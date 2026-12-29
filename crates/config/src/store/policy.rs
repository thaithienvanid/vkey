//! The settings that an administrator fixes: a file, a property list or the registry.

use super::*;

pub const DEFAULT_MDM_PLIST_PATH: &str = "/Library/Managed Preferences/dev.vkey.app.plist";
pub const DEFAULT_LINUX_POLICY_PATH: &str = "/etc/vkey/policy.toml";
/// 32-bit and 64-bit applications share `Software\Policies`.
#[cfg(windows)]
const REGISTRY_POLICY_KEY: &str = r"Software\Policies\VKey";

/// Where administrators put the managed policy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicySource {
    /// TOML, or a property list if the name ends in `.plist`.
    File(PathBuf),
    /// `HKEY_LOCAL_MACHINE\Software\Policies\VKey`, which Group Policy and MDM write.
    #[cfg(windows)]
    Registry,
}

impl PolicySource {
    /// The policy of this computer. Users cannot redirect it, or it would not be a policy.
    pub fn system() -> Self {
        #[cfg(windows)]
        {
            Self::Registry
        }
        #[cfg(not(windows))]
        {
            Self::File(PathBuf::from(if cfg!(target_os = "macos") {
                DEFAULT_MDM_PLIST_PATH
            } else {
                DEFAULT_LINUX_POLICY_PATH
            }))
        }
    }

    /// The file to watch for changes, if the policy is one.
    pub fn file(&self) -> Option<&Path> {
        match self {
            Self::File(path) => Some(path),
            #[cfg(windows)]
            Self::Registry => None,
        }
    }

    /// Read the policy. A missing one is empty; an unreadable one is an error, because an
    /// administrator needs to know that it is not in force.
    pub fn read(&self) -> Result<MdmPolicy, ConfigError> {
        self.read_reporting().map(|(policy, _)| policy)
    }

    /// The policy, and what is wrong with single keys of it. Those are left out: a mistake in
    /// one must not lift the restrictions in the others.
    pub fn read_reporting(&self) -> Result<(MdmPolicy, Vec<String>), ConfigError> {
        self.read_keys()
            .map(|(keys, problems)| (keys.into(), problems))
    }

    fn read_keys(&self) -> Result<(PolicyKeys, Vec<String>), ConfigError> {
        match self {
            Self::File(path) => read_policy_file(path),
            #[cfg(windows)]
            Self::Registry => read_policy_key(windows_registry::LOCAL_MACHINE, REGISTRY_POLICY_KEY),
        }
    }
}

impl From<PathBuf> for PolicySource {
    fn from(path: PathBuf) -> Self {
        Self::File(path)
    }
}

impl std::fmt::Display for PolicySource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::File(path) => write!(f, "{}", path.display()),
            #[cfg(windows)]
            Self::Registry => write!(f, r"HKEY_LOCAL_MACHINE\{REGISTRY_POLICY_KEY}"),
        }
    }
}

/// What a policy says, where a key that is missing differs from one that restricts nothing.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct PolicyKeys {
    /// Empty if no method is locked.
    pub locked_method: Option<SmolStr>,
    pub disable_update_check: Option<bool>,
    pub excluded_apps: Option<Vec<SmolStr>>,
}

impl PolicyKeys {
    /// The policy, with what `earlier` says for each key that is missing here.
    fn or(self, earlier: MdmPolicy) -> MdmPolicy {
        MdmPolicy {
            locked_method: match self.locked_method {
                Some(id) => Some(id).filter(|id| !id.is_empty()),
                None => earlier.locked_method,
            },
            disable_update_check: self
                .disable_update_check
                .unwrap_or(earlier.disable_update_check),
            excluded_apps: self.excluded_apps.unwrap_or(earlier.excluded_apps),
        }
    }
}

impl From<PolicyKeys> for MdmPolicy {
    fn from(keys: PolicyKeys) -> Self {
        keys.or(Self::default())
    }
}

