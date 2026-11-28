//! Protokół zdarzeń asystent → UI, klient TCP i model stanu.

pub mod client;
pub mod event;
pub mod model;

pub use client::{spawn, ClientMsg, Commander};
pub use event::{now_unix, AudioDevice, Command, Event, EventKind, DEFAULT_ADDR};
pub use model::AssistantModel;
