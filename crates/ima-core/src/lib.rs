//! The part of the tracker that is the same on every operating system.
//!
//! A platform's job is small: turn OS events into [`Signal`]s. Everything
//! after that lives here: [`Engine`] decides what may be recorded (the privacy
//! rule) and cuts it into sessions, and [`sync`] gets those to the backend.

pub mod config;
pub mod engine;
pub mod games;
pub mod id;
pub mod model;
pub mod sources;
pub mod sync;
pub mod update;

pub use config::Config;
pub use engine::Engine;
pub use model::{Art, Category, Foreground, Media, Session, Signal};
