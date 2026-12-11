//! Where the device key lives: Windows Credential Manager, the same place
//! browsers and git keep theirs. It never goes in the settings file.

use std::{collections::BTreeMap, fs, path::PathBuf, ptr::null_mut};

use windows_sys::Win32::Security::Credentials::{CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC};

use super::util::wide;

pub enum KeyStore {
    Vault,
    /// A file next to a portable install's settings.
    File(PathBuf),
}

fn target(server: &str, handle: &str) -> String {
    format!("ima:{}|{}", server.trim_end_matches('/').to_lowercase(), handle.to_lowercase())
}

impl KeyStore {
    pub fn load(&self, server: &str, handle: &str) -> Option<String> {
        if server.is_empty() || handle.is_empty() {
            return None;
        }
        let name = target(server, handle);
        match self {
            Self::File(path) => read_file(path).remove(&name),
            Self::Vault => unsafe {
                let mut cred: *mut CREDENTIALW = null_mut();
                if CredReadW(wide(&name).as_ptr(), CRED_TYPE_GENERIC, 0, &mut cred) == 0 || cred.is_null() {
                    return None;
                }
                let blob = std::slice::from_raw_parts((*cred).CredentialBlob, (*cred).CredentialBlobSize as usize);
                let key = String::from_utf8(blob.to_vec()).ok();
                CredFree(cred.cast());
                key
            },
        }
    }

    pub fn save(&self, server: &str, handle: &str, key: &str) -> bool {
        let name = target(server, handle);
        match self {
            Self::File(path) => {
                let mut all = read_file(path);
                all.insert(name, key.to_string());
                if let Some(dir) = path.parent() {
                    let _ = fs::create_dir_all(dir);
                }
                serde_json::to_string(&all).is_ok_and(|text| fs::write(path, text).is_ok())
            }
            Self::Vault => unsafe {
                let mut name = wide(&name);
                let mut user = wide(handle);
                let mut blob = key.as_bytes().to_vec();
                let mut cred: CREDENTIALW = std::mem::zeroed();
                cred.Type = CRED_TYPE_GENERIC;
                cred.TargetName = name.as_mut_ptr();
                cred.UserName = user.as_mut_ptr();
                cred.CredentialBlob = blob.as_mut_ptr();
                cred.CredentialBlobSize = blob.len() as u32;
                cred.Persist = CRED_PERSIST_LOCAL_MACHINE;
                CredWriteW(&cred, 0) != 0
            },
        }
    }

    /// Forgets the key for a name, after the name is deleted.
    pub fn remove(&self, server: &str, handle: &str) {
        let name = target(server, handle);
        match self {
            Self::File(path) => {
                let mut all = read_file(path);
                if all.remove(&name).is_some() {
                    let _ = serde_json::to_string(&all).map(|text| fs::write(path, text));
                }
            }
            Self::Vault => unsafe {
                CredDeleteW(wide(&name).as_ptr(), CRED_TYPE_GENERIC, 0);
            },
        }
    }
}

fn read_file(path: &PathBuf) -> BTreeMap<String, String> {
    fs::read_to_string(path).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}
