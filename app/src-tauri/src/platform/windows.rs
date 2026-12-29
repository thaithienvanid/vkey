use crate::{ImeError, ImeErrorCode};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use tauri::Manager;
use vkey_config::{ImeStatus, RunningApp};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_CANCELLED, FreeLibrary, HANDLE, HWND, LPARAM, MAX_PATH, WAIT_OBJECT_0,
};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows::Win32::System::Threading::{
    GetExitCodeProcess, INFINITE, OpenProcess, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW, WaitForSingleObject,
};
use windows::Win32::UI::Input::KeyboardAndMouse::HKL;
use windows::Win32::UI::Shell::{
    FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS,
    SHELLEXECUTEINFOW, SHGetKnownFolderPath, ShellExecuteExW, ShellExecuteW,
};
use windows::Win32::UI::TextServices::{
    CLSID_TF_InputProcessorProfiles, ITfInputProcessorProfileMgr, TF_INPUTPROCESSORPROFILE,
    TF_IPP_FLAG_ACTIVE, TF_IPP_FLAG_ENABLED, TF_IPPMF_FORSESSION, TF_PROFILETYPE_INPUTPROCESSOR,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextLengthW, GetWindowThreadProcessId, IsWindowVisible, SW_HIDE,
    SW_SHOWNORMAL,
};
use windows::core::{BOOL, GUID, HRESULT, HSTRING, PCWSTR, PWSTR, s, w};

const LANGID_VIETNAMESE: u16 = 0x042A;
const CLSID_VKEY: GUID = GUID::from_u128(0x8b4e3c12_9f2a_4d7e_a615_5e2c89d14b70);
const GUID_PROFILE_VI: GUID = GUID::from_u128(0xc3a72104_6e8b_49d2_95f1_7a4d3e8b2c01);
/// `<language>:<text service class><profile>`, the format of `InstallLayoutOrTip`.
const LAYOUT_OR_TIP: PCWSTR =
    w!("0x042a:{8B4E3C12-9F2A-4D7E-A615-5E2C89D14B70}{C3A72104-6E8B-49D2-95F1-7A4D3E8B2C01}");
/// Flag of `InstallLayoutOrTip`; no public header defines it.
const ILOT_UNINSTALL: u32 = 1;

const DLL_NAME: &str = "vkey_tsf.dll";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const CONFLICTING_HOOK_EXES: &[(&str, &str)] = &[
    ("UniKeyNT.exe", "UniKey"),
    ("EVKey64.exe", "EVKey"),
    ("EVKey32.exe", "EVKey"),
    ("OpenKey64.exe", "OpenKey"),
    ("OpenKey32.exe", "OpenKey"),
];

struct ComGuard(HRESULT);

impl ComGuard {
    fn new() -> Self {
        Self(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) })
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0.is_ok() {
            unsafe { CoUninitialize() };
        }
    }
}

/// `%ProgramFiles%\VKey\vkey_tsf.dll`: readable by Store apps, writable only by administrators.
fn dll_install_path() -> PathBuf {
    // Not from the environment, which other programs of the user can change: administrators run
    // what is found here.
    let known = unsafe {
        SHGetKnownFolderPath(&FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, None).map(|path| {
            let folder = PathBuf::from(OsString::from_wide(path.as_wide()));
            CoTaskMemFree(Some(path.as_ptr().cast()));
            folder
        })
    };
    known
        .unwrap_or_else(|_| PathBuf::from(r"C:\Program Files"))
        .join("VKey")
        .join(DLL_NAME)
}

/// The engine to install: the copy that the installer puts next to this application, in a folder
/// that only administrators can change. Development builds take it from the workspace instead.
fn find_source_tsf_dll(app: &tauri::AppHandle) -> Option<PathBuf> {
    let bundled = app
        .path()
        .resource_dir()
        .ok()
        .map(|dir| dir.join("engine").join(DLL_NAME));
    let workspace = cfg!(debug_assertions).then(|| {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(r"..\..\target\debug")
            .join(DLL_NAME)
    });
    bundled.into_iter().chain(workspace).find(|p| p.exists())
}

fn profile_manager() -> windows::core::Result<ITfInputProcessorProfileMgr> {
    unsafe { CoCreateInstance(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER) }
}

/// Flags of the registered VKey profile (`TF_IPP_FLAG_*`), or `None` if it is not registered.
fn profile_flags() -> Option<u32> {
    let _com = ComGuard::new();
    let mut profile = TF_INPUTPROCESSORPROFILE::default();
    unsafe {
        profile_manager()
            .ok()?
            .GetProfile(
                TF_PROFILETYPE_INPUTPROCESSOR,
                LANGID_VIETNAMESE,
                &CLSID_VKEY,
                &GUID_PROFILE_VI,
                HKL::default(),
                &mut profile,
            )
            .ok()?;
    }
    (profile.clsid == CLSID_VKEY).then_some(profile.dwFlags)
}

