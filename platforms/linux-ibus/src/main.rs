#[cfg(target_os = "linux")]
mod dbus;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod ibus_core;

const COMPONENT_XML_TEMPLATE: &str = include_str!("../data/vkey.xml.in");

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--xml") {
        let xml = COMPONENT_XML_TEMPLATE
            .replace("@VKEY_IBUS_EXEC@", "/usr/lib/vkey/vkey-ibus")
            .replace("@VKEY_VERSION@", env!("CARGO_PKG_VERSION"));
        print!("{xml}");
        return;
    }

    #[cfg(target_os = "linux")]
    {
        let launched_by_ibus = args.iter().any(|a| a == "--ibus");
        let global = vkey_adapter::init_global();
        if let Err(err) = dbus::run_ibus_service(global, launched_by_ibus) {
            eprintln!("vkey-ibus: {err}");
            std::process::exit(1);
        }
    }

    #[cfg(not(target_os = "linux"))]
    {
        eprintln!(
            "vkey-ibus requires Linux with an active IBus daemon (pass --xml to inspect component XML)."
        );
    }
}
