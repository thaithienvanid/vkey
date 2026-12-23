use std::path::Path;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "linux")]
pub use linux::*;
#[cfg(target_os = "macos")]
pub use macos::*;
#[cfg(target_os = "windows")]
pub use windows::*;

/// Return true if both `src` and `dst` exist on disk and their contents differ.
pub(crate) fn files_differ(src: &Path, dst: &Path) -> bool {
    let (Ok(m_src), Ok(m_dst)) = (std::fs::metadata(src), std::fs::metadata(dst)) else {
        return false;
    };
    if m_src.len() != m_dst.len() {
        return true;
    }
    match (std::fs::read(src), std::fs::read(dst)) {
        (Ok(b_src), Ok(b_dst)) => b_src != b_dst,
        _ => false,
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs;
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    use std::path::Path;
    use std::process::Command;

    /// A bundle whose program notes how it was called.
    fn write_bundle(path: &Path, version: &str, extra: &str) {
        let program = path.join("Contents/MacOS/vkey-ime");
        fs::create_dir_all(program.parent().unwrap()).unwrap();
        fs::create_dir_all(path.join("Contents/Resources")).unwrap();
        fs::write(path.join("Contents/Resources").join(extra), version).unwrap();
        fs::write(
            &program,
            format!(
                "#!/bin/sh\necho \"{version} $1\" > \"$(dirname \"$0\")/../../../called\"\nexit 1\n"
            ),
        )
        .unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn the_macos_install_script_updates_the_bundle_in_place() {
        let root = std::env::temp_dir().join(format!("vkey install '{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (stage, dir) = (root.join("stage.app"), root.join("Input Methods"));
        let bundle = dir.join("vkey-ime.app");
        let install = || {
            Command::new("/bin/sh")
                .args(["-c", include_str!("install_ime.sh"), "install_ime"])
                .args([&stage, &bundle])
                .status()
                .unwrap()
                .success()
        };

        write_bundle(&stage, "one", "old only");
        assert!(
            install(),
            "a failed registration must not fail the installation"
        );
        assert_eq!(
            fs::read_to_string(dir.join("called")).unwrap(),
            "one --register-input-source\n"
        );
        let folder = fs::metadata(&bundle).unwrap().ino();

        fs::remove_dir_all(&stage).unwrap();
        write_bundle(&stage, "two", "new only");
        fs::create_dir_all(dir.join("vkey.app")).unwrap();
        assert!(install());
        assert_eq!(
            fs::read_to_string(dir.join("called")).unwrap(),
            "two --register-input-source\n"
        );
        assert_eq!(fs::metadata(&bundle).unwrap().ino(), folder);
        assert!(bundle.join("Contents/Resources/new only").exists());
        assert!(!bundle.join("Contents/Resources/old only").exists());
        assert!(!dir.join("vkey.app").exists() && !dir.join(".vkey-ime.incoming").exists());

        // The new copy cannot be made: what is installed stays as it is.
        fs::remove_dir_all(&stage).unwrap();
        assert!(!install());
        assert!(bundle.join("Contents/MacOS/vkey-ime").exists());
        fs::remove_dir_all(&root).unwrap();
    }
}
