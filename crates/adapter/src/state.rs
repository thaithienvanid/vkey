use notify::{Event, EventKind, RecursiveMode, Watcher, event::ModifyKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};
use vkey_config::{
    ConfigSnapshot, InputMode, RuntimeState, builtin_prefers_english,
    store::{self, ManagedPolicy, PolicySource},
};
use vkey_engine::EngineConfig;
use vkey_methods::MethodSpec;

const IDLE_EXIT_CEILING_BYTES: u64 = 64 * 1024 * 1024;
const IDLE_EXIT_THRESHOLD_SECS: u64 = 300;

pub struct GlobalState {
    pub config_dir: PathBuf,
    pub snapshot: RwLock<Arc<ConfigSnapshot>>,
    pub runtime: RwLock<RuntimeState>,
    config_generation: AtomicU64,
    pub last_activity: RwLock<Instant>,
    active_compositions: AtomicUsize,
    global_mode: AtomicU8,
    /// An administrator has fixed the typing method, in the policy that is in force.
    method_locked: AtomicBool,
    /// The custom method last used, which stays in force while its file is broken.
    custom_method: Mutex<Option<MethodSpec>>,
}

static GLOBAL: OnceLock<Arc<GlobalState>> = OnceLock::new();

pub fn init_global() -> Arc<GlobalState> {
    GLOBAL
        .get_or_init(|| GlobalState::watching(store::config_dir(), PolicySource::system()))
        .clone()
}

pub fn global() -> Arc<GlobalState> {
    init_global()
}

/// `path` with every symbolic link resolved, also when its last parts do not exist yet. macOS
/// reports changes under these names (`/private/etc`, never `/etc`), so a path must be resolved
/// before it can be compared with an event.
fn real_path(path: &Path) -> PathBuf {
    path.ancestors()
        .find_map(|existing| {
            let real = std::fs::canonicalize(existing).ok()?;
            let rest = path.strip_prefix(existing).ok()?;
            // Joining an empty path would add a trailing slash.
            Some(if rest.as_os_str().is_empty() {
                real
            } else {
                real.join(rest)
            })
        })
        .unwrap_or_else(|| path.to_path_buf())
}

/// Watch the closest existing directory above `policy`, now `watched`. The policy's own directory
/// usually does not exist until an administrator deploys a policy. `policy` must be resolved.
fn follow_policy(watcher: &mut impl Watcher, policy: &Path, watched: &mut Option<PathBuf>) {
    let closest = policy.ancestors().skip(1).find(|p| p.is_dir());
    if closest == watched.as_deref() {
        return;
    }
    if let Some(old) = watched.take() {
        let _ = watcher.unwatch(&old);
    }
    *watched = closest
        .filter(|p| watcher.watch(p, RecursiveMode::NonRecursive).is_ok())
        .map(PathBuf::from);
}

