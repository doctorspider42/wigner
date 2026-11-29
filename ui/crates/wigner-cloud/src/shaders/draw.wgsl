// Cząsteczki jako billboardy (vertex pulling z bufora storage), addytywnie do HDR.
// Plus pass „wygaszania” — ściemnia poprzednią klatkę, co daje smugi.

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var<storage, read> particles: array<Particle>;

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec3<f32>,
}

@vertex
fn vs_particle(@builtin(vertex_index) vi: u32, @builtin(instance_index) ii: u32) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0),
    );
    let c = corners[vi];
    let p = particles[ii];
    let seed = p.pos.w;
    let temp = p.vel.w;
    let audio = g.dyn0.w;

    let size = g.tick.w * (0.45 + 1.1 * hash11(seed * 7.0)) * (1.0 + audio * 0.5);
    let world = p.pos.xyz + (g.cam_right.xyz * c.x + g.cam_up.xyz * c.y) * size;
    var out: VsOut;
    out.clip = g.view_proj * vec4<f32>(world, 1.0);
    out.uv = c;

    let mix_t = clamp(hash11(seed * 3.0) * g.dyn1.w + temp * 0.55, 0.0, 1.0);
    var base = mix(g.color_a.rgb, g.color_b.rgb, mix_t);
    let style = u32(g.style.x + 0.5);
    if (style == 2u || style == 4u) {
        // orb i fala: własna paleta cyjan → magenta → fiolet (kąt na kuli / numer linii)
        var k = 0.0;
        if (style == 2u) {
            k = fract(atan2(p.pos.y, p.pos.x) / TAU + p.pos.z * 0.15 + g.tick.x * 0.05);
        } else {
            k = floor(hash11(seed * 389.0 * 1.37 + 11.1) * 4.0) / 4.0 + 0.1;
        }
        let c1 = vec3<f32>(0.15, 0.85, 1.0);
        let c2 = vec3<f32>(1.0, 0.22, 0.75);
        let c3 = vec3<f32>(0.45, 0.3, 1.0);
        let q = k * 3.0;
        base = select(select(mix(c3, c1, q - 2.0), mix(c2, c3, q - 1.0), q < 2.0), mix(c1, c2, q), q < 1.0);
        base = mix(base, g.color_a.rgb, 0.18);
    }
    var hide = 1.0;
    if (style == 6u) {
        // czarna dziura: kolor ciała doskonale czarnego — biało-złoty środek, pomarańcz, czerwony brzeg
        let k = clamp(temp / 1.6, 0.0, 1.0);
        let hot = vec3<f32>(1.0, 0.93, 0.78);
        let warm = vec3<f32>(1.0, 0.56, 0.18);
        let cool = vec3<f32>(0.62, 0.14, 0.04);
        base = select(mix(warm, hot, (k - 0.5) * 2.0), mix(cool, warm, k * 2.0), k < 0.5);
        // dysk ZA dziurą, który wpada w jej cień, jest niewidoczny (jego obraz to łuki soczewkowania)
        let fwd = cross(g.cam_up.xyz, g.cam_right.xyz);
        let sx = dot(p.pos.xyz, g.cam_right.xyz);
        let sy = dot(p.pos.xyz, g.cam_up.xyz);
        if (dot(p.pos.xyz, fwd) > 0.06 && length(vec2<f32>(sx, sy)) < 0.345) {
            hide = 0.0;
        }
    }
    let depth_fade = clamp(1.6 - out.clip.w * 0.25, 0.25, 1.0) * hide;
    // przy krawędzi kadru gaśnie zamiast być uciętym
    let ndc = abs(out.clip.xy / out.clip.w);
    let edge_fade = smoothstep(1.0, 0.8, max(ndc.x, ndc.y));
    let intensity = g.dyn1.y * (0.3 + temp * 1.4) * (0.55 + 0.45 * hash11(seed * 13.0)) * depth_fade * edge_fade;
    out.color = base * intensity;
    return out;
}

@fragment
fn fs_particle(in: VsOut) -> @location(0) vec4<f32> {
    let d2 = dot(in.uv, in.uv);
    if (d2 > 1.0) {
        discard;
    }
    // ostry rdzeń + miękka poświata => „iskra”, a nie kłaczek
    let a = exp(-d2 * 9.0) + 0.12 * (1.0 - d2);
    return vec4<f32>(in.color * a, a);
}

@vertex
fn vs_fade(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4<f32> {
    return fullscreen_pos(vi);
}

@fragment
fn fs_fade() -> @location(0) vec4<f32> {
    // blend: dst * (1 - src.a)  => src.a = ile wygasić
    return vec4<f32>(0.0, 0.0, 0.0, 1.0 - g.dyn1.z);
}
