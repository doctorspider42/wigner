//! Walidacja WGSL nagą — błąd w shaderze ma wywalić `cargo test`, a nie apkę w runtime.

fn validate(name: &str, body: &str) {
    let src = format!("{}\n{}", include_str!("../src/shaders/common.wgsl"), body);
    let module = naga::front::wgsl::parse_str(&src)
        .unwrap_or_else(|e| panic!("{name}: parse\n{}", e.emit_to_string(&src)));
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .unwrap_or_else(|e| panic!("{name}: validate\n{}", e.emit_to_string(&src)));
}

#[test]
fn sim_wgsl() {
    validate("sim", include_str!("../src/shaders/sim.wgsl"));
}

#[test]
fn draw_wgsl() {
    validate("draw", include_str!("../src/shaders/draw.wgsl"));
}

#[test]
fn composite_wgsl() {
    validate("composite", include_str!("../src/shaders/composite.wgsl"));
}
