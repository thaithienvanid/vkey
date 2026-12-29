//! Reading and writing the settings files.

mod policy;

pub use policy::*;

use crate::*;
use serde::{Deserialize, Serialize};
use smol_str::SmolStr;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use vkey_methods::MethodSpec;

/// Return the platform config directory (`~/Library/Application Support/vkey` on macOS,
/// `$XDG_CONFIG_HOME/vkey` on Linux, `%APPDATA%\vkey` on Windows).
pub fn config_dir() -> PathBuf {
    if let Ok(override_dir) = std::env::var("VKEY_CONFIG_DIR") {
        return PathBuf::from(override_dir);
    }
    if let Some(base) = dirs::config_dir() {
        return base.join("vkey");
    }
    PathBuf::from(".vkey")
}

pub fn config_path(dir: &Path) -> PathBuf {
    dir.join("config.toml")
}

pub fn apps_path(dir: &Path) -> PathBuf {
    dir.join("apps.toml")
}

pub fn macros_path(dir: &Path) -> PathBuf {
    dir.join("macros.toml")
}

pub fn state_path(dir: &Path) -> PathBuf {
    dir.join("state.toml")
}

pub fn methods_dir(dir: &Path) -> PathBuf {
    dir.join("methods")
}

/// Create a directory and restrict it to owner-only (`0700`) on Unix.
pub fn ensure_private_dir(dir: &Path) -> Result<(), ConfigError> {
    fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // Only if needed: every change wakes up whoever watches the folder.
        if fs::metadata(dir)?.permissions().mode() & 0o777 != 0o700 {
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
        }
    }
    Ok(())
}

/// The user's own input methods, by ID, and what is wrong with the files left out. The names of
/// the files do not matter; if two have the same ID, the first name counts.
pub fn read_custom_methods(dir: &Path) -> (Vec<MethodSpec>, Vec<ConfigIssue>) {
    let mut files: Vec<PathBuf> = fs::read_dir(methods_dir(dir))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "toml"))
        .collect();
    files.sort();
    let mut methods: Vec<MethodSpec> = Vec::new();
    let mut issues = Vec::new();
    for path in files {
        let method = read_method(&path).and_then(|method| {
            if methods.iter().any(|known| known.id == method.id) {
                return Err(format!("another file already has the id {:?}", method.id));
            }
            Ok(method)
        });
        match method {
            Ok(method) => methods.push(method),
            Err(message) => issues.push(ConfigIssue {
                file: format!(
                    "methods/{}",
                    path.file_name().unwrap_or_default().to_string_lossy()
                ),
                message,
            }),
        }
    }
    methods.sort_by(|a, b| a.id.cmp(&b.id));
    (methods, issues)
}

fn read_method(path: &Path) -> Result<MethodSpec, String> {
    let src = read_text(path)
        .map_err(|e| e.to_string())?
        .ok_or("the file does not exist")?;
    let method = MethodSpec::from_toml(&src)?;
    if !is_valid_method_id(&method.id) || MethodSpec::builtin(&method.id).is_some() {
        return Err(format!("the id {:?} is not allowed", method.id));
    }
    Ok(method)
}