/// Read a managed policy: TOML (Linux) or an XML or binary plist (macOS).
fn read_policy_file(path: &Path) -> Result<(PolicyKeys, Vec<String>), ConfigError> {
    let Some(mut bytes) = read_bounded(path)? else {
        return Ok(Default::default());
    };
    if bytes.starts_with(b"bplist") {
        bytes = binary_plist_to_xml(path)?;
    }
    let text = String::from_utf8(bytes)
        .map_err(|_| ConfigError::Validation("managed policy is not UTF-8".into()))?;
    let is_plist = path.extension().is_some_and(|ext| ext == "plist");
    let (mut policy, mut problems) = if is_plist {
        if !text.contains("<plist") || !text.contains("</plist>") {
            return Err(ConfigError::Validation(
                "managed policy is not a valid property list".into(),
            ));
        }
        parse_mdm_plist_xml(&text)
    } else {
        policy_from_toml(toml::from_str(&text)?)
    };
    problems.extend(drop_invalid_method(
        &mut policy,
        if is_plist {
            "LockedMethod"
        } else {
            "locked_method"
        },
    ));
    Ok((policy, problems))
}

/// Take out a method that cannot exist. An empty one means that none is locked.
fn drop_invalid_method(policy: &mut PolicyKeys, key: &str) -> Option<String> {
    let method = policy.locked_method.take()?;
    let id = method.trim();
    if id.is_empty() || is_valid_method_id(id) {
        policy.locked_method = Some(id.into());
        return None;
    }
    Some(format!("{key} is not the ID of an input method: {id:?}"))
}

#[cfg(target_os = "macos")]
fn binary_plist_to_xml(path: &Path) -> Result<Vec<u8>, ConfigError> {
    use std::process::{Command, Stdio};
    /// XML is longer than the binary form.
    const MAX_XML_BYTES: u64 = 8 * MAX_CONFIG_FILE_BYTES;
    let mut child = Command::new("/usr/bin/plutil")
        .args(["-convert", "xml1", "-o", "-", "--"])
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut xml = Vec::new();
    let read = match child.stdout.take() {
        Some(stdout) => stdout.take(MAX_XML_BYTES + 1).read_to_end(&mut xml),
        None => Ok(0),
    };
    let is_too_long = xml.len() as u64 > MAX_XML_BYTES;
    if is_too_long || read.is_err() {
        let _ = child.kill();
    }
    let status = child.wait()?;
    read?;
    if is_too_long || !status.success() {
        return Err(ConfigError::Validation(
            "managed policy is not a valid property list, or too large".into(),
        ));
    }
    Ok(xml)
}

#[cfg(not(target_os = "macos"))]
fn binary_plist_to_xml(_path: &Path) -> Result<Vec<u8>, ConfigError> {
    Err(ConfigError::Validation(
        "a binary property list can be read on macOS only".into(),
    ))
}

/// Read each key on its own, so that a mistake in one does not lift the others.
fn policy_from_toml(table: toml::Table) -> (PolicyKeys, Vec<String>) {
    let mut policy = PolicyKeys::default();
    let mut problems = Vec::new();
    for (key, value) in table {
        match (key.as_str(), value) {
            ("locked_method", toml::Value::String(id)) => policy.locked_method = Some(id.into()),
            ("locked_method", _) => problems.push(format!("{key} must be a string")),
            ("disable_update_check", toml::Value::Boolean(is_disabled)) => {
                policy.disable_update_check = Some(is_disabled);
            }
            ("disable_update_check", _) => problems.push(format!("{key} must be true or false")),
            ("excluded_apps", toml::Value::Array(apps)) => {
                let count = apps.len();
                let apps: Vec<_> = apps
                    .into_iter()
                    .filter_map(|app| app.as_str().map(SmolStr::new))
                    .collect();
                if apps.len() < count {
                    problems.push(format!("{key} must hold strings only"));
                }
                // Without any usable entry it says nothing, unless it was meant to be empty.
                policy.excluded_apps = Some(apps).filter(|apps| !apps.is_empty() || count == 0);
            }
            ("excluded_apps", _) => problems.push(format!("{key} must be a list of strings")),
            _ => problems.push(format!("unknown key {key}")),
        }
    }
    (policy, problems)
}

