//! Test mikrofonu: lista wejść i żywy poziom (WASAPI przez cpal). Whispera jeszcze nie ma,
//! więc „słyszę cię” = kilkaset ms głosu wyraźnie ponad szumem.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

pub struct Mic {
    pub devices: Vec<String>,
    pub current: usize,
    level: Arc<AtomicU32>,
    stream: Option<cpal::Stream>,
    pub error: Option<String>,
    /// Wygładzony poziom 0..1 i licznik „mowy” (s).
    pub smooth: f32,
    pub heard_for: f32,
    pub heard: bool,
}

impl Mic {
    pub fn new() -> Self {
        let host = cpal::default_host();
        let default = host.default_input_device().and_then(|d| d.name().ok());
        let devices: Vec<String> = host.input_devices().map(|it| it.filter_map(|d| d.name().ok()).collect()).unwrap_or_default();
        let current = default.and_then(|n| devices.iter().position(|d| *d == n)).unwrap_or(0);
        let mut m = Self { devices, current, level: Arc::new(AtomicU32::new(0)), stream: None, error: None, smooth: 0.0, heard_for: 0.0, heard: false };
        m.open();
        m
    }

    pub fn pick(&mut self, i: usize) {
        if i != self.current && i < self.devices.len() {
            self.current = i;
            self.heard = false;
            self.heard_for = 0.0;
            self.open();
        }
    }

    pub fn name(&self) -> Option<&str> {
        self.devices.get(self.current).map(String::as_str)
    }

    /// Zamyka strumień (np. po przejściu dalej — mikrofon nie ma świecić).
    pub fn close(&mut self) {
        self.stream = None;
    }

    pub fn open(&mut self) {
        self.stream = None;
        self.error = None;
        let Some(name) = self.devices.get(self.current).cloned() else {
            self.error = Some("nie widzę żadnego mikrofonu".into());
            return;
        };
        let host = cpal::default_host();
        let dev = host.input_devices().ok().and_then(|mut it| it.find(|d| d.name().ok().as_deref() == Some(&name)));
        let Some(dev) = dev else { return };
        let Ok(cfg) = dev.default_input_config() else {
            self.error = Some("mikrofon nie odpowiada".into());
            return;
        };
        let level = self.level.clone();
        let err = |e| log::warn!("mikrofon: {e}");
        let sc: cpal::StreamConfig = cfg.clone().into();
        let r = match cfg.sample_format() {
            cpal::SampleFormat::F32 => dev.build_input_stream(&sc, move |d: &[f32], _| feed(&level, d.iter().copied()), err, None),
            cpal::SampleFormat::I16 => dev.build_input_stream(&sc, move |d: &[i16], _| feed(&level, d.iter().map(|s| *s as f32 / 32768.0)), err, None),
            cpal::SampleFormat::U16 => dev.build_input_stream(&sc, move |d: &[u16], _| feed(&level, d.iter().map(|s| (*s as f32 - 32768.0) / 32768.0)), err, None),
            _ => {
                self.error = Some("nieobsługiwany format mikrofonu".into());
                return;
            }
        };
        match r {
            Ok(s) => {
                let _ = s.play();
                self.stream = Some(s);
            }
            Err(e) => self.error = Some(format!("{e}")),
        }
    }

    /// Wołane co klatkę.
    pub fn step(&mut self, dt: f32) {
        let raw = f32::from_bits(self.level.load(Ordering::Relaxed));
        // RMS → 0..1 w skali „ludzkiej” (dB od −55 do −10)
        let db = 20.0 * raw.max(1e-6).log10();
        let v = ((db + 55.0) / 45.0).clamp(0.0, 1.0);
        let k = 1.0 - (-dt * if v > self.smooth { 18.0 } else { 6.0 }).exp();
        self.smooth += (v - self.smooth) * k;
        if self.smooth > 0.45 {
            self.heard_for += dt;
        } else {
            self.heard_for = (self.heard_for - dt * 0.5).max(0.0);
        }
        if self.heard_for > 0.6 {
            self.heard = true;
        }
    }
}

fn feed(level: &AtomicU32, it: impl Iterator<Item = f32>) {
    let (mut s, mut n) = (0.0f32, 0u32);
    for x in it {
        s += x * x;
        n += 1;
    }
    if n > 0 {
        level.store((s / n as f32).sqrt().to_bits(), Ordering::Relaxed);
    }
}
