//! Getting sessions to the backend.
//!
//! One worker thread owns the outbox. It sleeps on its channel until there is
//! something to send, batches what arrives close together, and retries with a
//! growing delay when the network is down. Everything it sends is an upsert
//! keyed by the session's id, so sending twice is harmless.

use std::{
    collections::{HashSet, VecDeque},
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicU8, Ordering},
        mpsc::{Receiver, RecvTimeoutError},
        Arc,
    },
    time::{Duration, Instant},
};

use serde_json::json;

use crate::{Art, Session};

/// Changes that arrive within this long go out as one request.
const DEBOUNCE: Duration = Duration::from_millis(1500);
const RETRY_MIN: Duration = Duration::from_secs(5);
const RETRY_MAX: Duration = Duration::from_secs(300);
/// Most sessions in one request, and most kept while offline.
const BATCH: usize = 200;
const KEEP: usize = 5000;
/// Most pictures in one request (the server takes six), and most waiting.
const ART_BATCH: usize = 6;
const KEEP_ART: usize = 24;

/// What one request carried: how many sessions and pictures, from the front.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Batch {
    pub sessions: usize,
    pub art: usize,
}

pub const LINK_OK: u8 = 0;
pub const LINK_OFFLINE: u8 = 1;
pub const LINK_NOT_REGISTERED: u8 = 2;

pub enum Msg {
    Upsert(Session),
    /// A picture a session sent with [`Msg::Upsert`] names. Each is sent once.
    Art(Art),
    /// "Still here": sent on a slow timer while something is live.
    Beat,
    Settings { public_history: bool },
    /// The server or key changed.
    Account { server: String, key: Option<String> },
    Quit,
}

/// How a request gets to the server. A trait so tests need no network.
pub trait Transport: Send {
    /// POSTs JSON; returns the HTTP status and body, or why it could not connect.
    fn post(&self, url: &str, bearer: Option<&str>, body: &str) -> Result<(u16, String), String>;
}

pub struct Http(ureq::Agent);

impl Http {
    pub fn new() -> Self {
        let mut builder = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(5))
            .timeout(Duration::from_secs(10))
            .max_idle_connections(1)
            .user_agent(concat!("ima-tracker/", env!("CARGO_PKG_VERSION")));
        if let Ok(tls) = native_tls::TlsConnector::new() {
            builder = builder.tls_connector(Arc::new(tls));
        }
        Self(builder.build())
    }
}

impl Default for Http {
    fn default() -> Self {
        Self::new()
    }
}

impl Transport for Http {
    fn post(&self, url: &str, bearer: Option<&str>, body: &str) -> Result<(u16, String), String> {
        let mut req = self.0.post(url).set("Content-Type", "application/json");
        if let Some(key) = bearer {
            req = req.set("Authorization", &format!("Bearer {key}"));
        }
        match req.send_string(body) {
            Ok(res) => Ok((res.status(), res.into_string().unwrap_or_default())),
            Err(ureq::Error::Status(code, res)) => Ok((code, res.into_string().unwrap_or_default())),
            Err(e) => Err(e.to_string()),
        }
    }
}

fn error_text(body: &str, status: u16) -> String {
    serde_json::from_str::<serde_json::Value>(body)
        .ok()
        .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(str::to_string))
        .unwrap_or_else(|| format!("the server answered {status}"))
}

/// What a person is told when the request never arrived, and when the server
/// could not deal with it. Neither is something they did wrong.
pub const OFFLINE: &str = "could not reach ima; check your internet connection and try again";
pub const TROUBLE: &str = "ima is having trouble right now; try again in a few minutes";

/// A reason from the server or from above, as sentences to show a person.
pub fn sentence(reason: &str) -> String {
    let mut out = String::with_capacity(reason.len() + 2);
    for part in reason.split("; ").filter(|p| !p.is_empty()) {
        if !out.is_empty() {
            out.push_str(". ");
        }
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            out.extend(first.to_uppercase());
            out.push_str(chars.as_str());
        }
    }
    if !out.ends_with(['.', '?', '!']) {
        out.push('.');
    }
    out
}

/// Sends one request whose failure a person will read.
fn ask(transport: &dyn Transport, url: &str, bearer: Option<&str>, body: &str) -> Result<String, String> {
    let (status, text) = transport.post(url, bearer, body).map_err(|_| OFFLINE.to_string())?;
    match status {
        200 => Ok(text),
        500.. => Err(TROUBLE.to_string()),
        _ => Err(error_text(&text, status)),
    }
}

