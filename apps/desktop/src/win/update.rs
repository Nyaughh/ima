//! Installs new releases by itself.
//!
//! One thread that sleeps for a day at a time. When a newer release is
//! published it downloads the program next to this one, checks it against
//! the release signature, swaps the two files and asks the tracker to
//! restart. A running program cannot be overwritten on Windows but it can be
//! renamed, so the old one is moved aside and removed on the next start.
//!
//! The check uses Windows' own crypto (CNG), like the rest of the tracker
//! uses Windows' own TLS.

use std::{
    env,
    ffi::c_void,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::Duration,
};

use ima_core::update::{fetch_file, fetch_text, from_hex, is_newer, release_for, statement, to_hex, Release, MANIFEST_URL};
use windows_sys::Win32::{
    Foundation::HWND,
    Security::Cryptography::{
        BCryptCloseAlgorithmProvider, BCryptCreateHash, BCryptDestroyHash, BCryptDestroyKey, BCryptFinishHash, BCryptHashData, BCryptImportKeyPair, BCryptOpenAlgorithmProvider, BCryptVerifySignature,
    },
    UI::WindowsAndMessaging::{MessageBoxW, PostMessageW, IDYES, MB_ICONINFORMATION, MB_ICONWARNING, MB_SETFOREGROUND, MB_YESNO},
};

use super::{
    update_key::PUBLIC_KEY,
    util::{log, wide},
};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// Nothing this program downloads to replace itself is anywhere near this.
const MAX_SIZE: u64 = 64 * 1024 * 1024;
/// "ECS1": an ECDSA P-256 public key, in the layout CNG imports.
const ECDSA_P256_PUBLIC: u32 = 0x3153_4345;

fn beside(exe: &Path, suffix: &str) -> PathBuf {
    let mut name = exe.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    exe.with_file_name(name)
}

/// Removes what the last update left behind.
pub fn clean_up() {
    if let Ok(exe) = env::current_exe() {
        let _ = fs::remove_file(beside(&exe, ".old"));
        let _ = fs::remove_file(beside(&exe, ".new"));
    }
}

/// Manual checks share the automatic worker so two installs can never race.
pub struct Checks {
    request: mpsc::Sender<()>,
    busy: Arc<AtomicBool>,
}

impl Checks {
    pub fn busy(&self) -> bool {
        self.busy.load(Ordering::Acquire)
    }

    pub fn check(&self) {
        if self.busy.swap(true, Ordering::AcqRel) {
            return;
        }
        if self.request.send(()).is_err() {
            self.busy.store(false, Ordering::Release);
            notice("The updater could not start. Restart ima and try again.", MB_ICONWARNING);
        }
    }
}

fn notice(text: &str, flags: u32) -> i32 {
    unsafe { MessageBoxW(null_mut(), wide(text).as_ptr(), wide("ima · Updates").as_ptr(), flags | MB_SETFOREGROUND) }
}

pub fn spawn(hwnd: HWND, message: u32, state: PathBuf, enabled: Arc<AtomicBool>) -> Checks {
    let target = hwnd as isize;
    let (request, rx) = mpsc::channel();
    let busy = Arc::new(AtomicBool::new(false));
    let checks = Checks { request, busy: busy.clone() };
    let _ = std::thread::Builder::new().name("ima-update".into()).stack_size(256 * 1024).spawn(move || {
        let mut delay = Duration::from_secs(if env::var_os("IMA_UPDATE_URL").is_some() { 2 } else { 90 });
        loop {
            let manual = match rx.recv_timeout(delay) {
                Ok(()) => true,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Err(mpsc::RecvTimeoutError::Timeout) => false,
            };
            delay = DAY;
            if !manual && (!enabled.load(Ordering::Relaxed) || busy.swap(true, Ordering::AcqRel)) {
                continue;
            }
            clean_up();
            let result = check_and_install(&state, manual, &enabled);
            busy.store(false, Ordering::Release);
            match result {
                Ok(Some(version)) => {
                    log(|| format!("updated to {version}; restarting"));
                    unsafe { PostMessageW(target as HWND, message, 0, 0) };
                    return;
                }
                Ok(None) => {}
                Err(why) if manual => {
                    notice(&format!("Could not update ima.\n\n{why}\n\nChoose Check for updates to try again."), MB_ICONWARNING);
                }
                Err(why) => log(|| format!("update check failed: {why}")),
            }
        }
    });
    checks
}

