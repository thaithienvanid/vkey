use crate::guids::{
    CLSID_VKEY_STR, CLSID_VKEY_TEXT_SERVICE, GUID_VKEY_PROFILE_VI, LANGID_VIETNAMESE,
};
use crate::tsf::TextService;
use crate::win_core::is_same_file;
use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Once;
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_INVALIDARG, E_NOTIMPL, HINSTANCE,
    HMODULE, S_FALSE, S_OK, TRUE,
};
use windows::Win32::Storage::FileSystem::{MOVEFILE_DELAY_UNTIL_REBOOT, MoveFileExW};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize, IClassFactory, IClassFactory_Impl,
};
use windows::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_PIN, GetModuleFileNameW,
    GetModuleHandleExW,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
    RegCreateKeyExW, RegDeleteTreeW, RegSetValueExW,
};
use windows::Win32::System::SystemServices::DLL_PROCESS_ATTACH;
use windows::Win32::UI::Input::KeyboardAndMouse::HKL;
use windows::Win32::UI::Shell::{
    FOLDERID_ProgramFiles, FOLDERID_SystemX86, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
};
use windows::Win32::UI::TextServices::{
    CLSID_TF_CategoryMgr, CLSID_TF_InputProcessorProfiles, GUID_TFCAT_DISPLAYATTRIBUTEPROVIDER,
    GUID_TFCAT_TIP_KEYBOARD, GUID_TFCAT_TIPCAP_IMMERSIVESUPPORT, GUID_TFCAT_TIPCAP_SYSTRAYSUPPORT,
    ITfCategoryMgr, ITfInputProcessorProfileMgr, ITfTextInputProcessorEx,
};
use windows_core::{
    BOOL, GUID, HRESULT, IUnknown, Interface, PCWSTR, Ref, Result as WinResult, implement,
};

static DLL_INSTANCE: AtomicIsize = AtomicIsize::new(0);
/// Secure mode (`GUID_TFCAT_TIPCAP_SECUREMODE`) is deliberately left out: without it Windows does
/// not load the DLL on the logon screen or the UAC desktop.
const CATEGORIES: [GUID; 4] = [
    GUID_TFCAT_TIP_KEYBOARD,
    GUID_TFCAT_DISPLAYATTRIBUTEPROVIDER,
    GUID_TFCAT_TIPCAP_IMMERSIVESUPPORT,
    GUID_TFCAT_TIPCAP_SYSTRAYSUPPORT,
];

const DLL_NAME: &str = "vkey_tsf.dll";
/// Optional 32-bit build, needed by 32-bit applications, shipped next to the 64-bit one.
const DLL_NAME_X86: &str = "vkey_tsf_x86.dll";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

static DLL_LOCKS: AtomicU32 = AtomicU32::new(0);
static DLL_OBJECTS: AtomicU32 = AtomicU32::new(0);

fn saturating_dec(counter: &AtomicU32) {
    let mut cur = counter.load(Ordering::Relaxed);
    while cur > 0 {
        match counter.compare_exchange_weak(cur, cur - 1, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => break,
            Err(next) => cur = next,
        }
    }
}

pub(crate) fn inc_dll_objects() {
    DLL_OBJECTS.fetch_add(1, Ordering::Relaxed);
}

pub(crate) fn dec_dll_objects() {
    saturating_dec(&DLL_OBJECTS);
}

struct ComInitGuard {
    initialized: bool,
}

impl ComInitGuard {
    fn new() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self {
            initialized: hr == S_OK || hr == S_FALSE,
        }
    }
}