/// The content of a small regular file; `None` if there is none. Anything else is refused before
/// it is opened, because reading a pipe or a device may never end.
fn read_bounded(path: &Path) -> Result<Option<Vec<u8>>, ConfigError> {
    let too_large = || {
        ConfigError::Validation(format!(
            "{} is larger than {} MiB",
            path.display(),
            MAX_CONFIG_FILE_BYTES >> 20
        ))
    };
    match fs::metadata(path) {
        Ok(meta) if !meta.is_file() => {
            return Err(ConfigError::Validation(format!(
                "{} is not a regular file",
                path.display()
            )));
        }
        Ok(meta) if meta.len() > MAX_CONFIG_FILE_BYTES => return Err(too_large()),
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    }
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let mut bytes = Vec::new();
    // It may have grown since.
    file.take(MAX_CONFIG_FILE_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_CONFIG_FILE_BYTES {
        return Err(too_large());
    }
    Ok(Some(bytes))
}

fn read_text(path: &Path) -> Result<Option<String>, ConfigError> {
    let to_text = |bytes| {
        String::from_utf8(bytes)
            .map_err(|_| ConfigError::Validation(format!("{} is not UTF-8", path.display())))
    };
    read_bounded(path)?.map(to_text).transpose()
}

/// The file that `path` leads to if it is a link, also when that does not exist yet.
fn link_target(path: &Path) -> Result<PathBuf, ConfigError> {
    /// As many as Linux follows.
    const MAX_LINKS: usize = 40;
    let mut target = path.to_path_buf();
    for _ in 0..MAX_LINKS {
        match fs::read_link(&target) {
            // An absolute link replaces the folder.
            Ok(next) => target = target.parent().unwrap_or(Path::new("")).join(next),
            Err(_) => return Ok(target),
        }
    }
    Err(ConfigError::Validation(format!(
        "{} is a link that leads nowhere",
        path.display()
    )))
}

/// Windows refuses to replace a file that another program, such as a virus scanner, has open
/// for a moment.
fn rename_patiently(from: &Path, to: &Path) -> io::Result<()> {
    /// `ERROR_ACCESS_DENIED` and `ERROR_SHARING_VIOLATION`
    const IN_USE: [Option<i32>; 2] = [Some(5), Some(32)];
    let mut result = fs::rename(from, to);
    for wait in [10, 20, 40, 80] {
        let is_in_use = result
            .as_ref()
            .is_err_and(|e| IN_USE.contains(&e.raw_os_error()));
        if !cfg!(windows) || !is_in_use {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(wait));
        result = fs::rename(from, to);
    }
    result
}

/// Atomically write a TOML file with `0600` permissions and `fsync` before rename. If `path` is
/// a link, for example into a folder of dotfiles, the file behind it is written.
pub fn write_toml_atomic<T: Serialize>(path: &Path, value: &T) -> Result<(), ConfigError> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

    if let Some(parent) = path.parent() {
        ensure_private_dir(parent)?;
    }
    let content = toml::to_string_pretty(value)?;
    // The next start would refuse to read it.
    if content.len() as u64 > MAX_CONFIG_FILE_BYTES {
        return Err(ConfigError::Validation(format!(
            "{} would be larger than {} MiB",
            path.display(),
            MAX_CONFIG_FILE_BYTES >> 20
        )));
    }
    let target = link_target(path)?;
    let path = target.as_path();
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("file.toml");
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    // A crash may have left a file of that name, from a process with the same ID.
    let (mut file, tmp_path) = loop {
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp_path =
            path.with_file_name(format!(".{file_name}.{}.{seq}.tmp", std::process::id()));
        match opts.open(&tmp_path) {
            Ok(file) => break (file, tmp_path),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
    };

    let write_result = (|| -> Result<(), ConfigError> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        Ok(())
    })();
    drop(file);

    if let Err(err) = write_result {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    if let Err(err) = rename_patiently(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(ConfigError::Io(err));
    }
    // The new name is safe only once its folder is on disk too. The file is saved either way.
    #[cfg(unix)]
    if let Some(folder) = path.parent().and_then(|folder| fs::File::open(folder).ok()) {
        let _ = folder.sync_all();
    }
    Ok(())
}

pub fn read_toml_or_default<T>(path: &Path) -> Result<T, ConfigError>
where
    T: for<'de> Deserialize<'de> + Default,
{
    match read_text(path)? {
        Some(text) => Ok(toml::from_str(&text)?),
        None => Ok(T::default()),
    }
}

fn read_part<T>(
    path: &Path,
    fallback: &T,
    validate: impl Fn(&T) -> Result<(), ConfigError>,
    issues: &mut Vec<ConfigIssue>,
) -> T
where
    T: for<'de> Deserialize<'de> + Default + Clone,
{
    match read_toml_or_default::<T>(path).and_then(|v| validate(&v).map(|()| v)) {
        Ok(value) => value,
        Err(err) => {
            issues.push(ConfigIssue {
                file: path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                message: err.to_string(),
            });
            fallback.clone()
        }
    }
}

/// Load every settings file independently. A file that cannot be read or parsed keeps the
/// value from `last_good` and is reported, so a typo in `macros.toml` never resets the
/// typing method or the per-app rules. The same goes for the managed policy.
pub fn load_snapshot_keeping(
    dir: &Path,
    policy: Option<&mut ManagedPolicy>,
    last_good: &ConfigSnapshot,
) -> (ConfigSnapshot, Vec<ConfigIssue>) {
    let mut issues = Vec::new();
    let mut snap = ConfigSnapshot {
        config: read_part(
            &config_path(dir),
            &last_good.config,
            AppConfig::validate,
            &mut issues,
        ),
        apps: read_part(
            &apps_path(dir),
            &last_good.apps,
            AppsConfig::validate,
            &mut issues,
        ),
        macros: read_part(
            &macros_path(dir),
            &last_good.macros,
            MacrosConfig::validate,
            &mut issues,
        ),
    };
    if let Some(policy) = policy {
        issues.extend(policy.refresh());
        policy.current.apply(&mut snap);
    }
    (snap, issues)
}

/// `load_snapshot_keeping` with defaults for unreadable files and the system policy applied.
pub fn load_snapshot_lenient(dir: &Path) -> (ConfigSnapshot, Vec<ConfigIssue>) {
    load_snapshot_keeping(
        dir,
        Some(&mut PolicySource::system().into()),
        &ConfigSnapshot::default(),
    )
}

/// Move a file that was not used, because it does not parse or is not valid, to `<name>.bak`,
/// so that saving never destroys the user's hand-written content.
fn back_up_if_unusable<T>(
    path: &Path,
    validate: impl Fn(&T) -> Result<(), ConfigError>,
) -> Result<(), ConfigError>
where
    T: for<'de> Deserialize<'de> + Default,
{
    let usable = read_toml_or_default::<T>(path).and_then(|value| validate(&value));
    if path.exists() && usable.is_err() {
        let mut bak = path.as_os_str().to_owned();
        bak.push(".bak");
        if path.is_symlink() && path.is_file() {
            // Saving keeps the link and writes the file behind it.
            fs::copy(path, bak)?;
        } else {
            rename_patiently(path, Path::new(&bak))?;
        }
    }
    Ok(())
}

/// `disk` with everything that was changed from `base` to `edited`.
fn merge_table(disk: &mut toml::Table, base: &toml::Table, edited: &toml::Table) {
    for key in base.keys().filter(|key| !edited.contains_key(*key)) {
        disk.remove(key);
    }
    for (key, value) in edited {
        let before = base.get(key);
        if before == Some(value) {
            continue;
        }
        if let (Some(toml::Value::Table(before)), toml::Value::Table(value)) = (before, value) {
            let own = disk
                .entry(key.clone())
                .or_insert_with(|| toml::Table::new().into());
            if let toml::Value::Table(own) = own {
                merge_table(own, before, value);
                continue;
            }
        }
        if let (Some(toml::Value::Array(before)), toml::Value::Array(value)) = (before, value)
            && let Some(toml::Value::Array(own)) = disk.get_mut(key)
        {
            *own = merge_list(own, before, value);
            continue;
        }
        disk.insert(key.clone(), value.clone());
    }
}

/// The same for a list, whose entries are recognised by their trigger if they have one.
fn merge_list(
    disk: &[toml::Value],
    base: &[toml::Value],
    edited: &[toml::Value],
) -> Vec<toml::Value> {
    fn id(value: &toml::Value) -> &toml::Value {
        value.get("trigger").unwrap_or(value)
    }
    let find = |list: &[toml::Value], value: &toml::Value| {
        list.iter().find(|other| id(other) == id(value)).cloned()
    };
    let kept = edited.iter().filter_map(|value| {
        if base.contains(value) {
            find(disk, value) // Changed or removed elsewhere, or still the same.
        } else {
            Some(value.clone())
        }
    });
    let added_elsewhere = disk
        .iter()
        .filter(|value| find(base, value).is_none() && find(edited, value).is_none())
        .cloned();
    kept.chain(added_elsewhere).collect()
}

/// Save the changes that the Settings app made to `base`, the effective settings as it last
/// knew them. Everything else stays as it is on disk now, where the input menu or a text editor
/// may have changed it. Values forced by the managed policy are no changes, so they are never
/// written into the user's own files.
pub fn save_user_changes(
    dir: &Path,
    base: &ConfigSnapshot,
    edited: &ConfigSnapshot,
) -> Result<(), ConfigError> {
    let merge = |disk: &ConfigSnapshot| -> Result<ConfigSnapshot, ConfigError> {
        let mut merged = toml::Table::try_from(disk)?;
        merge_table(
            &mut merged,
            &toml::Table::try_from(base)?,
            &toml::Table::try_from(edited)?,
        );
        Ok(merged.try_into()?)
    };
    // A file that cannot be used counts as the defaults, which the Settings app showed.
    let (own, _) = load_snapshot_keeping(dir, None, &ConfigSnapshot::default());
    let snap = merge(&own)?;
    validate_snapshot(&snap)?;

    back_up_if_unusable(&config_path(dir), AppConfig::validate)?;
    back_up_if_unusable(&apps_path(dir), AppsConfig::validate)?;
    back_up_if_unusable(&macros_path(dir), MacrosConfig::validate)?;
    save_snapshot(dir, &snap)
}

fn validate_snapshot(snap: &ConfigSnapshot) -> Result<(), ConfigError> {
    snap.config.validate()?;
    snap.apps.validate()?;
    snap.macros.validate()
}

/// Write `value`, unless the file already says the same: the user may have commented it.
fn write_if_changed<T>(path: &Path, value: &T) -> Result<(), ConfigError>
where
    T: for<'de> Deserialize<'de> + Default + Serialize + PartialEq,
{
    if path.exists() && read_toml_or_default::<T>(path).is_ok_and(|now| now == *value) {
        return Ok(());
    }
    write_toml_atomic(path, value)
}

pub fn save_snapshot(dir: &Path, snap: &ConfigSnapshot) -> Result<(), ConfigError> {
    validate_snapshot(snap)?;
    ensure_private_dir(dir)?;
    let methods = methods_dir(dir);
    if methods.exists() {
        ensure_private_dir(&methods)?;
    }
    write_if_changed(&config_path(dir), &snap.config)?;
    write_if_changed(&apps_path(dir), &snap.apps)?;
    write_if_changed(&macros_path(dir), &snap.macros)
}

/// Change only the typing method in the user's `config.toml`. A file that cannot be used is
/// left as it is and reported, because only the Settings app can show what is wrong with it.
pub fn save_method(dir: &Path, method: &str) -> Result<(), ConfigError> {
    let path = config_path(dir);
    let mut config: AppConfig = read_toml_or_default(&path)?;
    config.validate()?;
    config.method = SmolStr::new(method);
    config.validate()?;
    write_toml_atomic(&path, &config)
}

pub fn load_state(dir: &Path) -> Result<RuntimeState, ConfigError> {
    let mut st: RuntimeState = read_toml_or_default(&state_path(dir))?;
    st.validate()?;
    st.tidy();
    Ok(st)
}

pub fn save_state(dir: &Path, state: &RuntimeState) -> Result<(), ConfigError> {
    state.validate()?;
    write_toml_atomic(&state_path(dir), state)
}