fn available(manifest: &str) -> Result<Option<Release>, String> {
    let release = release_for(manifest, "windows").ok_or("No valid Windows release was found.")?;
    if !is_newer(&release.version, VERSION) {
        return Ok(None);
    }
    if release.size == 0 || release.size > MAX_SIZE || from_hex(&release.sig).is_none_or(|s| s.len() != 64) {
        return Err("The Windows release has an invalid size or signature.".into());
    }
    Ok(Some(release))
}

fn check_and_install(state: &Path, manual: bool, enabled: &AtomicBool) -> Result<Option<String>, String> {
    let url = env::var("IMA_UPDATE_URL").unwrap_or_else(|_| MANIFEST_URL.to_string());
    let manifest = fetch_text(&url, 64 * 1024)?;
    let Some(release) = available(&manifest)? else {
        if manual {
            notice(&format!("ima {VERSION} is up to date."), MB_ICONINFORMATION);
        }
        return Ok(None);
    };
    let marker = state.join("updated-to");
    if manual {
        let prompt = format!("ima {} is available. You have {VERSION}.\n\nDownload the update and restart ima now?", release.version);
        if notice(&prompt, MB_YESNO | MB_ICONINFORMATION) != IDYES {
            return Ok(None);
        }
    } else if !enabled.load(Ordering::Relaxed) || fs::read_to_string(&marker).is_ok_and(|done| done.trim() == release.version) {
        return Ok(None);
    }

    let exe = env::current_exe().map_err(|e| e.to_string())?;
    let (new, old) = (beside(&exe, ".new"), beside(&exe, ".old"));
    fetch_file(&release.url, &new, release.size)?;
    if !verify(&new, &release, &PUBLIC_KEY) {
        let _ = fs::remove_file(&new);
        return Err("the download does not match the release signature".into());
    }

    let _ = fs::remove_file(&old);
    fs::rename(&exe, &old).map_err(|e| format!("could not move the running program aside: {e}"))?;
    if let Err(e) = fs::rename(&new, &exe) {
        let _ = fs::rename(&old, &exe);
        return Err(format!("could not put the new program in place: {e}"));
    }
    let _ = fs::create_dir_all(state);
    let _ = fs::write(&marker, &release.version);
    Ok(Some(release.version))
}

/// True when the file is the one the release names, and the release was
/// signed by the holder of the key this program was built with.
fn verify(file: &Path, release: &Release, public_key: &[u8; 64]) -> bool {
    let Some(hash) = sha256_file(file) else { return false };
    if to_hex(&hash) != release.sha256 {
        return false;
    }
    let (Some(signature), Some(digest)) = (from_hex(&release.sig), sha256(statement("windows", &release.version, &release.sha256).as_bytes())) else { return false };
    signature.len() == 64 && ecdsa_verifies(public_key, &digest, &signature)
}

struct Hasher {
    algorithm: *mut c_void,
    hash: *mut c_void,
}

impl Hasher {
    fn new() -> Option<Self> {
        let mut h = Self { algorithm: null_mut(), hash: null_mut() };
        unsafe {
            if BCryptOpenAlgorithmProvider(&mut h.algorithm, wide("SHA256").as_ptr(), null(), 0) != 0 {
                return None;
            }
            if BCryptCreateHash(h.algorithm, &mut h.hash, null_mut(), 0, null(), 0, 0) != 0 {
                return None;
            }
        }
        Some(h)
    }

    fn update(&mut self, data: &[u8]) -> bool {
        unsafe { BCryptHashData(self.hash, data.as_ptr(), data.len() as u32, 0) == 0 }
    }

    fn finish(self) -> Option<[u8; 32]> {
        let mut out = [0u8; 32];
        (unsafe { BCryptFinishHash(self.hash, out.as_mut_ptr(), 32, 0) } == 0).then_some(out)
    }
}

impl Drop for Hasher {
    fn drop(&mut self) {
        unsafe {
            if !self.hash.is_null() {
                BCryptDestroyHash(self.hash);
            }
            if !self.algorithm.is_null() {
                BCryptCloseAlgorithmProvider(self.algorithm, 0);
            }
        }
    }
}

