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

    // --- siły
    let pos = p.pos.xyz;
    var vel = p.vel.xyz;
    let to_target = goal - pos;
    var acc = to_target * (5.0 + 4.0 * energy);
    acc += flow(pos * 1.1, t) * turb * 1.3;
    acc += cross(vec3<f32>(0.0, 1.0, 0.0), pos) * swirl * 2.0;
    let rlen = max(length(pos), 1e-3);
    let ring = exp(-pow((rlen - pulse_radius(t)) * 4.0, 2.0));
    acc += (pos / rlen) * pulse * (2.0 + 10.0 * ring);

    vel = vel * exp(-2.4 * dt) + acc * dt;
    let new_pos = pos + vel * dt;

    let temp = mix(p.vel.w, clamp(length(vel) * 0.35 + audio * 0.4, 0.0, 2.0), 1.0 - exp(-6.0 * dt));
    particles[i] = Particle(vec4<f32>(new_pos, seed), vec4<f32>(vel, temp));
}

// Fala pulsu biegnie od środka; faza z czasu, żeby nie trzeba było trzymać stanu.
fn pulse_radius(t: f32) -> f32 {
    return fract(t * 0.9) * 1.8;
}