fn system_directory() -> Result<PathBuf, ImeError> {
    let mut path = [0u16; MAX_PATH as usize];
    let len = unsafe { GetSystemDirectoryW(Some(&mut path)) } as usize;
    match path.get(..len) {
        Some(path) if len > 0 => Ok(PathBuf::from(OsString::from_wide(path))),
        _ => Err(ImeError::from(
            "Could not find the Windows system folder".to_string(),
        )),
    }
}

/// Run `regsvr32` elevated on `dll` and wait for it. This shows the UAC prompt.
fn run_regsvr32_elevated(switches: &str, dll: &Path) -> Result<(), ImeError> {
    let _com = ComGuard::new();
    // The full path, so that no other file of that name is ever run as administrator.
    let program = HSTRING::from(system_directory()?.join("regsvr32.exe").as_path());
    let parameters = HSTRING::from(format!("/s {switches} \"{}\"", dll.display()));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(program.as_ptr()),
        lpParameters: PCWSTR(parameters.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    unsafe {
        ShellExecuteExW(&mut info).map_err(|e| {
            if e.code() == ERROR_CANCELLED.to_hresult() {
                ImeError::from(ImeErrorCode::Cancelled)
            } else {
                format!("Could not start regsvr32.exe: {e}").into()
            }
        })?;
        let mut exit_code = 1u32;
        let finished = WaitForSingleObject(info.hProcess, INFINITE) == WAIT_OBJECT_0
            && GetExitCodeProcess(info.hProcess, &mut exit_code).is_ok();
        let _ = CloseHandle(info.hProcess);
        if finished && exit_code == 0 {
            Ok(())
        } else {
            Err(format!(
                "regsvr32.exe failed with code {exit_code} for {}",
                dll.display()
            )
            .into())
        }
    }
}

/// Add VKey to the keyboards of the current user, or remove it with `ILOT_UNINSTALL`.
fn change_user_keyboards(flags: u32) -> bool {
    type InstallLayoutOrTip = unsafe extern "system" fn(PCWSTR, u32) -> BOOL;
    unsafe {
        // `input.dll` has no import library; Microsoft documents loading it dynamically.
        let Ok(input) = LoadLibraryExW(w!("input.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else {
            return false;
        };
        let added = GetProcAddress(input, s!("InstallLayoutOrTip")).is_some_and(|address| {
            let install: InstallLayoutOrTip = std::mem::transmute(address);
            install(LAYOUT_OR_TIP, flags).as_bool()
        });
        let _ = FreeLibrary(input);
        added
    }
}

/// Switch the current session to VKey.
fn activate_for_session() -> bool {
    let _com = ComGuard::new();
    unsafe {
        profile_manager().is_ok_and(|mgr| {
            mgr.ActivateProfile(
                TF_PROFILETYPE_INPUTPROCESSOR,
                LANGID_VIETNAMESE,
                &CLSID_VKEY,
                &GUID_PROFILE_VI,
                HKL::default(),
                TF_IPPMF_FORSESSION,
            )
            .is_ok()
        })
    }
}

fn running_process_names() -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return names;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = Process32FirstW(snapshot, &mut entry);
        while found.is_ok() {
            let len = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            names.insert(String::from_utf16_lossy(&entry.szExeFile[..len]));
            found = Process32NextW(snapshot, &mut entry);
        }
        let _ = CloseHandle(snapshot);
    }
    names
}

fn detect_conflicting_apps(procs: &BTreeSet<String>) -> Vec<String> {
    let mut found = Vec::new();
    for &(exe, label) in CONFLICTING_HOOK_EXES {
        if procs.iter().any(|p| p.eq_ignore_ascii_case(exe))
            && !found.iter().any(|n: &String| n == label)
        {
            found.push(label.to_string());
        }
    }
    found
}

fn system_language_is_vi() -> bool {
    const PRIMARY_LANGUAGE_MASK: u16 = 0x3ff;
    let ui_language = unsafe { GetUserDefaultUILanguage() };
    ui_language & PRIMARY_LANGUAGE_MASK == LANGID_VIETNAMESE & PRIMARY_LANGUAGE_MASK
}

fn is_ime_outdated(app: &tauri::AppHandle) -> bool {
    find_source_tsf_dll(app).is_some_and(|src| super::files_differ(&src, &dll_install_path()))
}

/// Upgrading writes to `%ProgramFiles%` and needs a UAC prompt, which must never appear without
/// the user asking for it. The settings window offers the update through `ImeStatus::outdated`.
pub fn auto_upgrade_ime_if_needed(_app: &tauri::AppHandle) {}

