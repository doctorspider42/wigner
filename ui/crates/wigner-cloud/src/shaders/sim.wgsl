// Krok symulacji: każda cząsteczka ciągnie do punktu na mieszance kształtów,
// a pole przepływu (curl noise, bez dywergencji) robi z tego „dym”.

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var<storage, read_write> particles: array<Particle>;

// Potencjał wektorowy z sinusów; rotacja liczona analitycznie => pole bezźródłowe.
fn curl_octave(p: vec3<f32>, t: f32, f1: f32, f2: f32) -> vec3<f32> {
    let ax = p.y * f1 + t;        let bx = p.z * f2 - t * 0.7;
    let ay = p.z * f1 + t * 1.1;  let by = p.x * f2 + t * 0.5;
    let az = p.x * f1 - t * 0.9;  let bz = p.y * f2 + t * 0.3;
    // psi = (sin(ax)cos(bx), sin(ay)cos(by), sin(az)cos(bz))
    let dpz_dy = -sin(az) * sin(bz) * f2;
    let dpz_dx = cos(az) * f1 * cos(bz);
    let dpy_dz = cos(ay) * f1 * cos(by);
    let dpy_dx = -sin(ay) * sin(by) * f2;
    let dpx_dz = -sin(ax) * sin(bx) * f2;
    let dpx_dy = cos(ax) * f1 * cos(bx);
    return vec3<f32>(dpz_dy - dpy_dz, dpx_dz - dpz_dx, dpy_dx - dpx_dy);
}

fn flow(p: vec3<f32>, t: f32) -> vec3<f32> {
    return curl_octave(p, t * 0.6, 1.7, 2.3) + 0.45 * curl_octave(p * 2.1 + vec3<f32>(3.1, 1.7, 5.2), t * 1.1, 2.9, 3.7);
}

fn rot_x(v: vec3<f32>, a: f32) -> vec3<f32> {
    let c = cos(a); let s = sin(a);
    return vec3<f32>(v.x, c * v.y - s * v.z, s * v.y + c * v.z);
}

fn rot_y(v: vec3<f32>, a: f32) -> vec3<f32> {
    let c = cos(a); let s = sin(a);
    return vec3<f32>(c * v.x + s * v.z, v.y, -s * v.x + c * v.z);
}

fn target_sphere(i: f32, n: f32, seed: f32) -> vec3<f32> {
    let y = 1.0 - 2.0 * (i + 0.5) / n;
    let r = sqrt(max(0.0, 1.0 - y * y));
    let phi = i * TAU * GOLDEN;
    let shell = 0.86 + 0.14 * pow(hash11(seed * 911.0), 0.5);
    return vec3<f32>(cos(phi) * r, y, sin(phi) * r) * shell;
}

fn target_torus(i: f32, seed: f32, t: f32) -> vec3<f32> {
    let u = TAU * fract(i * GOLDEN) + t * 0.25;
    let v = TAU * hash11(seed * 313.0);
    let rr = 0.34 * (0.55 + 0.45 * hash11(seed * 77.0));
    let p = vec3<f32>((0.95 + rr * cos(v)) * cos(u), rr * sin(v), (0.95 + rr * cos(v)) * sin(u));
    return rot_x(p, 0.45);
}

fn target_rings(i: u32, seed: f32, t: f32) -> vec3<f32> {
    let k = f32(i % 3u);
    let dir = select(1.0, -1.0, (i % 2u) == 1u);
    let a = TAU * seed + t * (1.1 + 0.45 * k) * dir;
    let rad = 1.0 + 0.10 * (hash11(seed * 51.0) - 0.5) + 0.12 * k;
    let h = 0.06 * (hash11(seed * 17.0) - 0.5);
    let p = vec3<f32>(cos(a) * rad, h, sin(a) * rad);
    return rot_y(rot_x(p, 1.05 * k + 0.3), 0.8 * k);
}

