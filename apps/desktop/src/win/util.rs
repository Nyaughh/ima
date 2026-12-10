use std::{
    fs::{File, OpenOptions},
    io::Write,
    path::Path,
    sync::{Mutex, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};

use windows_sys::Win32::System::Time::{GetDynamicTimeZoneInformation, DYNAMIC_TIME_ZONE_INFORMATION};

/// A Rust string as a NUL-terminated UTF-16 buffer for Win32.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn from_wide(buf: &[u16]) -> String {
    let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// Minutes east of UTC right now, daylight saving included.
pub fn utc_offset_minutes() -> i32 {
    unsafe {
        let mut tz: DYNAMIC_TIME_ZONE_INFORMATION = std::mem::zeroed();
        let extra = match GetDynamicTimeZoneInformation(&mut tz) {
            1 => tz.StandardBias,
            2 => tz.DaylightBias,
            _ => 0,
        };
        -(tz.Bias + extra)
    }
}

static LOG: OnceLock<Option<Mutex<File>>> = OnceLock::new();

/// Turns on a debug log, only when IMA_LOG is set. Off, `log` costs one branch.
pub fn init_log(dir: &Path) {
    LOG.get_or_init(|| {
        std::env::var_os("IMA_LOG")?;
        std::fs::create_dir_all(dir).ok()?;
        OpenOptions::new().create(true).append(true).open(dir.join("ima.log")).ok().map(Mutex::new)
    });
}

pub fn log(line: impl FnOnce() -> String) {
    if let Some(Some(file)) = LOG.get() {
        if let Ok(mut f) = file.lock() {
            let _ = writeln!(f, "{} {}", now_ms(), line());
        }
    }
}
