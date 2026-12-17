fn main() {
    // `tauri::generate_context!` needs the built UI folder to exist. Make a
    // placeholder so `cargo check`/`clippy` work before `trunk build` has run;
    // release builds always build the real UI first (scripts/bundle-macos.sh).
    let dist = std::path::Path::new("../ui/dist");
    if !dist.join("index.html").exists() {
        std::fs::create_dir_all(dist).expect("create ../ui/dist");
        std::fs::write(
            dist.join("index.html"),
            "<!doctype html><p>Run <code>trunk build</code> in app/ui first.</p>",
        )
        .expect("write placeholder index.html");
    }
    tauri_build::build();
}
