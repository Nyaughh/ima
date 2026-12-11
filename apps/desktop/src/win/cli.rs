//! `ima setup`: what the first-run window does, from a terminal. For people
//! who script their machines or run their own server; nobody has to use it.

use ima_core::{
    id,
    sync::{self, Http},
    Config,
};
use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};

use super::paths::Paths;

/// The public instance, for people who do not run their own.
pub const DEFAULT_SERVER: &str = "https://ima.lh3k.dev";

pub const USAGE: &str = "ima                 run the tracker in the tray
ima setup --handle NAME [--server URL] [--invite CODE | --pair CODE] [--device NAME]
ima --version

--server  your own server; without it, https://ima.lh3k.dev
--invite  for a new handle, when the server asks for an invite code
--pair    to join a handle you already have: the code from \"Add a device\"";

/// Prints to the terminal the command was run from. A tray app has no console
/// of its own, so it borrows its parent's.
pub fn say(text: &str) {
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    println!("{text}");
}

fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).map(String::as_str)
}

pub fn setup(args: &[String], paths: &Paths) {
    let fail = |why: &str| -> ! {
        say(&format!("ima: {why}"));
        std::process::exit(1)
    };

    let mut cfg = Config::load(&paths.config).unwrap_or_else(|e| fail(&format!("the settings file does not parse: {e}")));
    let server = flag(args, "--server").map(str::to_string).unwrap_or_else(|| if cfg.server.is_empty() { DEFAULT_SERVER.to_string() } else { cfg.server.clone() });
    let handle = flag(args, "--handle").map(str::to_lowercase).unwrap_or_else(|| cfg.handle.clone());
    if server.is_empty() || handle.is_empty() {
        fail(USAGE);
    }
    let server = server.trim_end_matches('/').to_string();
    let device = flag(args, "--device").map(str::to_string).or_else(|| std::env::var("COMPUTERNAME").ok()).unwrap_or_else(|| "desktop".into());

    // Setting up twice keeps the same key, so the server sees the same device.
    let keys = paths.keys();
    let key = keys.load(&server, &handle).unwrap_or_else(id::device_key);
    if let Err(why) = sync::register(&Http::new(), &server, &handle, &key, &device, "windows", flag(args, "--invite"), flag(args, "--pair")) {
        fail(&why);
    }
    if !keys.save(&server, &handle, &key) {
        fail("registered, but the device key could not be stored");
    }

    cfg.server = server;
    cfg.handle = handle;
    if let Err(e) = cfg.save(&paths.config) {
        fail(&format!("could not write {}: {e}", paths.config.display()));
    }
    say(&format!("Set up as {} on {}", cfg.handle, cfg.server));
}
