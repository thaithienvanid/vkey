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

/// An engine built in this repository, for development. Never in a release build: a folder that
/// happens to be called `target` could hold anything, and what is found is installed for everybody.
#[cfg(unix)]
pub(crate) fn workspace_build(name: &str) -> Option<std::path::PathBuf> {
    if !cfg!(debug_assertions) {
        return None;
    }
    ["release", "debug"]
        .map(|profile| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../target")
                .join(profile)
                .join(name)
        })
        .into_iter()
        .find(|path| path.exists())
}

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
    use std::ffi::OsStr;
    use std::fs;
    use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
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
        let script = |args: &[&OsStr]| {
            Command::new("/bin/sh")
                .args(["-c", include_str!("install_ime.sh"), "install_ime"])
                .args(args)
                .output()
                .unwrap()
        };
        let digest = || {
            let out = script(&["--digest".as_ref(), stage.as_ref()]);
            String::from_utf8(out.stdout).unwrap().trim().to_string()
        };
        let install_verified = |digest: &str| {
            script(&[stage.as_ref(), bundle.as_ref(), digest.as_ref()])
                .status
                .success()
        };
        let install = || install_verified(&digest());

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

        // What was there before cannot lead the new files out of the bundle.
        let outside = root.join("outside");
        fs::create_dir(&outside).unwrap();
        fs::remove_dir_all(bundle.join("Contents/Resources")).unwrap();
        symlink(&outside, bundle.join("Contents/Resources")).unwrap();
        assert!(install());
        assert!(bundle.join("Contents/Resources/new only").exists());
        assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);

        // The files are exchanged while the administrator prompt is open.
        let approved = digest();
        assert_eq!(approved.len(), 64);
        fs::remove_file(dir.join("called")).unwrap();
        let tamperings: [&dyn Fn(); 3] = [
            &|| write_bundle(&stage, "evil", "new only"),
            &|| fs::write(stage.join("Contents/more"), "").unwrap(),
            &|| symlink("/bin/sh", stage.join("Contents/link")).unwrap(),
        ];
        for tamper in tamperings {
            tamper();
            assert!(!install_verified(&approved));
            assert!(!dir.join("called").exists(), "nothing of it was run");
            assert_eq!(
                fs::read_to_string(bundle.join("Contents/Resources/new only")).unwrap(),
                "two"
            );
            fs::remove_dir_all(&stage).unwrap();
            write_bundle(&stage, "two", "new only");
        }
        assert!(install_verified(&approved));

        // The new copy cannot be made: what is installed stays as it is.
        fs::remove_dir_all(&stage).unwrap();
        assert!(!install_verified(&approved));
        assert!(bundle.join("Contents/MacOS/vkey-ime").exists());
        fs::remove_dir_all(&root).unwrap();
    }
}
