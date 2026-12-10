//! What is playing, from the Windows media session: the same source the
//! volume flyout and keyboard media keys use. Any player that shows up there
//! (Spotify, browsers, VLC, ...) is covered without talking to it directly.
//!
//! Windows calls us when the track or play state changes. A thread sleeps on a
//! channel until then; nothing polls.

use std::{
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread,
    time::Duration,
};

use ima_core::{sources, Media};
use windows::{
    core::Result,
    Foundation::TypedEventHandler,
    Media::Control::{
        CurrentSessionChangedEventArgs, GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status, MediaPropertiesChangedEventArgs, PlaybackInfoChangedEventArgs, SessionsChangedEventArgs,
    },
};

pub enum Cmd {
    /// Begin listening. Sent when the music switch is on.
    Start,
    /// Stop listening and let go of the media session entirely.
    Stop,
    /// Report the current state even if it has not changed.
    Refresh,
    Changed,
    SessionsChanged,
    Quit,
}

/// A track change arrives as a burst (title, then artist, then artwork);
/// wait for it to settle and read once.
const SETTLE: Duration = Duration::from_millis(250);

type Undo = Box<dyn FnOnce()>;

struct Watch {
    manager: Manager,
    undo: Vec<Undo>,
    session_undo: Vec<Undo>,
}

impl Watch {
    fn new(tx: &Sender<Cmd>) -> Result<Self> {
        let manager = Manager::RequestAsync()?.get()?;
        let mut undo: Vec<Undo> = Vec::new();

        let t = tx.clone();
        let token = manager.SessionsChanged(&TypedEventHandler::<Manager, SessionsChangedEventArgs>::new(move |_, _| {
            let _ = t.send(Cmd::SessionsChanged);
            Ok(())
        }))?;
        let m = manager.clone();
        undo.push(Box::new(move || {
            let _ = m.RemoveSessionsChanged(token);
        }));

        let t = tx.clone();
        let token = manager.CurrentSessionChanged(&TypedEventHandler::<Manager, CurrentSessionChangedEventArgs>::new(move |_, _| {
            let _ = t.send(Cmd::Changed);
            Ok(())
        }))?;
        let m = manager.clone();
        undo.push(Box::new(move || {
            let _ = m.RemoveCurrentSessionChanged(token);
        }));

        let mut watch = Self { manager, undo, session_undo: Vec::new() };
        watch.subscribe(tx);
        Ok(watch)
    }

    /// Listens to every session there is now, replacing the previous set.
    fn subscribe(&mut self, tx: &Sender<Cmd>) {
        for undo in self.session_undo.drain(..) {
            undo();
        }
        let Ok(sessions) = self.manager.GetSessions() else { return };
        for session in sessions {
            let t = tx.clone();
            if let Ok(token) = session.MediaPropertiesChanged(&TypedEventHandler::<Session, MediaPropertiesChangedEventArgs>::new(move |_, _| {
                let _ = t.send(Cmd::Changed);
                Ok(())
            })) {
                let s = session.clone();
                self.session_undo.push(Box::new(move || {
                    let _ = s.RemoveMediaPropertiesChanged(token);
                }));
            }
            let t = tx.clone();
            if let Ok(token) = session.PlaybackInfoChanged(&TypedEventHandler::<Session, PlaybackInfoChangedEventArgs>::new(move |_, _| {
                let _ = t.send(Cmd::Changed);
                Ok(())
            })) {
                let s = session.clone();
                self.session_undo.push(Box::new(move || {
                    let _ = s.RemovePlaybackInfoChanged(token);
                }));
            }
        }
    }

    /// What is playing: the session Windows considers current if it is
    /// playing, otherwise any other that is.
    fn read(&self) -> Option<Media> {
        if let Some(media) = self.manager.GetCurrentSession().ok().and_then(|s| playing(&s)) {
            return Some(media);
        }
        self.manager.GetSessions().ok()?.into_iter().find_map(|s| playing(&s))
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        for undo in self.undo.drain(..).chain(self.session_undo.drain(..)) {
            undo();
        }
    }
}

fn playing(session: &Session) -> Option<Media> {
    if session.GetPlaybackInfo().ok()?.PlaybackStatus().ok()? != Status::Playing {
        return None;
    }
    let props = session.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
    let title = props.Title().ok()?.to_string_lossy().trim().to_string();
    if title.is_empty() {
        return None;
    }
    let artist = props.Artist().map(|a| a.to_string_lossy().trim().to_string()).unwrap_or_default();
    let (source, source_name) = sources::describe(&session.SourceAppUserModelId().ok()?.to_string_lossy());
    Some(Media { source, source_name, title, artist })
}

fn run(rx: Receiver<Cmd>, tx: Sender<Cmd>, report: impl Fn(Option<Media>)) {
    let mut watch: Option<Watch> = None;
    let mut last: Option<Media> = None;

    while let Ok(cmd) = rx.recv() {
        let mut resubscribe = false;
        let mut force = false;
        match cmd {
            Cmd::Quit => return,
            Cmd::Stop => {
                watch = None;
                last = None;
                continue;
            }
            Cmd::Start => {
                if watch.is_none() {
                    watch = Watch::new(&tx).ok();
                }
                force = true;
            }
            Cmd::Refresh => force = true,
            Cmd::SessionsChanged => resubscribe = true,
            Cmd::Changed => {}
        }

        loop {
            match rx.recv_timeout(SETTLE) {
                Ok(Cmd::Changed) => {}
                Ok(Cmd::SessionsChanged) => resubscribe = true,
                Ok(Cmd::Refresh) => force = true,
                Ok(Cmd::Start) => {
                    if watch.is_none() {
                        watch = Watch::new(&tx).ok();
                    }
                    force = true;
                }
                Ok(Cmd::Stop) => {
                    watch = None;
                    last = None;
                }
                Ok(Cmd::Quit) | Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => break,
            }
        }

        let Some(w) = watch.as_mut() else { continue };
        if resubscribe {
            w.subscribe(&tx);
        }
        let now = w.read();
        if force || now != last {
            last = now.clone();
            report(now);
        }
    }
}

/// Starts the media thread, idle until it is sent [`Cmd::Start`]. `report` is
/// called from that thread whenever what is playing changes.
pub fn spawn(report: impl Fn(Option<Media>) + Send + 'static) -> Sender<Cmd> {
    let (tx, rx) = mpsc::channel();
    let own = tx.clone();
    let _ = thread::Builder::new().name("ima-media".into()).spawn(move || run(rx, own, report));
    tx
}
