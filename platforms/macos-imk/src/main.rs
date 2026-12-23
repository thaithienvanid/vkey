// The session logic is platform-neutral, so its tests run on every CI host.
#[cfg(any(target_os = "macos", test))]
mod controller;
#[cfg(any(target_os = "macos", test))]
mod plan;

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn vkey_imk_run_main() -> i32;
    fn vkey_imk_register_input_source() -> i32;
}

#[cfg(target_os = "macos")]
fn main() {
    // Run by the installer as root, so before anything that touches the user's settings.
    if std::env::args().any(|arg| arg == "--register-input-source") {
        std::process::exit(unsafe { vkey_imk_register_input_source() });
    }
    let _ = vkey_adapter::init_global();
    let code = unsafe { vkey_imk_run_main() };
    std::process::exit(code);
}

#[cfg(not(target_os = "macos"))]
fn main() {}
