//! The tracker itself: a hidden window whose message loop receives everything.
//!
//! Nothing here runs unless Windows or one of our own timers wakes it:
//!   - a focus change        -> the WinEvent hook, only while apps or games are on
//!   - a track change        -> the media thread, only while music is on
//!   - a session to settle   -> a one-shot timer set to the engine's next deadline
//!   - "still here"          -> a 30 s timer, only while something is live
//!   - a settings file edit  -> a change notification on the settings folder
//!   - a new release         -> the update thread, which wakes once a day
//!   - open windows         -> a 5 s snapshot, only while background sharing is enabled

use std::{
    cell::RefCell,
    collections::HashMap,
    ffi::c_void,
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc::{self, Sender},
        Arc, Mutex,
    },
    thread::JoinHandle,
};

use ima_core::{
    config::toggle,
    games,
    sync::{forget, pairing_code, sentence, Http, Msg, Worker, LINK_NOT_REGISTERED, LINK_OFFLINE},
    Art, Category, Config, Engine, Foreground, Media, Session, Signal,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, GetLastError, BOOLEAN, ERROR_ALREADY_EXISTS, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM, LRESULT, WPARAM},
    Storage::FileSystem::{FindFirstChangeNotificationW, FindNextChangeNotification, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE},
    System::{
        LibraryLoader::GetModuleHandleW,
        RemoteDesktop::WTSRegisterSessionNotification,
        SystemInformation::GetTickCount,
        Threading::{CreateMutexW, RegisterWaitForSingleObject, INFINITE, WT_EXECUTEDEFAULT},
    },
    UI::{
        Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK},
        Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
        Shell::ShellExecuteW,
        WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyIcon, DispatchMessageW, FindWindowW, GetMessageW, KillTimer, MessageBoxW, PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SetTimer, TranslateMessage, HICON,
            MB_OK, MB_SETFOREGROUND, MSG, SW_SHOWNORMAL, WM_APP, WM_CLOSE, WM_DESTROY, WM_ENDSESSION, WM_LBUTTONUP, WM_POWERBROADCAST, WM_RBUTTONUP, WM_SETTINGCHANGE, WM_TIMER, WNDCLASSW,
        },
    },
};

use windows_sys::Win32::UI::WindowsAndMessaging::{IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_YESNO};

use super::{
    art, autostart, foreground, icon, install, media,
    paths::Paths,
    setup,
    tray::{self, Menu},
    update,
    util::{init_log, log, now_ms, utc_offset_minutes, wide},
};

const WM_TRAY: u32 = WM_APP + 1;
const WM_MEDIA: u32 = WM_APP + 2;
const WM_CONFIG: u32 = WM_APP + 3;
const WM_UPDATED: u32 = WM_APP + 4;
/// "Show yourself": from the menu, from the first run, and from a second copy
/// of ima that someone opened while this one was running.
const WM_SHOW: u32 = WM_APP + 5;
const WM_SETUP_DONE: u32 = WM_APP + 6;
/// The server deleted this computer's name.
const WM_FORGOTTEN: u32 = WM_APP + 7;
/// The icon thread has read a program's icon.
const WM_ART: u32 = WM_APP + 8;
const WM_WTSSESSION_CHANGE: u32 = 0x02B1;

const EVENT_SYSTEM_FOREGROUND: u32 = 0x0003;
const EVENT_OBJECT_NAMECHANGE: u32 = 0x800C;
const WINEVENT_OUTOFCONTEXT: u32 = 0;
const WINEVENT_SKIPOWNPROCESS: u32 = 2;
const PBT_APMSUSPEND: usize = 4;
const PBT_APMRESUMEAUTOMATIC: usize = 0x12;
const WTS_SESSION_LOCK: usize = 7;
const WTS_SESSION_UNLOCK: usize = 8;

const TIMER_DEADLINE: usize = 1;
const TIMER_BEAT: usize = 2;
const TIMER_RETURN: usize = 3;
const TIMER_RELOAD: usize = 4;
const TIMER_OPEN: usize = 5;

/// Shorter stretches than this are never recorded.
const MIN_SESSION_MS: u64 = 5_000;
/// How often the server hears "still here" while something is live.
const BEAT_MS: u32 = 30_000;
/// While the person is away, how often to look for them coming back.
const RETURN_MS: u32 = 5_000;

const ID_MUSIC: usize = 1;
const ID_APPS: usize = 2;
const ID_GAMES: usize = 3;
const ID_TITLES: usize = 4;
const ID_HIDE_APP: usize = 5;
const ID_IS_GAME: usize = 6;
const ID_HIDE_SOURCE: usize = 7;
const ID_PAUSE: usize = 8;
const ID_SHARE: usize = 9;
const ID_AUTOSTART: usize = 10;
const ID_PROFILE: usize = 11;
const ID_SETTINGS: usize = 12;
const ID_QUIT: usize = 13;
const ID_PAIR: usize = 14;
const ID_UPDATE: usize = 15;
const ID_HELP: usize = 16;
const ID_FORGET: usize = 17;
const ID_BACKGROUND: usize = 18;
const ID_CHECK: usize = 19;
const ID_RELEASES: usize = 20;
const ID_UNHIDE: usize = 1000;

