use std::{env, path::PathBuf};

use super::keys::KeyStore;

/// Where the tracker keeps things. Setting IMA_HOME puts everything in one
/// folder instead (a portable install, or a test run that must not touch the
/// real one).
pub struct Paths {
    /// The settings file the person can edit.
    pub config: PathBuf,
    /// Unsent sessions and the debug log.
    pub state: PathBuf,
    portable: bool,
}

impl Paths {
    pub fn resolve() -> Self {
        if let Some(home) = env::var_os("IMA_HOME").map(PathBuf::from) {
            return Self { config: home.join("config.json"), state: home.join("state"), portable: true };
        }
        let dir = |var: &str| env::var_os(var).map(PathBuf::from).unwrap_or_else(env::temp_dir).join("ima");
        Self { config: dir("APPDATA").join("config.json"), state: dir("LOCALAPPDATA"), portable: false }
    }

    /// Everything in one folder, chosen with IMA_HOME.
    pub fn is_portable(&self) -> bool {
        self.portable
    }

    /// What this copy is called among running copies: one per folder of
    /// settings, so a copy with IMA_HOME runs beside the installed one.
    pub fn instance(&self) -> String {
        if !self.portable {
            return "ima".into();
        }
        // FNV-1a: stable across runs, unlike the standard library's hasher.
        let folder = self.config.to_string_lossy().to_lowercase();
        let hash = folder.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
        format!("ima {hash:016x}")
    }

    pub fn keys(&self) -> KeyStore {
        if self.portable {
            KeyStore::File(self.state.join("device-keys.json"))
        } else {
            KeyStore::Vault
        }
    }

    pub fn queue(&self) -> PathBuf {
        self.state.join("queue.json")
    }
}
