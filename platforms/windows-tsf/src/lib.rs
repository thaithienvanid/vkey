pub mod guids;
pub mod win_core;

#[cfg(target_os = "windows")]
mod display_attribute;
#[cfg(target_os = "windows")]
mod dll;
#[cfg(target_os = "windows")]
mod language_bar;
#[cfg(target_os = "windows")]
mod settings_app;
#[cfg(target_os = "windows")]
mod tsf;

#[cfg(target_os = "windows")]
pub use dll::{
    DllCanUnloadNow, DllGetClassObject, DllInstall, DllMain, DllRegisterServer, DllUnregisterServer,
};