/// Reload the settings in `dir` and the managed `policy` whenever a file changes. A policy in the
/// Windows registry is read again together with the settings, or when an application starts:
/// waiting for the registry would take one more thread in every application.
fn run_config_watcher(dir: PathBuf, mut policy: ManagedPolicy, state: Arc<GlobalState>) {
    let (tx, rx) = std::sync::mpsc::channel::<notify::Result<Event>>();
    let started = tx.clone();
    let Ok(mut watcher) = notify::recommended_watcher(move |res| {
        let _ = tx.send(res);
    }) else {
        return;
    };
    let watched_dir = real_path(&dir);
    if watcher
        .watch(&watched_dir, RecursiveMode::Recursive)
        .is_err()
    {
        return;
    }
    // Someone may delete the folder to start over, and with it goes the watch on it. On macOS the
    // watch is on the path and stays; there, watching the parent would report every change below it.
    if cfg!(not(target_os = "macos"))
        && let Some(parent) = watched_dir.parent()
    {
        let _ = watcher.watch(parent, RecursiveMode::NonRecursive);
    }
    // The methods may be a link of their own, for example to a folder of dotfiles.
    let methods_dir = real_path(&store::methods_dir(&watched_dir));
    if !methods_dir.starts_with(&watched_dir) {
        let _ = watcher.watch(&methods_dir, RecursiveMode::Recursive);
    }
    // So may the settings files. Only the files themselves count in the folders they are in.
    let linked_files: Vec<PathBuf> = [store::config_path, store::apps_path, store::macros_path]
        .map(|path| real_path(&path(&watched_dir)))
        .into_iter()
        .filter(|file| !file.starts_with(&watched_dir))
        .collect();
    for folder in linked_files.iter().filter_map(|file| file.parent()) {
        let _ = watcher.watch(folder, RecursiveMode::NonRecursive);
    }
    let policy_file = policy.source().file().map(Path::to_path_buf);
    let mut real_policy = policy_file.as_deref().map(real_path);
    let mut policy_parent = None;
    if let Some(path) = &real_policy {
        follow_policy(&mut watcher, path, &mut policy_parent);
    }

    // Reading the files below produces access events of its own; reacting to those would loop.
    // Neighbours of our folder and of the policy file, such as the rest of `/etc`, are none of
    // our business.
    let is_relevant = |res: &notify::Result<Event>, real_policy: &Option<PathBuf>| match res {
        Ok(event) => {
            let is_neighbour = |path: &PathBuf| {
                !path.starts_with(&watched_dir)
                    && !path.starts_with(&methods_dir)
                    && !linked_files.contains(path)
                    && !real_policy.as_ref().is_some_and(|p| p.starts_with(path))
            };
            !event.kind.is_access() && !event.paths.iter().all(is_neighbour)
        }
        Err(_) => true, // e.g. a dropped-events overflow: reload to be safe
    };
    let touches_methods = |res: &notify::Result<Event>| {
        res.as_ref().map_or(true, |event| {
            event.paths.iter().any(|p| p.starts_with(&methods_dir))
        })
    };

    let replaces_folder = |res: &notify::Result<Event>| {
        res.as_ref().is_ok_and(|event| {
            matches!(
                event.kind,
                EventKind::Create(_) | EventKind::Modify(ModifyKind::Name(_))
            ) && event.paths.contains(&watched_dir)
        })
    };

    // The files may have changed after they were loaded and before the watch began.
    let _ = started.send(Ok(Event::default().add_path(watched_dir.clone())));
    drop(started);

    while let Ok(first) = rx.recv() {
        if !is_relevant(&first, &real_policy) {
            continue;
        }
        let mut methods_changed = touches_methods(&first);
        let mut folder_replaced = replaces_folder(&first);
        // Debounce burst of filesystem events for 100 ms.
        std::thread::sleep(Duration::from_millis(100));
        while let Ok(next) = rx.try_recv() {
            methods_changed |= is_relevant(&next, &real_policy) && touches_methods(&next);
            folder_replaced |= replaces_folder(&next);
        }
        if folder_replaced && watched_dir.is_dir() {
            let _ = watcher.unwatch(&watched_dir);
            let _ = watcher.watch(&watched_dir, RecursiveMode::Recursive);
            methods_changed = true;
        }
        // A folder that was missing before may have appeared as a link.
        real_policy = policy_file.as_deref().map(real_path);
        if let Some(path) = &real_policy {
            follow_policy(&mut watcher, path, &mut policy_parent);
        }

        // Reload; a file that fails to parse keeps its last good value.
        let (fresh, _issues) =
            store::load_snapshot_keeping(&dir, Some(&mut policy), &state.snapshot());
        state
            .method_locked
            .store(policy.locks_method(), Ordering::Relaxed);
        if let Ok(mut guard) = state.snapshot.write()
            && **guard != fresh
        {
            *guard = Arc::new(fresh);
            methods_changed = true;
        }
        if methods_changed {
            state.bump_generation();
        }
        if let Ok(fresh_rt) = store::load_state(&dir)
            && let Ok(mut rt_guard) = state.runtime.write()
            && *rt_guard != fresh_rt
        {
            *rt_guard = fresh_rt;
        }
    }
}

impl GlobalState {
    /// Load the settings in `dir` and the managed `policy`, and follow their changes.
    pub fn watching(dir: PathBuf, policy: impl Into<PolicySource>) -> Arc<Self> {
        let mut policy = ManagedPolicy::from(policy.into());
        let (snapshot, _issues) =
            store::load_snapshot_keeping(&dir, Some(&mut policy), &ConfigSnapshot::default());
        let runtime = store::load_state(&dir).unwrap_or_default();

        let state = Arc::new(Self {
            method_locked: AtomicBool::new(policy.locks_method()),
            custom_method: Mutex::new(None),
            config_dir: dir.clone(),
            snapshot: RwLock::new(Arc::new(snapshot)),
            runtime: RwLock::new(runtime),
            config_generation: AtomicU64::new(1),
            last_activity: RwLock::new(Instant::now()),
            active_compositions: AtomicUsize::new(0),
            global_mode: AtomicU8::new(0),
        });

        let _ = store::ensure_private_dir(&dir);
        let watcher_state = Arc::clone(&state);
        let _ = std::thread::Builder::new()
            .name("vkey-config-watch".into())
            .spawn(move || run_config_watcher(dir, policy, watcher_state));
        state
    }

