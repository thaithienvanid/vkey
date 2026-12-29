//! Opening the VKey settings application from the text service.

use std::ffi::c_void;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, HWND};
use windows::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, RRF_NOEXPAND, RRF_RT_REG_SZ, RegGetValueW,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows_core::{Error, HSTRING, PCWSTR, Result as WinResult, w};

/// Written by the installer (`app/src-tauri/windows/installer.nsh`). `App Paths` is where Windows
/// applications record their location, and 32-bit and 64-bit applications share it.
const APP_PATH_KEY: PCWSTR =
    w!(r"Software\Microsoft\Windows\CurrentVersion\App Paths\vkey-settings.exe");

/// The default value of `key`, if it is a string.
fn default_string(root: HKEY, key: PCWSTR) -> Option<HSTRING> {
    // The longest path Windows accepts, and its terminator.
    let mut buffer = vec![0u16; 32_768];
    let mut size = size_of_val(buffer.as_slice()) as u32;
    unsafe {
        RegGetValueW(
            root,
            key,
            PCWSTR::null(),
            RRF_RT_REG_SZ | RRF_NOEXPAND,
            None,
            Some(buffer.as_mut_ptr().cast::<c_void>()),
            Some(&mut size),
        )
        .ok()
        .ok()?;
    }
    // `RegGetValueW` always terminates the string and counts the terminator.
    let length = (size as usize / 2).checked_sub(1).filter(|&n| n > 0)?;
    Some(HSTRING::from_wide(&buffer[..length]))
}

/// Full path of the installed settings application.
fn path() -> Option<HSTRING> {
    default_string(HKEY_LOCAL_MACHINE, APP_PATH_KEY)
}

pub fn is_installed() -> bool {
    path().is_some()
}

pub fn open(parent: Option<HWND>) -> WinResult<()> {
    let path = path().ok_or_else(|| Error::from(ERROR_FILE_NOT_FOUND.to_hresult()))?;
    let result = unsafe {
        ShellExecuteW(
            parent,
            w!("open"),
            &path,
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    // Documented contract: values above 32 mean success.
    if result.0 as isize > 32 {
        Ok(())
    } else {
        Err(Error::from_thread())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_DWORD, REG_SZ, RegDeleteTreeW, RegSetKeyValueW,
    };

    #[test]
    fn only_a_non_empty_string_is_a_path() {
        let key = HSTRING::from(format!(r"Software\VKeyAppPathTest-{}", std::process::id()));
        let key = PCWSTR(key.as_ptr());
        let read = || default_string(HKEY_CURRENT_USER, key);
        let write = |ty, data: &[u16]| unsafe {
            let size = size_of_val(data) as u32;
            let data = Some(data.as_ptr().cast());
            RegSetKeyValueW(HKEY_CURRENT_USER, key, None, ty, data, size)
                .ok()
                .unwrap();
        };
        assert_eq!(read(), None);
        write(REG_DWORD.0, &[1, 0]);
        assert_eq!(read(), None);
        write(REG_SZ.0, &[0]);
        assert_eq!(read(), None);
        let path = r"C:\Thư mục\vkey-settings.exe";
        write(
            REG_SZ.0,
            &path.encode_utf16().chain([0]).collect::<Vec<_>>(),
        );
        assert_eq!(read(), Some(HSTRING::from(path)));
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, key).ok().unwrap() };
    }
}