pub struct Registered {
    /// The handle is new, not one this device joined.
    pub created: bool,
    /// The handle's sharing choice, for a device that joins it.
    pub public_history: bool,
}

/// Claims a handle, or adds this device to one, with a key made on the device.
/// `invite` is for a new handle on a server that asks for one; `pair` is a
/// code from a device already on the handle.
pub fn register(transport: &dyn Transport, server: &str, handle: &str, key: &str, device: &str, platform: &str, invite: Option<&str>, pair: Option<&str>) -> Result<Registered, String> {
    let body = json!({ "handle": handle, "key": key, "device": { "name": device, "platform": platform }, "invite": invite, "pair": pair });
    let text = ask(transport, &format!("{}/v1/register", server.trim_end_matches('/')), None, &body.to_string())?;
    let reply: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    let flag = |name: &str| reply.get(name).and_then(serde_json::Value::as_bool).unwrap_or(false);
    Ok(Registered { created: flag("created"), public_history: flag("publicHistory") })
}

/// Asks the server for a short-lived code that lets one more device join
/// this device's handle.
pub fn pairing_code(transport: &dyn Transport, server: &str, key: &str) -> Result<String, String> {
    let text = ask(transport, &format!("{}/v1/pair", server.trim_end_matches('/')), Some(key), "{}")?;
    serde_json::from_str::<serde_json::Value>(&text).ok().and_then(|v| v.get("code").and_then(|c| c.as_str()).map(str::to_string)).ok_or_else(|| "the server sent no code".to_string())
}

/// Deletes this device's name on the server, with everything kept for it and
/// every device on it. The name is free for anyone afterwards.
pub fn forget(transport: &dyn Transport, server: &str, key: &str) -> Result<(), String> {
    ask(transport, &format!("{}/v1/forget", server.trim_end_matches('/')), Some(key), "{}").map(|_| ())
}

/// What is waiting to be sent, and what the device considers live.
#[derive(Default)]
pub struct Outbox {
    pending: VecDeque<Session>,
    art: VecDeque<Art>,
    art_sent: HashSet<String>,
    open: Vec<String>,
    public_history: Option<bool>,
    settings_sent: Option<bool>,
}

impl Outbox {
    pub fn push(&mut self, s: Session) {
        self.open.retain(|id| *id != s.id);
        if s.end.is_none() {
            self.open.push(s.id.clone());
        }
        // Only the latest state of a session matters.
        match self.pending.iter_mut().find(|p| p.id == s.id) {
            Some(p) => *p = s,
            None => self.pending.push_back(s),
        }
        while self.pending.len() > KEEP {
            self.pending.pop_front();
        }
    }

    pub fn push_art(&mut self, art: Art) {
        if self.art_sent.contains(&art.id) || self.art.iter().any(|a| a.id == art.id) {
            return;
        }
        self.art.push_back(art);
        while self.art.len() > KEEP_ART {
            self.art.pop_front();
        }
    }

    pub fn set_public_history(&mut self, on: bool) {
        self.public_history = Some(on);
    }

    pub fn has_work(&self) -> bool {
        !self.pending.is_empty() || !self.art.is_empty() || self.public_history != self.settings_sent
    }

    pub fn has_open(&self) -> bool {
        !self.open.is_empty()
    }

    /// The next request body and what it carries.
    pub fn payload(&self, now: u64, utc_offset: i32) -> (String, Batch) {
        let batch = Batch { sessions: self.pending.len().min(BATCH), art: self.art.len().min(ART_BATCH) };
        let sessions: Vec<&Session> = self.pending.iter().take(batch.sessions).collect();
        let mut body = json!({ "v": 1, "now": now, "utc_offset": utc_offset, "sessions": sessions, "open": self.open });
        if let Some(on) = self.public_history.filter(|on| Some(*on) != self.settings_sent) {
            body["settings"] = json!({ "public_history": on });
        }
        if batch.art > 0 {
            body["art"] = self.art.iter().take(batch.art).map(Art::json).collect();
        }
        (body.to_string(), batch)
    }

    pub fn sent(&mut self, batch: Batch) {
        self.pending.drain(..batch.sessions.min(self.pending.len()));
        for art in self.art.drain(..batch.art.min(self.art.len())) {
            self.art_sent.insert(art.id);
        }
        self.settings_sent = self.public_history.or(self.settings_sent);
    }

    fn drop_batch(&mut self) {
        let count = self.pending.len().min(BATCH);
        self.pending.drain(..count);
        let count = self.art.len().min(ART_BATCH);
        self.art.drain(..count);
    }

