use crate::ibus_core::{IbusAction, IbusEngineCore, PROP_MODE_KEY};
use std::collections::HashMap;
use std::os::fd::AsRawFd;
use std::os::linux::net::SocketAddrExt;
use std::os::unix::{
    ffi::OsStrExt,
    net::{SocketAddr, UnixStream},
};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use vkey_adapter::GlobalState;
use vkey_linux_common::read_clipboard;
use zbus::address::transport::{Transport, UnixSocket};
use zbus::connection::Builder;
use zbus::object_server::SignalEmitter;
use zbus::{Address, OwnedObjectPath, Structure, Variant, interface};

const IBUS_BUS_NAME: &str = "dev.vkey.VKey";
const IBUS_ENGINE_INTERFACE: &str = "org.freedesktop.IBus.Engine";
const IBUS_FACTORY_PATH: &str = "/org/freedesktop/IBus/Factory";
/// `IBUS_ENGINE_PREEDIT_COMMIT`: on focus loss the visible preedit is committed, not discarded.
const PREEDIT_MODE_COMMIT: u32 = 1;

/// Build an IBus `IBusText` D-Bus variant:
/// `("IBusText", a{sv}{}, text, ("IBusAttrList", a{sv}{}, attrs))`
///
/// When `is_preedit` is true and `text` is non-empty, always emits an explicit
/// `IBUS_ATTR_TYPE_UNDERLINE` (`1`) attribute with `SINGLE` (`1`) or `NONE` (`0`) so
/// GTK, Qt, and Chromium IBus clients suppress their default fallback preedit underline
/// when `underline` is false.
fn ibus_text_value(text: &str, is_preedit: bool, underline: bool) -> Variant<'static> {
    let empty_attachments: HashMap<String, Variant<'static>> = HashMap::new();
    let mut attrs: Vec<Variant<'static>> = Vec::new();
    if is_preedit && !text.is_empty() {
        let underline_style = if underline { 1u32 } else { 0u32 };
        let attr = Structure::builder()
            .add_field("IBusAttribute".to_string())
            .add_field(empty_attachments.clone())
            .add_field(1u32)
            .add_field(underline_style)
            .add_field(0u32)
            .add_field(text.chars().count() as u32)
            .build()
            .expect("valid IBusAttribute structure");
        attrs.push(Variant::Structure(attr));
    }

    let attr_list = Structure::builder()
        .add_field("IBusAttrList".to_string())
        .add_field(empty_attachments.clone())
        .add_field(attrs)
        .build()
        .expect("valid IBusAttrList structure");

    let ibus_text: Structure<'static> = Structure::builder()
        .add_field("IBusText".to_string())
        .add_field(empty_attachments)
        .add_field(text.to_string())
        .add_field(Variant::Structure(attr_list))
        .build()
        .expect("valid IBusText structure");

    Variant::Structure(ibus_text)
}

/// Build an IBus `IBusProperty` for the V/E status toggle menu item.
fn ibus_mode_property(is_vi: bool) -> Variant<'static> {
    let empty_attachments: HashMap<String, Variant<'static>> = HashMap::new();
    let empty_subprops: Vec<Variant<'static>> = Vec::new();
    let sub_prop_list = Structure::builder()
        .add_field("IBusPropList".to_string())
        .add_field(empty_attachments.clone())
        .add_field(empty_subprops)
        .build()
        .expect("valid empty IBusPropList");

    let label = if is_vi {
        "VKey — Tiếng Việt (V)"
    } else {
        "VKey — English (E)"
    };
    let symbol = if is_vi { "V" } else { "E" };
    let tooltip = if is_vi {
        "Vietnamese input mode (click to switch)"
    } else {
        "English passthrough mode (click to switch)"
    };

    // IBusProperty fields:
    // ("IBusProperty", attachments, key, type(0=NORMAL), label, icon, tooltip,
    //  sensitive, visible, state, sub_props, symbol)
    let prop = Structure::builder()
        .add_field("IBusProperty".to_string())
        .add_field(empty_attachments)
        .add_field(PROP_MODE_KEY.to_string())
        .add_field(0u32)
        .add_field(ibus_text_value(label, false, false))
        .add_field(String::new())
        .add_field(ibus_text_value(tooltip, false, false))
        .add_field(true)
        .add_field(true)
        .add_field(u32::from(is_vi))
        .add_field(Variant::Structure(sub_prop_list))
        .add_field(ibus_text_value(symbol, false, false))
        .build()
        .expect("valid IBusProperty structure");

    Variant::Structure(prop)
}

