//! Turns raw signals into sessions, and is the one place the privacy rule is
//! enforced: a category that is off, an excluded app or a paused tracker
//! produces nothing here, so nothing about it can be queued or uploaded.
//!
//! The engine is pure. It is given the time, never reads a clock, and never
//! does I/O, which is what lets the rule be tested exhaustively.

use std::collections::BTreeMap;
use crate::{games, id, Category, Config, Foreground, Media, Session, Signal};

/// While focus flickers between windows without settling, the last settled
/// session is kept alive at most this long.
const LINGER_MS: u64 = 30_000;
/// A window title that keeps changing (a terminal, a video player) is sent at
/// most this often.
const TITLE_EVERY_MS: u64 = 15_000;

/// What a slot should be showing right now, before it has an id or a start.
struct Want {
    category: Category,
    app: String,
    name: String,
    title: Option<String>,
    detail: Option<String>,
}

impl Want {
    /// Whether a session is this same activity continuing. A track change is a
    /// new session; a title change within an app is not.
    fn continues(&self, s: &Session) -> bool {
        s.category == self.category && s.app == self.app && (s.category != Category::Music || (s.title == self.title && s.detail == self.detail))
    }

    fn start(self, now: u64) -> Session {
        Session { id: id::session_id(now), category: self.category, app: self.app, name: self.name, title: self.title, detail: self.detail, start: now, end: None, art: None, background: false }
    }
}

/// A single activity, pending or live.
#[derive(Default)]
struct Slot {
    live: Option<Session>,
    /// When the live session stopped being what is wanted, if it has.
    left_at: Option<u64>,
    /// What is wanted instead, waiting to last long enough to count.
    next: Option<Session>,
}

impl Slot {
    fn set(&mut self, want: Option<Want>, now: u64) {
        if let (Some(w), Some(live)) = (&want, &self.live) {
            if w.continues(live) {
                // Back before anything else settled: the session never ended.
                self.left_at = None;
                self.next = None;
                return;
            }
        }
        if self.live.is_some() && self.left_at.is_none() {
            self.left_at = Some(now);
        }
        match want {
            Some(w) if self.next.as_ref().is_some_and(|n| w.continues(n)) => {}
            Some(w) => self.next = Some(w.start(now)),
            None => self.next = None,
        }
    }

    fn end(&mut self, at: u64, out: &mut Vec<Session>) {
        if let Some(mut s) = self.live.take() {
            s.end = Some(self.left_at.unwrap_or(at).max(s.start));
            out.push(s);
        }
        self.left_at = None;
    }

    /// Ends the live session at once and forgets what was waiting.
    fn stop(&mut self, at: u64, out: &mut Vec<Session>) {
        self.end(at, out);
        self.next = None;
    }

    fn tick(&mut self, now: u64, min_ms: u64, out: &mut Vec<Session>) {
        if self.next.as_ref().is_some_and(|n| now >= n.start + min_ms) {
            let next = self.next.take().expect("checked above");
            self.end(next.start, out);
            out.push(next.clone());
            self.live = Some(next);
        } else if self.left_at.is_some_and(|left| now >= left + self.patience(min_ms)) {
            self.end(now, out);
        }
    }

    fn patience(&self, min_ms: u64) -> u64 {
        if self.next.is_some() {
            LINGER_MS
        } else {
            min_ms
        }
    }

    fn deadline(&self, min_ms: u64) -> Option<u64> {
        let settles = self.next.as_ref().map(|n| n.start + min_ms);
        let gives_up = self.live.as_ref().and(self.left_at).map(|left| left + self.patience(min_ms));
        [settles, gives_up].into_iter().flatten().min()
    }
}

pub struct Engine {
    cfg: Config,
    /// How long something must last before it counts. Shorter stretches
    /// (alt-tabbing past a window, skipping a track) are never recorded.
    min_ms: u64,
    foreground: Option<Foreground>,
    media: Option<Media>,
    idle: bool,
    focus: Slot,
    music: Slot,
    background: BTreeMap<String, Slot>,
    title_changed: bool,
    title_sent_at: u64,
}

