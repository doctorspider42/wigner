//! Stan asystenta → wejście dla [`Director`](crate::Director). Wspólne dla okna
//! debug i widgetu, żeby chmura wszędzie reagowała identycznie.

use wigner_proto::{now_unix, AssistantModel, EventKind};

use crate::{Director, Mood};

/// Nastrój wynikający ze stanu asystenta (priorytet od góry).
pub fn mood_from(m: &AssistantModel) -> Mood {
    if m.connected.is_none() {
        return Mood::Dormant;
    }
    if m.last_error.as_ref().is_some_and(|(t, _)| now_unix() - t < 3.0) {
        return Mood::Error;
    }
    if m.speaking {
        Mood::Speaking
    } else if m.thinking {
        Mood::Thinking
    } else if m.asr_busy || m.gate_busy {
        Mood::Pondering
    } else if m.vad {
        Mood::Hearing
    } else if m.ready {
        Mood::Idle
    } else {
        Mood::Dormant
    }
}

/// Poziom dźwięku dla chmury. Gdy asystent mówi: prawdziwa amplituda głosu, jeśli
/// syntezator ją wysyła (Chatterbox), albo `None` => reżyser syntetyzuje obwiednię (SAPI).
pub fn audio_from(m: &AssistantModel, mood: Mood) -> Option<f32> {
    if m.speaking || mood == Mood::Speaking {
        return m.voice_live().then(|| m.voice_norm());
    }
    if m.level_live() && !m.muted {
        Some(m.level_norm())
    } else {
        Some(0.0)
    }
}

/// Reakcja chmury na świeże zdarzenia (kopnięcia).
pub fn react(director: &mut Director, fresh: &[EventKind]) {
    for e in fresh {
        match e {
            EventKind::Vad { active: true } => director.kick(0.25),
            EventKind::Gate { directed: true, .. } => director.kick(0.8),
            EventKind::BrainEnd { silent: false, .. } => director.kick(0.6),
            EventKind::TimerRing { .. } | EventKind::Error { .. } => director.kick(1.0),
            _ => {}
        }
    }
}