fn ibus_prop_list(is_vi: bool) -> Variant<'static> {
    let empty_attachments: HashMap<String, Variant<'static>> = HashMap::new();
    let props = vec![ibus_mode_property(is_vi)];
    let list = Structure::builder()
        .add_field("IBusPropList".to_string())
        .add_field(empty_attachments)
        .add_field(props)
        .build()
        .expect("valid IBusPropList structure");
    Variant::Structure(list)
}

/// One IBus engine object.
///
/// `spawn = false` makes zbus answer calls strictly one after another, in the order they arrive,
/// so keys sent without waiting for a reply can neither overtake each other nor interleave edits.
/// The same goes for [`EngineProperties`], which has to be on the same object.
struct IbusEngineService {
    core: IbusEngineCore,
}

impl IbusEngineService {
    async fn focus_in_as(
        &mut self,
        client: Option<&str>,
        emitter: &SignalEmitter<'_>,
    ) -> zbus::Result<()> {
        self.core.focus_in(client);
        Self::register_properties(emitter, ibus_prop_list(self.core.is_vi())).await?;
        if self.core.needs_surrounding_text() {
            Self::require_surrounding_text(emitter).await?;
        }
        Ok(())
    }

    async fn dispatch_actions(
        emitter: &SignalEmitter<'_>,
        actions: Vec<IbusAction>,
    ) -> zbus::Result<()> {
        for action in actions {
            match action {
                IbusAction::UpdatePreedit {
                    text,
                    cursor_pos,
                    visible,
                    underline,
                } => {
                    Self::update_preedit_text(
                        emitter,
                        ibus_text_value(&text, true, underline),
                        cursor_pos,
                        visible,
                        PREEDIT_MODE_COMMIT,
                    )
                    .await?;
                }
                IbusAction::HidePreedit => {
                    Self::hide_preedit_text(emitter).await?;
                }
                IbusAction::CommitText(text) => {
                    Self::commit_text(emitter, ibus_text_value(&text, false, false)).await?;
                }
                IbusAction::DeleteSurrounding { offset, nchars } => {
                    Self::delete_surrounding_text(emitter, offset, nchars).await?;
                }
                IbusAction::UpdateModeProperty { is_vi } => {
                    Self::update_property(emitter, ibus_mode_property(is_vi)).await?;
                }
            }
        }
        Ok(())
    }
}