/// The managed policy of this computer; empty if there is none or it cannot be read.
pub fn load_mdm_policy() -> MdmPolicy {
    PolicySource::system().read().unwrap_or_default()
}

/// Read `LockedMethod` (REG_SZ), `DisableUpdateCheck` (REG_DWORD) and `ExcludedApps`
/// (REG_MULTI_SZ), the names that the macOS property list uses.
#[cfg(windows)]
pub(crate) fn read_policy_key(
    root: &windows_registry::Key,
    path: &str,
) -> Result<(PolicyKeys, Vec<String>), ConfigError> {
    use windows_registry::Type;

    /// `None` if the key or value does not exist.
    fn existing<T>(result: windows_registry::Result<T>) -> Result<Option<T>, ConfigError> {
        /// `HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND)`
        const NOT_FOUND: i32 = 0x8007_0002_u32 as i32;
        match result {
            Ok(value) => Ok(Some(value)),
            Err(e) if e.code().0 == NOT_FOUND => Ok(None),
            Err(e) => Err(io::Error::from(e).into()),
        }
    }

    fn read_value<T>(
        key: &windows_registry::Key,
        name: &str,
        (expected, type_name): (Type, &str),
        problems: &mut Vec<String>,
        get: impl FnOnce() -> windows_registry::Result<T>,
    ) -> Result<Option<T>, ConfigError> {
        match existing(key.get_type(name))? {
            None => Ok(None),
            Some(ty) if ty == expected => existing(get()),
            Some(_) => {
                problems.push(format!("{name} must be a {type_name} value"));
                Ok(None)
            }
        }
    }

    let Some(key) = existing(root.open(path))? else {
        return Ok(Default::default());
    };
    const NAMES: [&str; 3] = ["LockedMethod", "DisableUpdateCheck", "ExcludedApps"];
    let mut problems: Vec<String> = key
        .values()
        .into_iter()
        .flatten()
        .map(|(name, _)| name)
        // The value without a name belongs to every key.
        .filter(|name| !name.is_empty() && !NAMES.iter().any(|n| n.eq_ignore_ascii_case(name)))
        .map(|name| format!("unknown value {name}"))
        .collect();
    let (string, dword, multi_string) = (
        (Type::String, "REG_SZ"),
        (Type::U32, "REG_DWORD"),
        (Type::MultiString, "REG_MULTI_SZ"),
    );
    let locked_method = read_value(&key, "LockedMethod", string, &mut problems, || {
        key.get_string("LockedMethod")
    })?;
    let disable_update_check =
        read_value(&key, "DisableUpdateCheck", dword, &mut problems, || {
            key.get_u32("DisableUpdateCheck")
        })?;
    let excluded_apps = read_value(&key, "ExcludedApps", multi_string, &mut problems, || {
        key.get_multi_string("ExcludedApps")
    })?;
    let mut policy = PolicyKeys {
        locked_method: locked_method.map(SmolStr::from),
        disable_update_check: disable_update_check.map(|v| v != 0),
        excluded_apps: excluded_apps.map(|apps| {
            apps.into_iter()
                .filter(|app| !app.is_empty())
                .map(SmolStr::from)
                .collect()
        }),
    };
    problems.extend(drop_invalid_method(&mut policy, "LockedMethod"));
    Ok((policy, problems))
}

/// The policy last read from `source`. It stays in force while the source is unreadable: a typo
/// by the administrator must not lift it.
pub struct ManagedPolicy {
    source: PolicySource,
    pub(super) current: MdmPolicy,
}