impl Engine {
    pub fn new(cfg: Config, min_ms: u64) -> Self {
        Self { cfg, min_ms, foreground: None, media: None, idle: false, focus: Slot::default(), music: Slot::default(), background: BTreeMap::new(), title_changed: false, title_sent_at: 0 }
    }

    pub fn config(&self) -> &Config {
        &self.cfg
    }

    pub fn is_idle(&self) -> bool {
        self.idle
    }

    /// Sessions that are live right now.
    pub fn live(&self) -> impl Iterator<Item = &Session> {
        self.focus.live.iter().chain(self.music.live.iter()).chain(self.background.values().filter_map(|s| s.live.as_ref()))
    }

    /// When [`Engine::tick`] next has something to do, if ever. The platform
    /// sleeps until then; there is no polling.
    pub fn deadline(&self) -> Option<u64> {
        let title = self.title_changed.then_some(self.title_sent_at + TITLE_EVERY_MS);
        [self.focus.deadline(self.min_ms), self.music.deadline(self.min_ms), title].into_iter().flatten()
            .chain(self.background.values().filter_map(|s| s.deadline(self.min_ms))).min()
    }

    /// Feeds one signal in. Returns the sessions that started, changed or
    /// ended as a result, ready to queue for upload.
    pub fn handle(&mut self, signal: Signal, now: u64) -> Vec<Session> {
        let mut out = Vec::new();
        match signal {
            Signal::Foreground(fg) => self.foreground = fg,
            Signal::Open(apps) => self.open(apps, now, &mut out),
            Signal::Title(title) => {
                if let Some(fg) = &mut self.foreground {
                    fg.title = title;
                }
            }
            Signal::Media(media) => self.media = media,
            Signal::Idle { since } => {
                self.idle = true;
                self.open(Vec::new(), since, &mut out);
                // A game keeps going: controllers do not count as input.
                if self.focus.live.as_ref().is_some_and(|s| s.category == Category::App) {
                    self.focus.stop(since, &mut out);
                }
            }
            Signal::Active => self.idle = false,
            Signal::Config(cfg) => {
                self.cfg = cfg;
                self.background.retain(|_, slot| {
                    if self.cfg.background && slot.live.iter().chain(&slot.next).all(|s| allowed(&self.cfg, s)) {
                        return true;
                    }
                    slot.stop(now, &mut out);
                    false
                });
                // Whatever the new settings no longer allow ends now, not
                // after a grace period, and what the platform had reported for
                // a source that is now off is forgotten.
                if !self.cfg.wants_foreground() {
                    self.foreground = None;
                    self.idle = false;
                }
                if !self.cfg.wants_media() {
                    self.media = None;
                }
                for slot in [&mut self.focus, &mut self.music] {
                    if slot.live.as_ref().is_some_and(|s| !allowed(&self.cfg, s)) {
                        slot.stop(now, &mut out);
                    }
                    if slot.next.as_ref().is_some_and(|s| !allowed(&self.cfg, s)) {
                        slot.next = None;
                    }
                }
            }
        }
        self.focus.set(self.want_focus(), now);
        self.music.set(self.want_music(), now);
        self.follow_title();
        self.run(now, &mut out);
        out
    }

    /// Call when [`Engine::deadline`] is reached.
    pub fn tick(&mut self, now: u64) -> Vec<Session> {
        let mut out = Vec::new();
        self.run(now, &mut out);
        out
    }

    /// Ends everything, for sleep and for quitting.
    pub fn stop(&mut self, now: u64) -> Vec<Session> {
        let mut out = Vec::new();
        self.focus.stop(now, &mut out);
        self.music.stop(now, &mut out);
        self.open(Vec::new(), now, &mut out);
        self.foreground = None;
        self.media = None;
        self.idle = false;
        self.title_changed = false;
        out
    }

