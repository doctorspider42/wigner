//! Chmura z pyłu: cząstki rozsypane wokół, które z postępem `t` sklejają się w kulę.
//! Ta sama matematyka co w makiecie (spirala Fibonacciego, pochylenie, płaty, opóźnienie
//! per cząstka), rysowana na CPU kółkami egui — ~400 kółek to nic.
//!
//! Stan (`t`, środek, rozmiar) goni cel z wygładzaniem, więc przy zmianie ekranu chmura
//! sama przelatuje na nowe miejsce i dokleja się albo rozsypuje.

use eframe::egui::{self, Color32, Pos2, Vec2};

struct Dot {
    /// Punkt na kuli (jednostkowej, po pochyleniu) i pył (w promieniach R), oba względem środka.
    sphere: Vec2,
    scatter: Vec2,
    z: f32,
    /// 0..1 — jak późno ta cząstka dolatuje.
    delay: f32,
    phase: f32,
    color: [f32; 3],
}

pub struct Dust {
    dots: Vec<Dot>,
    pub t: f32,
    pub center: Pos2,
    pub size: f32,
    pub energy: f32,
    /// Poziom dźwięku 0..1 (mikrofon) — kula lekko pulsuje.
    pub level: f32,
}

#[derive(Clone, Copy)]
pub struct Target {
    pub t: f32,
    pub center: Pos2,
    pub size: f32,
    pub energy: f32,
}

const PAL: [[f32; 3]; 3] = [[111.0, 231.0, 255.0], [167.0, 139.0, 250.0], [255.0, 120.0, 200.0]];

impl Dust {
    pub fn new(n: usize, start: Target) -> Self {
        let mut seed: u32 = 1337;
        let mut rnd = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            seed as f32 / 4_294_967_296.0
        };
        let (ct, st) = (0.42f32.cos(), 0.42f32.sin());
        let mut dots = Vec::with_capacity(n);
        for i in 0..n {
            let y0 = 1.0 - 2.0 * (i as f32 + 0.5) / n as f32;
            let rr = (1.0 - y0 * y0).max(0.0).sqrt();
            let ph = i as f32 * 2.399_963;
            let (x, z0) = (ph.cos() * rr, ph.sin() * rr);
            let (y, z) = (y0 * ct - z0 * st, y0 * st + z0 * ct);
            let lobe = 1.0 + 0.1 * (3.0 * x + 2.0 * y + 1.3).sin() * (2.0 * z - 0.7).cos();
            let shell = (0.82 + 0.18 * rnd().sqrt()) * lobe;
            let a = rnd() * std::f32::consts::TAU;
            let dist = 0.9 + rnd() * 1.9;
            let delay = rnd();
            let h = ((y.atan2(x) / std::f32::consts::TAU) + 1.0 + z * 0.15).rem_euclid(1.0);
            let q = h * 3.0;
            let j = q.floor() as usize % 3;
            let f = q.fract();
            let (c0, c1) = (PAL[j], PAL[(j + 1) % 3]);
            let color = [0, 1, 2].map(|m| c0[m] + (c1[m] - c0[m]) * f);
            dots.push(Dot {
                sphere: Vec2::new(x, y) * shell,
                scatter: Vec2::new(a.cos() * dist, a.sin() * dist * 0.8),
                z,
                delay,
                phase: rnd() * std::f32::consts::TAU,
                color,
            });
        }
        dots.sort_by(|a, b| a.z.total_cmp(&b.z));
        Self { dots, t: start.t, center: start.center, size: start.size, energy: start.energy, level: 0.0 }
    }

    /// Goni cel; `dt` w sekundach.
    pub fn step(&mut self, to: Target, dt: f32) {
        let k = 1.0 - (-dt * 3.2).exp();
        let kt = 1.0 - (-dt * 1.6).exp(); // sklejanie wolniej — ma być widać, jak pył leci
        self.t += (to.t - self.t) * kt;
        self.center += (to.center - self.center) * k;
        self.size += (to.size - self.size) * k;
        self.energy += (to.energy - self.energy) * k;
    }

    pub fn paint(&self, p: &egui::Painter, time: f32) {
        let r = self.size * 0.3 * (1.0 + 0.035 * (time * 0.9).sin() + self.level * 0.08);
        // miękka poświata (gradient z wielu cienkich warstw) rośnie z postępem
        let layers = 26;
        for i in 0..layers {
            let k = 1.0 - i as f32 / layers as f32; // 1 → 0: od zewnątrz do środka
            let rad = r * (0.15 + 1.35 * k);
            let al = 0.016 * self.t * (1.0 - k * 0.6);
            let col = [167.0 + (111.0 - 167.0) * (1.0 - k), 139.0 + (231.0 - 139.0) * (1.0 - k), 250.0 + (255.0 - 250.0) * (1.0 - k)];
            p.circle_filled(self.center, rad, Color32::from_rgba_unmultiplied(col[0] as u8, col[1] as u8, col[2] as u8, (al * 255.0).round() as u8));
        }
        let scale = self.size / 420.0;
        for d in &self.dots {
            let ti = ((self.t - d.delay * 0.4) / 0.6).clamp(0.0, 1.0);
            let k = ti * ti * (3.0 - 2.0 * ti);
            // płaty falują w czasie (energia), pył dryfuje
            let wob = 1.0 + 0.03 * (1.0 + self.energy) * (time * 1.3 + d.phase).sin() * k;
            let drift = Vec2::new((time * 0.21 + d.phase).sin(), (time * 0.17 + d.phase * 1.3).cos()) * 0.06 * (1.0 - k);
            let pos = self.center + (d.scatter + drift + (d.sphere * wob - d.scatter - drift) * k) * r;
            let depth = (d.z + 1.0) / 2.0;
            let tw = 0.6 + 0.65 * (0.5 + 0.5 * (time * 2.24 + d.phase).sin());
            let s = (1.4 + depth * 3.0) * (0.75 + 0.25 * k) * scale.max(0.55) * tw;
            let o = ((0.3 + 0.7 * depth) * (0.5 + 0.5 * k)).clamp(0.0, 1.0);
            let w = (1.0 - k) * 0.35;
            let c = [0, 1, 2].map(|m| (d.color[m] * (1.0 - w) + 236.0 * w) as u8);
            // bliższe cząstki z delikatną aureolą — „iskra”, nie kropka
            if depth > 0.55 {
                p.circle_filled(pos, s * 1.3, Color32::from_rgba_unmultiplied(c[0], c[1], c[2], (o * 40.0) as u8));
            }
            p.circle_filled(pos, s * 0.5, Color32::from_rgba_unmultiplied(c[0], c[1], c[2], (o * 255.0) as u8));
        }
    }
}