#[interface(name = "org.freedesktop.IBus.Engine", spawn = false)]
impl IbusEngineService {
    async fn process_key_event(
        &mut self,
        keyval: u32,
        keycode: u32,
        state: u32,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> bool {
        let resp = self
            .core
            .process_key_event(keyval, keycode, state, read_clipboard);
        let _ = Self::dispatch_actions(&emitter, resp.actions).await;
        resp.handled
    }

    async fn focus_in(&mut self, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) {
        let _ = self.focus_in_as(None, &emitter).await;
    }

    /// Used instead of `FocusIn` by IBus 1.5.27+, because the `FocusId` property is true.
    async fn focus_in_id(
        &mut self,
        _object_path: &str,
        client: &str,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) {
        let _ = self.focus_in_as(Some(client), &emitter).await;
    }

    async fn focus_out(&mut self) {
        self.core.reset();
    }

    async fn focus_out_id(&mut self, _object_path: &str) {
        self.core.reset();
    }

    async fn reset(&mut self) {
        self.core.reset();
    }

    async fn enable(&mut self) {}

    async fn disable(&mut self) {
        self.core.reset();
    }

    async fn property_activate(
        &mut self,
        prop_name: &str,
        _prop_state: u32,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) {
        let actions = self.core.property_activate(prop_name);
        let _ = Self::dispatch_actions(&emitter, actions).await;
    }

    async fn set_capabilities(&mut self, caps: u32) {
        self.core.set_capabilities(caps);
    }

    async fn set_surrounding_text(&mut self, text: Variant<'_>, cursor_pos: u32, anchor_pos: u32) {
        // IBusText: ("IBusText", attachments, text, attributes)
        if let Variant::Structure(fields) = &text
            && let Some(Variant::Str(text)) = fields.fields().get(2)
        {
            self.core
                .set_surrounding_text(text.as_str(), cursor_pos, anchor_pos);
        }
    }

    async fn set_cursor_location(&self, _x: i32, _y: i32, _w: i32, _h: i32) {}

    #[zbus(signal)]
    async fn commit_text(emitter: &SignalEmitter<'_>, text: Variant<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn update_preedit_text(
        emitter: &SignalEmitter<'_>,
        text: Variant<'_>,
        cursor_pos: u32,
        visible: bool,
        mode: u32,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn hide_preedit_text(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn delete_surrounding_text(
        emitter: &SignalEmitter<'_>,
        offset: i32,
        nchars: u32,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn require_surrounding_text(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn register_properties(
        emitter: &SignalEmitter<'_>,
        prop_list: Variant<'_>,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn update_property(emitter: &SignalEmitter<'_>, prop: Variant<'_>) -> zbus::Result<()>;
}

/// The properties of an engine object. zbus would handle them on tasks of their own, so the type of
/// a field (`ContentType`) could take effect after the first key typed there: a password would be
/// composed, or the first word after one not.
struct EngineProperties;

impl EngineProperties {
    fn value(name: &str) -> Option<Variant<'static>> {
        Some(match name {
            // Ask the daemon for `FocusInId`, which names the client application.
            "FocusId" => true.into(),
            "ActiveSurroundingText" => false.into(),
            "ContentType" => Structure::from((0u32, 0u32)).into(),
            _ => return None,
        })
    }
}

#[interface(name = "org.freedesktop.DBus.Properties", spawn = false)]
impl EngineProperties {
    async fn get(&self, _interface: &str, name: &str) -> zbus::fdo::Result<Variant<'static>> {
        Self::value(name).ok_or_else(|| zbus::fdo::Error::UnknownProperty(name.to_string()))
    }

    async fn get_all(&self, interface: &str) -> HashMap<&'static str, Variant<'static>> {
        if interface != IBUS_ENGINE_INTERFACE {
            return HashMap::new();
        }
        ["FocusId", "ActiveSurroundingText", "ContentType"]
            .into_iter()
            .filter_map(|name| Some((name, Self::value(name)?)))
            .collect()
    }

    async fn set(
        &self,
        _interface: &str,
        name: &str,
        value: Variant<'_>,
        #[zbus(header)] header: zbus::message::Header<'_>,
        #[zbus(object_server)] server: &zbus::ObjectServer,
    ) -> zbus::fdo::Result<()> {
        if name != "ContentType" {
            return Err(zbus::fdo::Error::UnknownProperty(name.to_string()));
        }
        let (purpose, _hints) = <(u32, u32)>::try_from(value)
            .map_err(|e| zbus::fdo::Error::InvalidArgs(e.to_string()))?;
        let path = header
            .path()
            .ok_or_else(|| zbus::fdo::Error::Failed("no object path".into()))?;
        let engine = server.interface::<_, IbusEngineService>(path).await?;
        let actions = engine.get_mut().await.core.set_content_type(purpose);
        let _ = IbusEngineService::dispatch_actions(engine.signal_emitter(), actions).await;
        Ok(())
    }
}

/// `org.freedesktop.IBus.Service`: the daemon destroys engines through this interface.
struct EngineLifetime {
    path: OwnedObjectPath,
    ended: mpsc::Sender<Ended>,
}

/// Work for the main thread.
enum Ended {
    Engine(OwnedObjectPath),
    Service,
}

#[interface(name = "org.freedesktop.IBus.Service")]
impl EngineLifetime {
    async fn destroy(&self) {
        // Removing this interface from inside its own method would wait on itself.
        let _ = self.ended.send(Ended::Engine(self.path.clone()));
    }
}

async fn remove_engine(server: &zbus::ObjectServer, path: &OwnedObjectPath) {
    let _ = server.remove::<IbusEngineService, _>(path).await;
    let _ = server.remove::<EngineLifetime, _>(path).await;
}

/// The factory's `Destroy` ends the process.
struct FactoryLifetime {
    ended: mpsc::Sender<Ended>,
}

#[interface(name = "org.freedesktop.IBus.Service")]
impl FactoryLifetime {
    async fn destroy(&self) {
        let _ = self.ended.send(Ended::Service);
    }
}

struct IbusFactoryService {
    global: Arc<GlobalState>,
    next_id: AtomicU64,
    ended: mpsc::Sender<Ended>,
}

#[interface(name = "org.freedesktop.IBus.Factory")]
impl IbusFactoryService {
    async fn create_engine(
        &self,
        _engine_name: &str,
        #[zbus(object_server)] server: &zbus::ObjectServer,
    ) -> zbus::fdo::Result<OwnedObjectPath> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        let failed = |e: String| zbus::fdo::Error::Failed(e);
        let path = OwnedObjectPath::try_from(format!("/org/freedesktop/IBus/Engine/vkey/{id}"))
            .map_err(|e| failed(e.to_string()))?;
        let engine = IbusEngineService {
            core: IbusEngineCore::new(Arc::clone(&self.global)),
        };
        server
            .at(&path, engine)
            .await
            .map_err(|e| failed(e.to_string()))?;
        // Before the daemon knows the object, so that nobody sees it without properties.
        server
            .remove::<zbus::fdo::Properties, _>(&path)
            .await
            .map_err(|e| failed(e.to_string()))?;
        server
            .at(&path, EngineProperties)
            .await
            .map_err(|e| failed(e.to_string()))?;
        server
            .at(
                &path,
                EngineLifetime {
                    path: path.clone(),
                    ended: self.ended.clone(),
                },
            )
            .await
            .map_err(|e| failed(e.to_string()))?;
        Ok(path)
    }
}

fn process_is_alive(pid: &str) -> bool {
    !pid.is_empty()
        && pid.bytes().all(|b| b.is_ascii_digit())
        && PathBuf::from("/proc").join(pid).exists()
}

/// Read `IBUS_ADDRESS` from a bus file, unless the daemon that wrote it is gone.
fn live_address(content: &str, is_alive: impl Fn(&str) -> bool) -> Option<String> {
    let field = |name: &str| {
        content
            .lines()
            .find_map(|l| l.strip_prefix(name)?.strip_prefix('='))
            .map(str::trim)
            .filter(|v| !v.is_empty())
    };
    let address = field("IBUS_ADDRESS")?;
    match field("IBUS_DAEMON_PID") {
        Some(pid) if !is_alive(pid) => None,
        _ => Some(address.to_string()),
    }
}

/// Suffix of the bus file for the current display: `<machine-id>-<host>-<display>`.
fn bus_file_suffix(wayland: Option<&str>, x11: Option<&str>) -> Option<String> {
    if let Some(display) = wayland.filter(|d| !d.is_empty()) {
        return Some(format!("-unix-{display}"));
    }
    let (host, rest) = x11?.rsplit_once(':')?;
    let host = if host.is_empty() { "unix" } else { host };
    let number = rest.split('.').next()?;
    Some(format!("-{host}-{number}"))
}

/// Open the daemon's Unix socket. Other transports, such as TCP, are refused: typed text must not
/// leave the computer, whatever the address says.
fn connect_locally(address: &Address) -> Result<UnixStream, String> {
    let stream = match address.transport() {
        Transport::Unix(unix) => match unix.path() {
            UnixSocket::File(path) => UnixStream::connect(path),
            UnixSocket::Abstract(name) => SocketAddr::from_abstract_name(name.as_bytes())
                .and_then(|addr| UnixStream::connect_addr(&addr)),
            _ => return Err("not the address of a listening socket".into()),
        },
        _ => return Err("not a local socket".into()),
    };
    let stream = stream.map_err(|e| e.to_string())?;
    // SAFETY: `geteuid` has no preconditions and cannot fail.
    check_owner(&stream, unsafe { libc::geteuid() })?;
    Ok(stream)
}

/// Any user can listen at an abstract address that is free, for example after the daemon has ended.
/// Only a process of `user` may see what is typed.
fn check_owner(stream: &UnixStream, user: libc::uid_t) -> Result<(), String> {
    let mut peer = libc::ucred {
        pid: 0,
        uid: libc::uid_t::MAX,
        gid: 0,
    };
    let mut size = size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: the socket is open, and `peer` and `size` describe one writable `ucred`.
    let result = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&raw mut peer).cast(),
            &mut size,
        )
    };
    if result != 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    if peer.uid != user {
        return Err("the socket belongs to another user".into());
    }
    Ok(())
}