    fn run(&mut self, now: u64, out: &mut Vec<Session>) {
        let before = self.focus.live.as_ref().map(|s| s.id.clone());
        self.focus.tick(now, self.min_ms, out);
        self.music.tick(now, self.min_ms, out);
        // When focus flickers for longer than the minimum, a background
        // session may settle before the next focused window does.
        self.background.retain(|app, slot| {
            if self.foreground.as_ref().is_some_and(|fg| fg.exe == *app) {
                slot.stop(now, out);
                return false;
            }
            slot.tick(now, self.min_ms, out);
            if slot.live.is_some() && self.focus.live.as_ref().is_some_and(|s| s.app == *app) {
                self.focus.end(now, out);
            }
            true
        });

        if self.focus.live.as_ref().map(|s| &s.id) != before.as_ref() {
            // A new session went out with its title; start the clock again.
            self.title_changed = false;
            self.title_sent_at = now;
        } else if self.title_changed && now >= self.title_sent_at + TITLE_EVERY_MS {
            if let Some(s) = &self.focus.live {
                out.push(s.clone());
            }
            self.title_changed = false;
            self.title_sent_at = now;
        }
    }

    /// One slot per executable, regardless of how many windows it owns.
    /// Only the focused window can ever supply a title.
    fn open(&mut self, apps: Vec<Foreground>, now: u64, out: &mut Vec<Session>) {
        let mut previous = std::mem::take(&mut self.background);
        if self.cfg.background && self.cfg.wants_foreground() && !self.idle {
            for app in apps {
                if self.foreground.as_ref().is_some_and(|fg| fg.exe == app.exe) || self.background.contains_key(&app.exe) {
                    continue;
                }
                let Some(want) = self.want_app(&app, true) else { continue };
                let mut slot = previous.remove(&app.exe).unwrap_or_default();
                if slot.live.as_ref().is_some_and(|s| !want.continues(s)) {
                    slot.stop(now, out);
                }
                slot.set(Some(want), now);
                if let Some(s) = &mut slot.next {
                    s.background = true;
                }
                self.background.insert(app.exe, slot);
                // Reserve a slot each for focus and music within the server limit.
                if self.background.len() == 126 { break; }
            }
        }
        for slot in previous.values_mut() {
            slot.stop(now, out);
        }
    }

    /// The privacy rule for what has focus.
    fn want_focus(&self) -> Option<Want> {
        self.want_app(self.foreground.as_ref()?, false)
    }

    fn want_app(&self, fg: &Foreground, background: bool) -> Option<Want> {
        if self.cfg.is_excluded(&fg.exe) {
            return None;
        }
        // A game is a game: with games off it is not reported as an app instead.
        let game = games::classify(fg, &self.cfg);
        let category = if game.is_some() { Category::Game } else { Category::App };
        if !self.cfg.category_on(category) || (self.idle && category == Category::App) {
            return None;
        }
        let title = (!background && category == Category::App && self.cfg.window_titles && !fg.title.is_empty()).then(|| fg.title.clone());
        Some(Want { category, app: fg.exe.clone(), name: game.unwrap_or_else(|| fg.name.clone()), title, detail: None })
    }

    /// The privacy rule for what is playing.
    fn want_music(&self) -> Option<Want> {
        let m = self.media.as_ref()?;
        if !self.cfg.category_on(Category::Music) || self.cfg.is_excluded(&m.source) {
            return None;
        }
        Some(Want { category: Category::Music, app: m.source.clone(), name: m.source_name.clone(), title: Some(m.title.clone()), detail: (!m.artist.is_empty()).then(|| m.artist.clone()) })
    }

    /// Keeps the live app session's title current, to be sent at a calm rate.
    fn follow_title(&mut self) {
        let Some(want) = self.want_focus() else { return };
        for s in [&mut self.focus.live, &mut self.focus.next].into_iter().flatten() {
            if want.continues(s) && s.title != want.title {
                s.title = want.title.clone();
                self.title_changed |= self.focus.left_at.is_none();
            }
        }
    }
}