    fn spill(&self) -> String {
        serde_json::to_string(&self.pending).unwrap_or_else(|_| "[]".into())
    }

    fn restore(&mut self, text: &str) {
        if let Ok(saved) = serde_json::from_str::<Vec<Session>>(text) {
            for mut s in saved {
                // Anything left open by a previous run ended when that run did;
                // the server closes it at the last time it heard from us.
                if s.end.is_none() {
                    continue;
                }
                s.end = s.end.map(|e| e.max(s.start));
                self.pending.push_back(s);
            }
        }
    }
}

pub struct Worker {
    pub rx: Receiver<Msg>,
    pub transport: Box<dyn Transport>,
    pub server: String,
    pub key: Option<String>,
    /// Where unsent sessions are kept across restarts. Written only when a
    /// send fails or on quit, never on a timer.
    pub spill: PathBuf,
    pub link: Arc<AtomicU8>,
    pub now: fn() -> u64,
    pub utc_offset: fn() -> i32,
}

enum Outcome {
    Sent,
    Retry,
    Unauthorized,
    Rejected,
}

impl Worker {
    fn send(&self, outbox: &mut Outbox) -> Outcome {
        let Some(key) = self.key.as_deref().filter(|_| !self.server.is_empty()) else { return Outcome::Unauthorized };
        let (body, count) = outbox.payload((self.now)(), (self.utc_offset)());
        match self.transport.post(&format!("{}/v1/sync", self.server.trim_end_matches('/')), Some(key), &body) {
            Ok((200, _)) => {
                outbox.sent(count);
                Outcome::Sent
            }
            Ok((401 | 403, _)) => Outcome::Unauthorized,
            // The server will never accept this batch; resending it forever
            // would block everything behind it.
            Ok((400..=499, _)) => {
                outbox.drop_batch();
                Outcome::Rejected
            }
            Ok(_) | Err(_) => Outcome::Retry,
        }
    }

    fn save(&self, outbox: &Outbox) {
        if outbox.pending.is_empty() {
            let _ = fs::remove_file(&self.spill);
        } else {
            if let Some(dir) = self.spill.parent() {
                let _ = fs::create_dir_all(dir);
            }
            let _ = fs::write(&self.spill, outbox.spill());
        }
    }