/// Discover the active IBus D-Bus socket address from `$IBUS_ADDRESS` or
/// `$XDG_CONFIG_HOME/ibus/bus/*` (`~/.config/ibus/bus/*`).
fn discover_ibus_address() -> Result<String, String> {
    if let Ok(addr) = std::env::var("IBUS_ADDRESS")
        && !addr.trim().is_empty()
    {
        return Ok(addr);
    }

    let bus_dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .ok_or_else(|| "cannot determine home directory for IBus bus socket".to_string())?
        .join("ibus")
        .join("bus");

    let entries = std::fs::read_dir(&bus_dir)
        .map_err(|e| format!("failed to read {}: {e}", bus_dir.display()))?;

    // Several sessions of one user (or stale files from old ones) can coexist: prefer the file of
    // this display, then the newest.
    let suffix = bus_file_suffix(
        std::env::var("WAYLAND_DISPLAY").ok().as_deref(),
        std::env::var("DISPLAY").ok().as_deref(),
    );
    let mut candidates: Vec<(bool, std::time::SystemTime, PathBuf)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() {
            let mtime = entry
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            let is_this_display = suffix
                .as_deref()
                .is_some_and(|s| path.to_string_lossy().ends_with(s));
            candidates.push((is_this_display, mtime, path));
        }
    }
    candidates.sort_by_key(|(this_display, mtime, _)| std::cmp::Reverse((*this_display, *mtime)));

    for (_, _, path) in candidates {
        if let Ok(content) = std::fs::read_to_string(&path)
            && let Some(address) = live_address(&content, process_is_alive)
        {
            return Ok(address);
        }
    }

    Err(format!(
        "no running IBus daemon found through IBUS_ADDRESS or {}",
        bus_dir.display()
    ))
}

