// Wspólne dla wszystkich passów chmury. Układ MUSI się zgadzać z `Globals` w gpu.rs.
struct Globals {
    view_proj: mat4x4<f32>,
    cam_right: vec4<f32>,
    cam_up: vec4<f32>,
    // x: czas [s], y: dt [s], z: liczba cząsteczek, w: rozmiar punktu (jednostki świata)
    tick: vec4<f32>,
    // wagi kształtów: x kula, y torus, z pierścienie (myślenie), w mgławica
    weights: vec4<f32>,
    // x energia, y turbulencja, z wir, w poziom audio
    dyn0: vec4<f32>,
    // x puls (fala od środka), y jasność, z ślad (0..1), w rozrzut koloru
    dyn1: vec4<f32>,
    color_a: vec4<f32>,
    color_b: vec4<f32>,
    // x szer., y wys., z 1/szer., w 1/wys. (piksele tekstury HDR)
    viewport: vec4<f32>,
    // x styl (0 chmura, 1 knight rider, 2 orb, 3 halo, 4 fala, 5 galaktyka, 6 czarna dziura), y „mówi” 0..1, z „myśli” 0..1
    style: vec4<f32>,
}

struct Particle {
    // xyz pozycja, w ziarno (0..1) — stałe przez całe życie cząsteczki
    pos: vec4<f32>,
    // xyz prędkość, w „temperatura” (do koloru/jasności)
    vel: vec4<f32>,
}

const TAU: f32 = 6.28318530718;
const GOLDEN: f32 = 0.61803398875;

fn hash11(x: f32) -> f32 {
    var p = fract(x * 0.1031);
    p *= p + 33.33;
    p *= p + p;
    return fract(p);
}

fn hash12(x: f32) -> vec2<f32> {
    return vec2<f32>(hash11(x * 1.37 + 11.1), hash11(x * 2.71 + 47.3));
}

fn hash13(x: f32) -> vec3<f32> {
    return vec3<f32>(hash11(x * 1.37 + 11.1), hash11(x * 2.71 + 47.3), hash11(x * 0.93 + 91.7));
}

// Pełnoekranowy trójkąt (3 wierzchołki, bez bufora).
fn fullscreen_pos(vi: u32) -> vec4<f32> {
    let uv = vec2<f32>(f32((vi << 1u) & 2u), f32(vi & 2u));
    return vec4<f32>(uv * 2.0 - 1.0, 0.0, 1.0);
}
