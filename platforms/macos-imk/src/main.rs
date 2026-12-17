//! vkey input source for macOS.
//!
//! macOS launches this binary from `~/Library/Input Methods/vkey.app`.
//! `vkey --register` registers and enables the input source after install.

#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

mod hotkey;
mod keys;
#[macro_use]
mod log;
mod respond;

#[cfg(target_os = "macos")]
mod mac;

#[cfg(target_os = "macos")]
fn main() {
    mac::main();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("vkey's InputMethodKit input source only runs on macOS.");
    std::process::exit(1);
}