impl Drop for ComInitGuard {
    fn drop(&mut self) {
        if self.initialized {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

/// Keep the DLL loaded until the process exits. The configuration watcher runs on a thread whose
/// code lives in this DLL, so unloading it while that thread sleeps would crash the application.
pub(crate) fn pin_module() {
    static PIN: Once = Once::new();
    PIN.call_once(|| {
        let mut module = HMODULE::default();
        let pinned = unsafe {
            GetModuleHandleExW(
                GET_MODULE_HANDLE_EX_FLAG_PIN | GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
                PCWSTR(&raw const DLL_INSTANCE as *const u16),
                &mut module,
            )
        };
        if pinned.is_err() {
            // A count that is never taken back: `DllCanUnloadNow` says no from now on.
            inc_dll_objects();
        }
    });
}

fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn current_dll_path() -> Option<String> {
    let raw = DLL_INSTANCE.load(Ordering::Relaxed);
    if raw == 0 {
        return None;
    }
    module_path(Some(HMODULE(raw as *mut c_void)))
}

/// Full path of a loaded module, or of the application itself.
pub(crate) fn module_path(module: Option<HMODULE>) -> Option<String> {
    // Almost every path fits into the first size, and no path is longer than the last.
    for size in [260, 32_768] {
        let mut buf = vec![0u16; size];
        let len = unsafe { GetModuleFileNameW(module, &mut buf) } as usize;
        if len == 0 {
            return None;
        }
        // A path that was cut off fills the buffer.
        if len < size {
            return Some(String::from_utf16_lossy(&buf[..len]));
        }
    }
    None
}

// The factory must stay on its apartment thread: a text service that it creates belongs there.
#[implement(IClassFactory, Agile = false)]
struct ClassFactory;

impl ClassFactory {
    fn new() -> Self {
        inc_dll_objects();
        Self
    }
}

impl Drop for ClassFactory {
    fn drop(&mut self) {
        dec_dll_objects();
    }
}

impl IClassFactory_Impl for ClassFactory_Impl {
    fn CreateInstance(
        &self,
        punkouter: Ref<'_, IUnknown>,
        riid: *const GUID,
        ppvobject: *mut *mut c_void,
    ) -> WinResult<()> {
        catch_unwind(AssertUnwindSafe(|| {
            if ppvobject.is_null() || riid.is_null() {
                return Err(E_INVALIDARG.into());
            }
            unsafe {
                *ppvobject = std::ptr::null_mut();
            }
            if punkouter.is_some() {
                return Err(CLASS_E_NOAGGREGATION.into());
            }

            let service: ITfTextInputProcessorEx = TextService::new().into();
            unsafe { service.query(riid, ppvobject) }.ok()
        }))
        .unwrap_or_else(|_| Err(E_FAIL.into()))
    }

    fn LockServer(&self, flock: BOOL) -> WinResult<()> {
        if flock.as_bool() {
            DLL_LOCKS.fetch_add(1, Ordering::Relaxed);
        } else {
            saturating_dec(&DLL_LOCKS);
        }
        Ok(())
    }
}

fn write_reg_sz(subkey: &str, value_name: Option<&str>, data: &str) -> WinResult<()> {
    let subkey_w = wide_null(subkey);
    let mut hkey = HKEY::default();
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(subkey_w.as_ptr()),
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
    };
    status.ok()?;

    let name_w = value_name.map(wide_null);
    let name_ptr = name_w
        .as_ref()
        .map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr()));
    let data_w = wide_null(data);
    let data_bytes =
        unsafe { std::slice::from_raw_parts(data_w.as_ptr() as *const u8, data_w.len() * 2) };

    let set_status = unsafe { RegSetValueExW(hkey, name_ptr, None, REG_SZ, Some(data_bytes)) };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    set_status.ok()
}

/// Register the COM class for the whole machine. `ITfInputProcessorProfileMgr::RegisterProfile`
/// writes `HKLM\SOFTWARE\Microsoft\CTF\TIP`, so registration needs an elevated process anyway,
/// and COM ignores per-user classes in elevated applications.
fn register_com_class(dll_path: &str) -> WinResult<()> {
    let clsid_key = format!("Software\\Classes\\CLSID\\{CLSID_VKEY_STR}");
    let inproc_key = format!("{clsid_key}\\InprocServer32");
    write_reg_sz(&clsid_key, None, "VKey Vietnamese Text Service")?;
    write_reg_sz(&inproc_key, None, dll_path)?;
    write_reg_sz(&inproc_key, Some("ThreadingModel"), "Apartment")?;
    Ok(())
}

fn unregister_com_class() {
    let clsid_key = wide_null(&format!("Software\\Classes\\CLSID\\{CLSID_VKEY_STR}"));
    unsafe {
        let _ = RegDeleteTreeW(HKEY_LOCAL_MACHINE, PCWSTR(clsid_key.as_ptr()));
    }
}

/// The keys as VKey expects them. Without a substitute, Windows would use its own layout for
/// Vietnamese, whose number row types `ă`, `â` and tone marks instead of digits.
const US_LAYOUT: HKL = HKL(0x0409_0409 as *mut core::ffi::c_void);