pub fn query_ime_status(app: &tauri::AppHandle) -> ImeStatus {
    let dst = dll_install_path();
    let flags = profile_flags();
    let has_flag = |flag: u32| flags.is_some_and(|f| f & flag != 0);

    ImeStatus {
        installed: dst.exists(),
        registered: flags.is_some(),
        enabled: has_flag(TF_IPP_FLAG_ENABLED),
        selected: has_flag(TF_IPP_FLAG_ACTIVE),
        outdated: is_ime_outdated(app),
        conflicting_apps: detect_conflicting_apps(&running_process_names()),
        install_path: dst.display().to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        system_lang_vi: system_language_is_vi(),
        needs_kwin_setup: false,
        platform: "windows".to_string(),
    }
}

pub fn install_ime(app: &tauri::AppHandle) -> Result<ImeStatus, ImeError> {
    let source = find_source_tsf_dll(app).ok_or(ImeErrorCode::EngineMissing)?;
    // `/n /i` calls `DllInstall`, which copies the DLL into place and registers it.
    run_regsvr32_elevated("/n /i", &source)?;
    change_user_keyboards(0);
    activate_for_session();
    Ok(query_ime_status(app))
}

pub fn select_ime(app: &tauri::AppHandle) -> Result<ImeStatus, ImeError> {
    if !(change_user_keyboards(0) && activate_for_session()) {
        open_input_sources_settings();
    }
    Ok(query_ime_status(app))
}

pub fn quit_conflicting_imes(app: &tauri::AppHandle) -> ImeStatus {
    let procs = running_process_names();
    for &(exe, _) in CONFLICTING_HOOK_EXES {
        if procs.iter().any(|p| p.eq_ignore_ascii_case(exe)) {
            let _ = Command::new(system_directory().unwrap_or_default().join("taskkill.exe"))
                .args(["/IM", exe])
                .creation_flags(CREATE_NO_WINDOW)
                .status();
        }
    }
    std::thread::sleep(std::time::Duration::from_millis(350));
    query_ime_status(app)
}

pub fn uninstall_ime(app: &tauri::AppHandle) -> Result<ImeStatus, ImeError> {
    let dst = dll_install_path();
    if dst.exists() {
        run_regsvr32_elevated("/u /n /i", &dst)?;
    }
    change_user_keyboards(ILOT_UNINSTALL);
    Ok(query_ime_status(app))
}

fn shell_open(target: &str) -> Result<(), String> {
    let wide_target = HSTRING::from(target);
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &wide_target,
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    // Documented contract: values above 32 mean success.
    if result.0 as isize > 32 {
        Ok(())
    } else {
        Err(format!("Failed to open {target}"))
    }
}

pub fn open_input_sources_settings() {
    let _ = shell_open("ms-settings:regionlanguage");
}

pub fn open_external_url(url: &str) -> Result<(), String> {
    shell_open(url)
}

pub fn open_folder(dir: &Path) -> Result<(), String> {
    shell_open(&dir.to_string_lossy())
}

fn process_exe_name(pid: u32) -> Option<String> {
    let mut buf = [0u16; MAX_PATH as usize];
    let mut size = buf.len() as u32;
    unsafe {
        let process: HANDLE = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let result = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut size,
        );
        let _ = CloseHandle(process);
        result.ok()?;
    }
    let path = String::from_utf16_lossy(&buf[..size as usize]);
    path.rsplit('\\').next().map(str::to_string)
}

unsafe extern "system" fn collect_window_process(hwnd: HWND, pids: LPARAM) -> BOOL {
    unsafe {
        if IsWindowVisible(hwnd).as_bool() && GetWindowTextLengthW(hwnd) > 0 {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            (*(pids.0 as *mut BTreeSet<u32>)).insert(pid);
        }
    }
    true.into()
}

/// Applications with a visible window; background processes never receive typing.
pub fn list_running_apps() -> Vec<RunningApp> {
    let mut pids = BTreeSet::<u32>::new();
    unsafe {
        let _ = EnumWindows(Some(collect_window_process), LPARAM(&raw mut pids as isize));
    }
    let mut apps = BTreeMap::new();
    for exe in pids.into_iter().filter_map(process_exe_name) {
        let stem = Path::new(&exe).file_stem().unwrap_or_default();
        let name = stem.to_string_lossy().into_owned();
        apps.insert(exe, name);
    }
    apps.into_iter()
        .map(|(bundle_id, name)| RunningApp { bundle_id, name })
        .collect()
}

pub fn curl_binary() -> PathBuf {
    system_directory().unwrap_or_default().join("curl.exe")
}