fn target_nebula(seed: f32, t: f32) -> vec3<f32> {
    let h = hash13(seed * 1013.0) * 2.0 - 1.0;
    let dir = normalize(h + vec3<f32>(1e-4));
    let r = 1.55 * pow(hash11(seed * 2027.0), 0.333);
    let drift = 0.18 * vec3<f32>(sin(t * 0.21 + seed * 40.0), sin(t * 0.17 + seed * 23.0), cos(t * 0.19 + seed * 31.0));
    return dir * r + drift;
}


// ======================================================================= style
// Każdy styl zwraca cel (xyz) i jasność (w, trafia do „temperatury” => intensywność w draw).

// --- Knight Rider: rząd lamp ze skanerem tam i z powrotem; przy mowie „głos” KITT-a (3 kolumny od środka)
fn style_kitt(seed: f32, t: f32, audio: f32, talk: f32) -> vec4<f32> {
    let h = hash13(seed * 977.0);
    // skaner: 12 lamp w rzędzie
    let segs = 12.0;
    let k = floor(h.x * segs);
    let cx = (k + 0.5) / segs * 2.8 - 1.4;
    let scan_pos = vec3<f32>(cx + (h.y - 0.5) * 0.19, (h.z - 0.5) * 0.11, 0.0);
    let ph = fract(t * 0.42);
    let tri = 1.0 - abs(2.0 * ph - 1.0);
    let ease = tri * tri * (3.0 - 2.0 * tri);
    let head = mix(-1.4, 1.4, ease);
    let dir = select(-1.0, 1.0, ph < 0.5);
    let d = (cx - head) * dir;              // > 0 przed głowicą, < 0 za nią (ogon)
    let scan_i = select(exp(d * 2.6), exp(-d * d * 60.0), d > 0.0) * 1.9 + 0.035;
    // głos: 3 kolumny po 15 segmentów, rosną od środka w górę i w dół
    let col = floor(h.y * 3.0);
    let rows = 15.0;
    let r = floor(h.x * rows);
    let ry = (r + 0.5) / rows * 2.0 - 1.0;
    let colx = (col - 1.0) * 0.42;
    let voice_pos = vec3<f32>(colx + (h.z - 0.5) * 0.26, ry * 0.95 + (fract(h.x * 37.0) - 0.5) * 0.06, 0.0);
    let wob = 0.75 + 0.25 * sin(t * 13.0 + col * 2.1);
    let level = clamp(audio * 1.7, 0.0, 1.0) * select(0.72, 1.0, col == 1.0) * wob;
    let voice_i = select(0.035, 1.9, abs(ry) < level + 0.04);
    return vec4<f32>(mix(scan_pos, voice_pos, talk), mix(scan_i, voice_i, talk));
}

// --- Orb: kula z falującymi płatami (kolor z kąta liczony w draw)
fn style_orb(seed: f32, i: f32, n: f32, t: f32, audio: f32, energy: f32) -> vec4<f32> {
    let y = 1.0 - 2.0 * (i + 0.5) / n;
    let rr = sqrt(max(0.0, 1.0 - y * y));
    let phi = i * TAU * GOLDEN;
    let dir = vec3<f32>(cos(phi) * rr, y, sin(phi) * rr);
    let amp = 0.07 + audio * 0.38 + energy * 0.06;
    let lobe = sin(3.0 * dir.x + t * 1.3) * sin(2.0 * dir.y + t * 0.9) + 0.6 * sin(4.0 * dir.z - t * 1.7 + dir.x * 2.0);
    let inner = hash11(seed * 53.0);
    let depth = select(1.0, pow(hash11(seed * 71.0), 0.5) * 0.92, inner < 0.25);
    let r = (0.82 + amp * lobe) * depth;
    return vec4<f32>(dir * r, 0.55 + max(lobe, 0.0) * (0.5 + audio * 2.0) + select(0.0, 0.25, inner < 0.25));
}

