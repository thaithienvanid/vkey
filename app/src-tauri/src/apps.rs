//! The apps a user can pick for per-app settings: installed apps with the
//! names Finder shows, plus any app vkey has been used in.

use std::collections::BTreeMap;
use std::path::Path;

use vkey_config::{AppInfo, CONFIG_FILE, Config, STATE_FILE, State};

/// Lists apps by name; apps vkey has seen are marked `recent`.
pub fn list(config_dir: &Path) -> Vec<AppInfo> {
    let state: State = vkey_config::load(&config_dir.join(STATE_FILE)).unwrap_or_default();
    let config: Config = vkey_config::load(&config_dir.join(CONFIG_FILE)).unwrap_or_default();

    let mut apps: BTreeMap<String, AppInfo> = BTreeMap::new();
    for (id, name) in installed() {
        apps.entry(id.clone()).or_insert(AppInfo {
            id,
            name,
            recent: false,
        });
    }
    for id in state.apps.into_keys().chain(config.apps.into_keys()) {
        apps.entry(id.clone())
            .or_insert_with(|| AppInfo {
                name: id.clone(),
                id,
                recent: false,
            })
            .recent = true;
    }
    let mut list: Vec<AppInfo> = apps
        .into_values()
        .filter(|a| !a.id.starts_with("io.github.thaithienvanid."))
        .collect();
    list.sort_by_cached_key(|a| a.name.to_lowercase());
    list
}

/// (bundle ID, name) of every app in the usual folders.
fn installed() -> Vec<(String, String)> {
    let mut found = Vec::new();
    if !cfg!(target_os = "macos") {
        return found;
    }
    let mut roots = vec![
        "/Applications".into(),
        "/System/Applications".into(),
        "/System/Applications/Utilities".into(),
        "/Applications/Utilities".into(),
    ];
    if let Some(home) = std::env::var_os("HOME") {
        roots.push(Path::new(&home).join("Applications"));
    }
    for root in roots {
        scan(&root, 2, &mut found);
    }
    found
}

/// Collects `.app` bundles in `dir`, looking `depth` folders down for apps
/// grouped in plain folders (e.g. /Applications/Microsoft Office).
fn scan(dir: &Path, depth: u32, found: &mut Vec<(String, String)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "app") {
            if let Some(app) = read_app(&path) {
                found.push(app);
            }
        } else if depth > 1 && entry.file_type().is_ok_and(|t| t.is_dir()) {
            scan(&path, depth - 1, found);
        }
    }
}

fn read_app(path: &Path) -> Option<(String, String)> {
    let info: plist::Dictionary = plist::from_file(path.join("Contents/Info.plist")).ok()?;
    let id = info.get("CFBundleIdentifier")?.as_string()?.to_string();
    // Background-only helpers never take typing.
    if info
        .get("LSBackgroundOnly")
        .and_then(plist::Value::as_boolean)
        == Some(true)
    {
        return None;
    }
    let name = path.file_stem()?.to_string_lossy().into_owned();
    Some((id, name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_bundles_and_marks_recent_apps() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("Folder/Sample Editor.app/Contents");
        std::fs::create_dir_all(&app).unwrap();
        let mut info = plist::Dictionary::new();
        info.insert("CFBundleIdentifier".into(), "org.example.Editor".into());
        plist::to_file_xml(app.join("Info.plist"), &info).unwrap();

        let mut found = Vec::new();
        scan(dir.path(), 2, &mut found);
        assert_eq!(
            found,
            [("org.example.Editor".into(), "Sample Editor".into())]
        );

        let mut state = State::default();
        state
            .apps
            .insert("org.example.Seen".into(), vkey_config::Mode::English);
        vkey_config::save(&dir.path().join(STATE_FILE), &state).unwrap();
        let list = list(dir.path());
        let seen = list.iter().find(|a| a.id == "org.example.Seen").unwrap();
        assert!(seen.recent);
    }
}
