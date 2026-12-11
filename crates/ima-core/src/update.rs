//! Finding out whether a newer release exists, and fetching it.
//!
//! Every release publishes a small manifest next to its files:
//!
//! ```json
//! { "version": "0.2.0",
//!   "windows": { "url": "https://…/ima.exe", "sha256": "…", "size": 700000, "sig": "…" },
//!   "android": { "url": "https://…/ima.apk", "sha256": "…", "size": 20000000, "version_code": 200 } }
//! ```
//!
//! `sig` is a signature over [`statement`], made with a key that is in no
//! repository and on no server. A tracker only installs a file whose hash is
//! in a statement that verifies against the public key it was built with, so
//! whoever serves the manifest cannot swap the program for another one, or
//! pass off an old release as a new one.

use std::{
    fs::File,
    io::{self, Read, Write},
    path::Path,
    sync::Arc,
    time::Duration,
};

use serde_json::Value;

/// Where releases are published. The same address always answers with the
/// newest one.
pub const MANIFEST_URL: &str = "https://github.com/Nyaughh/ima/releases/latest/download/latest.json";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub url: String,
    /// Lowercase hex.
    pub sha256: String,
    pub size: u64,
    /// Hex of the signature over [`statement`]; empty where the platform
    /// checks the file's origin itself (Android).
    pub sig: String,
}

/// `1.2.3` as numbers. Anything after the third number is ignored.
pub fn parse_version(text: &str) -> Option<(u32, u32, u32)> {
    let mut parts = text.trim().trim_start_matches('v').split(['.', '-', '+']);
    let mut next = || parts.next()?.parse::<u32>().ok();
    Some((next()?, next()?, next()?))
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    match (parse_version(candidate), parse_version(current)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

/// The release for one platform, if the manifest has a usable one.
pub fn release_for(manifest: &str, platform: &str) -> Option<Release> {
    let doc: Value = serde_json::from_str(manifest).ok()?;
    let entry = doc.get(platform)?;
    let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(str::to_string);
    let release = Release {
        version: text(&doc, "version")?,
        url: text(entry, "url")?,
        sha256: text(entry, "sha256")?.to_ascii_lowercase(),
        size: entry.get("size").and_then(Value::as_u64)?,
        sig: text(entry, "sig").unwrap_or_default(),
    };
    let sound = parse_version(&release.version).is_some()
        // Plain HTTP only from this machine, for tests. The signature is what
        // protects the download, not the address.
        && (release.url.starts_with("https://") || release.url.starts_with("http://127.0.0.1:"))
        && release.sha256.len() == 64
        && release.sha256.bytes().all(|b| b.is_ascii_hexdigit());
    sound.then_some(release)
}

/// What a release signature signs: the platform, the version and the hash of
/// the file, so none of the three can be changed without the others.
pub fn statement(platform: &str, version: &str, sha256: &str) -> String {
    format!("ima {platform} {version} {sha256}")
}

pub fn from_hex(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 {
        return None;
    }
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok()).collect()
}

pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn agent(total: Duration) -> ureq::Agent {
    let mut builder = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout(total)
        .user_agent(concat!("ima-tracker/", env!("CARGO_PKG_VERSION")));
    if let Ok(tls) = native_tls::TlsConnector::new() {
        builder = builder.tls_connector(Arc::new(tls));
    }
    builder.build()
}

/// GETs a small text document.
pub fn fetch_text(url: &str, max_bytes: u64) -> Result<String, String> {
    let res = agent(Duration::from_secs(20)).get(url).call().map_err(|e| e.to_string())?;
    let mut text = String::new();
    res.into_reader().take(max_bytes).read_to_string(&mut text).map_err(|e| e.to_string())?;
    Ok(text)
}

/// Downloads to `dest`, refusing anything that is not exactly `size` bytes.
pub fn fetch_file(url: &str, dest: &Path, size: u64) -> Result<(), String> {
    let res = agent(Duration::from_secs(600)).get(url).call().map_err(|e| e.to_string())?;
    let mut file = File::create(dest).map_err(|e| e.to_string())?;
    // One byte more than expected is read, so a longer file is noticed.
    let copied = io::copy(&mut res.into_reader().take(size + 1), &mut file).map_err(|e| e.to_string())?;
    file.flush().map_err(|e| e.to_string())?;
    if copied != size {
        return Err(format!("expected {size} bytes, got {copied}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = r#"{
        "version": "0.2.0",
        "windows": { "url": "https://example.com/ima.exe", "sha256": "AB12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12", "size": 700000, "sig": "00ff" },
        "android": { "url": "https://example.com/ima.apk", "sha256": "cd34cd34cd34cd34cd34cd34cd34cd34cd34cd34cd34cd34cd34cd34cd34cd34", "size": 20000000, "version_code": 200 }
    }"#;

    #[test]
    fn versions_compare_as_numbers() {
        assert!(is_newer("0.10.0", "0.9.9"));
        assert!(is_newer("v1.0.0", "0.99.99"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("0.1.0", "0.1.1"));
        assert!(!is_newer("nonsense", "0.1.0"));
        assert!(!is_newer("0.2", "0.1.0"));
    }

    #[test]
    fn the_manifest_gives_each_platform_its_release() {
        let win = release_for(MANIFEST, "windows").unwrap();
        assert_eq!(win.version, "0.2.0");
        assert_eq!(win.size, 700_000);
        assert_eq!(win.sig, "00ff");
        assert_eq!(win.sha256, "ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12");
        assert_eq!(release_for(MANIFEST, "android").unwrap().sig, "");
        assert!(release_for(MANIFEST, "macos").is_none());
    }

    #[test]
    fn a_manifest_that_is_not_sound_is_no_release() {
        assert!(release_for("not json", "windows").is_none());
        assert!(release_for(&MANIFEST.replace("https://example.com/ima.exe", "http://example.com/ima.exe"), "windows").is_none());
        assert!(release_for(&MANIFEST.replace("AB12ab12", "zz12ab12"), "windows").is_none());
        assert!(release_for(&MANIFEST.replace("0.2.0", "soon"), "windows").is_none());
    }

    #[test]
    fn the_statement_binds_platform_version_and_hash() {
        assert_eq!(statement("windows", "0.2.0", "abcd"), "ima windows 0.2.0 abcd");
    }

    #[test]
    fn hex_round_trips() {
        assert_eq!(from_hex("00ff10").unwrap(), vec![0, 255, 16]);
        assert_eq!(to_hex(&[0, 255, 16]), "00ff10");
        assert!(from_hex("0").is_none());
        assert!(from_hex("zz").is_none());
    }
}
