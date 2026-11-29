// HDR -> ekran. Wynik jest premultiplied alpha, więc tak samo dobrze siądzie na
// panelu egui, jak i (w przyszłości) na przezroczystym oknie-widgecie na pulpicie.

struct Composite {
    // x ekspozycja, y 1.0 gdy cel jest sRGB (nie kodujemy gammy sami), z próg alfy,
    // w promień czarnego cienia jako ułamek wysokości obrazu (0 = brak; styl „czarna dziura”)
    params: vec4<f32>,
}

@group(0) @binding(0) var<uniform> c: Composite;
@group(0) @binding(1) var hdr: texture_2d<f32>;
@group(0) @binding(2) var samp: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_composite(@builtin(vertex_index) vi: u32) -> VsOut {
    var out: VsOut;
    out.pos = fullscreen_pos(vi);
    out.uv = vec2<f32>(out.pos.x * 0.5 + 0.5, 0.5 - out.pos.y * 0.5);
    return out;
}

@fragment
fn fs_composite(in: VsOut) -> @location(0) vec4<f32> {
    let dims = vec2<f32>(textureDimensions(hdr));
    let texel = 1.0 / dims;
    // cień czarnej dziury (styl 6): 1 w środku, 0 poza nim
    var shadow = 0.0;
    if (c.params.w > 0.0) {
        let d = length((in.uv - 0.5) * dims) / (c.params.w * dims.y);
        shadow = smoothstep(1.0, 0.94, d);
    }
    // „glow”: gwiazdka z 8 kierunków, próbki co 2,5 px z wygasaniem. Wcześniej były 4 próbki
    // w rosnących odstępach (1,5 / 6 / 13,5 / 24 px) — przy jasnych cienkich liniach robiły
    // z nich wyraźne, przesunięte kopie (duchy pierścieni w halo i czarnej dziurze).
    var col = textureSample(hdr, samp, in.uv).rgb;
    var glow = vec3<f32>(0.0);
    let dirs = array<vec2<f32>, 8>(
        vec2<f32>(1.0, 0.0), vec2<f32>(-1.0, 0.0), vec2<f32>(0.0, 1.0), vec2<f32>(0.0, -1.0),
        vec2<f32>(0.7071, 0.7071), vec2<f32>(-0.7071, 0.7071), vec2<f32>(0.7071, -0.7071), vec2<f32>(-0.7071, -0.7071),
    );
    for (var k = 1; k <= 6; k++) {
        let w = exp(-0.45 * f32(k));
        let o = texel * f32(k) * 2.5;
        for (var j = 0; j < 8; j++) {
            glow += textureSample(hdr, samp, in.uv + dirs[j] * o).rgb * w;
        }
    }
    // ta sama łączna siła co dawny krzyż (16 × 0,035); w cieniu czarnej dziury bez poświaty
    col += glow * 0.042 * (1.0 - shadow);

    var mapped = vec3<f32>(1.0) - exp(-col * c.params.x);
    if (c.params.y < 0.5) {
        mapped = pow(mapped, vec3<f32>(1.0 / 2.2));
    }
    // alfa >= każdy kanał => poprawne premultiplied (świecenie, nie „naklejka”)
    var alpha = clamp(max(mapped.r, max(mapped.g, mapped.b)) * c.params.z, 0.0, 1.0);
    // cień czarnej dziury: nieprzezroczysta czerń (zasłania pulpit); przednia część dysku,
    // która przechodzi przed nim, zostaje — premultiplied: kolor = światło, alfa = max(światło, cień)
    alpha = max(alpha, shadow);
    return vec4<f32>(mapped, alpha);
}
