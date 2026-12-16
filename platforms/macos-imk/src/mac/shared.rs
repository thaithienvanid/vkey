//! State shared by all input controllers: config, current mode, per-app memory.
//! Everything runs on the main thread, so a thread-local is enough.

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::SystemTime;

use vkey_config::{CONFIG_FILE, CONFIG_VERSION, Config, Mode, STATE_FILE, State};

pub struct Shared {
    pub config: Config,
    pub mode: Mode,
    pub bundle_id: String,
    /// Apps that could not report their text in direct mode this session.
    pub direct_unsupported: HashSet<String>,
    state: State,
    dir: Option<PathBuf>,
    config_mtime: Option<SystemTime>,
}

thread_local! {
    static SHARED: RefCell<Option<Shared>> = const { RefCell::new(None) };
}

pub fn init(bundle_id: String) {
    let dir = vkey_config::config_dir();
    let state = dir
        .as_ref()
        .and_then(|d| vkey_config::load::<State>(&d.join(STATE_FILE)).ok())
        .unwrap_or_default();
    let mut shared = Shared {
        config: Config::default(),
        mode: Mode::Vietnamese,
        bundle_id,
        direct_unsupported: HashSet::new(),
        state,
        dir,
        config_mtime: None,
    };
    shared.reload_if_changed();
    SHARED.with(|s| *s.borrow_mut() = Some(shared));
}

/// Runs `f` with the shared state. Do not call macOS APIs that may call back
/// into vkey (such as selecting an input source) from inside `f`.
pub fn with<R>(f: impl FnOnce(&mut Shared) -> R) -> R {
    SHARED.with(|s| {
        f(s.borrow_mut()
            .as_mut()
            .expect("shared state initialised in main"))
    })
}

impl Shared {
    pub fn config_path(&self) -> Option<PathBuf> {
        self.dir.as_ref().map(|d| d.join(CONFIG_FILE))
    }

    /// Reloads `config.toml` if it changed. An invalid file keeps the last good config.
    pub fn reload_if_changed(&mut self) {
        let Some(path) = self.config_path() else {
            return;
        };
        let mtime = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if mtime == self.config_mtime {
            return;
        }
        self.config_mtime = mtime;
        match vkey_config::load::<Config>(&path) {
            Ok(c) => self.config = c,
            Err(e) => eprintln!("vkey: keeping previous settings, {}: {e}", path.display()),
        }
    }

    pub fn mode_id(&self, mode: Mode) -> String {
        match mode {
            Mode::Vietnamese => format!("{}.vi", self.bundle_id),
            Mode::English => format!("{}.en", self.bundle_id),
        }
    }

    pub fn mode_for_id(&self, id: &str) -> Option<Mode> {
        if id == self.mode_id(Mode::Vietnamese) {
            Some(Mode::Vietnamese)
        } else if id == self.mode_id(Mode::English) {
            Some(Mode::English)
        } else {
            None
        }
    }

    pub fn remembered_mode(&self, app: &str) -> Option<Mode> {
        if self.config.per_app_mode {
            self.state.apps.get(app).copied()
        } else {
            None
        }
    }

    /// Sets the mode and remembers it for `app`. Returns true if it changed.
    pub fn set_mode(&mut self, mode: Mode, app: Option<&str>) -> bool {
        let changed = self.mode != mode;
        self.mode = mode;
        if let (true, Some(app)) = (self.config.per_app_mode, app) {
            if self.state.apps.get(app) != Some(&mode) {
                self.state.apps.insert(app.to_string(), mode);
                self.state.version = CONFIG_VERSION;
                if let Some(dir) = &self.dir {
                    if let Err(e) = vkey_config::save(&dir.join(STATE_FILE), &self.state) {
                        eprintln!("vkey: could not save state: {e}");
                    }
                }
            }
        }
        changed
    }
}
