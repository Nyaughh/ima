//! Keeps a copy of the tracker where it can stay. People open ima from their
//! Downloads folder and empty that folder later; "start with Windows" has to
//! keep working when they do.

use std::{env, fs, path::PathBuf};

/// The copy that Windows should start: `%LOCALAPPDATA%\Programs\ima\ima.exe`,
/// made now if it is not there yet. A portable install stays where it is.
pub fn settle(portable: bool) -> PathBuf {
    let Ok(here) = env::current_exe() else { return PathBuf::from("ima.exe") };
    if portable {
        return here;
    }
    let Some(local) = env::var_os("LOCALAPPDATA") else { return here };
    let home = PathBuf::from(local).join("Programs").join("ima").join("ima.exe");
    // A copy that is already there is left alone: it may be running, and it
    // keeps itself up to date.
    if home.exists() {
        return home;
    }
    let made = home.parent().is_some_and(|dir| fs::create_dir_all(dir).is_ok()) && fs::copy(&here, &home).is_ok();
    if made {
        home
    } else {
        here
    }
}
