use super::store::PolicySource;
use super::*;
use smol_str::SmolStr;

fn unique_tmp_dir(name: &str) -> std::path::PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let id = SEQ.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("vkey-config-{name}-{}-{id}", std::process::id()))
}

/// Load settings, requiring every file to be readable.
fn load_clean(dir: &std::path::Path, policy: Option<&std::path::Path>) -> ConfigSnapshot {
    let mut policy = policy.map(|path| PolicySource::File(path.to_path_buf()).into());
    let (snap, issues) =
        store::load_snapshot_keeping(dir, policy.as_mut(), &ConfigSnapshot::default());
    assert_eq!(issues, []);
    snap
}

#[test]
fn a_broken_policy_is_reported_and_a_missing_one_is_not() {
    let dir = unique_tmp_dir("policy");
    std::fs::create_dir_all(&dir).unwrap();
    load_clean(&dir, Some(&dir.join("missing.toml")));
    for (name, content) in [
        ("policy.toml", "locked_method = "),
        ("policy.plist", "<plist><dict>"),
        ("other.plist", "not a plist"),
    ] {
        let path = dir.join(name);
        std::fs::write(&path, content).unwrap();
        let mut policy = PolicySource::File(path.clone()).into();
        let (_, issues) =
            store::load_snapshot_keeping(&dir, Some(&mut policy), &ConfigSnapshot::default());
        assert_eq!(issues.len(), 1, "{name}");
        assert_eq!(issues[0].file, path.display().to_string());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_policy_that_becomes_unreadable_stays_in_force() {
    let dir = unique_tmp_dir("policy-typo");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("policy.toml");
    let mut policy = PolicySource::File(path.clone()).into();
    let mut method = |content: &str| {
        std::fs::write(&path, content).unwrap();
        let (snap, issues) =
            store::load_snapshot_keeping(&dir, Some(&mut policy), &ConfigSnapshot::default());
        (snap.config.method, issues.len())
    };
    assert_eq!(method("locked_method = \"vni\""), ("vni".into(), 0));
    assert_eq!(method("locked_method = "), ("vni".into(), 1));
    assert_eq!(method(""), ("telex".into(), 0));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_invalid_file_is_backed_up_before_saving() {
    let dir = unique_tmp_dir("invalid-backup");
    std::fs::create_dir_all(&dir).unwrap();
    let content = "version = 999\n";
    std::fs::write(dir.join("macros.toml"), content).unwrap();
    store::save_user_changes(&dir, &ConfigSnapshot::default(), &ConfigSnapshot::default()).unwrap();
    let backup = std::fs::read_to_string(dir.join("macros.toml.bak")).unwrap();
    assert_eq!(backup, content);
    assert!(!dir.join("config.toml.bak").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn no_rule_of_the_user_lifts_an_exclusion_of_the_administrator() {
    let mut snap = ConfigSnapshot::default();
    for name in ["citrix-viewer", "keepass.exe"] {
        snap.apps.rules.insert(name.into(), AppRule::default());
    }
    let policy = MdmPolicy {
        excluded_apps: vec!["Citrix-*".into(), "KeePass.exe".into()],
        ..MdmPolicy::default()
    };
    policy.apply(&mut snap);
    for name in ["citrix-viewer", "keepass.exe", "KeePass.exe"] {
        assert!(snap.apps.is_excluded(name), "{name}");
    }
    assert!(!snap.apps.is_excluded("citrix"));
    assert!(!snap.apps.is_excluded(""));
}

#[test]
fn roundtrip_snapshot_atomic_write() {
    let tmp = unique_tmp_dir("roundtrip");
    let _ = std::fs::remove_dir_all(&tmp);

    let mut snap = ConfigSnapshot::default();
    snap.config.method = SmolStr::new_static("vni");
    snap.config.tone_style = ToneStyle::Old;
    snap.apps.rules.insert(
        SmolStr::new_static("com.apple.Terminal"),
        AppRule {
            display_name: Some(SmolStr::new_static("Terminal")),
            pinned_mode: Some(InputMode::English),
            strategy: CompositionStrategy::HiddenPreedit,
            excluded: false,
        },
    );

    store::save_snapshot(&tmp, &snap).unwrap();
    let loaded = load_clean(&tmp, None);
    assert_eq!(loaded, snap);

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn rejects_empty_macro_trigger() {
    let mut macros = MacrosConfig::default();
    macros.entries.push(MacroEntry {
        trigger: SmolStr::new_static("   "),
        expansion: SmolStr::new_static("test"),
        enabled: true,
    });
    assert!(macros.validate().is_err());
}

#[cfg(unix)]
#[test]
fn enforces_0700_dir_and_0600_file_permissions() {
    use std::os::unix::fs::PermissionsExt;

    let tmp = unique_tmp_dir("perms");
    let _ = std::fs::remove_dir_all(&tmp);

    let methods = store::methods_dir(&tmp);
    store::ensure_private_dir(&methods).unwrap();

    let snap = ConfigSnapshot::default();
    store::save_snapshot(&tmp, &snap).unwrap();
    store::save_state(&tmp, &RuntimeState::default()).unwrap();

    let dir_mode = std::fs::metadata(&tmp).unwrap().permissions().mode() & 0o777;
    assert_eq!(dir_mode, 0o700, "config dir must be 0700");

    let methods_mode = std::fs::metadata(&methods).unwrap().permissions().mode() & 0o777;
    assert_eq!(methods_mode, 0o700, "methods dir must be 0700");

    for file in [
        store::config_path(&tmp),
        store::apps_path(&tmp),
        store::macros_path(&tmp),
        store::state_path(&tmp),
    ] {
        let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "{} must be 0600", file.display());
    }

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn mdm_xml_plist_overlay_enforces_corporate_policy() {
    let tmp = unique_tmp_dir("mdm-xml");
    let _ = std::fs::remove_dir_all(&tmp);

    let mut user_snap = ConfigSnapshot::default();
    user_snap.config.method = SmolStr::new_static("vni");
    user_snap.config.check_updates_opt_in = true;
    user_snap.apps.rules.insert(
        SmolStr::new_static("com.1password.1password"),
        AppRule {
            display_name: Some(SmolStr::new_static("1Password")),
            pinned_mode: Some(InputMode::Vietnamese),
            strategy: CompositionStrategy::Auto,
            excluded: false,
        },
    );
    store::save_snapshot(&tmp, &user_snap).unwrap();

    let plist_path = tmp.join("dev.vkey.app.plist");
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
<key>NestedIgnored</key>
<dict>
    <key>LockedMethod</key>
    <string>should_not_override</string>
</dict>
<key>LockedMethod</key>
<string>telex</string>
<key>DisableUpdateCheck</key>
<true/>
<key>ExcludedApps</key>
<array>
    <string>com.1password.1password</string>
    <string>com.apple.Terminal</string>
</array>
</dict>
</plist>
"#;
    std::fs::write(&plist_path, xml).unwrap();

    let effective = load_clean(&tmp, Some(&plist_path));
    assert_eq!(effective.config.method.as_str(), "telex");
    assert!(!effective.config.check_updates_opt_in);
    assert!(effective.apps.is_excluded("com.1password.1password"));
    assert_eq!(effective.apps.pinned_mode("com.1password.1password"), None);
    assert!(effective.apps.is_excluded("com.apple.Terminal"));

    let _ = std::fs::remove_dir_all(&tmp);
}

#[cfg(target_os = "macos")]
#[test]
fn mdm_binary_plist_is_parsed_via_plutil() {
    let tmp = unique_tmp_dir("mdm-bplist");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();

    let plist_path = tmp.join("dev.vkey.app.plist");
    let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
<key>LockedMethod</key>
<string>simple_telex</string>
<key>DisableUpdateCheck</key>
<true/>
<key>ExcludedApps</key>
<array>
    <string>com.bitwarden.desktop</string>
</array>
</dict>
</plist>
"#;
    std::fs::write(&plist_path, xml).unwrap();
    let status = std::process::Command::new("/usr/bin/plutil")
        .args(["-convert", "binary1"])
        .arg(&plist_path)
        .status()
        .unwrap();
    assert!(status.success());

    let bytes = std::fs::read(&plist_path).unwrap();
    assert!(bytes.starts_with(b"bplist"));

    let policy = PolicySource::File(plist_path).read().unwrap();
    assert_eq!(policy.locked_method.as_deref(), Some("simple_telex"));
    assert!(policy.disable_update_check);
    assert_eq!(
        policy.excluded_apps,
        vec![SmolStr::new_static("com.bitwarden.desktop")]
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

#[cfg(windows)]
#[test]
fn a_policy_in_the_registry_is_read_and_wrong_types_are_reported() {
    let root = windows_registry::CURRENT_USER;
    let path = format!(r"Software\VKeyPolicyTest-{}", std::process::id());
    assert_eq!(
        store::read_policy_key(root, &path).unwrap(),
        Default::default()
    );

    let key = root.create(&path).unwrap();
    assert_eq!(
        store::read_policy_key(root, &path).unwrap(),
        Default::default()
    );
    key.set_string("LockedMethod", "vni").unwrap();
    key.set_u32("DisableUpdateCheck", 1).unwrap();
    key.set_multi_string("ExcludedApps", &["mstsc.exe", "putty.exe"])
        .unwrap();
    assert_eq!(
        store::read_policy_key(root, &path).unwrap(),
        (
            store::PolicyKeys {
                locked_method: Some("vni".into()),
                disable_update_check: Some(true),
                excluded_apps: Some(vec!["mstsc.exe".into(), "putty.exe".into()]),
            },
            vec![]
        )
    );

    key.set_string("DisableUpdateCheck", "1").unwrap();
    key.set_string("LockMethod", "vni").unwrap();
    let (policy, problems) = store::read_policy_key(root, &path).unwrap();
    assert_eq!(policy.locked_method.as_deref(), Some("vni"));
    assert_eq!(policy.excluded_apps.map(|apps| apps.len()), Some(2));
    assert!(
        problems
            .iter()
            .any(|p| p.contains("must be a REG_DWORD value"))
    );
    assert!(problems.iter().any(|p| p == "unknown value LockMethod"));
    root.remove_tree(&path).unwrap();
}

#[test]
fn mdm_toml_policy_overlay_works_cross_platform() {
    let tmp = unique_tmp_dir("mdm-toml");
    let _ = std::fs::remove_dir_all(&tmp);

    let mut user_snap = ConfigSnapshot::default();
    user_snap.config.method = SmolStr::new_static("vni");
    user_snap.config.check_updates_opt_in = true;
    store::save_snapshot(&tmp, &user_snap).unwrap();

    let policy_path = tmp.join("policy.toml");
    let toml_src = r#"
locked_method = "telex"
disable_update_check = true
excluded_apps = ["keepassxc", "1password.exe"]
"#;
    std::fs::write(&policy_path, toml_src).unwrap();

    let effective = load_clean(&tmp, Some(&policy_path));
    assert_eq!(effective.config.method.as_str(), "telex");
    assert!(!effective.config.check_updates_opt_in);
    assert!(effective.apps.is_excluded("keepassxc"));
    assert!(effective.apps.is_excluded("1password.exe"));

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn rejects_path_traversal_method_ids_and_future_schema_versions() {
    for bad_id in ["", "   ", "../evil", "foo/bar", "foo\\bar", "telex.toml"] {
        let cfg = AppConfig {
            method: SmolStr::new(bad_id),
            ..AppConfig::default()
        };
        assert!(
            cfg.validate().is_err(),
            "expected invalid method id {bad_id:?}"
        );
    }
    assert!(is_valid_method_id("custom_telex-2"));

    let future_cfg = AppConfig {
        version: CURRENT_SCHEMA_VERSION + 1,
        ..AppConfig::default()
    };
    assert!(future_cfg.validate().is_err());

    // MDM locked_method ignores invalid traversal strings
    let mut snap = ConfigSnapshot::default();
    let mdm = MdmPolicy {
        locked_method: Some(SmolStr::new_static("../../etc/passwd")),
        ..MdmPolicy::default()
    };
    mdm.apply(&mut snap);
    assert_eq!(snap.config.method.as_str(), "telex");
}

#[test]
fn xml_plist_unescape_does_not_double_unescape_entities() {
    let xml = r#"<plist><dict>
        <key>ExcludedApps</key>
        <array><string>app&amp;lt;1&amp;gt;</string></array>
    </dict></plist>"#;
    let (policy, problems) = store::parse_mdm_plist_xml(xml);
    assert_eq!(problems, [""; 0]);
    assert_eq!(
        policy.excluded_apps,
        Some(vec![SmolStr::new_static("app&lt;1&gt;")])
    );
}

#[test]
fn wildcard_app_rules_and_builtin_english_classification_work() {
    let mut apps = AppsConfig::default();
    apps.rules.insert(
        SmolStr::new_static("com.jetbrains.*"),
        AppRule {
            display_name: None,
            pinned_mode: Some(InputMode::English),
            strategy: CompositionStrategy::HiddenPreedit,
            excluded: false,
        },
    );
    apps.rules.insert(
        SmolStr::new_static("steam_app_*"),
        AppRule {
            display_name: None,
            pinned_mode: None,
            strategy: CompositionStrategy::Auto,
            excluded: true,
        },
    );

    assert_eq!(
        apps.pinned_mode("com.jetbrains.rustrover"),
        Some(InputMode::English)
    );
    assert!(apps.is_excluded("steam_app_730"));
    assert!(!apps.is_excluded("org.gnome.TextEditor"));

    assert!(builtin_prefers_english("com.apple.Terminal"));
    assert!(builtin_prefers_english("com.valvesoftware.steam"));
    assert!(builtin_prefers_english("alacritty"));
    assert!(builtin_prefers_english("co.zeit.hyper"), "every terminal");
    assert!(builtin_prefers_english("steam_app_570"));
    assert!(builtin_prefers_english("Code.exe"));
    assert!(builtin_prefers_english(
        r"C:\Program Files (x86)\Steam\steamapps\common\CS2\cs2.exe"
    ));
    assert!(!builtin_prefers_english("com.apple.Notes"));
    assert!(!builtin_prefers_english("notepad.exe"));

    // Smart DirectReplace default: terminals stay HiddenPreedit, browsers/apps use DirectReplace.
    assert_eq!(
        builtin_app_strategy("com.apple.Terminal"),
        CompositionStrategy::HiddenPreedit
    );
    assert_eq!(
        builtin_app_strategy("com.mitchellh.ghostty"),
        CompositionStrategy::HiddenPreedit
    );
    assert_eq!(
        builtin_app_strategy("com.google.Chrome"),
        CompositionStrategy::DirectReplace
    );
    assert_eq!(
        builtin_app_strategy("com.microsoft.teams2"),
        CompositionStrategy::DirectReplace
    );
    assert_eq!(
        builtin_app_strategy("com.apple.Notes"),
        CompositionStrategy::DirectReplace
    );
}

#[test]
fn the_least_recently_chosen_app_is_forgotten_first() {
    let mut state = RuntimeState::default();
    for i in 0..RuntimeState::MAX_REMEMBERED_APPS {
        assert!(state.remember(&format!("app.{i}"), InputMode::English));
    }
    assert!(!state.remember("app.0", InputMode::English), "unchanged");
    assert!(state.remember("app.0", InputMode::Vietnamese));
    assert!(state.remember("one.more", InputMode::English));
    assert_eq!(state.mode_of("app.0"), Some(InputMode::Vietnamese));
    assert_eq!(state.mode_of("app.1"), None);
    assert_eq!(state.app_modes.len(), RuntimeState::MAX_REMEMBERED_APPS);
}

#[test]
fn issue_link_encodes_its_parts() {
    let url = typing_issue_url(
        &ConfigSnapshot::default(),
        "Linux & \"KDE\"",
        Some("com.example.App & Co#1"),
    );
    let query = url.strip_prefix(ISSUES_NEW_URL).unwrap();
    assert!(
        query.starts_with(
            "?template=typing-bug.yml&app=com.example.App%20%26%20Co%231\
             &system=Linux%20%26%20%22KDE%22&settings=VKey%20"
        ),
        "{url}"
    );
    assert!(query.contains("method%20telex"), "{url}");
}

#[test]
fn words_to_keep_must_be_typeable_as_one_word() {
    let mut config = AppConfig {
        keep_words: vec!["test".into(), "h2".into()],
        ..AppConfig::default()
    };
    assert!(config.validate().is_ok());
    for bad in ["", "two words", "tét"] {
        config.keep_words = vec![bad.into()];
        assert!(config.validate().is_err(), "{bad:?}");
    }
}

#[test]
fn one_broken_file_does_not_reset_the_others_and_is_backed_up() {
    let dir = unique_tmp_dir("lenient");
    let mut snap = ConfigSnapshot::default();
    snap.config.method = SmolStr::new_static("vni");
    store::save_snapshot(&dir, &snap).unwrap();
    std::fs::write(store::macros_path(&dir), "entries = [[[ my macros").unwrap();

    let (loaded, issues) = store::load_snapshot_keeping(&dir, None, &ConfigSnapshot::default());
    assert_eq!(loaded.config.method, "vni");
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].file, "macros.toml");

    store::save_user_changes(&dir, &loaded, &loaded).unwrap();
    let kept = std::fs::read_to_string(dir.join("macros.toml.bak")).unwrap();
    assert!(kept.contains("my macros"));
    load_clean(&dir, None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn saving_keeps_what_was_changed_elsewhere_in_the_meantime() {
    let dir = unique_tmp_dir("merge");
    let shown = ConfigSnapshot::default();
    store::save_snapshot(&dir, &shown).unwrap();

    // Meanwhile: another method from the input menu, and macros from a text editor.
    store::save_method(&dir, "vni").unwrap();
    let macros = "# mine\n[[entries]]\ntrigger = \"hn\"\nexpansion = \"Hà Nội\"\n";
    std::fs::write(store::macros_path(&dir), macros).unwrap();

    let mut edited = shown.clone();
    edited.config.quick_telex = true;
    edited.apps.rules.insert("notes".into(), AppRule::default());
    store::save_user_changes(&dir, &shown, &edited).unwrap();
    let saved = load_clean(&dir, None);
    assert_eq!(saved.config.method, "vni");
    assert!(saved.config.quick_telex);
    assert!(saved.apps.rules.contains_key("notes"));
    let kept = std::fs::read_to_string(store::macros_path(&dir)).unwrap();
    assert_eq!(kept, macros);

    // Taking the rule away again is a change too.
    store::save_user_changes(&dir, &edited, &shown).unwrap();
    assert!(load_clean(&dir, None).apps.rules.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn macros_added_in_two_places_are_all_kept() {
    let dir = unique_tmp_dir("merge-list");
    let entry = |trigger: &str, expansion: &str| MacroEntry {
        trigger: trigger.into(),
        expansion: expansion.into(),
        enabled: true,
    };
    let with = |entries: &[MacroEntry]| {
        let mut snap = ConfigSnapshot::default();
        snap.macros.entries = entries.to_vec();
        snap
    };
    let (a, b, c) = (entry("a", "1"), entry("b", "1"), entry("c", "1"));
    let shown = with(&[a.clone(), b.clone(), c.clone()]);
    // Elsewhere: `a` changed, `b` removed, `d` added. In the window: `c` changed, `e` added.
    let (a2, c2) = (entry("a", "2"), entry("c", "2"));
    let (d, e) = (entry("d", "1"), entry("e", "1"));
    store::save_snapshot(&dir, &with(&[a2.clone(), c.clone(), d.clone()])).unwrap();
    store::save_user_changes(&dir, &shown, &with(&[a, b, c2.clone(), e.clone()])).unwrap();
    assert_eq!(load_clean(&dir, None).macros.entries, [a2, c2, e, d]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn settings_too_large_to_be_read_again_are_not_saved() {
    let dir = unique_tmp_dir("too-large");
    let mut snap = ConfigSnapshot::default();
    store::save_snapshot(&dir, &snap).unwrap();
    snap.macros.entries = (0..300)
        .map(|i| MacroEntry {
            trigger: format!("m{i}").into(),
            expansion: "x".repeat(4000).into(),
            enabled: true,
        })
        .collect();
    assert!(store::save_snapshot(&dir, &snap).is_err());
    assert_eq!(load_clean(&dir, None), ConfigSnapshot::default());
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn saving_through_a_link_keeps_the_link() {
    let root = unique_tmp_dir("linked-file");
    let (dir, real) = (root.join("config"), root.join("dotfiles/config.toml"));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::create_dir_all(real.parent().unwrap()).unwrap();
    std::fs::write(&real, "version = 1\n").unwrap();
    std::os::unix::fs::symlink(&real, store::config_path(&dir)).unwrap();
    store::save_method(&dir, "vni").unwrap();
    assert!(store::config_path(&dir).is_symlink());
    assert!(std::fs::read_to_string(&real).unwrap().contains("vni"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn managed_policy_is_never_written_into_user_files() {
    let dir = unique_tmp_dir("policy-save");
    let mut own = ConfigSnapshot::default();
    own.config.method = SmolStr::new_static("vni");
    store::save_snapshot(&dir, &own).unwrap();

    let policy = MdmPolicy {
        locked_method: Some(SmolStr::new_static("telex")),
        disable_update_check: true,
        excluded_apps: vec![SmolStr::new_static("corp.vault")],
    };
    let mut effective = own.clone();
    policy.apply(&mut effective);
    let shown = effective.clone();
    effective.config.quick_telex = true;
    store::save_user_changes(&dir, &shown, &effective).unwrap();

    let saved = load_clean(&dir, None);
    assert_eq!(saved.config.method, "vni");
    assert!(saved.config.quick_telex);
    assert!(!saved.apps.rules.contains_key("corp.vault"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_most_specific_rule_decides() {
    let pinned = |mode| AppRule {
        pinned_mode: Some(mode),
        ..AppRule::default()
    };
    let (vi, en) = (InputMode::Vietnamese, InputMode::English);
    for (general, specific, app) in [
        ("*.exe", "Code.exe", "code.exe"),
        ("com.*", "com.jetbrains.*", "com.jetbrains.rustrover"),
        ("*e", "*.exe", "code.exe"),
        ("CODE.exe", "code.exe", "code.exe"),
    ] {
        let mut apps = AppsConfig::default();
        apps.rules.insert(general.into(), pinned(en));
        apps.rules.insert(specific.into(), pinned(vi));
        assert_eq!(apps.pinned_mode(app), Some(vi), "{specific} for {app}");
    }
}

/// Whatever is wrong with one key, the restrictions in the others must hold, also when VKey
/// has just started and knows no earlier version of the policy.
#[test]
fn a_fault_in_one_policy_key_is_reported_and_lifts_nothing_else() {
    let dir = unique_tmp_dir("policy-strict");
    std::fs::create_dir_all(&dir).unwrap();
    const REST: &str = "excluded_apps = [\"corp.vault\"]\n";
    let plist = |inside: &str| {
        format!(
            "<plist><dict>{inside}<key>ExcludedApps</key>\
             <array><string>corp.vault</string></array></dict></plist>"
        )
    };
    for (name, content, says) in [
        (
            "a.toml",
            format!("lock_method = \"vni\"\n{REST}"),
            "lock_method",
        ),
        (
            "b.toml",
            format!("LockedMethod = \"vni\"\n{REST}"),
            "LockedMethod",
        ),
        (
            "c.toml",
            format!("locked_method = 1\n{REST}"),
            "locked_method",
        ),
        (
            "d.toml",
            format!("locked_method = \"../evil\"\n{REST}"),
            "locked_method",
        ),
        (
            "e.toml",
            format!("disable_update_check = 1\n{REST}"),
            "disable_update_check",
        ),
        (
            "f.toml",
            "excluded_apps = [1, \"corp.vault\"]".into(),
            "excluded_apps",
        ),
        (
            "a.plist",
            plist("<key>LockMethod</key><string>vni</string>"),
            "LockMethod",
        ),
        (
            "b.plist",
            plist("<key>DisableUpdateCheck</key><string>yes</string>"),
            "DisableUpdateCheck",
        ),
        ("c.plist", plist("").replace("</dict>", ""), "property list"),
    ] {
        let path = dir.join(name);
        std::fs::write(&path, &content).unwrap();
        let mut policy = PolicySource::File(path).into();
        let (snap, issues) =
            store::load_snapshot_keeping(&dir, Some(&mut policy), &ConfigSnapshot::default());
        assert!(snap.apps.is_excluded("corp.vault"), "{content}");
        assert_eq!(issues.len(), 1, "{content}");
        assert!(issues[0].message.contains(says), "{}", issues[0].message);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_misspelt_policy_key_does_not_lift_what_was_in_force() {
    let dir = unique_tmp_dir("policy-misspelt");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("policy.toml");
    let mut policy = PolicySource::File(path.clone()).into();
    let mut load = |content: &str| {
        std::fs::write(&path, content).unwrap();
        store::load_snapshot_keeping(&dir, Some(&mut policy), &ConfigSnapshot::default())
    };
    load("locked_method = \"vni\"\nexcluded_apps = [\"a\"]");
    let (snap, issues) = load("lock_method = \"vni\"\nexcluded_apps = [\"b\"]");
    assert_eq!(snap.config.method, "vni");
    assert!(snap.apps.is_excluded("b") && !snap.apps.is_excluded("a"));
    assert_eq!(issues.len(), 1);
    let (snap, issues) = load("excluded_apps = [\"b\"]");
    assert_eq!((snap.config.method.as_str(), issues.len()), ("telex", 0));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The key is there, so it is not the one that is misspelt.
#[test]
fn a_policy_key_that_restricts_nothing_lifts_what_was_in_force() {
    let dir = unique_tmp_dir("policy-lifted");
    std::fs::create_dir_all(&dir).unwrap();
    let plist = |content: &str| {
        format!("<plist><dict><key>Typo</key><true/>{content}</dict></plist>").into_bytes()
    };
    for (file, locked, lifted, faulty) in [
        (
            "policy.toml",
            b"locked_method = \"vni\"\nexcluded_apps = [\"a\"]".to_vec(),
            b"typo = 1\nlocked_method = \"\"\nexcluded_apps = []".to_vec(),
            b"typo = 1\nlocked_method = 1\nexcluded_apps = [1]".to_vec(),
        ),
        (
            "policy.plist",
            plist(
                "<key>LockedMethod</key><string>vni</string>
                 <key>ExcludedApps</key><array><string>a</string></array>",
            ),
            plist("<key>LockedMethod</key><string/><key>ExcludedApps</key><array/>"),
            plist(
                "<key>LockedMethod</key><true/>
                 <key>ExcludedApps</key><array><true/></array>",
            ),
        ),
    ] {
        let path = dir.join(file);
        let mut policy = PolicySource::File(path.clone()).into();
        let mut in_force = |content: &[u8]| {
            std::fs::write(&path, content).unwrap();
            let user = ConfigSnapshot::default();
            let (snap, _) = store::load_snapshot_keeping(&dir, Some(&mut policy), &user);
            (snap.config.method == "vni", snap.apps.is_excluded("a"))
        };
        assert_eq!(in_force(&locked), (true, true), "{file}");
        assert_eq!(in_force(&faulty), (true, true), "{file}");
        assert_eq!(in_force(&lifted), (false, false), "{file}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Opening a pipe waits until something writes to it, which may be never.
#[cfg(unix)]
#[test]
fn a_settings_file_that_is_no_file_is_reported_and_not_waited_for() {
    let dir = unique_tmp_dir("fifo");
    std::fs::create_dir_all(&dir).unwrap();
    let made = std::process::Command::new("mkfifo")
        .arg(store::config_path(&dir))
        .status()
        .unwrap();
    assert!(made.success());
    let (tx, rx) = std::sync::mpsc::channel();
    let folder = dir.clone();
    std::thread::spawn(move || {
        let loaded = store::load_snapshot_keeping(&folder, None, &ConfigSnapshot::default());
        let _ = tx.send(loaded.1);
    });
    let issues = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].file, "config.toml");
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn saving_through_a_link_to_a_missing_file_creates_that_file() {
    let root = unique_tmp_dir("dangling-link");
    let (dir, real) = (root.join("config"), root.join("dotfiles/config.toml"));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::create_dir_all(real.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink("../dotfiles/config.toml", store::config_path(&dir)).unwrap();
    store::save_method(&dir, "vni").unwrap();
    assert!(store::config_path(&dir).is_symlink());
    assert!(std::fs::read_to_string(&real).unwrap().contains("vni"));
    let _ = std::fs::remove_dir_all(&root);
}

#[cfg(unix)]
#[test]
fn backing_up_a_broken_linked_file_keeps_the_link() {
    let root = unique_tmp_dir("linked-backup");
    let (dir, real) = (root.join("config"), root.join("dotfiles/macros.toml"));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::create_dir_all(real.parent().unwrap()).unwrap();
    std::fs::write(&real, "my macros [").unwrap();
    std::os::unix::fs::symlink(&real, store::macros_path(&dir)).unwrap();
    let shown = ConfigSnapshot::default();
    store::save_user_changes(&dir, &shown, &shown).unwrap();
    assert!(store::macros_path(&dir).is_symlink());
    assert_eq!(load_clean(&dir, None), shown);
    assert!(std::fs::read_to_string(&real).unwrap().contains("version"));
    let backup = dir.join("macros.toml.bak");
    assert!(!backup.is_symlink());
    assert_eq!(std::fs::read_to_string(backup).unwrap(), "my macros [");
    let _ = std::fs::remove_dir_all(&root);
}

/// A crash can leave a temporary file, and process IDs are used again after a restart.
#[test]
fn a_leftover_temporary_file_does_not_stop_saving() {
    let dir = unique_tmp_dir("leftover");
    std::fs::create_dir_all(&dir).unwrap();
    let leftovers: Vec<_> = (0..200)
        .step_by(2)
        .map(|seq| dir.join(format!(".state.toml.{}.{seq}.tmp", std::process::id())))
        .collect();
    for path in &leftovers {
        std::fs::write(path, "").unwrap();
    }
    for _ in 0..4 {
        store::save_state(&dir, &RuntimeState::default()).unwrap();
    }
    assert!(leftovers.iter().all(|path| path.exists()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn too_many_or_repeated_remembered_apps_are_dropped_when_loading() {
    let dir = unique_tmp_dir("state-size");
    std::fs::create_dir_all(&dir).unwrap();
    let mut text = String::from("version = 1\n");
    for i in 0..RuntimeState::MAX_REMEMBERED_APPS + 10 {
        text += &format!("[[app_modes]]\napp = \"a{i}\"\nmode = \"english\"\n");
    }
    text += "[[app_modes]]\napp = \"a100\"\nmode = \"vietnamese\"\n";
    std::fs::write(store::state_path(&dir), text).unwrap();
    let state = store::load_state(&dir).unwrap();
    assert_eq!(state.app_modes.len(), RuntimeState::MAX_REMEMBERED_APPS);
    assert_eq!(state.mode_of("a100"), Some(InputMode::Vietnamese), "newest");
    assert_eq!(state.mode_of("a0"), None, "oldest");
    let _ = std::fs::remove_dir_all(&dir);
}
