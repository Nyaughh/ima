//! The Windows tracker. Everything here is event-driven: the main thread
//! sleeps in the message loop, and the two worker threads sleep on channels.

mod app;
mod art;
mod autostart;
mod cli;
mod foreground;
mod icon;
mod install;
mod keys;
mod media;
mod paths;
mod setup;
mod tray;
mod update;
mod update_key;
mod util;

pub fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let paths = paths::Paths::resolve();
    match args.first().map(String::as_str) {
        None => app::run(paths),
        Some("setup") => cli::setup(&args[1..], &paths),
        Some("--version" | "-V") => cli::say(concat!("ima ", env!("CARGO_PKG_VERSION"))),
        Some(_) => cli::say(cli::USAGE),
    }
}
