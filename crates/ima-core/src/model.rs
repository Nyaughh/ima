use serde::{Deserialize, Serialize};

use crate::Config;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Music,
    Game,
    App,
}

/// One stretch of doing one thing, as it is sent to the backend. `end` is
/// `None` while it is still going.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    pub category: Category,
    /// Stable id of the app: a lowercased exe name or a media source id.
    pub app: String,
    /// Name to show for the app.
    pub name: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub background: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    pub start: u64,
    #[serde(default)]
    pub end: Option<u64>,
    /// The name of its picture (an app icon or a track cover), see [`Art`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub art: Option<String>,
}

/// A small picture for sessions: an app's icon or a track's cover, a PNG or
/// JPEG of at most 16 kB. It is named by the first 32 hex digits of its
/// SHA-256, which the platform works out, and sent once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Art {
    pub id: String,
    /// `image/png` or `image/jpeg`.
    pub mime: &'static str,
    pub data: Vec<u8>,
}

impl Art {
    pub const MAX_BYTES: usize = 16 * 1024;

    /// From the picture and its SHA-256; None if it is too big to send.
    pub fn new(mime: &'static str, data: Vec<u8>, sha256: &[u8; 32]) -> Option<Self> {
        if data.is_empty() || data.len() > Self::MAX_BYTES {
            return None;
        }
        let id = sha256[..16].iter().map(|b| format!("{b:02x}")).collect();
        Some(Self { id, mime, data })
    }

    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({ "id": self.id, "type": self.mime, "data": base64(&self.data) })
    }
}

fn base64(data: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = (u32::from(chunk[0]) << 16) | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8) | u32::from(*chunk.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ABC[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The window the person is looking at, as the OS reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Foreground {
    /// Lowercased file name, e.g. `code.exe`.
    pub exe: String,
    /// Full path, used only on the device to recognise games.
    pub path: String,
    pub name: String,
    /// Used on the device to recognise games; uploaded only when the person
    /// turns on window titles.
    pub title: String,
}

/// What is playing, as the OS reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Media {
    /// Lowercased id of the app that is playing.
    pub source: String,
    pub source_name: String,
    pub title: String,
    pub artist: String,
}

/// Everything a platform tells the engine.
#[derive(Clone, Debug)]
pub enum Signal {
    Foreground(Option<Foreground>),
    /// Snapshot of open apps, including the one in front.
    Open(Vec<Foreground>),
    /// The foreground window's title changed.
    Title(String),
    Media(Option<Media>),
    /// No keyboard or mouse input since `since`.
    Idle { since: u64 },
    Active,
    Config(Config),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_named_by_its_hash_and_sent_as_base64() {
        let art = Art::new("image/png", b"Man".to_vec(), &[0xab; 32]).unwrap();
        assert_eq!(art.id, "ab".repeat(16));
        assert_eq!(art.json()["data"], "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
        assert!(Art::new("image/png", vec![0; Art::MAX_BYTES + 1], &[0; 32]).is_none());
    }
}