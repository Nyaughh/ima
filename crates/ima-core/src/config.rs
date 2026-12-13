use std::{fs, io, path::Path};

use serde::{Deserialize, Serialize};

use crate::Category;

/// The person's settings, kept as a JSON file they can read and edit. The
/// device key is not in here; it lives in the OS credential store.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub server: String,
    pub handle: String,
    /// Stops everything, whatever the switches below say.
    pub paused: bool,
    pub categories: Categories,
    /// Share the titles of app windows. Off by default: titles carry file
    /// names, page titles and the like.
    pub window_titles: bool,
    /// Share open windows outside focus. Requires separate consent.
    pub background: bool,
    /// Apps that are never tracked in any category, by exe name or media
    /// source id.
    pub exclude: Vec<String>,
    /// Apps to treat as games, and apps wrongly detected as games.
    pub games: Vec<String>,
    pub not_games: Vec<String>,
    /// Minutes without input before app use stops counting. 0 turns it off.
    pub idle_minutes: u32,
    /// Let anyone see history totals, not only what is live.
    pub public_history: bool,
    /// Install new releases as they are published.
    pub auto_update: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Categories {
    pub music: bool,
    pub apps: bool,
    pub games: bool,
}

impl Default for Categories {
    fn default() -> Self {
        Self { music: true, apps: true, games: true }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            server: String::new(),
            handle: String::new(),
            paused: false,
            categories: Categories::default(),
            window_titles: false,
            background: false,
            exclude: Vec::new(),
            games: Vec::new(),
            not_games: Vec::new(),
            idle_minutes: 5,
            public_history: false,
            auto_update: true,
        }
    }
}

fn listed(list: &[String], id: &str) -> bool {
    list.iter().any(|x| x.eq_ignore_ascii_case(id))
}

impl Config {
    pub fn category_on(&self, category: Category) -> bool {
        !self.paused
            && match category {
                Category::Music => self.categories.music,
                Category::App => self.categories.apps,
                Category::Game => self.categories.games,
            }
    }

    pub fn is_excluded(&self, app: &str) -> bool {
        listed(&self.exclude, app)
    }

    pub fn is_marked_game(&self, exe: &str) -> bool {
        listed(&self.games, exe)
    }

    pub fn is_marked_not_game(&self, exe: &str) -> bool {
        listed(&self.not_games, exe)
    }

    /// Whether anything needs the foreground window. When this is false the
    /// platform does not listen for it at all.
    pub fn wants_foreground(&self) -> bool {
        !self.paused && (self.categories.apps || self.categories.games)
    }

    /// Whether anything needs the media session. Same rule.
    pub fn wants_media(&self) -> bool {
        !self.paused && self.categories.music
    }

    pub fn is_set_up(&self) -> bool {
        !self.server.is_empty() && !self.handle.is_empty()
    }

    /// A missing file is the defaults; a file that does not parse is an error,
    /// so a typo never silently resets someone's switches.
    pub fn load(path: &Path) -> io::Result<Self> {
        match fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, serde_json::to_string_pretty(self).map_err(io::Error::other)?)?;
        fs::rename(tmp, path)
    }
}

pub fn toggle(list: &mut Vec<String>, id: &str) {
    if listed(list, id) {
        list.retain(|x| !x.eq_ignore_ascii_case(id));
    } else {
        list.push(id.to_string());
    }
}
