//! „Reżyser” chmury: zamienia nastrój asystenta (+ poziom dźwięku) na płynnie
//! zmieniające się parametry symulacji. Czysty CPU, zero zależności od okien —
//! ten sam kod pojedzie w oknie debug i w przyszłym widgecie na pulpicie.

/// W jakim „stanie ducha” jest asystent. Kolejność = priorytet (wyższy wygrywa).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub enum Mood {
    /// Brak połączenia z asystentem — chmura się rozpływa.
    #[default]
    Dormant,
    /// Nasłuch w tle, cisza.
    Idle,
    /// VAD: ktoś mówi.
    Hearing,
    /// Whisper + bramka mielą wypowiedź.
    Pondering,
    /// Claude myśli nad odpowiedzią.
    Thinking,
    /// TTS gada.
    Speaking,
    /// Coś się wywaliło.
    Error,
}

impl Mood {
    pub const ALL: [Mood; 7] = [
        Mood::Dormant,
        Mood::Idle,
        Mood::Hearing,
        Mood::Pondering,
        Mood::Thinking,
        Mood::Speaking,
        Mood::Error,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Mood::Dormant => "uśpiony",
            Mood::Idle => "nasłuch",
            Mood::Hearing => "słyszy mowę",
            Mood::Pondering => "rozważa",
            Mood::Thinking => "myśli",
            Mood::Speaking => "mówi",
            Mood::Error => "błąd",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Mood::Dormant => "💤",
            Mood::Idle => "👂",
            Mood::Hearing => "🎤",
            Mood::Pondering => "🚦",
            Mood::Thinking => "🧠",
            Mood::Speaking => "🔊",
            Mood::Error => "💥",
        }
    }

    /// Docelowy wygląd chmury dla nastroju.
    pub fn look(self) -> Look {
        match self {
            Mood::Dormant => Look {
                weights: [0.25, 0.0, 0.0, 1.0],
                energy: 0.05,
                turbulence: 0.18,
                swirl: 0.05,
                color_a: [0.22, 0.26, 0.40],
                color_b: [0.42, 0.44, 0.55],
                brightness: 0.45,
                spread: 0.6,
            },
            Mood::Idle => Look {
                weights: [1.0, 0.0, 0.0, 0.15],
                energy: 0.2,
                turbulence: 0.25,
                swirl: 0.12,
                color_a: [0.12, 0.30, 1.0],
                color_b: [0.50, 0.72, 1.0],
                brightness: 0.8,
                spread: 0.7,
            },
            Mood::Hearing => Look {
                weights: [1.0, 0.0, 0.0, 0.05],
                energy: 0.55,
                turbulence: 0.45,
                swirl: 0.2,
                color_a: [0.05, 0.85, 0.90],
                color_b: [0.60, 1.0, 0.90],
                brightness: 1.0,
                spread: 0.8,
            },
            Mood::Pondering => Look {
                weights: [0.6, 0.45, 0.0, 0.0],
                energy: 0.5,
                turbulence: 0.35,
                swirl: 0.55,
                color_a: [0.10, 0.75, 0.80],
                color_b: [0.55, 0.40, 1.0],
                brightness: 1.0,
                spread: 0.9,
            },
            Mood::Thinking => Look {
                weights: [0.0, 0.3, 1.0, 0.0],
                energy: 0.85,
                turbulence: 0.35,
                swirl: 0.9,
                color_a: [0.55, 0.18, 1.0],
                color_b: [1.0, 0.40, 0.80],
                brightness: 1.15,
                spread: 0.9,
            },
            Mood::Speaking => Look {
                weights: [1.0, 0.2, 0.0, 0.0],
                energy: 0.7,
                turbulence: 0.3,
                swirl: 0.25,
                color_a: [1.0, 0.50, 0.12],
                color_b: [1.0, 0.85, 0.50],
                brightness: 1.15,
                spread: 0.8,
            },
            Mood::Error => Look {
                weights: [0.4, 0.0, 0.0, 0.7],
                energy: 0.6,
                turbulence: 0.9,
                swirl: 0.1,
                color_a: [1.0, 0.10, 0.08],
                color_b: [1.0, 0.45, 0.25],
                brightness: 1.0,
                spread: 0.6,
            },
        }
    }
}

/// Wygląd chmury — wszystko, co da się płynnie interpolować.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// Wagi kształtów: kula, torus, pierścienie, mgławica.
    pub weights: [f32; 4],
    pub energy: f32,
    pub turbulence: f32,
    pub swirl: f32,
    pub color_a: [f32; 3],
    pub color_b: [f32; 3],
    pub brightness: f32,
    pub spread: f32,
}