struct App {
    hwnd: HWND,
    paths: Paths,
    cfg: Config,
    engine: Engine,
    sync: Sender<Msg>,
    sync_thread: Option<JoinHandle<()>>,
    link: Arc<AtomicU8>,
    media: Sender<media::Cmd>,
    media_inbox: Arc<Mutex<Vec<(Option<Media>, Option<Art>)>>>,
    /// Asks the icon thread for a program's icon; its answers wait here.
    art: Sender<(String, String)>,
    art_inbox: Arc<Mutex<Vec<(String, Option<Art>)>>>,
    /// Each program's icon once it is read (None: it has none). A program in
    /// here has been asked for.
    pictures: HashMap<String, Option<Art>>,
    /// The cover of what is playing: its title, artist and picture.
    cover: Option<(String, String, Art)>,
    media_on: bool,
    focus_hook: HWINEVENTHOOK,
    title_hook: HWINEVENTHOOK,
    focus_hwnd: HWND,
    focus_pid: u32,
    /// The last real app that had focus, for the menu's "Hide ..." item.
    last_app: Option<Foreground>,
    names: HashMap<String, String>,
    beating: bool,
    locked: bool,
    suspended: bool,
    icons: [HICON; 2],
    tip: String,
    taskbar_created: u32,
    /// Read by the update thread.
    auto_update: Arc<AtomicBool>,
    checks: update::Checks,
    /// A new version is in place: start it once this one has shut down.
    restart: bool,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Runs `f` on the app. Everything that touches it is on the main thread; if
/// a callback arrives while the app is already in use, it is skipped.
fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|cell| cell.try_borrow_mut().ok().and_then(|mut app| app.as_mut().map(f)))
}

fn idle_ms() -> u64 {
    unsafe {
        let mut info = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        if GetLastInputInfo(&mut info) == 0 {
            return 0;
        }
        GetTickCount().wrapping_sub(info.dwTime) as u64
    }
}

fn describe(s: &Session) -> String {
    if s.background {
        return format!("{} (background)", s.name);
    }
    match s.category {
        Category::Music => format!("Listening to {}", s.title.as_deref().unwrap_or(&s.name)),
        Category::Game => format!("Playing {}", s.name),
        Category::App => format!("Using {}", s.name),
    }
}

impl App {
    fn signal(&mut self, signal: Signal) {
        let out = self.engine.handle(signal, now_ms());
        self.after(out);
    }

    /// Queues what the engine produced and sets the timers for what it needs next.
    fn after(&mut self, out: Vec<Session>) {
        for s in out {
            log(|| format!("{} {:?} {} ({})", if s.end.is_some() { "end  " } else { "start" }, s.category, s.name, s.app));
            self.send(s);
        }
        unsafe {
            match self.engine.deadline() {
                Some(at) => SetTimer(self.hwnd, TIMER_DEADLINE, at.saturating_sub(now_ms()).clamp(10, 3_600_000) as u32, None),
                None => KillTimer(self.hwnd, TIMER_DEADLINE) as usize,
            };
            let live = self.engine.live().next().is_some();
            if live != self.beating {
                self.beating = live;
                if live {
                    SetTimer(self.hwnd, TIMER_BEAT, BEAT_MS, None);
                } else {
                    KillTimer(self.hwnd, TIMER_BEAT);
                }
            }
        }
        self.show_status();
    }

    /// Queues a session the engine allowed, with its picture if there is one.
    /// The picture goes with it, so nothing is sent for anything not shared.
    fn send(&self, mut s: Session) {
        let art = match s.category {
            Category::Music => self.cover.as_ref().filter(|(title, artist, _)| s.title.as_deref() == Some(title) && s.detail.as_deref().unwrap_or("") == artist).map(|(_, _, art)| art),
            _ => self.pictures.get(&s.app).and_then(Option::as_ref),
        };
        if let Some(art) = art {
            s.art = Some(art.id.clone());
            let _ = self.sync.send(Msg::Art(art.clone()));
        }
        let _ = self.sync.send(Msg::Upsert(s));
    }

    /// Sends the live sessions a picture just arrived for again, with it.
    fn resend_live(&self, which: impl Fn(&Session) -> bool) {
        let live: Vec<Session> = self.engine.live().filter(|s| which(s)).cloned().collect();
        for s in live {
            self.send(s);
        }
    }