    pub fn run(mut self) {
        let mut outbox = Outbox::default();
        let mut spilled = false;
        if let Ok(text) = fs::read_to_string(&self.spill) {
            outbox.restore(&text);
            spilled = true;
        }
        self.link.store(if self.key.is_some() { LINK_OK } else { LINK_NOT_REGISTERED }, Ordering::Relaxed);

        // `due` is when to send next; None means asleep until a message comes.
        let mut due = outbox.has_work().then(Instant::now);
        let mut retry = RETRY_MIN;
        let mut retrying = false;

        loop {
            let msg = match due {
                None => match self.rx.recv() {
                    Ok(m) => Some(m),
                    Err(_) => Some(Msg::Quit),
                },
                Some(at) => match self.rx.recv_timeout(at.saturating_duration_since(Instant::now())) {
                    Ok(m) => Some(m),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => Some(Msg::Quit),
                },
            };

            match msg {
                Some(Msg::Upsert(s)) => {
                    outbox.push(s);
                    if !retrying && self.key.is_some() {
                        due = Some(due.unwrap_or_else(|| Instant::now() + DEBOUNCE));
                    }
                }
                Some(Msg::Art(art)) => {
                    outbox.push_art(art);
                    if !retrying && self.key.is_some() && outbox.has_work() {
                        due = Some(due.unwrap_or_else(|| Instant::now() + DEBOUNCE));
                    }
                }
                Some(Msg::Settings { public_history }) => {
                    outbox.set_public_history(public_history);
                    if !retrying && self.key.is_some() && outbox.has_work() {
                        due = Some(due.unwrap_or_else(|| Instant::now() + DEBOUNCE));
                    }
                }
                Some(Msg::Beat) => {
                    if !retrying && self.key.is_some() && (outbox.has_open() || outbox.has_work()) {
                        due = Some(Instant::now());
                    }
                }
                Some(Msg::Account { server, key }) => {
                    self.server = server;
                    self.key = key;
                    retrying = false;
                    retry = RETRY_MIN;
                    self.link.store(if self.key.is_some() { LINK_OK } else { LINK_NOT_REGISTERED }, Ordering::Relaxed);
                    due = (self.key.is_some() && (outbox.has_work() || outbox.has_open())).then(Instant::now);
                }
                Some(Msg::Quit) => {
                    if outbox.has_work() && self.key.is_some() {
                        let _ = self.send(&mut outbox);
                    }
                    if spilled || !outbox.pending.is_empty() {
                        self.save(&outbox);
                    }
                    return;
                }
                None => match self.send(&mut outbox) {
                    Outcome::Sent | Outcome::Rejected => {
                        self.link.store(LINK_OK, Ordering::Relaxed);
                        retrying = false;
                        retry = RETRY_MIN;
                        due = outbox.has_work().then(Instant::now);
                        if spilled && outbox.pending.is_empty() {
                            self.save(&outbox);
                            spilled = false;
                        }
                    }
                    Outcome::Retry => {
                        self.link.store(LINK_OFFLINE, Ordering::Relaxed);
                        retrying = true;
                        due = Some(Instant::now() + retry);
                        retry = (retry * 2).min(RETRY_MAX);
                        self.save(&outbox);
                        spilled = true;
                    }
                    Outcome::Unauthorized => {
                        // Nothing to do until the person sets the tracker up.
                        self.link.store(LINK_NOT_REGISTERED, Ordering::Relaxed);
                        retrying = false;
                        due = None;
                        self.save(&outbox);
                        spilled = true;
                    }
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Category;
    use std::sync::{mpsc, Mutex};

    fn session(id: &str, end: Option<u64>) -> Session {
        Session { id: id.into(), category: Category::Music, app: "spotify.exe".into(), name: "Spotify".into(), title: Some("Plastic Love".into()), detail: None, start: 1000, end, art: None, background: false }
    }

    #[test]
    fn the_outbox_keeps_only_the_latest_state_and_tracks_what_is_open() {
        let mut o = Outbox::default();
        o.push(session("a", None));
        o.push(session("b", None));
        o.push(session("a", Some(2000)));
        let (body, count) = o.payload(5000, 330);
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(count.sessions, 2);
        assert_eq!(v["sessions"][0]["end"], 2000);
        assert_eq!(v["open"], json!(["b"]));
        assert_eq!((v["v"].as_u64(), v["now"].as_u64(), v["utc_offset"].as_i64()), (Some(1), Some(5000), Some(330)));
        assert!(v.get("settings").is_none());

        o.sent(count);
        assert!(!o.has_work());
        assert!(o.has_open(), "b is still live, so heartbeats continue");
    }

    #[test]
    fn each_picture_is_sent_once() {
        let mut o = Outbox::default();
        let art = Art::new("image/png", vec![1, 2, 3], &[7; 32]).unwrap();
        o.push_art(art.clone());
        o.push_art(art.clone());
        assert!(o.has_work());
        let (body, batch) = o.payload(1, 0);
        let v: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!((batch.art, v["art"].as_array().map(Vec::len)), (1, Some(1)));
        assert_eq!(v["art"][0]["type"], "image/png");
        o.sent(batch);
        assert!(!o.has_work());
        o.push_art(art);
        assert!(!o.has_work(), "the server has it already");
    }

    #[test]
    fn a_setting_is_sent_once() {
        let mut o = Outbox::default();
        o.set_public_history(true);
        assert!(o.has_work());
        let (body, count) = o.payload(1, 0);
        assert!(body.contains(r#""settings":{"public_history":true}"#));
        o.sent(count);
        assert!(!o.has_work());
        assert!(!o.payload(2, 0).0.contains("settings"));
    }

    /// A server that gives the same answer to everything.
    struct Says(Result<(u16, &'static str), &'static str>);

    impl Transport for Says {
        fn post(&self, _url: &str, _bearer: Option<&str>, _body: &str) -> Result<(u16, String), String> {
            self.0.map(|(status, body)| (status, body.to_string())).map_err(str::to_string)
        }
    }

    #[test]
    fn what_went_wrong_is_said_in_plain_words() {
        let claim = |server: Says| register(&server, "https://ima.test", "aarin", "key", "pc", "windows", None, None).map(|r| (r.created, r.public_history));
        assert_eq!(claim(Says(Ok((200, r#"{"ok":true,"handle":"aarin","created":false,"publicHistory":true}"#)))), Ok((false, true)));
        assert_eq!(claim(Says(Ok((409, r#"{"error":"that name is taken"}"#)))), Err("that name is taken".to_string()));
        // Not something the person did: no status code, no server wording.
        assert_eq!(claim(Says(Ok((503, r#"{"error":"this server has no database yet"}"#)))), Err(TROUBLE.to_string()));
        assert_eq!(claim(Says(Err("dns error"))), Err(OFFLINE.to_string()));
        assert_eq!(pairing_code(&Says(Err("timed out")), "https://ima.test", "key"), Err(OFFLINE.to_string()));
        assert_eq!(forget(&Says(Ok((200, r#"{"ok":true,"handle":"aarin"}"#))), "https://ima.test", "key"), Ok(()));
        assert_eq!(forget(&Says(Ok((401, r#"{"error":"this device is not registered"}"#))), "https://ima.test", "key"), Err("this device is not registered".to_string()));

        assert_eq!(sentence("that name is taken"), "That name is taken.");
        assert_eq!(sentence(OFFLINE), "Could not reach ima. Check your internet connection and try again.");
        assert_eq!(sentence("that code is wrong or has expired; get a new one on your other device"), "That code is wrong or has expired. Get a new one on your other device.");
    }

    struct Fake {
        calls: Arc<Mutex<Vec<String>>>,
        answers: Mutex<VecDeque<Result<(u16, String), String>>>,
    }

    impl Transport for Fake {
        fn post(&self, _url: &str, _bearer: Option<&str>, body: &str) -> Result<(u16, String), String> {
            self.calls.lock().unwrap().push(body.to_string());
            self.answers.lock().unwrap().pop_front().unwrap_or(Ok((200, "{}".into())))
        }
    }

    fn worker(answers: Vec<Result<(u16, String), String>>, key: Option<&str>) -> (mpsc::Sender<Msg>, Arc<Mutex<Vec<String>>>, Arc<AtomicU8>, std::thread::JoinHandle<()>, PathBuf) {
        let (tx, rx) = mpsc::channel();
        let calls = Arc::new(Mutex::new(Vec::new()));
        let link = Arc::new(AtomicU8::new(LINK_OK));
        let spill = std::env::temp_dir().join(format!("ima-test-{}.json", crate::id::session_id(0)));
        let w = Worker {
            rx,
            transport: Box::new(Fake { calls: calls.clone(), answers: Mutex::new(answers.into()) }),
            server: "http://test".into(),
            key: key.map(str::to_string),
            spill: spill.clone(),
            link: link.clone(),
            now: || 9000,
            utc_offset: || 0,
        };
        (tx, calls, link, std::thread::spawn(move || w.run()), spill)
    }

    #[test]
    fn with_no_key_nothing_is_ever_sent() {
        let (tx, calls, link, thread, spill) = worker(vec![], None);
        tx.send(Msg::Upsert(session("a", Some(2000)))).unwrap();
        tx.send(Msg::Beat).unwrap();
        tx.send(Msg::Quit).unwrap();
        thread.join().unwrap();
        assert!(calls.lock().unwrap().is_empty());
        assert_eq!(link.load(Ordering::Relaxed), LINK_NOT_REGISTERED);
        assert!(fs::read_to_string(&spill).unwrap().contains("Plastic Love"), "kept for when the tracker is set up");
        let _ = fs::remove_file(spill);
    }

    #[test]
    fn what_fails_to_send_is_kept_on_disk_and_sent_next_time() {
        let (tx, calls, _, thread, spill) = worker(vec![Err("offline".into())], Some("key"));
        tx.send(Msg::Upsert(session("a", Some(2000)))).unwrap();
        tx.send(Msg::Quit).unwrap();
        thread.join().unwrap();
        assert_eq!(calls.lock().unwrap().len(), 1);
        assert!(fs::read_to_string(&spill).unwrap().contains("Plastic Love"));

        // The next run picks the file up and sends it without being asked.
        let (tx2, rx2) = mpsc::channel();
        let calls2 = Arc::new(Mutex::new(Vec::new()));
        let w = Worker { rx: rx2, transport: Box::new(Fake { calls: calls2.clone(), answers: Mutex::new(VecDeque::new()) }), server: "http://test".into(), key: Some("key".into()), spill: spill.clone(), link: Arc::new(AtomicU8::new(0)), now: || 9000, utc_offset: || 0 };
        let thread = std::thread::spawn(move || w.run());
        std::thread::sleep(Duration::from_millis(200));
        tx2.send(Msg::Quit).unwrap();
        thread.join().unwrap();
        assert!(calls2.lock().unwrap()[0].contains("Plastic Love"));
        assert!(!spill.exists(), "nothing left to keep");
    }
}