impl Look {
    fn approach(&mut self, to: &Look, k: f32) {
        let l = |a: &mut f32, b: f32| *a += (b - *a) * k;
        for i in 0..4 {
            l(&mut self.weights[i], to.weights[i]);
        }
        for i in 0..3 {
            l(&mut self.color_a[i], to.color_a[i]);
            l(&mut self.color_b[i], to.color_b[i]);
        }
        l(&mut self.energy, to.energy);
        l(&mut self.turbulence, to.turbulence);
        l(&mut self.swirl, to.swirl);
        l(&mut self.brightness, to.brightness);
        l(&mut self.spread, to.spread);
    }
}

/// Wszystko, czego GPU potrzebuje w danej klatce (poza ustawieniami).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CloudFrame {
    pub time: f32,
    pub dt: f32,
    pub look: Look,
    /// 0..1, wygładzony poziom dźwięku (mikrofon albo głos asystenta).
    pub audio: f32,
    /// 0..1, zanikający „kopniak” po ważnym zdarzeniu.
    pub pulse: f32,
    /// 0..1, płynnie: asystent mówi (style zmieniają wtedy formę, np. Knight Rider → „głos” KITT-a).
    pub talk: f32,
}

#[derive(Clone, Debug)]
pub struct Director {
    pub mood: Mood,
    look: Look,
    time: f64,
    audio: f32,
    pulse: f32,
    talk: f32,
    /// Jak szybko wygląd goni cel (1/s).
    pub morph_rate: f32,
    /// Ile ms trwało ostatnie przejście (do debugowania): czas od zmiany nastroju.
    pub since_change: f32,
}

impl Default for Director {
    fn default() -> Self {
        Self {
            mood: Mood::Dormant,
            look: Mood::Dormant.look(),
            time: 0.0,
            audio: 0.0,
            pulse: 0.0,
            talk: 0.0,
            morph_rate: 2.2,
            since_change: 0.0,
        }
    }
}

impl Director {
    /// Jednorazowy impuls (np. bramka powiedziała „do mnie”).
    pub fn kick(&mut self, strength: f32) {
        self.pulse = self.pulse.max(strength.clamp(0.0, 1.0));
    }

    pub fn look(&self) -> &Look {
        &self.look
    }

    /// `audio_in` — chwilowy poziom 0..1 (RMS przeskalowany). Gdy `None`, a asystent mówi,
    /// reżyser sam syntetyzuje obwiednię mowy (SAPI nie daje nam amplitudy).
    pub fn step(&mut self, dt: f32, mood: Mood, audio_in: Option<f32>) -> CloudFrame {
        let dt = dt.clamp(0.0, 0.1);
        self.time += dt as f64;
        if mood != self.mood {
            self.mood = mood;
            self.since_change = 0.0;
        } else {
            self.since_change += dt;
        }
        let k = 1.0 - (-self.morph_rate * dt).exp();
        self.look.approach(&mood.look(), k);

        let t = self.time as f32;
        let raw = match (mood, audio_in) {
            (Mood::Speaking, None) => synth_speech(t),
            (_, Some(a)) => a.clamp(0.0, 1.0),
            _ => 0.0,
        };
        // szybki atak, wolne opadanie — jak w VU-metrze
        let rate = if raw > self.audio { 25.0 } else { 4.0 };
        self.audio += (raw - self.audio) * (1.0 - (-rate * dt).exp());
        self.pulse *= (-2.5 * dt).exp();
        let talk_to = if mood == Mood::Speaking { 1.0 } else { 0.0 };
        self.talk += (talk_to - self.talk) * (1.0 - (-3.0 * dt).exp());

        CloudFrame {
            time: t,
            dt,
            look: self.look,
            audio: self.audio,
            pulse: self.pulse,
            talk: self.talk,
        }
    }
}

/// Udawana obwiednia mowy: sylaby ~4-6 Hz, frazy ~0.5 Hz.
pub fn synth_speech(t: f32) -> f32 {
    use std::f32::consts::TAU;
    let syll = (t * TAU * 3.7).sin() * 0.6 + (t * TAU * 5.9 + 1.3).sin() * 0.4;
    let phrase = 0.55 + 0.45 * (t * TAU * 0.45).sin();
    (syll.max(0.0) * phrase * 0.9).clamp(0.0, 1.0)
}
