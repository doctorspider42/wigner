//! „Myśląca chmura” — cząsteczki na GPU, które zmieniają formę w zależności od
//! tego, co robi asystent.
//!
//! * [`Director`] — CPU: nastrój + dźwięk → płynne parametry klatki ([`CloudFrame`]).
//! * [`CloudRenderer`] — GPU (wgpu): compute + render do HDR + kompozyt do dowolnego passa.
//!
//! Crate nie wie nic o egui ani o oknach — to celowe, żeby ten sam kod dało się
//! potem wsadzić w przezroczysty widget na pulpicie.

mod director;
mod gpu;

#[cfg(feature = "assistant")]
pub mod assistant;
#[cfg(feature = "egui")]
pub mod egui_glue;

pub use director::{synth_speech, CloudFrame, Director, Look, Mood};
pub use gpu::{CloudRenderer, CloudSettings, RenderStats, STYLES};
pub use wgpu;