pub fn run_ibus_service(global: Arc<GlobalState>, launched_by_ibus: bool) -> Result<(), String> {
    let addr_str = discover_ibus_address()?;
    let addr: Address = addr_str
        .parse()
        .map_err(|e| format!("invalid IBus D-Bus address `{addr_str}`: {e}"))?;
    let stream = connect_locally(&addr)
        .map_err(|e| format!("cannot connect to the IBus daemon at {addr_str}: {e}"))?;

    let (ended, work) = mpsc::channel();
    let factory = IbusFactoryService {
        global,
        next_id: AtomicU64::new(0),
        ended: ended.clone(),
    };

    let mut builder = Builder::unix_stream(stream)
        .serve_at(IBUS_FACTORY_PATH, factory)
        .serve_at(
            IBUS_FACTORY_PATH,
            FactoryLifetime {
                ended: ended.clone(),
            },
        );
    if launched_by_ibus {
        builder = builder.name(IBUS_BUS_NAME);
    }
    let conn = zbus::block_on(builder.build())
        .map_err(|e| format!("cannot serve the IBus daemon at {addr_str}: {e}"))?;

    // zbus serves requests on its own thread. Stop when the daemon goes away; without this the
    // engine would outlive every logout and `ibus restart`.
    let daemon = conn.clone();
    std::thread::spawn(move || {
        zbus::block_on(daemon.closed());
        let _ = ended.send(Ended::Service);
    });
    while let Ok(Ended::Engine(path)) = work.recv() {
        zbus::block_on(remove_engine(conn.object_server(), &path));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_local_sockets_are_connected_to() {
        for address in [
            "tcp:host=127.0.0.1,port=1",
            "nonce-tcp:host=127.0.0.1,port=1,noncefile=/tmp/x",
            "unixexec:path=true",
            "unix:tmpdir=/tmp",
        ] {
            // zbus itself does not know transports that VKey is built without.
            if let Ok(parsed) = address.parse() {
                let error = connect_locally(&parsed).unwrap_err();
                assert!(error.starts_with("not "), "{address}: {error}");
            }
        }
    }

    #[test]
    fn the_daemon_must_belong_to_the_same_user() {
        let name = format!("vkey-test-{}", std::process::id());
        let address = SocketAddr::from_abstract_name(&name).unwrap();
        let _listener = std::os::unix::net::UnixListener::bind_addr(&address).unwrap();
        let stream = connect_locally(&format!("unix:abstract={name}").parse().unwrap()).unwrap();
        // SAFETY: `geteuid` has no preconditions and cannot fail.
        let someone_else = unsafe { libc::geteuid() } + 1;
        assert!(check_owner(&stream, someone_else).is_err());
    }

    #[test]
    fn stale_bus_files_are_skipped() {
        let file = "# comment\nIBUS_ADDRESS=unix:path=/tmp/x,guid=1\nIBUS_DAEMON_PID=42\n";
        assert_eq!(live_address(file, |_| false), None);
        assert_eq!(
            live_address(file, |pid| pid == "42").as_deref(),
            Some("unix:path=/tmp/x,guid=1")
        );
        assert_eq!(live_address("IBUS_DAEMON_PID=42\n", |_| true), None);
    }

    #[test]
    fn bus_file_matches_the_current_display() {
        for (wayland, x11, suffix) in [
            (Some("wayland-0"), Some(":0"), Some("-unix-wayland-0")),
            (None, Some(":1.0"), Some("-unix-1")),
            (None, Some("remote:10.0"), Some("-remote-10")),
            (None, None, None),
        ] {
            assert_eq!(bus_file_suffix(wayland, x11).as_deref(), suffix);
        }
    }
}