/// Whether a session already under way may continue under these settings.
fn allowed(cfg: &Config, s: &Session) -> bool {
    cfg.category_on(s.category) && !cfg.is_excluded(&s.app) && (s.title.is_none() || s.category != Category::App || cfg.window_titles)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: u64 = 5_000;
    const T: u64 = 1_000_000;

    fn app(exe: &str, title: &str) -> Signal {
        Signal::Foreground(Some(Foreground { exe: exe.into(), path: format!("C:\\Apps\\{exe}"), name: exe.trim_end_matches(".exe").into(), title: title.into() }))
    }

    fn game() -> Signal {
        Signal::Foreground(Some(Foreground { exe: "hades2.exe".into(), path: "D:\\steamapps\\common\\Hades II\\Hades2.exe".into(), name: "Hades2".into(), title: "Hades II".into() }))
    }

    fn song(title: &str, source: &str) -> Signal {
        Signal::Media(Some(Media { source: source.into(), source_name: "Spotify".into(), title: title.into(), artist: "Mariya Takeuchi".into() }))
    }

    fn engine(edit: impl FnOnce(&mut Config)) -> Engine {
        let mut cfg = Config::default();
        edit(&mut cfg);
        Engine::new(cfg, MIN)
    }

    /// Feeds signals at their times and lets every deadline in between fire,
    /// the way the platform's timer would.
    fn play(e: &mut Engine, steps: Vec<(u64, Signal)>, until: u64) -> Vec<Session> {
        let mut out = Vec::new();
        let drain = |e: &mut Engine, to: u64, out: &mut Vec<Session>| {
            while let Some(d) = e.deadline().filter(|d| *d <= to) {
                out.extend(e.tick(d));
            }
        };
        for (at, signal) in steps {
            drain(e, at, &mut out);
            out.extend(e.handle(signal, at));
        }
        drain(e, until, &mut out);
        out
    }

    #[test]
    fn background_is_opt_in_deduplicated_and_never_has_titles() {
        let window = |exe: &str| Foreground { exe: exe.into(), path: String::new(), name: exe.into(), title: "private".into() };
        let open = || Signal::Open(vec![window("codex.exe"), window("codex.exe"), window("secret.exe"), window("firefox.exe"), window("osu!.exe")]);
        let mut off = engine(|_| {});
        assert!(play(&mut off, vec![(T, open())], T + MIN).is_empty());
        let mut e = engine(|c| {
            c.background = true;
            c.window_titles = true;
            c.exclude.push("secret.exe".into());
            c.categories.games = false;
        });
        let out = play(&mut e, vec![(T, app("firefox.exe", "tab")), (T, open()), (T + MIN, open())], T + 2 * MIN);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].title.as_deref(), Some("tab"));
        assert!(out[1].background && out[1].title.is_none());
        assert_eq!(out[1].app, "codex.exe");
        let switched = e.handle(app("codex.exe", ""), T + 3 * MIN);
        assert_eq!(switched[0].id, out[1].id);
        assert_eq!(switched[0].end, Some(T + 3 * MIN));
        e.handle(open(), T + 3 * MIN);
        e.tick(T + 4 * MIN);
        assert_eq!(e.live().find(|s| s.background).unwrap().app, "firefox.exe");
        assert_eq!(e.handle(Signal::Open(vec![]), T + 5 * MIN).len(), 1);
        assert_eq!(e.live().count(), 1);
    }

    #[test]
    fn background_respects_idle_pause_and_exclusions() {
        let mut e = engine(|c| c.background = true);
        let open = || Signal::Open(vec![Foreground { exe: "editor.exe".into(), name: "Editor".into(), path: String::new(), title: String::new() }]);
        play(&mut e, vec![(T, open())], T + MIN);
        assert_eq!(e.handle(Signal::Idle { since: T + MIN }, T + 2 * MIN)[0].end, Some(T + MIN));
        assert!(play(&mut e, vec![(T + 2 * MIN, open())], T + 3 * MIN).is_empty());
        play(&mut e, vec![(T + 4 * MIN, Signal::Active), (T + 4 * MIN, open())], T + 5 * MIN);
        let mut cfg = e.config().clone();
        cfg.exclude.push("editor.exe".into());
        assert_eq!(e.handle(Signal::Config(cfg), T + 6 * MIN).len(), 1);
        assert!(e.deadline().is_none());
        assert!(e.live().next().is_none());
    }

    #[test]
    fn an_app_counts_once_it_has_lasted_and_ends_when_focus_moves() {
        let mut e = engine(|_| {});
        let out = play(&mut e, vec![(T, app("code.exe", "")), (T + 60_000, app("firefox.exe", ""))], T + 120_000);
        assert_eq!(out.len(), 3);
        assert_eq!((out[0].app.as_str(), out[0].start, out[0].end), ("code.exe", T, None));
        assert_eq!((out[1].app.as_str(), out[1].end), ("code.exe", Some(T + 60_000)));
        assert_eq!((out[2].app.as_str(), out[2].start, out[2].end), ("firefox.exe", T + 60_000, None));
        assert_eq!(out[0].id, out[1].id);
    }

    #[test]
    fn a_glance_at_another_window_is_never_recorded() {
        let mut e = engine(|_| {});
        let out = play(&mut e, vec![(T, app("code.exe", "")), (T + 60_000, app("slack.exe", "")), (T + 62_000, app("code.exe", ""))], T + 120_000);
        assert_eq!(out.len(), 1, "one session, never ended: {out:?}");
        assert!(out.iter().all(|s| s.app == "code.exe"));
    }

    #[test]
    fn focus_that_never_settles_ends_the_last_session_where_it_was_left() {
        let mut e = engine(|_| {});
        let mut steps = vec![(T, app("code.exe", ""))];
        for i in 0..20 {
            steps.push((T + 60_000 + i * 2_000, app(if i % 2 == 0 { "a.exe" } else { "b.exe" }, "")));
        }
        let out = play(&mut e, steps, T + 100_000);
        assert_eq!(out.last().unwrap().end, Some(T + 60_000));
        assert!(out.iter().all(|s| s.app == "code.exe"));
    }

    #[test]
    fn a_category_that_is_off_produces_nothing() {
        for (name, off) in [("music", Category::Music), ("apps", Category::App), ("games", Category::Game)] {
            let mut e = engine(|c| match off {
                Category::Music => c.categories.music = false,
                Category::App => c.categories.apps = false,
                Category::Game => c.categories.games = false,
            });
            let out = play(&mut e, vec![(T, app("code.exe", "secret.txt")), (T, song("Plastic Love", "spotify.exe")), (T + 60_000, game())], T + 120_000);
            assert!(!out.is_empty());
            assert!(out.iter().all(|s| s.category != off), "{name} is off but something was recorded: {out:?}");
        }
    }

    #[test]
    fn a_game_with_games_off_is_not_reported_as_an_app() {
        let mut e = engine(|c| c.categories.games = false);
        assert!(play(&mut e, vec![(T, game())], T + 60_000).is_empty());
    }

    #[test]
    fn paused_produces_nothing_at_all() {
        let mut e = engine(|c| c.paused = true);
        let out = play(&mut e, vec![(T, app("code.exe", "")), (T, song("Plastic Love", "spotify.exe")), (T + 60_000, game())], T + 120_000);
        assert!(out.is_empty());
    }

    #[test]
    fn an_excluded_app_produces_nothing_in_any_category() {
        let mut e = engine(|c| c.exclude = vec!["Firefox.exe".into(), "hades2.exe".into()]);
        let out = play(&mut e, vec![(T, app("firefox.exe", "")), (T, song("A video", "firefox.exe")), (T + 60_000, game())], T + 120_000);
        assert!(out.is_empty(), "{out:?}");
    }

    #[test]
    fn turning_a_category_off_ends_its_session_at_once() {
        let mut e = engine(|_| {});
        let mut out = play(&mut e, vec![(T, app("code.exe", "")), (T, song("Plastic Love", "spotify.exe"))], T + 60_000);
        assert_eq!(out.len(), 2);

        let mut cfg = e.config().clone();
        cfg.categories.music = false;
        out = e.handle(Signal::Config(cfg), T + 61_000);
        assert_eq!(out.len(), 1);
        assert_eq!((out[0].category, out[0].end), (Category::Music, Some(T + 61_000)));
        assert_eq!(e.live().count(), 1);

        // Turning it back on does not resurrect what the platform reported
        // while it was allowed; it waits for the platform to report again.
        let mut cfg = e.config().clone();
        cfg.categories.music = true;
        assert!(play(&mut e, vec![(T + 62_000, Signal::Config(cfg))], T + 120_000).is_empty());
    }

    #[test]
    fn window_titles_are_only_shared_when_switched_on() {
        let mut e = engine(|_| {});
        let out = play(&mut e, vec![(T, app("code.exe", "secret.txt"))], T + 60_000);
        assert_eq!(out[0].title, None);

        let mut e = engine(|c| c.window_titles = true);
        let out = play(&mut e, vec![(T, app("code.exe", "notes.md")), (T + 6_000, Signal::Title("todo.md".into())), (T + 7_000, Signal::Title("plan.md".into()))], T + 60_000);
        assert_eq!(out[0].title.as_deref(), Some("notes.md"));
        assert_eq!(out.len(), 2, "two quick title changes are one update: {out:?}");
        assert_eq!((out[1].title.as_deref(), out[1].id == out[0].id, out[1].end), (Some("plan.md"), true, None));

        // Switching titles off ends the session that carried one.
        let mut cfg = e.config().clone();
        cfg.window_titles = false;
        let out = play(&mut e, vec![(T + 61_000, Signal::Config(cfg)), (T + 61_000, app("code.exe", "plan.md"))], T + 120_000);
        assert_eq!(out[0].end, Some(T + 61_000));
        assert_eq!(out[1].title, None);
    }

    #[test]
    fn a_game_is_named_by_its_folder_and_never_carries_a_title() {
        let mut e = engine(|c| c.window_titles = true);
        let out = play(&mut e, vec![(T, game())], T + 60_000);
        assert_eq!((out[0].category, out[0].name.as_str(), out[0].title.clone()), (Category::Game, "Hades II", None));
    }

    #[test]
    fn going_idle_ends_app_use_when_input_stopped_but_not_games_or_music() {
        let mut e = engine(|_| {});
        let out = play(
            &mut e,
            vec![(T, app("code.exe", "")), (T, song("Plastic Love", "spotify.exe")), (T + 400_000, Signal::Idle { since: T + 100_000 }), (T + 500_000, Signal::Active)],
            T + 600_000,
        );
        let code: Vec<_> = out.iter().filter(|s| s.category == Category::App).collect();
        assert_eq!(code[1].end, Some(T + 100_000));
        assert_eq!((code[2].start, code[2].end), (T + 500_000, None), "a fresh session once back");
        assert_ne!(code[2].id, code[0].id);
        assert!(out.iter().filter(|s| s.category == Category::Music).all(|s| s.end.is_none()));

        let mut e = engine(|_| {});
        let out = play(&mut e, vec![(T, game()), (T + 400_000, Signal::Idle { since: T + 100_000 })], T + 600_000);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].end, None);
    }

    #[test]
    fn a_new_track_is_a_new_session_and_a_short_pause_is_not() {
        let mut e = engine(|_| {});
        let out = play(
            &mut e,
            vec![
                (T, song("Plastic Love", "spotify.exe")),
                (T + 200_000, Signal::Media(None)),
                (T + 202_000, song("Plastic Love", "spotify.exe")),
                (T + 300_000, song("Stay With Me", "spotify.exe")),
                (T + 400_000, Signal::Media(None)),
            ],
            T + 500_000,
        );
        let got: Vec<_> = out.iter().map(|s| (s.title.as_deref().unwrap(), s.start, s.end)).collect();
        assert_eq!(got, vec![("Plastic Love", T, None), ("Plastic Love", T, Some(T + 300_000)), ("Stay With Me", T + 300_000, None), ("Stay With Me", T + 300_000, Some(T + 400_000))]);
        assert_eq!(out[0].detail.as_deref(), Some("Mariya Takeuchi"));
    }

    #[test]
    fn stopping_ends_everything_and_then_nothing_is_pending() {
        let mut e = engine(|_| {});
        play(&mut e, vec![(T, app("code.exe", "")), (T, song("Plastic Love", "spotify.exe"))], T + 60_000);
        let out = e.stop(T + 61_000);
        assert_eq!(out.len(), 2);
        assert!(out.iter().all(|s| s.end == Some(T + 61_000)));
        assert_eq!(e.deadline(), None);
        assert_eq!(e.live().count(), 0);
    }
}