    /// Construct a pure in-memory `GlobalState` with an explicit snapshot (no disk watcher).
    pub fn from_snapshot(config_dir: PathBuf, snapshot: ConfigSnapshot) -> Arc<Self> {
        Arc::new(Self {
            method_locked: AtomicBool::new(false),
            custom_method: Mutex::new(None),
            config_dir,
            snapshot: RwLock::new(Arc::new(snapshot)),
            runtime: RwLock::new(RuntimeState::default()),
            config_generation: AtomicU64::new(1),
            last_activity: RwLock::new(Instant::now()),
            active_compositions: AtomicUsize::new(0),
            global_mode: AtomicU8::new(0),
        })
    }

    /// Track per-session active composition transitions without risk of double-counting.
    pub fn update_composing(&self, was_composing: &mut bool, now_composing: bool) {
        if !*was_composing && now_composing {
            *was_composing = true;
            self.active_compositions.fetch_add(1, Ordering::Relaxed);
        } else if *was_composing && !now_composing {
            *was_composing = false;
            let mut cur = self.active_compositions.load(Ordering::Relaxed);
            while cur > 0 {
                match self.active_compositions.compare_exchange_weak(
                    cur,
                    cur - 1,
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                ) {
                    Ok(_) => break,
                    Err(actual) => cur = actual,
                }
            }
        }
    }

    pub fn active_compositions(&self) -> usize {
        self.active_compositions.load(Ordering::Relaxed)
    }

    pub fn touch_activity(&self) {
        if let Ok(mut guard) = self.last_activity.write() {
            *guard = Instant::now();
        }
    }

    pub fn idle_seconds(&self) -> u64 {
        self.last_activity
            .read()
            .map(|t| t.elapsed().as_secs())
            .unwrap_or(0)
    }

    /// Memory hygiene check: returns true if no session has an uncommitted composition,
    /// the IME has been idle for >= 5 minutes, and private dirty footprint exceeds 64 MiB.
    pub fn should_idle_exit(&self, rss_bytes: u64) -> bool {
        self.active_compositions() == 0
            && self.idle_seconds() >= IDLE_EXIT_THRESHOLD_SECS
            && rss_bytes > IDLE_EXIT_CEILING_BYTES
    }

    pub fn generation(&self) -> u64 {
        self.config_generation.load(Ordering::Acquire)
    }

    /// Tell every session to rebuild its engine on the next key.
    pub fn bump_generation(&self) {
        self.config_generation.fetch_add(1, Ordering::Release);
    }

    pub fn snapshot(&self) -> Arc<ConfigSnapshot> {
        self.snapshot
            .read()
            .map(|g| Arc::clone(&*g))
            .unwrap_or_else(|_| Arc::new(ConfigSnapshot::default()))
    }

    pub fn engine_config(&self) -> EngineConfig {
        let snap = self.snapshot();
        snap.engine_config(self.resolve_method(&snap.config.method))
    }

    /// Type with `method` from the next word on, in every app, and remember it as if it had been
    /// chosen in the Settings app. Returns whether that worked: not if an administrator has fixed
    /// the method, or the settings file is broken.
    pub fn choose_method(&self, method: &str) -> bool {
        if self.is_method_locked() || store::save_method(&self.config_dir, method).is_err() {
            return false;
        }
        // The watcher will find the same, but only after a while.
        if let Ok(mut guard) = self.snapshot.write() {
            Arc::make_mut(&mut guard).config.method = method.into();
        }
        self.bump_generation();
        true
    }

    /// The name of the current method if it is one of the user's own.
    pub fn custom_method_name(&self) -> Option<String> {
        let id = &self.snapshot().config.method;
        let is_custom = MethodSpec::builtin(id).is_none();
        is_custom.then(|| self.resolve_method(id).name.to_string())
    }

    /// Whether an administrator has fixed the typing method.
    pub fn is_method_locked(&self) -> bool {
        self.method_locked.load(Ordering::Relaxed)
    }

