mod controller;
mod post;
mod shared;
use vkey_macos_tis as tis;

use objc2::{AnyThread, ClassType, MainThreadMarker};
use objc2_app_kit::NSApplication;
use objc2_foundation::{NSBundle, NSString};
use objc2_input_method_kit::IMKServer;

use controller::Controller;

const FALLBACK_BUNDLE_ID: &str = "io.github.thaithienvanid.inputmethod.vkey";

pub fn main() {
    crate::log::install_panic_hook();
    let bundle = NSBundle::mainBundle();
    let bundle_id = bundle
        .bundleIdentifier()
        .map(|s| s.to_string())
        .unwrap_or_else(|| FALLBACK_BUNDLE_ID.into());

    if std::env::args().any(|a| a == "--status") {
        print_status(&bundle, &bundle_id);
        return;
    }
    if std::env::args().any(|a| a == "--diagnose") {
        for line in tis::diagnose(&bundle_id) {
            println!("{line}");
        }
        return;
    }
    if std::env::args().any(|a| a == "--unregister") {
        tis::unregister(&bundle_id);
        println!("vkey is turned off. You can now delete it.");
        return;
    }
    if std::env::args().any(|a| a == "--register") {
        let (vi, en) = (format!("{bundle_id}.vi"), format!("{bundle_id}.en"));
        match tis::register(
            &bundle.bundlePath().to_string(),
            &bundle_id,
            &[&vi, &en],
            &vi,
        ) {
            Ok(()) => println!("vkey is added to your input sources and selected."),
            Err(e) => {
                eprintln!("vkey: {e}");
                std::process::exit(1);
            }
        }
        return;
    }

    let mtm = MainThreadMarker::new().expect("vkey must start on the main thread");

    let bundle_path = bundle.bundlePath().to_string();
    vlog!(
        "start {} from {bundle_path} (pid {}, parent {})",
        vkey_config::BUILD_VERSION,
        std::process::id(),
        std::os::unix::process::parent_id()
    );

    shared::init(bundle_id.clone());
    let app = NSApplication::sharedApplication(mtm);

    // Register the controller class before IMKServer looks it up by name.
    let _ = Controller::class();

    let connection = bundle
        .objectForInfoDictionaryKey(&NSString::from_str("InputMethodConnectionName"))
        .and_then(|o| o.downcast::<NSString>().ok())
        .unwrap_or_else(|| NSString::from_str("vkey_Connection"));
    let server = unsafe {
        IMKServer::initWithName_bundleIdentifier(
            IMKServer::alloc(),
            Some(&connection),
            Some(&NSString::from_str(&bundle_id)),
        )
    };
    if server.is_none() {
        vlog!("IMKServer failed to start (connection {connection})");
        eprintln!("vkey: could not start IMKServer");
        std::process::exit(1);
    }

    app.run();
    drop(server);
}

/// `vkey --status`: what macOS knows about vkey, as one JSON object.
/// Read by the settings app and handy for troubleshooting.
fn print_status(bundle: &NSBundle, bundle_id: &str) {
    let sources: Vec<String> = tis::status(bundle_id)
        .iter()
        .map(|s| {
            format!(
                r#"{{"id":{},"enabled":{},"selectable":{},"selected":{}}}"#,
                json_string(&s.id),
                s.enabled,
                s.selectable,
                s.selected
            )
        })
        .collect();
    println!(
        r#"{{"version":{},"bundle_id":{},"path":{},"sources":[{}]}}"#,
        json_string(vkey_config::BUILD_VERSION),
        json_string(bundle_id),
        json_string(&bundle.bundlePath().to_string()),
        sources.join(",")
    );
}

fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// vkey's own menus and alerts follow the vkey app's language setting, and
/// otherwise the system's preferred language.
pub fn vietnamese_ui() -> bool {
    let setting = vkey_config::config_dir()
        .and_then(|d| {
            vkey_config::load::<vkey_config::Config>(&d.join(vkey_config::CONFIG_FILE)).ok()
        })
        .map(|c| c.ui_language)
        .unwrap_or_default();
    match setting {
        vkey_config::UiLanguage::Vi => true,
        vkey_config::UiLanguage::En => false,
        vkey_config::UiLanguage::Auto => objc2_foundation::NSLocale::preferredLanguages()
            .firstObject()
            .is_some_and(|l| l.to_string().to_ascii_lowercase().starts_with("vi")),
    }
}