// --- Halo: pierścienie HUD-a z przerwami, kręcą się w różne strony; w środku pulsujący rdzeń
fn style_halo(seed: f32, t: f32, audio: f32, think: f32) -> vec4<f32> {
    let h = hash13(seed * 613.0);
    if (h.x < 0.1) {
        let a = TAU * h.y;
        let r = 0.13 * sqrt(h.z) * (1.0 + audio * 1.4);
        return vec4<f32>(cos(a) * r, sin(a) * r, 0.0, 1.6 + audio * 2.0);
    }
    let ring = floor(h.y * 4.0);
    let radius = vec4<f32>(0.42, 0.68, 0.98, 1.24)[u32(ring)];
    let segs = vec4<f32>(3.0, 24.0, 5.0, 72.0)[u32(ring)];
    let duty = vec4<f32>(0.78, 0.55, 0.62, 0.18)[u32(ring)];
    let speed = vec4<f32>(0.6, -0.25, 0.35, -0.08)[u32(ring)] * (1.0 + think * 3.0);
    let s = floor(h.z * segs);
    let a = (s + fract(h.z * segs) * duty) / segs * TAU + t * speed;
    let thick = select(0.018, 0.07, ring == 3.0);
    let rad = radius + (fract(h.x * 91.0) - 0.5) * thick + select(0.0, audio * 0.12, ring == 0.0);
    return vec4<f32>(cos(a) * rad, sin(a) * rad, 0.0, select(0.7, 1.1, ring == 0.0 || ring == 2.0));
}

// --- Fala: 4 linie sinusów nakładające się jak w Siri; amplituda z głosu
fn style_wave(seed: f32, t: f32, audio: f32, energy: f32) -> vec4<f32> {
    let h = hash13(seed * 389.0);
    let c = floor(h.x * 4.0);
    let x = (h.y - 0.5) * 3.0;
    let e = 1.0 - pow(x / 1.5, 2.0);
    let env = e * e;
    let freq = vec4<f32>(2.4, 3.3, 4.1, 1.8)[u32(c)];
    let spd = vec4<f32>(2.2, -2.9, 3.6, -1.6)[u32(c)];
    let amp = (0.16 + audio * 0.8 + energy * 0.12) * (0.55 + 0.18 * c);
    let y = amp * env * sin(x * freq + t * spd + c * 1.7) + (h.z - 0.5) * 0.025;
    return vec4<f32>(x, y, (c - 1.5) * 0.04, 0.35 + env * 1.2);
}

// --- Galaktyka: dysk z dwoma ramionami spirali i jasnym jądrem, wiruje różnicowo
fn style_galaxy(seed: f32, t: f32, audio: f32, energy: f32) -> vec4<f32> {
    let h = hash13(seed * 251.0);
    let h2 = hash12(seed * 739.0);
    if (h.x < 0.16) {
        let dir = normalize(hash13(seed * 31.0) * 2.0 - 1.0 + vec3<f32>(1e-4));
        let r = 0.24 * pow(h.y, 0.5) * (1.0 + audio * 0.6);
        return vec4<f32>(dir * vec3<f32>(r, r * 0.6, r), 1.9);
    }
    let r = 0.22 + 1.28 * pow(h.y, 0.8);
    let arm = floor(h.z * 2.0);
    // gęsto przy osi ramienia, rzadko dalej (rozkład ~ kwadrat), ramiona rozjeżdżają się na zewnątrz
    let g0 = h2.x * 2.0 - 1.0;
    let spread = g0 * abs(g0) * (0.5 + 0.35 * r);
    let theta = arm * 3.14159 + log(r / 0.22) * 2.1 + spread - t * (0.12 + energy * 0.2) / (r + 0.35);
    let y = (h2.y - 0.5) * 0.07 * (1.6 - r);
    return vec4<f32>(cos(theta) * r, y, sin(theta) * r, 0.45 + 0.9 * exp(-abs(spread) * 6.0) * (1.0 - r * 0.4));
}

// --- Czarna dziura: dysk akrecyjny prawie z boku + soczewkowanie grawitacyjne.
// Promień cienia (czarny dysk dorysowuje composite) — MUSI się zgadzać z BH_SHADOW w gpu.rs.
const BH_SHADOW: f32 = 0.34;

// Kamera w układzie świata: prawo, góra, przód (fwd = up × right, bo right = fwd × Y, up = right × fwd).
fn cam_basis() -> mat3x3<f32> {
    let r = g.cam_right.xyz;
    let u = g.cam_up.xyz;
    return mat3x3<f32>(r, u, cross(u, r));
}