fn register_tsf_profile_and_categories(dll_path: &str) -> WinResult<()> {
    let profile_mgr: ITfInputProcessorProfileMgr =
        unsafe { CoCreateInstance(&CLSID_TF_InputProcessorProfiles, None, CLSCTX_INPROC_SERVER)? };
    let desc: Vec<u16> = "VKey — Vietnamese".encode_utf16().collect();
    let icon: Vec<u16> = dll_path.encode_utf16().collect();

    unsafe {
        profile_mgr.RegisterProfile(
            &CLSID_VKEY_TEXT_SERVICE,
            LANGID_VIETNAMESE,
            &GUID_VKEY_PROFILE_VI,
            &desc,
            &icon,
            0,
            US_LAYOUT,
            0,
            true,
            0,
        )?;
    }

    let cat_mgr: ITfCategoryMgr =
        unsafe { CoCreateInstance(&CLSID_TF_CategoryMgr, None, CLSCTX_INPROC_SERVER)? };
    for cat in CATEGORIES {
        unsafe {
            cat_mgr.RegisterCategory(&CLSID_VKEY_TEXT_SERVICE, &cat, &CLSID_VKEY_TEXT_SERVICE)?;
        }
    }
    Ok(())
}

fn unregister_tsf_profile_and_categories() {
    if let Ok(profile_mgr) = unsafe {
        CoCreateInstance::<_, ITfInputProcessorProfileMgr>(
            &CLSID_TF_InputProcessorProfiles,
            None,
            CLSCTX_INPROC_SERVER,
        )
    } {
        unsafe {
            let _ = profile_mgr.UnregisterProfile(
                &CLSID_VKEY_TEXT_SERVICE,
                LANGID_VIETNAMESE,
                &GUID_VKEY_PROFILE_VI,
                0,
            );
        }
    }
    if let Ok(cat_mgr) = unsafe {
        CoCreateInstance::<_, ITfCategoryMgr>(&CLSID_TF_CategoryMgr, None, CLSCTX_INPROC_SERVER)
    } {
        for cat in CATEGORIES {
            unsafe {
                let _ = cat_mgr.UnregisterCategory(
                    &CLSID_VKEY_TEXT_SERVICE,
                    &cat,
                    &CLSID_VKEY_TEXT_SERVICE,
                );
            }
        }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn DllMain(hinst: HINSTANCE, reason: u32, _reserved: *mut c_void) -> BOOL {
    let _ = catch_unwind(|| {
        if reason == DLL_PROCESS_ATTACH {
            DLL_INSTANCE.store(hinst.0 as isize, Ordering::Relaxed);
        }
    });
    TRUE
}

/// # Safety
/// Called by COM (`CoGetClassObject`) with valid `rclsid`, `riid`, and `ppv` pointers.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(
    rclsid: *const GUID,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    catch_unwind(AssertUnwindSafe(|| {
        if rclsid.is_null() || riid.is_null() || ppv.is_null() {
            return E_INVALIDARG;
        }
        unsafe {
            *ppv = std::ptr::null_mut();
        }
        if unsafe { *rclsid } != CLSID_VKEY_TEXT_SERVICE {
            return CLASS_E_CLASSNOTAVAILABLE;
        }

        let factory: IClassFactory = ClassFactory::new().into();
        unsafe { factory.query(riid, ppv) }
    }))
    .unwrap_or(E_FAIL)
}

#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    if DLL_LOCKS.load(Ordering::Relaxed) == 0 && DLL_OBJECTS.load(Ordering::Relaxed) == 0 {
        S_OK
    } else {
        S_FALSE
    }
}

fn register(dll_path: &str) -> WinResult<()> {
    let _com = ComInitGuard::new();
    register_com_class(dll_path)?;
    register_tsf_profile_and_categories(dll_path)
}

fn unregister() {
    let _com = ComInitGuard::new();
    unregister_tsf_profile_and_categories();
    unregister_com_class();
}

fn known_folder(id: &GUID) -> WinResult<PathBuf> {
    unsafe {
        let raw = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None)?;
        let path = raw.to_string();
        CoTaskMemFree(Some(raw.0 as *const c_void));
        Ok(PathBuf::from(path?))
    }
}

/// Delete a file that other applications may have loaded. A loaded DLL cannot be deleted but can
/// be renamed, which frees its name now; the renamed copy goes away at the next restart.
fn retire_file(path: &Path) -> std::io::Result<()> {
    if !path.exists() || std::fs::remove_file(path).is_ok() {
        return Ok(());
    }
    let retired = (0..1000u32)
        .map(|n| path.with_extension(format!("dll.{n}.old")))
        .find(|p| !p.exists() || std::fs::remove_file(p).is_ok())
        .ok_or_else(|| std::io::Error::other("too many retired DLLs"))?;
    std::fs::rename(path, &retired)?;
    delete_on_restart(&retired);
    Ok(())
}

fn delete_on_restart(path: &Path) {
    let wide = wide_null(&path.to_string_lossy());
    unsafe {
        let _ = MoveFileExW(
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            MOVEFILE_DELAY_UNTIL_REBOOT,
        );
    }
}

