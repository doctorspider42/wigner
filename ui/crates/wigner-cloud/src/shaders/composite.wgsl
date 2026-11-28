// HDR -> ekran. Wynik jest premultiplied alpha, więc tak samo dobrze siądzie na
// panelu egui, jak i (w przyszłości) na przezroczystym oknie-widgecie na pulpicie.

struct Composite {
    // x ekspozycja, y 1.0 gdy cel jest sRGB (nie kodujemy gammy sami), z próg alfy, w nieużywane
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
    let texel = 1.0 / vec2<f32>(textureDimensions(hdr));
    // tani „glow”: rozmyty krzyż dodany do środka
    var col = textureSample(hdr, samp, in.uv).rgb;
    var glow = vec3<f32>(0.0);
    for (var k = 1; k <= 4; k++) {
        let o = texel * f32(k * k) * 1.5;
        glow += textureSample(hdr, samp, in.uv + vec2<f32>(o.x, 0.0)).rgb;
        glow += textureSample(hdr, samp, in.uv - vec2<f32>(o.x, 0.0)).rgb;
        glow += textureSample(hdr, samp, in.uv + vec2<f32>(0.0, o.y)).rgb;
        glow += textureSample(hdr, samp, in.uv - vec2<f32>(0.0, o.y)).rgb;
    }
    col += glow * 0.035;

    var mapped = vec3<f32>(1.0) - exp(-col * c.params.x);
    if (c.params.y < 0.5) {
        mapped = pow(mapped, vec3<f32>(1.0 / 2.2));
    }
    // alfa >= każdy kanał => poprawne premultiplied (świecenie, nie „naklejka”)
    let alpha = clamp(max(mapped.r, max(mapped.g, mapped.b)) * c.params.z, 0.0, 1.0);
    return vec4<f32>(mapped, alpha);
}