    fn on_art(&mut self) {
        let read: Vec<(String, Option<Art>)> = self.art_inbox.lock().map(|mut inbox| std::mem::take(&mut *inbox)).unwrap_or_default();
        for (app, art) in read {
            log(|| format!("icon of {app}: {}", art.as_ref().map_or("none".into(), |a| format!("{} {} bytes", a.mime, a.data.len()))));
            let found = art.is_some();
            self.pictures.insert(app.clone(), art);
            if found {
                self.resend_live(|s| s.category != Category::Music && s.app == app);
            }
        }
    }

    fn show_status(&mut self) {
        let tip = if self.cfg.paused {
            "ima · paused".to_string()
        } else {
            let doing: Vec<String> = self.engine.live().map(describe).collect();
            if doing.is_empty() {
                "ima".to_string()
            } else {
                format!("ima · {}", doing.join(" · "))
            }
        };
        if tip != self.tip {
            self.tip = tip;
            tray::update(self.hwnd, WM_TRAY, self.icons[usize::from(!self.cfg.paused)], &self.tip);
        }
    }

    fn on_focus(&mut self, hwnd: HWND) {
        if self.locked || self.suspended || !self.cfg.is_set_up() || !self.cfg.wants_foreground() { return; }
        let read = foreground::read(hwnd, &mut self.names);
        self.focus_hwnd = if read.is_some() { hwnd } else { null_mut() };
        self.focus_pid = read.as_ref().map_or(0, |(_, pid)| *pid);
        self.watch_title();
        let fg = read.map(|(fg, _)| fg);
        if let Some(fg) = &fg {
            self.last_app = Some(fg.clone());
            self.request_icon(fg);
        }
        self.signal(Signal::Foreground(fg));
        self.scan();
    }

    fn request_icon(&mut self, fg: &Foreground) {
        if !fg.path.is_empty() && !self.pictures.contains_key(&fg.exe) {
            if self.pictures.len() > 500 {
                self.pictures.clear();
            }
            self.pictures.insert(fg.exe.clone(), None);
            let _ = self.art.send((fg.exe.clone(), fg.path.clone()));
        }
    }

    fn scan(&mut self) {
        if !self.cfg.background || !self.cfg.is_set_up() || !self.cfg.wants_foreground() || self.locked || self.suspended || self.engine.is_idle() {
            return;
        }
        let apps = foreground::open(&mut self.names);
        for app in &apps {
            let category = if games::classify(app, &self.cfg).is_some() { Category::Game } else { Category::App };
            if self.cfg.category_on(category) && !self.cfg.is_excluded(&app.exe) {
                self.request_icon(app);
            }
        }
        self.signal(Signal::Open(apps));
    }

    /// Title changes are only listened for while titles are shared, and only
    /// for the one process that has focus.
    fn watch_title(&mut self) {
        unsafe {
            if !self.title_hook.is_null() {
                UnhookWinEvent(self.title_hook);
                self.title_hook = null_mut();
            }
            if self.cfg.window_titles && self.cfg.category_on(Category::App) && self.focus_pid != 0 {
                self.title_hook = SetWinEventHook(EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE, null_mut(), Some(on_win_event), self.focus_pid, 0, WINEVENT_OUTOFCONTEXT);
            }
        }
    }

