fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }

    println!("cargo:rerun-if-changed=objc/VKeyIMKBridge.m");
    println!("cargo:rerun-if-changed=objc/VKeyIMKBridge.h");

    cc::Build::new()
        .file("objc/VKeyIMKBridge.m")
        .flag("-fobjc-arc")
        .flag("-Wno-deprecated-declarations")
        // A method that the client of an input method does not have.
        .flag("-Werror=objc-method-access")
        .compile("vkey_imk_bridge");

    println!("cargo:rustc-link-lib=framework=Foundation");
    println!("cargo:rustc-link-lib=framework=AppKit");
    println!("cargo:rustc-link-lib=framework=InputMethodKit");
    println!("cargo:rustc-link-lib=framework=Carbon");
}