/// Run the 32-bit `regsvr32` for the 32-bit DLL, whose registry view is separate.
fn regsvr32_x86(dll: &Path, unregister: bool) -> WinResult<()> {
    // `SysWOW64` on 64-bit Windows.
    let mut command = Command::new(known_folder(&FOLDERID_SystemX86)?.join("regsvr32.exe"));
    command.arg("/s").creation_flags(CREATE_NO_WINDOW);
    if unregister {
        command.arg("/u");
    }
    if command.arg(dll).status()?.success() {
        Ok(())
    } else {
        Err(E_FAIL.into())
    }
}

fn install_dir() -> WinResult<PathBuf> {
    Ok(known_folder(&FOLDERID_ProgramFiles)?.join("VKey"))
}

/// Copy the DLLs to `%ProgramFiles%/VKey` and register them there. That folder is readable by
/// Store (AppContainer) applications and only writable by administrators, which matters for a
/// DLL that Windows loads into every application. The settings application is usually installed in
/// the same folder.
///
/// Only the 64-bit DLL does this. The 32-bit one would take the 64-bit name, in a folder of its own.
fn install() -> WinResult<()> {
    if cfg!(target_pointer_width = "32") {
        return Err(E_NOTIMPL.into());
    }
    let source = PathBuf::from(current_dll_path().ok_or(E_FAIL)?);
    let dir = install_dir()?;
    std::fs::create_dir_all(&dir)?;
    let target = dir.join(DLL_NAME);
    let target_x86 = dir.join(DLL_NAME_X86);
    if !is_same_file(&source, &target) {
        let source_x86 = source.with_file_name(DLL_NAME_X86);
        retire_file(&target)?;
        std::fs::copy(&source, &target)?;
        retire_file(&target_x86)?;
        if source_x86.exists() {
            std::fs::copy(&source_x86, &target_x86)?;
        }
    }
    register(&target.to_string_lossy())?;
    if target_x86.exists() {
        regsvr32_x86(&target_x86, false)?;
    }
    Ok(())
}

fn uninstall() -> WinResult<()> {
    let dir = install_dir()?;
    let x86 = dir.join(DLL_NAME_X86);
    if x86.exists() {
        let _ = regsvr32_x86(&x86, true);
    }
    unregister();
    retire_file(&dir.join(DLL_NAME))?;
    retire_file(&x86)?;
    if std::fs::remove_dir(&dir).is_err() {
        delete_on_restart(&dir);
    }
    Ok(())
}

fn to_hresult(result: WinResult<()>) -> HRESULT {
    result.map_or_else(|e| e.code(), |()| S_OK)
}

/// Register the DLL where it is: `regsvr32 vkey_tsf.dll`, elevated.
#[unsafe(no_mangle)]
pub extern "system" fn DllRegisterServer() -> HRESULT {
    catch_unwind(|| match current_dll_path() {
        Some(path) => to_hresult(register(&path)),
        None => E_FAIL,
    })
    .unwrap_or(E_FAIL)
}

#[unsafe(no_mangle)]
pub extern "system" fn DllUnregisterServer() -> HRESULT {
    catch_unwind(|| {
        unregister();
        S_OK
    })
    .unwrap_or(E_FAIL)
}

/// Install to or remove from `%ProgramFiles%/VKey`: `regsvr32 /n /i vkey_tsf.dll` and
/// `regsvr32 /u /n /i vkey_tsf.dll`. Because the DLL installs itself, one elevation prompt is
/// enough and no script runs elevated.
#[unsafe(no_mangle)]
pub extern "system" fn DllInstall(binstall: BOOL, _command_line: PCWSTR) -> HRESULT {
    catch_unwind(|| {
        to_hresult(if binstall.as_bool() {
            install()
        } else {
            uninstall()
        })
    })
    .unwrap_or(E_FAIL)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::TextServices::ITfFnConfigure;

    #[test]
    fn windows_settings_can_create_the_options_interface() {
        let mut factory: Option<IClassFactory> = None;
        unsafe {
            DllGetClassObject(
                &CLSID_VKEY_TEXT_SERVICE,
                &IClassFactory::IID,
                (&raw mut factory).cast(),
            )
            .ok()
            .unwrap();
            let configure: ITfFnConfigure = factory.unwrap().CreateInstance(None).unwrap();
            assert_eq!(configure.GetDisplayName().unwrap(), "VKey");
            // The settings application is not installed where the tests run.
            assert_eq!(
                configure
                    .Show(Default::default(), LANGID_VIETNAMESE, &GUID_VKEY_PROFILE_VI)
                    .is_ok(),
                crate::settings_app::is_installed()
            );
        }
    }
}