fn style_blackhole(seed: f32, t: f32, audio: f32, think: f32, talk: f32) -> vec4<f32> {
    let h = hash13(seed * 547.0);
    let h2 = hash12(seed * 829.0);
    let cam = cam_basis();
    // materia dysku: gęsto przy wewnętrznej krawędzi, rzadko na zewnątrz
    let r_in = 0.47;
    let r_out = 1.36;
    let r = r_in + (r_out - r_in) * pow(h.y, 1.7);
    let x = (r - r_in) / (r_out - r_in);                       // 0 środek … 1 brzeg
    // Kepler: ω ~ r^-1.5 — środek wiruje kilka razy szybciej niż brzeg; myślenie rozkręca dysk
    let omega = 0.55 * pow(r, -1.5) * (1.0 + think * 1.6 + talk * 0.4);
    let theta = TAU * h.z + t * omega;
    let vdir = vec3<f32>(-sin(theta), 0.0, cos(theta));      // kierunek ruchu po orbicie
    // Doppler: strona lecąca do kamery jaśniejsza, odlatująca ciemniejsza
    let beam = clamp(1.0 + 0.62 * dot(vdir, -cam[2]), 0.25, 1.8);
    // gorąco w środku, głos rozżarza wnętrze
    let heat = (1.9 * exp(-x * 3.2) + 0.25) * (1.0 + think * 0.6 + audio * 1.6 * exp(-x * 4.0));
    let fade_edge = smoothstep(1.0, 0.82, x);

    let pick = h.x;
    if (pick < 0.46) {
        // 1) dysk w płaszczyźnie równika, cienki, lekko „puchnie” przy myśleniu
        let y = (h2.x - 0.5) * (0.012 + 0.03 * x) * (1.0 + think);
        let p = vec3<f32>(cos(theta) * r, y, sin(theta) * r);
        return vec4<f32>(p, heat * beam * fade_edge);
    }
    // obrazy soczewkowane leżą w płaszczyźnie ekranu, wokół cienia
    let a = fract(theta / TAU) * 3.14159;                     // 0..π: od prawej, przez górę, do lewej
    let ends = pow(sin(a), 0.6);                               // na końcach łuku gaśnie (tam łączy się z dyskiem)
    if (pick < 0.85) {
        // 2) tylna część dysku przerzucona NAD cień — „kapelusz” dookoła dziury
        // węższy niż dysk (soczewka ściska obraz ku pierścieniowi), najjaśniejszy tuż przy cieniu
        let rl = BH_SHADOW * 1.06 + pow(x, 2.2) * 0.26;
        let thick = (h2.x - 0.5) * (0.01 + 0.02 * x);
        let sp = vec2<f32>(cos(a) * rl, sin(a) * (rl + thick) * 0.96);
        let p = cam[0] * sp.x + cam[1] * sp.y + cam[2] * 0.05;
        return vec4<f32>(p, heat * 1.6 * ends * fade_edge * clamp(1.0 + 0.5 * cos(a) * sign(dot(vdir, -cam[2])), 0.4, 1.5));
    }
    if (pick < 0.92) {
        // 3) drugi, cieńszy obraz POD cieniem (spód dysku)
        let rl = BH_SHADOW * 1.04 + x * 0.16;
        let sp = vec2<f32>(cos(a) * rl, -sin(a) * rl * 0.92);
        let p = cam[0] * sp.x + cam[1] * sp.y + cam[2] * 0.05;
        return vec4<f32>(p, heat * 0.45 * ends);
    }
    // 4) pierścień fotonowy: cienka, jasna obręcz tuż przy cieniu; pulsuje z głosem
    let ang = TAU * h2.y + t * 0.3;
    let rr = BH_SHADOW * (1.015 + (h2.x - 0.5) * 0.02) * (1.0 + audio * 0.05);
    let p = cam[0] * cos(ang) * rr + cam[1] * sin(ang) * rr + cam[2] * 0.04;
    return vec4<f32>(p, 0.9 + audio * 2.2 + think * 0.5);
}