    /// The method with this ID. A custom one whose file is broken keeps its last good version, and
    /// one that has never been read is replaced by Telex.
    pub fn resolve_method(&self, id: &str) -> MethodSpec {
        if let Some(m) = MethodSpec::builtin(id) {
            return m;
        }
        let found = store::read_custom_methods(&self.config_dir)
            .0
            .into_iter()
            .find(|method| method.id == id);
        let Ok(mut last) = self.custom_method.lock() else {
            return found.unwrap_or_else(vkey_methods::telex);
        };
        if found.is_some() {
            *last = found;
        }
        last.clone()
            .filter(|method| method.id == id)
            .unwrap_or_else(vkey_methods::telex)
    }

    pub fn global_mode(&self) -> InputMode {
        if self.global_mode.load(Ordering::Relaxed) == 0 {
            InputMode::Vietnamese
        } else {
            InputMode::English
        }
    }

    pub fn set_global_mode(&self, mode: InputMode) {
        let encoded = u8::from(mode == InputMode::English);
        self.global_mode.store(encoded, Ordering::Relaxed);
    }

    pub fn mode_for_app(&self, app_id: &str, is_dev_tool: bool) -> InputMode {
        let snap = self.snapshot();
        if snap.apps.is_excluded(app_id) {
            return InputMode::English;
        }
        if let Some(pinned) = snap.apps.pinned_mode(app_id) {
            return pinned;
        }
        if snap.config.per_app_memory
            && let Ok(rt) = self.runtime.read()
            && let Some(mode) = rt.mode_of(app_id)
        {
            return mode;
        }
        if snap.config.context_hints && (is_dev_tool || builtin_prefers_english(app_id)) {
            return InputMode::English;
        }
        self.global_mode()
    }

    /// The user switched to `mode` in this application. All others follow, unless a rule gives this
    /// one a mode of its own: then the switch is an exception that concerns nobody else.
    pub fn remember_app_mode(&self, app_id: &str, is_dev_tool: bool, mode: InputMode) {
        let snap = self.snapshot();
        let has_own_mode = snap.apps.pinned_mode(app_id).is_some()
            || (snap.config.context_hints && (is_dev_tool || builtin_prefers_english(app_id)));
        if !has_own_mode {
            self.set_global_mode(mode);
        }
        if !snap.config.per_app_memory
            || app_id.is_empty()
            || snap.apps.is_excluded(app_id)
            || snap.apps.pinned_mode(app_id).is_some()
        {
            return;
        }
        if let Ok(mut rt) = self.runtime.write()
            && rt.remember(app_id, mode)
        {
            let _ = store::save_state(&self.config_dir, &rt);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smol_str::SmolStr;
    use vkey_config::{AppRule, CompositionStrategy};

    fn unique_tmp_dir(name: &str) -> PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!("vkey-adapter-{name}-{}-{id}", std::process::id()))
    }