pub fn sha256(data: &[u8]) -> Option<[u8; 32]> {
    let mut hasher = Hasher::new()?;
    hasher.update(data).then_some(())?;
    hasher.finish()
}

fn sha256_file(path: &Path) -> Option<[u8; 32]> {
    let mut file = File::open(path).ok()?;
    let mut hasher = Hasher::new()?;
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        match file.read(&mut buf).ok()? {
            0 => return hasher.finish(),
            n => hasher.update(&buf[..n]).then_some(())?,
        }
    }
}

/// `public_key` is the point's X then Y; `signature` is r then s.
fn ecdsa_verifies(public_key: &[u8; 64], digest: &[u8; 32], signature: &[u8]) -> bool {
    let mut blob = Vec::with_capacity(72);
    blob.extend_from_slice(&ECDSA_P256_PUBLIC.to_le_bytes());
    blob.extend_from_slice(&32u32.to_le_bytes());
    blob.extend_from_slice(public_key);
    unsafe {
        let mut algorithm = null_mut();
        if BCryptOpenAlgorithmProvider(&mut algorithm, wide("ECDSA_P256").as_ptr(), null(), 0) != 0 {
            return false;
        }
        let mut key = null_mut();
        let imported = BCryptImportKeyPair(algorithm, null_mut(), wide("ECCPUBLICBLOB").as_ptr(), &mut key, blob.as_ptr(), blob.len() as u32, 0) == 0;
        let ok = imported && BCryptVerifySignature(key, null(), digest.as_ptr(), 32, signature.as_ptr(), signature.len() as u32, 0) == 0;
        if imported {
            BCryptDestroyKey(key);
        }
        BCryptCloseAlgorithmProvider(algorithm, 0);
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // A key pair made only for this test, and a signature made with it by
    // `crypto.sign("sha256", statement, { key, dsaEncoding: "ieee-p1363" })`
    // in Node, which is how the release script signs.
    const TEST_KEY: &str = include_str!("update_test_key.txt");

    fn fixture() -> ([u8; 64], Release, PathBuf) {
        let mut lines = TEST_KEY.lines();
        let key: [u8; 64] = from_hex(lines.next().unwrap()).unwrap().try_into().unwrap();
        let sig = lines.next().unwrap().to_string();
        let file = env::temp_dir().join(format!("ima-update-test-{}.bin", std::process::id()));
        fs::write(&file, b"this stands in for a program").unwrap();
        let sha256 = to_hex(&sha256_file(&file).unwrap());
        (key, Release { version: "9.9.9".into(), url: String::new(), sha256, size: 28, sig }, file)
    }

    #[test]
    fn checks_distinguish_current_newer_and_broken_releases() {
        let manifest = |version: &str| serde_json::json!({
            "version": version,
            "windows": {"url": "https://example.org/ima.exe", "size": 100, "sha256": "ab".repeat(32), "sig": "cd".repeat(64)}
        }).to_string();
        assert_eq!(available(&manifest(VERSION)).unwrap(), None);
        assert_eq!(available(&manifest("99.0.0")).unwrap().unwrap().version, "99.0.0");
        assert!(available("{}").is_err());
        assert!(available(&manifest("99.0.0").replace(&"cd".repeat(64), "")).is_err());
    }

    #[test]
    fn sha256_matches_the_known_answer() {
        assert_eq!(to_hex(&sha256(b"abc").unwrap()), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }

    #[test]
    fn a_signed_release_verifies() {
        let (key, release, file) = fixture();
        assert!(verify(&file, &release, &key));
        let _ = fs::remove_file(file);
    }

    #[test]
    fn a_changed_file_version_or_key_does_not() {
        let (key, release, file) = fixture();
        assert!(!verify(&file, &Release { version: "9.9.10".into(), ..release.clone() }, &key));
        let mut other = key;
        other[0] ^= 1;
        assert!(!verify(&file, &release, &other));
        assert!(!verify(&file, &Release { sig: String::new(), ..release.clone() }, &key));
        fs::write(&file, b"this stands in for another program").unwrap();
        assert!(!verify(&file, &release, &key));
        let _ = fs::remove_file(file);
    }
}
