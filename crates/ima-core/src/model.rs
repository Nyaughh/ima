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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    pub start: u64,
    #[serde(default)]
    pub end: Option<u64>,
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
    /// The foreground window's title changed.
    Title(String),
    Media(Option<Media>),
    /// No keyboard or mouse input since `since`.
    Idle { since: u64 },
    Active,
    Config(Config),
}