@compute @workgroup_size(256)
fn sim(@builtin(global_invocation_id) gid: vec3<u32>) {
    let n = u32(g.tick.z);
    let i = gid.x;
    if (i >= n) {
        return;
    }
    let t = g.tick.x;
    let dt = min(g.tick.y, 1.0 / 20.0);
    var p = particles[i];
    let seed = p.pos.w;
    let fi = f32(i);

    let energy = g.dyn0.x;
    let turb = g.dyn0.y;
    let swirl = g.dyn0.z;
    let audio = g.dyn0.w;
    let pulse = g.dyn1.x;

    // --- cel: mieszanka kształtów
    let w = g.weights;
    let wsum = max(w.x + w.y + w.z + w.w, 1e-4);
    var goal = (target_sphere(fi, f32(n), seed) * w.x
                + target_torus(fi, seed, t) * w.y
                + target_rings(i, seed, t) * w.z
                + target_nebula(seed, t) * w.w) / wsum;

    // oddech + migotanie od głosu (każda cząsteczka w swojej fazie => kolce)
    let breathe = 1.0 + 0.05 * sin(t * 1.3) * (0.4 + energy);
    let spike = audio * 0.5 * (0.35 + 0.65 * (0.5 + 0.5 * sin(seed * TAU * 9.0 + t * 11.0)));
    goal *= breathe + spike;

    // --- inne style: własny cel i jasność; ostrzejsze przyciąganie, mało dymu
    let style = u32(g.style.x + 0.5);
    var shaped = style != 0u;
    var style_temp = 0.0;
    if (shaped) {
        var st = vec4<f32>(0.0);
        switch (style) {
            case 1u: { st = style_kitt(seed, t, audio, g.style.y); }
            case 2u: { st = style_orb(seed, fi, f32(n), t, audio, energy); }
            case 3u: { st = style_halo(seed, t, audio, g.style.z); }
            case 4u: { st = style_wave(seed, t, audio, energy); }
            case 6u: { st = style_blackhole(seed, t, audio, g.style.z, g.style.y); }
            default: { st = style_galaxy(seed, t, audio, energy); }
        }
        goal = st.xyz;
        style_temp = st.w;
    }

    // --- siły
    let pos = p.pos.xyz;
    var vel = p.vel.xyz;
    let to_target = goal - pos;
    var acc = to_target * select(5.0 + 4.0 * energy, 16.0, shaped);
    acc += flow(pos * 1.1, t) * turb * select(1.3, 0.08, shaped);
    acc += cross(vec3<f32>(0.0, 1.0, 0.0), pos) * swirl * select(2.0, 0.0, shaped);
    let rlen = max(length(pos), 1e-3);
    let ring = exp(-pow((rlen - pulse_radius(t)) * 4.0, 2.0));
    acc += (pos / rlen) * pulse * (2.0 + 10.0 * ring);

    vel = vel * exp(select(-2.4, -9.0, shaped) * dt) + acc * dt;
    var new_pos = pos + vel * dt;
    if (style == 6u && length(to_target) > 0.5) {
        new_pos = goal;
        vel = vec3<f32>(0.0);
    }
    // miękka granica: nic nie ucieka poza kadr (kula r≈1,5 mieści się w polu widzenia kamery)
    let nl = length(new_pos);
    let lim = 1.38;
    if (nl > lim) {
        let dir_out = new_pos / nl;
        new_pos = dir_out * (lim + 0.14 * tanh((nl - lim) / 0.14));
        vel -= dir_out * max(dot(vel, dir_out), 0.0);
    }

    let want = select(clamp(length(vel) * 0.35 + audio * 0.4, 0.0, 2.0), style_temp, shaped);
    let temp = mix(p.vel.w, want, 1.0 - exp(select(-6.0, -14.0, shaped) * dt));
    particles[i] = Particle(vec4<f32>(new_pos, seed), vec4<f32>(vel, temp));
}

// Fala pulsu biegnie od środka; faza z czasu, żeby nie trzeba było trzymać stanu.
fn pulse_radius(t: f32) -> f32 {
    return fract(t * 0.9) * 1.8;
}
