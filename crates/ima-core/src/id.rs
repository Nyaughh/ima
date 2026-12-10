//! Ids and keys made on the device.

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

fn random<const N: usize>() -> [u8; N] {
    let mut buf = [0u8; N];
    getrandom::getrandom(&mut buf).expect("the OS random source is unavailable");
    buf
}

/// A session id: time first so ids sort by start, then random.
pub fn session_id(now_ms: u64) -> String {
    format!("{:012x}{}", now_ms & 0xffff_ffff_ffff, hex(&random::<8>()))
}

/// A device key: 256 random bits. The server only ever stores its hash.
pub fn device_key() -> String {
    hex(&random::<32>())
}
