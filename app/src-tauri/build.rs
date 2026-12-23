fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=objc/tis_bridge.m");

        cc::Build::new()
            .file("objc/tis_bridge.m")
            .flag("-fobjc-arc")
            .compile("vkey_tis_bridge");

        println!("cargo:rustc-link-lib=framework=Foundation");
        println!("cargo:rustc-link-lib=framework=AppKit");
        println!("cargo:rustc-link-lib=framework=Carbon");
        println!("cargo:rustc-link-lib=framework=CoreServices");
    }

    tauri_build::build();
}