    #[test]
    fn choosing_a_method_changes_and_saves_nothing_else() {
        let dir = unique_tmp_dir("choose-method");
        std::fs::create_dir_all(&dir).unwrap();
        let file = store::config_path(&dir);
        std::fs::write(&file, "version = 1\nshow_underline = true\n").unwrap();
        let state = GlobalState::from_snapshot(dir.clone(), store::load_snapshot_lenient(&dir).0);
        let generation = state.generation();

        assert!(state.choose_method("vni"));
        assert_eq!(state.engine_config().method.id, "vni");
        assert_ne!(state.generation(), generation);
        let saved = store::load_snapshot_lenient(&dir).0;
        assert_eq!(saved, *state.snapshot());
        assert!(saved.config.show_underline);

        assert!(!state.choose_method("../evil"));
        std::fs::write(&file, "not toml [").unwrap();
        assert!(!state.choose_method("telex"));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "not toml [");
        assert_eq!(state.engine_config().method.id, "vni");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn mode_for_app_precedence_and_persistence() {
        let dir = unique_tmp_dir("mode-precedence");
        let _ = std::fs::remove_dir_all(&dir);

        let mut snap = ConfigSnapshot::default();
        // Verify default config is predictable: no silent auto-switching.
        assert!(!snap.config.per_app_memory);
        assert!(!snap.config.context_hints);

        snap.apps.rules.insert(
            SmolStr::new_static("excluded.app"),
            AppRule {
                display_name: None,
                pinned_mode: Some(InputMode::Vietnamese),
                strategy: CompositionStrategy::Auto,
                excluded: true,
            },
        );
        snap.apps.rules.insert(
            SmolStr::new_static("pinned.en"),
            AppRule {
                display_name: None,
                pinned_mode: Some(InputMode::English),
                strategy: CompositionStrategy::Auto,
                excluded: false,
            },
        );

        let state = GlobalState::from_snapshot(dir.clone(), snap.clone());
        assert_eq!(
            state.mode_for_app("excluded.app", false),
            InputMode::English
        );
        assert_eq!(state.mode_for_app("pinned.en", false), InputMode::English);
        // With defaults off, dev tools stay in current global mode (Vietnamese).
        assert_eq!(
            state.mode_for_app("dev.editor", true),
            InputMode::Vietnamese
        );
        assert_eq!(
            state.mode_for_app("notes.app", false),
            InputMode::Vietnamese
        );

        // Toggling updates global mode across unpinned apps without persisting state.toml.
        state.remember_app_mode("notes.app", false, InputMode::English);
        assert_eq!(state.mode_for_app("other.app", false), InputMode::English);
        assert_eq!(store::load_state(&dir).unwrap(), RuntimeState::default());

        // When user opts in to per_app_memory + context_hints, both take effect.
        snap.config.per_app_memory = true;
        snap.config.context_hints = true;
        let opt_in = GlobalState::from_snapshot(dir.clone(), snap);
        assert_eq!(opt_in.mode_for_app("dev.editor", true), InputMode::English);
        opt_in.remember_app_mode("dev.editor", true, InputMode::Vietnamese);
        opt_in.remember_app_mode("dev.editor", true, InputMode::English);
        opt_in.remember_app_mode("pinned.en", false, InputMode::English);
        assert_eq!(
            opt_in.mode_for_app("other.app", false),
            InputMode::Vietnamese,
            "a switch where a rule sets the mode concerns no other application"
        );
        opt_in.remember_app_mode("notes.app", false, InputMode::English);
        assert_eq!(opt_in.mode_for_app("notes.app", false), InputMode::English);

        let loaded_state = store::load_state(&dir).unwrap();
        assert_eq!(loaded_state.mode_of("notes.app"), Some(InputMode::English));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn idle_exit_checks_both_idle_time_and_rss_ceiling() {
        let dir = unique_tmp_dir("idle-exit");
        let state = GlobalState::from_snapshot(dir, ConfigSnapshot::default());
        assert!(!state.should_idle_exit(96 * 1024 * 1024));
        *state.last_activity.write().unwrap() = Instant::now() - Duration::from_secs(305);
        assert!(!state.should_idle_exit(32 * 1024 * 1024));
        assert!(state.should_idle_exit(80 * 1024 * 1024));

        // Active composition blocks idle self-exit so uncommitted text is never lost.
        let mut composing = false;
        state.update_composing(&mut composing, true);
        assert!(!state.should_idle_exit(80 * 1024 * 1024));
        state.update_composing(&mut composing, false);
        assert!(state.should_idle_exit(80 * 1024 * 1024));
    }

    fn wait_for(what: &str, done: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !done() {
            assert!(Instant::now() < deadline, "{what} was not picked up");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    // On Windows the policy is in the registry, never in a file.
    #[cfg(not(windows))]
    #[test]
    fn a_policy_deployed_changed_or_removed_later_takes_effect() {
        let root = unique_tmp_dir("watch-policy");
        let (dir, etc) = (root.join("config"), root.join("etc"));
        std::fs::create_dir_all(&etc).unwrap();
        let policy = etc.join("vkey/policy.toml");
        let state = GlobalState::watching(dir, policy.clone());
        std::thread::sleep(Duration::from_millis(300)); // let the watcher attach
        let method_is = |id: &'static str| {
            let state = Arc::clone(&state);
            move || state.snapshot().config.method == id
        };

        std::fs::create_dir_all(policy.parent().unwrap()).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        std::fs::write(&policy, "locked_method = \"vni\"").unwrap();
        wait_for("a new policy", method_is("vni"));
        std::fs::write(&policy, "locked_method = \"simple_telex\"").unwrap();
        wait_for("a changed policy", method_is("simple_telex"));
        std::fs::remove_dir_all(policy.parent().unwrap()).unwrap();
        wait_for("removing the policy", method_is("telex"));

        // Other files next to it are ignored.
        std::thread::sleep(Duration::from_millis(300));
        let settled = state.generation();
        std::fs::write(etc.join("hosts"), "").unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(state.generation(), settled);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn paths_are_resolved_even_before_they_exist() {
        let root = std::fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(unique_tmp_dir("real-path").file_name().unwrap());
        std::fs::create_dir_all(root.join("private")).unwrap();
        std::os::unix::fs::symlink(root.join("private"), root.join("etc")).unwrap();
        for (path, real) in [
            ("etc", "private"),
            ("etc/vkey/policy.toml", "private/vkey/policy.toml"),
            ("none/at/all", "none/at/all"),
        ] {
            assert_eq!(real_path(&root.join(path)), root.join(real));
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Settings kept as dotfiles are links: the whole folder, or only the methods in it.
    #[cfg(unix)]
    #[test]
    fn edits_behind_symbolic_links_are_followed() {
        for linked in ["config", "config/methods"] {
            let root = unique_tmp_dir("watch-links");
            let _ = std::fs::remove_dir_all(&root);
            let (dir, target) = (root.join("config"), root.join("dotfiles"));
            std::fs::create_dir_all(target.join("methods")).unwrap();
            std::fs::create_dir_all(root.join(linked).parent().unwrap()).unwrap();
            std::os::unix::fs::symlink(&target, root.join(linked)).unwrap();
            std::fs::create_dir_all(store::methods_dir(&dir)).unwrap();
            let state = GlobalState::watching(dir.clone(), root.join("no-policy/policy.toml"));
            std::thread::sleep(Duration::from_millis(300)); // let the watcher attach
            let before = state.generation();
            std::fs::write(store::methods_dir(&dir).join("mine.toml"), "id = \"mine\"").unwrap();
            wait_for(linked, || state.generation() > before);
            let _ = std::fs::remove_dir_all(&root);
        }
    }

    #[test]
    fn editing_a_custom_method_file_reloads_sessions_without_a_reload_loop() {
        let root = unique_tmp_dir("watch-methods");
        let dir = root.join("config");
        std::fs::create_dir_all(store::methods_dir(&dir)).unwrap();
        let state = GlobalState::watching(dir.clone(), root.join("no-policy/policy.toml"));
        std::thread::sleep(Duration::from_millis(300)); // let the watcher attach
        let before = state.generation();
        std::fs::write(store::methods_dir(&dir).join("mine.toml"), "id = \"mine\"").unwrap();
        wait_for("the method edit", || state.generation() > before);
        std::thread::sleep(Duration::from_millis(400));
        let settled = state.generation();
        std::thread::sleep(Duration::from_millis(600));
        assert_eq!(
            state.generation(),
            settled,
            "watcher reacts to its own reads"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_settings_file_is_followed() {
        let root = unique_tmp_dir("watch-linked-file");
        let (dir, real) = (root.join("config"), root.join("dotfiles/vkey.toml"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(real.parent().unwrap()).unwrap();
        std::fs::write(&real, "version = 1\n").unwrap();
        std::os::unix::fs::symlink(&real, store::config_path(&dir)).unwrap();
        let state = GlobalState::watching(dir, root.join("no-policy/policy.toml"));
        std::thread::sleep(Duration::from_millis(300)); // let the watcher attach
        std::fs::write(&real, "version = 1\nmethod = \"vni\"\n").unwrap();
        wait_for("the linked file", || {
            state.snapshot().config.method == "vni"
        });
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn settings_are_followed_after_their_folder_was_deleted() {
        let root = unique_tmp_dir("watch-recreated");
        let dir = root.join("config");
        let state = GlobalState::watching(dir.clone(), root.join("no-policy/policy.toml"));
        std::thread::sleep(Duration::from_millis(300)); // let the watcher attach
        std::fs::remove_dir_all(&dir).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        for method in ["vni", "simple_telex"] {
            std::fs::create_dir_all(&dir).unwrap();
            let text = format!("version = 1\nmethod = \"{method}\"\n");
            std::fs::write(store::config_path(&dir), text).unwrap();
            wait_for(method, || state.snapshot().config.method == method);
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_custom_method_is_found_by_its_id_and_survives_a_broken_file() {
        let dir = unique_tmp_dir("method-id");
        let methods = store::methods_dir(&dir);
        std::fs::create_dir_all(&methods).unwrap();
        const MINE: &str = "id = \"mine\"\nname = \"Mine\"\n[tones]\ns = \"acute\"\n[marks]\n";
        let file = methods.join("my-layout.toml");
        std::fs::write(&file, MINE).unwrap();
        let state = GlobalState::from_snapshot(dir.clone(), ConfigSnapshot::default());
        assert_eq!(state.resolve_method("mine").id, "mine");
        std::fs::write(&file, "id = ").unwrap();
        assert_eq!(state.resolve_method("mine").id, "mine");
        assert_eq!(state.resolve_method("other").id, "telex");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
