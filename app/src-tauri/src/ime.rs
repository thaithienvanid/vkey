//! Installing and inspecting the platform input source.
//!
//! macOS: the input source ships inside this app, zipped, at
//! `Contents/Resources/InputMethod.zip`, and is unzipped to
//! `~/Library/Input Methods/vkey.app`. It is zipped so macOS never sees a
//! second launchable copy with the same bundle ID. Its `--status` and `--register`
//! commands do the macOS-specific work, so this app needs no Carbon code.

#[cfg(not(target_os = "macos"))]
use vkey_config::ImeStatus;

#[cfg(target_os = "macos")]
mod mac {
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use tauri::Manager;
    use vkey_config::ImeStatus;

    /// Bundle ID of the input source.
    const IME_ID: &str = "io.github.thaithienvanid.inputmethod.vkey";

    fn installed() -> Option<PathBuf> {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Input Methods/vkey.app"))
    }

    fn bundled(app: &tauri::AppHandle) -> Option<PathBuf> {
        let path = app.path().resource_dir().ok()?.join("InputMethod.zip");
        path.exists().then_some(path)
    }

    /// The build version written into the input source's Info.plist.
    fn version(bundle: &Path) -> Option<String> {
        let info: plist::Dictionary = plist::from_file(bundle.join("Contents/Info.plist")).ok()?;
        let key = |k| {
            info.get(k)
                .and_then(plist::Value::as_string)
                .map(str::to_string)
        };
        key("VKeyBuildVersion").or_else(|| key("CFBundleShortVersionString"))
    }

    /// Whether macOS has vkey's Vietnamese mode turned on. Asked through Text
    /// Input Sources directly: running the input source binary to ask would
    /// make macOS switch the user back to ABC when that copy quits.
    /// Both modes, Vietnamese and English, are in the input menu.
    fn enabled() -> bool {
        let modes: Vec<_> = vkey_macos_tis::status(IME_ID)
            .into_iter()
            .filter(|s| s.selectable)
            .collect();
        !modes.is_empty() && modes.iter().all(|s| s.enabled)
    }

    pub fn status(app: &tauri::AppHandle) -> ImeStatus {
        let mut status = ImeStatus {
            supported: true,
            ..ImeStatus::default()
        };
        // The input source is built with this app, so it carries this app's version.
        status.bundled_version = bundled(app).map(|_| vkey_config::BUILD_VERSION.to_string());
        let Some(path) = installed().filter(|p| p.exists()) else {
            return status;
        };
        status.installed = true;
        status.version = version(&path);
        let sources = vkey_macos_tis::status(IME_ID);
        status.enabled = sources.iter().any(|s| s.id.ends_with(".vi") && s.enabled);
        status.selected = sources.iter().any(|s| s.selected);
        status
    }

    /// Runs a command; on failure the error carries what it printed.
    fn run(cmd: &mut Command, what: &str) -> Result<(), String> {
        let out = cmd.output().map_err(|e| format!("{what} failed: {e}"))?;
        if out.status.success() {
            return Ok(());
        }
        let detail = String::from_utf8_lossy(&out.stderr);
        let detail = detail.trim();
        Err(if detail.is_empty() {
            format!("{what} failed ({}).", out.status)
        } else {
            format!("{what} failed: {detail}")
        })
    }

    pub fn install(app: &tauri::AppHandle) -> Result<(), String> {
        // An update of an input source macOS already has turned on only swaps
        // the files: registering again can leave macOS's saved list of input
        // sources out of step with what it shows.
        let already_on = installed().is_some_and(|p| p.exists()) && enabled();
        let was_selected = vkey_macos_tis::status(IME_ID).iter().any(|s| s.selected);
        let src = bundled(app).ok_or("This copy of vkey does not include the input source.")?;
        let dest = installed().ok_or("HOME is not set.")?;
        let dir = dest.parent().expect("has a parent");
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("Could not create {}: {e}", dir.display()))?;

        // Quit the running input source; macOS starts the new one on the next key.
        let _ = Command::new("/usr/bin/pkill").args(["-x", "vkey"]).status();
        if dest.exists() {
            std::fs::remove_dir_all(&dest)
                .map_err(|e| format!("Could not replace {}: {e}", dest.display()))?;
        }
        run(
            Command::new("/usr/bin/ditto")
                .args(["-x", "-k"])
                .arg(&src)
                .arg(dir),
            "Unpacking the input source",
        )?;
        let binary = dest.join("Contents/MacOS/vkey");
        if !binary.exists() {
            return Err(format!(
                "Copying left no input source at {}.",
                dest.display()
            ));
        }
        // macOS cannot ask the user to approve an input source, so the copy
        // must not carry the download's quarantine flag.
        let _ = Command::new("/usr/bin/xattr")
            .args(["-dr", "com.apple.quarantine"])
            .arg(&dest)
            .status();
        // Adding and selecting happen here, in this long-lived app, never in
        // a copy of the input source: macOS treats that copy quitting as vkey
        // quitting. The input helpers restart to read the new list, so the
        // app calls `turn_on` again until vkey is in the menu and selected.
        // On a first install or a selected update, vkey is selected again.
        if !already_on || was_selected {
            turn_on_at(&dest);
        }
        Ok(())
    }

    fn turn_on_at(dest: &Path) -> bool {
        let Some(path) = dest.to_str() else {
            return false;
        };
        let (vi, en) = (format!("{IME_ID}.vi"), format!("{IME_ID}.en"));
        vkey_macos_tis::turn_on(path, IME_ID, &[&vi, &en], &vi)
    }

    /// Adds both vkey input modes to the user's input sources if they are
    /// missing (registering vkey first if needed), and selects Vietnamese.
    pub fn turn_on() {
        if let Some(dest) = installed().filter(|p| p.exists()) {
            turn_on_at(&dest);
        }
    }

    pub fn open_input_sources() -> Result<(), String> {
        crate::open("x-apple.systempreferences:com.apple.Keyboard-Settings.extension".as_ref())
    }
}

#[cfg(target_os = "macos")]
pub use mac::{install, open_input_sources, status, turn_on};

#[cfg(not(target_os = "macos"))]
pub fn status(_app: &tauri::AppHandle) -> ImeStatus {
    ImeStatus::default()
}

#[cfg(not(target_os = "macos"))]
pub fn install(_app: &tauri::AppHandle) -> Result<(), String> {
    Err("vkey's input source is available on macOS first; Linux and Windows are coming.".into())
}

#[cfg(not(target_os = "macos"))]
pub fn turn_on() {}

#[cfg(not(target_os = "macos"))]
pub fn open_input_sources() -> Result<(), String> {
    Err("Not available on this system yet.".into())
}