    /// Makes what we listen to match the switches. A source nothing needs is
    /// not listened to at all.
    fn wire(&mut self) {
        unsafe {
            // Before a name is picked nothing is listened to, so nothing from
            // before the person chose what to share can ever be sent.
            let want_focus = self.cfg.is_set_up() && self.cfg.wants_foreground();
            if want_focus && self.focus_hook.is_null() {
                self.focus_hook = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, null_mut(), Some(on_win_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
                self.on_focus(foreground::current());
            } else if !want_focus && !self.focus_hook.is_null() {
                UnhookWinEvent(self.focus_hook);
                self.focus_hook = null_mut();
                self.focus_hwnd = null_mut();
                self.focus_pid = 0;
                self.last_app = None;
                KillTimer(self.hwnd, TIMER_RETURN);
            }
            self.watch_title();
            if want_focus && self.cfg.background {
                SetTimer(self.hwnd, TIMER_OPEN, 5_000, None);
                self.scan();
            } else {
                KillTimer(self.hwnd, TIMER_OPEN);
                self.signal(Signal::Open(Vec::new()));
            }
        }
        let want_media = self.cfg.is_set_up() && self.cfg.wants_media();
        if want_media != self.media_on {
            self.media_on = want_media;
            let _ = self.media.send(if want_media { media::Cmd::Start } else { media::Cmd::Stop });
        }
    }

    fn key(&self) -> Option<String> {
        self.paths.keys().load(&self.cfg.server, &self.cfg.handle)
    }

    /// No name yet, no key for it, or a key the server no longer knows.
    fn needs_setup(&self) -> bool {
        !self.cfg.is_set_up() || self.key().is_none() || self.link.load(Ordering::Relaxed) == LINK_NOT_REGISTERED
    }

    fn setup_start(&self) -> setup::Start {
        setup::Start {
            server: if self.cfg.server.is_empty() { super::cli::DEFAULT_SERVER.to_string() } else { self.cfg.server.clone() },
            handle: self.cfg.handle.clone(),
            categories: self.cfg.categories,
            public_history: self.cfg.public_history,
            // On unless the person has been here before and turned it off.
            autostart: !self.cfg.is_set_up() || autostart::is_on(),
            device: std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Windows PC".into()),
            keys: self.paths.keys(),
        }
    }

    /// The name is gone from the server: stop sharing and forget the key.
    fn forgotten(&mut self) {
        self.paths.keys().remove(&self.cfg.server, &self.cfg.handle);
        log(|| format!("deleted {}", self.cfg.handle));
        let mut cfg = self.cfg.clone();
        cfg.handle.clear();
        cfg.public_history = false;
        self.apply(cfg, true);
        let _ = self.sync.send(Msg::Account { server: self.cfg.server.clone(), key: None });
    }

    /// The first-run window got a name: take on what was chosen there.
    fn finish_setup(&mut self, done: setup::Outcome) {
        let mut cfg = self.cfg.clone();
        cfg.server = done.server;
        cfg.handle = done.handle;
        cfg.categories = done.categories;
        cfg.public_history = done.public_history;
        cfg.paused = false;
        autostart::set(done.autostart, &install::settle(self.paths.is_portable()));
        log(|| format!("set up as {}", cfg.handle));
        self.apply(cfg, true);
        // Said even when the name is the same as before: the key is new.
        let _ = self.sync.send(Msg::Account { server: self.cfg.server.clone(), key: self.key() });
        let _ = self.sync.send(Msg::Settings { public_history: self.cfg.public_history });
    }

    /// Takes on new settings, from the menu (`save`) or from the file.
    fn apply(&mut self, cfg: Config, save: bool) {
        if save {
            if let Err(e) = cfg.save(&self.paths.config) {
                log(|| format!("could not save settings: {e}"));
            }
        }
        if cfg == self.cfg {
            return;
        }
        let account_changed = cfg.server != self.cfg.server || cfg.handle != self.cfg.handle;
        let sharing_changed = cfg.public_history != self.cfg.public_history;
        self.cfg = cfg.clone();
        self.auto_update.store(cfg.auto_update, Ordering::Relaxed);
        // The engine ends whatever the new settings no longer allow, before
        // anything else happens.
        self.signal(Signal::Config(cfg));
        self.wire();
        if account_changed {
            let _ = self.sync.send(Msg::Account { server: self.cfg.server.clone(), key: self.key() });
        }
        if sharing_changed || account_changed {
            let _ = self.sync.send(Msg::Settings { public_history: self.cfg.public_history });
        }
        self.tip.clear();
        self.show_status();
    }

    fn reload(&mut self) {
        match Config::load(&self.paths.config) {
            Ok(cfg) => self.apply(cfg, false),
            // A half-saved or mistyped file changes nothing.
            Err(e) => log(|| format!("settings file ignored: {e}")),
        }
    }

    fn on_beat(&mut self) {
        let minutes = u64::from(self.cfg.idle_minutes);
        if minutes > 0 && !self.engine.is_idle() && self.cfg.wants_foreground() {
            let idle = idle_ms();
            if idle >= minutes * 60_000 {
                unsafe { SetTimer(self.hwnd, TIMER_RETURN, RETURN_MS, None) };
                self.signal(Signal::Idle { since: now_ms().saturating_sub(idle) });
            }
        }
        let _ = self.sync.send(Msg::Beat);
    }

    fn on_return_check(&mut self) {
        if self.engine.is_idle() && idle_ms() > u64::from(RETURN_MS) * 2 {
            return;
        }
        unsafe { KillTimer(self.hwnd, TIMER_RETURN) };
        if self.engine.is_idle() {
            self.signal(Signal::Active);
            if !self.focus_hook.is_null() {
                self.on_focus(foreground::current());
            }
        }
    }

    fn on_media(&mut self) {
        let reports: Vec<(Option<Media>, Option<Art>)> = self.media_inbox.lock().map(|mut inbox| std::mem::take(&mut *inbox)).unwrap_or_default();
        // A report that was already on its way when music was switched off is dropped.
        if let Some((latest, cover)) = reports.into_iter().last().filter(|_| self.media_on) {
            let came = cover.is_some();
            log(|| format!("cover: {}", cover.as_ref().map_or("none".into(), |a| format!("{} {} bytes", a.mime, a.data.len()))));
            self.cover = latest.as_ref().zip(cover).map(|(m, art)| (m.title.clone(), m.artist.clone(), art));
            self.signal(Signal::Media(latest));
            if came {
                // The cover may have come after the track was already sent.
                self.resend_live(|s| s.category == Category::Music);
            }
        }
    }

    fn on_sleep(&mut self) {
        self.suspended = true;
        let out = self.engine.stop(now_ms());
        self.after(out);
    }

    fn on_wake(&mut self) {
        self.suspended = false;
        if !self.focus_hook.is_null() {
            self.on_focus(foreground::current());
        }
        if self.media_on {
            let _ = self.media.send(media::Cmd::Refresh);
        }
    }

    fn refresh_icons(&mut self) {
        let old = self.icons;
        self.icons = [icon::make(false), icon::make(true)];
        tray::update(self.hwnd, WM_TRAY, self.icons[usize::from(!self.cfg.paused)], &self.tip);
        for icon in old {
            unsafe { DestroyIcon(icon) };
        }
    }

    fn menu(&self) -> Menu {
        let cfg = &self.cfg;
        let mut menu = Menu::new();
        menu.label(&match (cfg.is_set_up(), self.link.load(Ordering::Relaxed)) {
            (false, _) => "Not set up".to_string(),
            (true, LINK_NOT_REGISTERED) => format!("{} · needs setting up again", cfg.handle),
            (true, LINK_OFFLINE) => format!("{} · offline", cfg.handle),
            (true, _) => cfg.handle.clone(),
        });
        menu.separator();
        menu.item(ID_MUSIC, "Music", cfg.categories.music);
        menu.item(ID_APPS, "Apps", cfg.categories.apps);
        menu.item(ID_GAMES, "Games", cfg.categories.games);
        menu.item(ID_BACKGROUND, "Background apps", cfg.background);
        menu.item(ID_TITLES, "Window titles", cfg.window_titles);
        menu.separator();

        let mut any = false;
        if let Some(app) = self.last_app.as_ref().filter(|app| !cfg.is_excluded(&app.exe)) {
            menu.item(ID_HIDE_APP, &format!("Hide {}", app.name), false);
            menu.item(ID_IS_GAME, &format!("{} is a game", app.name), games::classify(app, cfg).is_some());
            any = true;
        }
        if let Some(music) = self.engine.live().find(|s| s.category == Category::Music) {
            menu.item(ID_HIDE_SOURCE, &format!("Hide music from {}", music.name), false);
            any = true;
        }
        if !cfg.exclude.is_empty() {
            let mut hidden = Menu::new();
            for (i, app) in cfg.exclude.iter().enumerate() {
                hidden.item(ID_UNHIDE + i, app, true);
            }
            menu.submenu("Hidden", hidden);
            any = true;
        }
        if any {
            menu.separator();
        }

        menu.item(ID_PAUSE, "Pause", cfg.paused);
        menu.item(ID_SHARE, "Share history", cfg.public_history);
        menu.item(ID_AUTOSTART, "Start with Windows", autostart::is_on());
        if self.checks.busy() {
            menu.label("Checking for updates…");
        } else {
            menu.item(ID_CHECK, "Check for updates", false);
        }
        menu.item(ID_RELEASES, "View releases", false);
        menu.item(ID_UPDATE, "Update automatically", cfg.auto_update);
        menu.separator();
        if self.needs_setup() {
            menu.item(ID_HELP, if cfg.is_set_up() { "Set up again" } else { "Set up" }, false);
        } else {
            menu.item(ID_PROFILE, "Open my page", false);
            menu.item(ID_PAIR, "Add a device", false);
            menu.item(ID_FORGET, "Delete my name", false);
        }
        menu.item(ID_SETTINGS, "Settings file", false);
        menu.item(ID_QUIT, "Quit", false);
        menu.separator();
        menu.label(concat!("ima ", env!("CARGO_PKG_VERSION")));
        menu
    }

    fn on_command(&mut self, id: usize) {
        let mut cfg = self.cfg.clone();
        match id {
            ID_MUSIC => cfg.categories.music ^= true,
            ID_APPS => cfg.categories.apps ^= true,
            ID_GAMES => cfg.categories.games ^= true,
            ID_BACKGROUND => cfg.background ^= true,
            ID_TITLES => cfg.window_titles ^= true,
            ID_PAUSE => cfg.paused ^= true,
            ID_SHARE => cfg.public_history ^= true,
            ID_CHECK => return self.checks.check(),
            ID_RELEASES => return open("https://github.com/Nyaughh/ima/releases"),
            ID_UPDATE => cfg.auto_update ^= true,
            ID_HIDE_APP => {
                if let Some(app) = &self.last_app {
                    toggle(&mut cfg.exclude, &app.exe);
                }
            }
            ID_IS_GAME => {
                if let Some(app) = &self.last_app {
                    let is_game = games::classify(app, &cfg).is_some();
                    cfg.games.retain(|x| !x.eq_ignore_ascii_case(&app.exe));
                    cfg.not_games.retain(|x| !x.eq_ignore_ascii_case(&app.exe));
                    // Only write an override when the built-in guess disagrees.
                    if games::classify(app, &cfg).is_some() == is_game {
                        toggle(if is_game { &mut cfg.not_games } else { &mut cfg.games }, &app.exe);
                    }
                }
            }
            ID_HIDE_SOURCE => {
                if let Some(music) = self.engine.live().find(|s| s.category == Category::Music) {
                    toggle(&mut cfg.exclude, &music.app);
                }
            }
            ID_AUTOSTART => return autostart::set(!autostart::is_on(), &install::settle(self.paths.is_portable())),
            ID_PROFILE => return open(&format!("{}/u/{}", cfg.server.trim_end_matches('/'), cfg.handle)),
            ID_PAIR => return show_pairing_code(cfg.server, cfg.handle, self.key()),
            ID_FORGET => return ask_to_forget(self.hwnd, cfg.server, cfg.handle, self.key()),
            ID_HELP => {
                // Posted: the window is made once this borrow of the app is over.
                unsafe { PostMessageW(self.hwnd, WM_SHOW, 0, 0) };
                return;
            }
            ID_SETTINGS => {
                // Make sure there is a file to open.
                if !self.paths.config.exists() {
                    let _ = cfg.save(&self.paths.config);
                }
                return open(&self.paths.config.display().to_string());
            }
            ID_QUIT => {
                // Posted, not sent: closing must happen after this borrow of
                // the app is over, or shutdown would find it busy and skip.
                unsafe { PostMessageW(self.hwnd, WM_CLOSE, 0, 0) };
                return;
            }
            id if id >= ID_UNHIDE => {
                if let Some(app) = self.cfg.exclude.get(id - ID_UNHIDE) {
                    toggle(&mut cfg.exclude, app);
                }
            }
            _ => return,
        }
        self.apply(cfg, true);
    }

    /// Ends every session, gives the last upload a moment, and lets go of
    /// everything we hooked.
    fn shutdown(&mut self) {
        let out = self.engine.stop(now_ms());
        for s in out {
            let _ = self.sync.send(Msg::Upsert(s));
        }
        let _ = self.sync.send(Msg::Quit);
        let _ = self.media.send(media::Cmd::Quit);
        if let Some(thread) = self.sync_thread.take() {
            let _ = thread.join();
        }
        unsafe {
            for hook in [self.focus_hook, self.title_hook] {
                if !hook.is_null() {
                    UnhookWinEvent(hook);
                }
            }
        }
        tray::remove(self.hwnd);
    }
}

/// Asks the server for a pairing code and shows it. On its own thread: the
/// request can take a moment and the message box waits for the person.
fn show_pairing_code(server: String, handle: String, key: Option<String>) {
    let _ = std::thread::Builder::new().name("ima-pair".into()).spawn(move || {
        let _ = &server;
        let text = match key.ok_or_else(|| "this computer is not set up yet".to_string()).and_then(|key| pairing_code(&Http::new(), &server, &key)) {
            Ok(code) => format!("{code}\n\nOn your other device, open ima and choose \"I already use ima on another device\". Enter your name, {handle}, and this code.\n\nThe code works once, for 10 minutes."),
            Err(why) => sentence(&why),
        };
        unsafe { MessageBoxW(null_mut(), wide(&text).as_ptr(), wide("ima · add a device").as_ptr(), MB_OK | MB_SETFOREGROUND) };
    });
}

/// Asks before deleting the name, then deletes it. On its own thread, like the
/// pairing code; the app hears of it through WM_FORGOTTEN.
fn ask_to_forget(hwnd: HWND, server: String, handle: String, key: Option<String>) {
    let hwnd = hwnd as isize;
    let _ = std::thread::Builder::new().name("ima-forget".into()).spawn(move || {
        let question = format!(
            "Delete {handle}?\n\nThis deletes your name, your page and everything ima has kept for it, on every device. Your other devices stop sharing, and anyone may pick the name afterwards.\n\nThis cannot be undone."
        );
        let answer = unsafe { MessageBoxW(null_mut(), wide(&question).as_ptr(), wide("ima · delete my name").as_ptr(), MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2 | MB_SETFOREGROUND) };
        if answer != IDYES {
            return;
        }
        match key.ok_or_else(|| "this computer is not set up yet".to_string()).and_then(|key| forget(&Http::new(), &server, &key)) {
            Ok(()) => unsafe {
                PostMessageW(hwnd as HWND, WM_FORGOTTEN, 0, 0);
            },
            Err(why) => unsafe {
                MessageBoxW(null_mut(), wide(&sentence(&why)).as_ptr(), wide("ima · delete my name").as_ptr(), MB_OK | MB_ICONWARNING | MB_SETFOREGROUND);
            },
        }
    });
}

fn open(target: &str) {
    unsafe { ShellExecuteW(null_mut(), wide("open").as_ptr(), wide(target).as_ptr(), null(), null(), SW_SHOWNORMAL) };
}

unsafe extern "system" fn on_win_event(_hook: HWINEVENTHOOK, event: u32, hwnd: HWND, object: i32, child: i32, _thread: u32, _time: u32) {
    with_app(|app| match event {
        EVENT_SYSTEM_FOREGROUND => app.on_focus(hwnd),
        // Only the window's own name, not every control inside it.
        EVENT_OBJECT_NAMECHANGE if hwnd == app.focus_hwnd && object == 0 && child == 0 => app.signal(Signal::Title(foreground::window_title(hwnd))),
        _ => {}
    });
}

/// Runs on a system thread-pool thread when the settings folder changes.
unsafe extern "system" fn on_folder_change(context: *mut c_void, _timed_out: BOOLEAN) {
    let (hwnd, change) = *(context as *const (isize, isize));
    PostMessageW(hwnd as HWND, WM_CONFIG, 0, 0);
    FindNextChangeNotification(change as HANDLE);
}

fn watch_settings(hwnd: HWND, paths: &Paths) {
    let Some(dir) = paths.config.parent() else { return };
    let _ = std::fs::create_dir_all(dir);
    unsafe {
        let change = FindFirstChangeNotificationW(wide(&dir.display().to_string()).as_ptr(), 0, FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_FILE_NAME);
        if change.is_null() || change == INVALID_HANDLE_VALUE {
            return;
        }
        // Lives as long as the process, like the wait it belongs to.
        let context = Box::into_raw(Box::new((hwnd as isize, change as isize)));
        let mut wait: HANDLE = null_mut();
        RegisterWaitForSingleObject(&mut wait, change, Some(on_folder_change), context as *const c_void, INFINITE, WT_EXECUTEDEFAULT);
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_TRAY => {
            if matches!(lparam as u32, WM_RBUTTONUP | WM_LBUTTONUP) {
                // The menu runs its own message loop, so the app must not be
                // borrowed while it is open.
                if let Some(menu) = with_app(|app| app.menu()) {
                    let chosen = menu.show(hwnd);
                    if chosen != 0 {
                        with_app(|app| app.on_command(chosen));
                    }
                }
            }
            0
        }
        WM_TIMER => {
            with_app(|app| match wparam {
                TIMER_DEADLINE => {
                    KillTimer(hwnd, TIMER_DEADLINE);
                    let out = app.engine.tick(now_ms());
                    app.after(out);
                }
                TIMER_OPEN => app.scan(),
                TIMER_BEAT => app.on_beat(),
                TIMER_RETURN => app.on_return_check(),
                TIMER_RELOAD => {
                    KillTimer(hwnd, TIMER_RELOAD);
                    app.reload();
                }
                _ => {}
            });
            0
        }
        WM_MEDIA => {
            with_app(App::on_media);
            0
        }
        WM_ART => {
            with_app(App::on_art);
            0
        }
        WM_SHOW => {
            match with_app(|app| app.needs_setup().then(|| app.setup_start())) {
                Some(Some(start)) => setup::open_window(hwnd, WM_SETUP_DONE, start),
                Some(None) => tray::notify(hwnd, "ima is running", "Its icon is next to the clock. Right-click it to pause or to change what is shared."),
                None => {}
            }
            0
        }
        WM_FORGOTTEN => {
            with_app(App::forgotten);
            tray::notify(hwnd, "Your name is deleted", "Nothing is shared now. To start again, choose Set up in the menu.");
            0
        }
        WM_SETUP_DONE => {
            let done = *Box::from_raw(lparam as *mut setup::Outcome);
            with_app(|app| app.finish_setup(done));
            0
        }
        WM_UPDATED => {
            // Closing ends every session and sends it; the new version starts
            // once the message loop is over.
            with_app(|app| app.restart = true);
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
            0
        }
        WM_CONFIG => {
            // Editors save in several steps; read once they are done.
            SetTimer(hwnd, TIMER_RELOAD, 300, None);
            0
        }
        WM_POWERBROADCAST => {
            with_app(|app| match wparam {
                PBT_APMSUSPEND => app.on_sleep(),
                PBT_APMRESUMEAUTOMATIC => app.on_wake(),
                _ => {}
            });
            1
        }
        WM_WTSSESSION_CHANGE => {
            if wparam == WTS_SESSION_LOCK {
                with_app(|app| {
                    app.locked = true;
                    app.signal(Signal::Foreground(None));
                    app.signal(Signal::Open(Vec::new()));
                });
            } else if wparam == WTS_SESSION_UNLOCK {
                with_app(|app| {
                    app.locked = false;
                    app.on_wake();
                });
            }
            0
        }
        WM_SETTINGCHANGE => {
            with_app(App::refresh_icons);
            0
        }
        WM_ENDSESSION => {
            if wparam != 0 {
                with_app(App::shutdown);
            }
            0
        }
        WM_DESTROY => {
            setup::close();
            with_app(App::shutdown);
            PostQuitMessage(0);
            0
        }
        _ => {
            // Explorer restarted: the tray is new and our icon is gone from it.
            if with_app(|app| msg == app.taskbar_created && msg != 0) == Some(true) {
                with_app(|app| tray::add(hwnd, WM_TRAY, app.icons[usize::from(!app.cfg.paused)], &app.tip));
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }
}

pub fn run(paths: Paths) {
    unsafe {
        // One tracker per person: a second copy would double every session.
        // A copy with its own IMA_HOME folder counts as another person.
        let name = paths.instance();
        let only_one = CreateMutexW(null(), 0, wide(&format!("Local\\ima-tracker{}", name.strip_prefix("ima").unwrap_or(""))).as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            // Opened twice: the copy that is running shows itself instead.
            let running = FindWindowW(wide("ima-tracker").as_ptr(), wide(&name).as_ptr());
            if !running.is_null() {
                PostMessageW(running, WM_SHOW, 0, 0);
            }
            return;
        }
        init_log(&paths.state);
        update::clean_up();

        let class = wide("ima-tracker");
        let instance = GetModuleHandleW(null());
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(wndproc);
        wc.hInstance = instance;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        // A normal top-level window that is never shown: unlike a message-only
        // window it receives power, session and taskbar broadcasts.
        let hwnd = CreateWindowExW(0, class.as_ptr(), wide(&name).as_ptr(), 0, 0, 0, 0, 0, null_mut(), null_mut(), instance, null());
        if hwnd.is_null() {
            return;
        }

        let cfg = Config::load(&paths.config).unwrap_or_default();
        let key = paths.keys().load(&cfg.server, &cfg.handle);
        log(|| format!("started; set up: {}, key: {}", cfg.is_set_up(), key.is_some()));

        let link = Arc::new(AtomicU8::new(0));
        let (sync, rx) = mpsc::channel();
        let worker = Worker { rx, transport: Box::new(Http::new()), server: cfg.server.clone(), key, spill: paths.queue(), link: link.clone(), now: now_ms, utc_offset: utc_offset_minutes };
        let sync_thread = std::thread::Builder::new().name("ima-sync".into()).spawn(move || worker.run()).ok();
        let _ = sync.send(Msg::Settings { public_history: cfg.public_history });

        let media_inbox = Arc::new(Mutex::new(Vec::new()));
        let (inbox, target) = (media_inbox.clone(), hwnd as isize);
        let media = media::spawn(move |playing, cover| {
            if let Ok(mut inbox) = inbox.lock() {
                inbox.push((playing, cover));
            }
            PostMessageW(target as HWND, WM_MEDIA, 0, 0);
        });
        let art_inbox = Arc::new(Mutex::new(Vec::new()));
        let inbox = art_inbox.clone();
        let art = art::spawn(move |app, picture| {
            if let Ok(mut inbox) = inbox.lock() {
                inbox.push((app, picture));
            }
            PostMessageW(target as HWND, WM_ART, 0, 0);
        });

        let icons = [icon::make(false), icon::make(true)];
        let auto_update = Arc::new(AtomicBool::new(cfg.auto_update));
        let checks = update::spawn(hwnd, WM_UPDATED, paths.state.clone(), auto_update.clone());
        let mut app = App {
            hwnd,
            paths,
            engine: Engine::new(cfg.clone(), MIN_SESSION_MS),
            cfg,
            sync,
            sync_thread,
            link,
            media,
            media_inbox,
            art,
            art_inbox,
            pictures: HashMap::new(),
            cover: None,
            media_on: false,
            focus_hook: null_mut(),
            title_hook: null_mut(),
            focus_hwnd: null_mut(),
            focus_pid: 0,
            last_app: None,
            names: HashMap::new(),
            beating: false,
            locked: false,
            suspended: false,
            icons,
            tip: String::new(),
            taskbar_created: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
            auto_update,
            checks,
            restart: false,
        };

        tray::add(hwnd, WM_TRAY, app.icons[usize::from(!app.cfg.paused)], "ima");
        WTSRegisterSessionNotification(hwnd, 0);
        watch_settings(hwnd, &app.paths);
        app.wire();
        app.show_status();
        // A first run opens the window where a name is picked.
        if app.needs_setup() {
            PostMessageW(hwnd, WM_SHOW, 0, 0);
        }
        APP.with(|cell| *cell.borrow_mut() = Some(app));

        // The whole tracker: sleep until Windows has something for us.
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if setup::handles(&msg) {
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let restart = APP.with(|cell| cell.borrow_mut().take()).is_some_and(|app| app.restart);
        if restart {
            // Let go of "only one tracker" first, or the new one would bow out.
            CloseHandle(only_one);
            if let Ok(exe) = std::env::current_exe() {
                let _ = std::process::Command::new(exe).spawn();
            }
        }
    }
}
