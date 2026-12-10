//! Telling a game from any other app. There is no OS flag for this, so it is
//! a set of honest heuristics, and the person can correct them either way.

use crate::{Config, Foreground};

/// Folders that game launchers install into. The folder under one of these is
/// the game, which also gives a better name than most games' file metadata.
const LIBRARIES: &[&str] = &[
    "\\steamapps\\common\\",
    "\\epic games\\",
    "\\riot games\\",
    "\\gog galaxy\\games\\",
    "\\gog games\\",
    "\\ubisoft game launchers\\games\\",
    "\\ea games\\",
    "\\origin games\\",
    "\\xboxgames\\",
    "\\rockstar games\\",
    "\\hoyoplay\\games\\",
    "\\itch\\apps\\",
];

/// Things that live in those folders and are not games.
const NOT_GAMES: &[&str] = &[
    "steam.exe",
    "steamwebhelper.exe",
    "epicgameslauncher.exe",
    "epicwebhelper.exe",
    "riotclientservices.exe",
    "riotclientux.exe",
    "riot client.exe",
    "launcher.exe",
    "launcherpatcher.exe",
    "unitycrashhandler64.exe",
    "crashreportclient.exe",
    "wallpaper32.exe",
    "wallpaper64.exe",
];
const NOT_GAME_FOLDERS: &[&str] = &["\\epic games\\launcher\\", "\\riot games\\riot client\\", "\\steamapps\\common\\steamvr\\", "\\steamapps\\common\\wallpaper_engine\\"];

/// Games installed elsewhere, by exe name.
const KNOWN: &[(&str, &str)] = &[
    ("robloxplayerbeta.exe", "Roblox"),
    ("minecraft.windows.exe", "Minecraft"),
    ("minecraftlauncher.exe", "Minecraft Launcher"),
    ("osu!.exe", "osu!"),
    ("valorant-win64-shipping.exe", "VALORANT"),
    ("league of legends.exe", "League of Legends"),
    ("genshinimpact.exe", "Genshin Impact"),
    ("starrail.exe", "Honkai: Star Rail"),
    ("zenlesszonezero.exe", "Zenless Zone Zero"),
    ("fortniteclient-win64-shipping.exe", "Fortnite"),
    ("overwatch.exe", "Overwatch"),
    ("wow.exe", "World of Warcraft"),
    ("hearthstone.exe", "Hearthstone"),
    ("gta5.exe", "Grand Theft Auto V"),
    ("rdr2.exe", "Red Dead Redemption 2"),
    ("ffxiv_dx11.exe", "Final Fantasy XIV"),
    ("lunarclient.exe", "Minecraft"),
];

/// The game's display name if the foreground window is a game.
pub fn classify(fg: &Foreground, cfg: &Config) -> Option<String> {
    if cfg.is_marked_not_game(&fg.exe) {
        return None;
    }
    if cfg.is_marked_game(&fg.exe) {
        return Some(fg.name.clone());
    }
    if NOT_GAMES.contains(&fg.exe.as_str()) {
        return None;
    }
    if let Some((_, name)) = KNOWN.iter().find(|(exe, _)| *exe == fg.exe) {
        return Some((*name).to_string());
    }

    let lower = fg.path.to_lowercase();
    if !NOT_GAME_FOLDERS.iter().any(|f| lower.contains(f)) {
        for library in LIBRARIES {
            if let Some(at) = lower.find(library) {
                // Lowercasing can change byte lengths outside ASCII, so only
                // slice the original when the two still line up.
                let rest = fg.path.get(at + library.len()..).filter(|_| lower.len() == fg.path.len());
                let folder = rest.and_then(|r| r.split('\\').next()).filter(|f| !f.is_empty() && !f.to_lowercase().ends_with(".exe"));
                return Some(folder.map_or_else(|| fg.name.clone(), str::to_string));
            }
        }
    }

    // Minecraft's Java edition is a generic Java process; only its title says so.
    if (fg.exe == "javaw.exe" || fg.exe == "java.exe") && fg.title.starts_with("Minecraft") {
        return Some("Minecraft".to_string());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fg(path: &str, title: &str) -> Foreground {
        let exe = path.rsplit('\\').next().unwrap().to_lowercase();
        Foreground { name: exe.trim_end_matches(".exe").to_string(), exe, path: path.to_string(), title: title.to_string() }
    }

    #[test]
    fn a_game_in_a_launcher_library_is_named_after_its_folder() {
        let cfg = Config::default();
        assert_eq!(classify(&fg("D:\\SteamLibrary\\steamapps\\common\\Hades II\\Ship\\Hades2.exe", ""), &cfg), Some("Hades II".into()));
        assert_eq!(classify(&fg("C:\\Program Files\\Epic Games\\Celeste\\Celeste.exe", ""), &cfg), Some("Celeste".into()));
    }

    #[test]
    fn launchers_and_ordinary_apps_are_not_games() {
        let cfg = Config::default();
        assert_eq!(classify(&fg("C:\\Program Files (x86)\\Steam\\steam.exe", ""), &cfg), None);
        assert_eq!(classify(&fg("C:\\Program Files (x86)\\Epic Games\\Launcher\\Portal\\Binaries\\Win64\\EpicGamesLauncher.exe", ""), &cfg), None);
        assert_eq!(classify(&fg("C:\\Program Files\\Microsoft VS Code\\Code.exe", ""), &cfg), None);
        assert_eq!(classify(&fg("C:\\Program Files\\Java\\bin\\javaw.exe", "Some IDE"), &cfg), None);
    }

    #[test]
    fn known_games_and_minecraft_are_recognised() {
        let cfg = Config::default();
        assert_eq!(classify(&fg("C:\\Riot\\VALORANT-Win64-Shipping.exe", ""), &cfg), Some("VALORANT".into()));
        assert_eq!(classify(&fg("C:\\Program Files\\Java\\bin\\javaw.exe", "Minecraft 1.21"), &cfg), Some("Minecraft".into()));
    }

    #[test]
    fn the_person_has_the_last_word() {
        let mut cfg = Config::default();
        cfg.games.push("mygame.exe".into());
        cfg.not_games.push("hades2.exe".into());
        assert_eq!(classify(&fg("C:\\dev\\MyGame.exe", ""), &cfg), Some("mygame".into()));
        assert_eq!(classify(&fg("D:\\SteamLibrary\\steamapps\\common\\Hades II\\Ship\\Hades2.exe", ""), &cfg), None);
    }
}
