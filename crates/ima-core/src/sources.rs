//! Names for the apps that play media. The OS gives an app id, which is an
//! exe name for classic apps and an opaque package id for store apps.

const KNOWN: &[(&str, &str)] = &[
    ("spotify.exe", "Spotify"),
    ("spotifyab.spotifymusic_zpdnekdrzrea0!spotify", "Spotify"),
    ("chrome.exe", "Chrome"),
    ("chrome", "Chrome"),
    ("msedge.exe", "Edge"),
    ("msedge", "Edge"),
    ("firefox.exe", "Firefox"),
    ("308046b0af4a39cb", "Firefox"),
    ("brave.exe", "Brave"),
    ("brave", "Brave"),
    ("opera.exe", "Opera"),
    ("vivaldi.exe", "Vivaldi"),
    ("zen.exe", "Zen"),
    ("arc.exe", "Arc"),
    ("vlc.exe", "VLC"),
    ("foobar2000.exe", "foobar2000"),
    ("musicbee.exe", "MusicBee"),
    ("aimp.exe", "AIMP"),
    ("itunes.exe", "iTunes"),
    ("tidal.exe", "TIDAL"),
    ("mpv.exe", "mpv"),
    ("mpc-hc64.exe", "MPC-HC"),
    ("appleinc.applemusicwin_nzyj5cx40ttqa!app", "Apple Music"),
    ("microsoft.zunemusic_8wekyb3d8bbwe!microsoft.zunemusic", "Media Player"),
    ("com.squirrel.tidal.tidal", "TIDAL"),
    ("ytmdesktop.exe", "YouTube Music"),
    ("youtube music.exe", "YouTube Music"),
    ("com.github.th-ch.youtube-music", "YouTube Music"),
    ("cider.exe", "Cider"),
];

/// A stable id and a display name for a media source's app id.
pub fn describe(app_id: &str) -> (String, String) {
    let id = app_id.trim().to_lowercase();
    if let Some((_, name)) = KNOWN.iter().find(|(known, _)| *known == id) {
        return (id, (*name).to_string());
    }
    // "Vendor.App_hash!Entry" becomes "App"; "player.exe" becomes "Player".
    let base = match id.split_once('!') {
        Some((package, _)) => package.split('_').next().unwrap_or(package),
        None => id.as_str(),
    };
    let base = base.rsplit('.').find(|part| *part != "exe" && !part.is_empty()).unwrap_or(base);
    let mut name = String::with_capacity(base.len());
    let mut chars = base.chars();
    if let Some(first) = chars.next() {
        name.extend(first.to_uppercase());
        name.push_str(chars.as_str());
    }
    (id.clone(), if name.is_empty() { "Media".to_string() } else { name })
}

#[cfg(test)]
mod tests {
    use super::describe;

    #[test]
    fn known_and_unknown_sources_get_a_name() {
        assert_eq!(describe("Spotify.exe"), ("spotify.exe".into(), "Spotify".into()));
        assert_eq!(describe("308046B0AF4A39CB").1, "Firefox");
        assert_eq!(describe("winamp.exe").1, "Winamp");
        assert_eq!(describe("Vendor.CoolPlayer_abc123!App").1, "Coolplayer");
    }
}
