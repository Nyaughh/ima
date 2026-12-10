// No console window: the tracker is a tray icon.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod win;

fn main() {
    #[cfg(windows)]
    win::main();

    // macOS and Linux need only their own version of `win`: something that
    // turns OS events into `ima_core::Signal`s and shows the switches.
    #[cfg(not(windows))]
    eprintln!("ima: the desktop tracker runs on Windows only for now");
}