impl From<PolicySource> for ManagedPolicy {
    fn from(source: PolicySource) -> Self {
        Self {
            source,
            current: MdmPolicy::default(),
        }
    }
}

impl ManagedPolicy {
    pub fn source(&self) -> &PolicySource {
        &self.source
    }

    /// Whether the policy in force fixes the typing method. An invalid ID has no effect.
    pub fn locks_method(&self) -> bool {
        let method = self.current.locked_method.as_deref();
        method.map(str::trim).is_some_and(is_valid_method_id)
    }

    pub(super) fn refresh(&mut self) -> Option<ConfigIssue> {
        let message = match self.source.read_keys() {
            Ok((keys, problems)) => {
                if problems.is_empty() {
                    self.current = keys.into();
                    return None;
                }
                // What is missing now may be what was misspelt.
                self.current = keys.or(std::mem::take(&mut self.current));
                format!("{}. The other keys apply.", problems.join("; "))
            }
            Err(err) => err.to_string(),
        };
        Some(ConfigIssue {
            file: self.source.to_string(),
            message,
        })
    }
}

fn unescape_xml(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// Lightweight zero-dependency XML plist parser extracting top-level MDM policy keys:
/// `LockedMethod` (string), `DisableUpdateCheck` (bool), `ExcludedApps` (array of strings).
/// Also returns what is wrong with it. Dictionaries of other names are no concern of ours.
pub(crate) fn parse_mdm_plist_xml(xml: &str) -> (PolicyKeys, Vec<String>) {
    let problem = |key: &str, tag: &str| match (key, tag) {
        ("LockedMethod", "string")
        | ("DisableUpdateCheck", "true" | "false")
        | ("ExcludedApps", "array") => None,
        ("LockedMethod", _) => Some("LockedMethod must be a string".to_string()),
        ("DisableUpdateCheck", _) => Some("DisableUpdateCheck must be a boolean".to_string()),
        ("ExcludedApps", _) => Some("ExcludedApps must be an array of strings".to_string()),
        (_, "dict") => None,
        _ => Some(format!("unknown key {key}")),
    };
    let mut problems: Vec<String> = Vec::new();
    let mut is_cut_off = false;
    let mut policy = PolicyKeys::default();
    let mut rest = xml;
    let mut dict_depth: usize = 0;
    let mut array_depth: usize = 0;
    let mut current_key: Option<String> = None;
    let mut in_excluded_apps = false;

    while let Some(lt) = rest.find('<') {
        rest = &rest[lt + 1..];
        // Skip XML comments <!-- ... -->
        if let Some(after_comment_start) = rest.strip_prefix("!--") {
            if let Some(end) = after_comment_start.find("-->") {
                rest = &after_comment_start[end + 3..];
                continue;
            } else {
                is_cut_off = true;
                break;
            }
        }
        let Some(gt) = rest.find('>') else {
            is_cut_off = true;
            break;
        };
        let raw_tag = rest[..gt].trim();
        rest = &rest[gt + 1..];

        if raw_tag.starts_with('?') || raw_tag.starts_with('!') {
            continue;
        }

        let is_closing = raw_tag.starts_with('/');
        let is_self_closing = !is_closing && raw_tag.ends_with('/');
        let tag_name = raw_tag
            .trim_start_matches('/')
            .trim_end_matches('/')
            .split_whitespace()
            .next()
            .unwrap_or("");

        if !is_closing && tag_name != "key" && dict_depth == 1 {
            if array_depth == 0 {
                problems.extend(
                    current_key
                        .as_deref()
                        .and_then(|key| problem(key, tag_name)),
                );
            } else if array_depth == 1 && in_excluded_apps && tag_name != "string" {
                problems.push("ExcludedApps must hold strings only".into());
            }
        }

        match (tag_name, is_closing, is_self_closing) {
            ("dict", false, false) => {
                if dict_depth == 1 && array_depth == 0 {
                    current_key = None;
                }
                dict_depth += 1;
            }
            ("dict", false, true) => {
                if dict_depth == 1 && array_depth == 0 {
                    current_key = None;
                }
            }
            ("dict", true, false) => {
                dict_depth = dict_depth.saturating_sub(1);
            }
            ("array", false, false) => {
                if dict_depth == 1 && array_depth == 0 {
                    in_excluded_apps = current_key.as_deref() == Some("ExcludedApps");
                    if in_excluded_apps {
                        policy.excluded_apps = Some(Vec::new());
                    }
                    current_key = None;
                }
                array_depth += 1;
            }
            ("array", false, true) => {
                if dict_depth == 1 && array_depth == 0 {
                    if current_key.as_deref() == Some("ExcludedApps") {
                        policy.excluded_apps = Some(Vec::new());
                    }
                    current_key = None;
                }
            }
            ("array", true, false) => {
                array_depth = array_depth.saturating_sub(1);
                if array_depth == 0 {
                    in_excluded_apps = false;
                }
            }
            ("key", false, false) => {
                if let Some(end_idx) = rest.find("</key>") {
                    let key_text = unescape_xml(rest[..end_idx].trim());
                    rest = &rest[end_idx + "</key>".len()..];
                    if dict_depth == 1 && array_depth == 0 {
                        current_key = Some(key_text);
                    }
                } else {
                    is_cut_off = true;
                }
            }
            ("string", false, false) => {
                if let Some(end_idx) = rest.find("</string>") {
                    let val = unescape_xml(rest[..end_idx].trim());
                    rest = &rest[end_idx + "</string>".len()..];
                    if dict_depth == 1 && array_depth == 0 {
                        if current_key.as_deref() == Some("LockedMethod") {
                            policy.locked_method = Some(SmolStr::new(val));
                        }
                        current_key = None;
                    } else if dict_depth == 1
                        && array_depth == 1
                        && in_excluded_apps
                        && !val.is_empty()
                    {
                        let apps = policy.excluded_apps.get_or_insert_default();
                        apps.push(SmolStr::new(val));
                    }
                } else {
                    is_cut_off = true;
                }
            }
            ("string", false, true) => {
                if dict_depth == 1 && array_depth == 0 {
                    if current_key.as_deref() == Some("LockedMethod") {
                        policy.locked_method = Some(SmolStr::default());
                    }
                    current_key = None;
                }
            }
            ("true", false, _) => {
                if dict_depth == 1 && array_depth == 0 {
                    if current_key.as_deref() == Some("DisableUpdateCheck") {
                        policy.disable_update_check = Some(true);
                    }
                    current_key = None;
                }
            }
            ("false", false, _) => {
                if dict_depth == 1 && array_depth == 0 {
                    if current_key.as_deref() == Some("DisableUpdateCheck") {
                        policy.disable_update_check = Some(false);
                    }
                    current_key = None;
                }
            }
            ("integer" | "real" | "date" | "data", false, false) => {
                let close_tag = format!("</{tag_name}>");
                if let Some(end_idx) = rest.find(&close_tag) {
                    rest = &rest[end_idx + close_tag.len()..];
                }
                if dict_depth == 1 && array_depth == 0 {
                    current_key = None;
                }
            }
            _ => {}
        }
    }

    if is_cut_off || dict_depth > 0 || array_depth > 0 {
        problems.push("the property list is not complete".into());
    }
    // Without any usable entry it says nothing, unless it was meant to be empty.
    if !problems.is_empty() && policy.excluded_apps.as_ref().is_some_and(Vec::is_empty) {
        let is_faulty = |p: &String| p.starts_with("ExcludedApps") || p.starts_with("the property");
        if problems.iter().any(is_faulty) {
            policy.excluded_apps = None;
        }
    }
    (policy, problems)
}
