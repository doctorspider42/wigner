// Wszywa ikonę „Mgławica” (ui/assets/wigner.ico) w exe — tylko na Windowsie.
fn main() {
    println!("cargo:rerun-if-changed=../../assets/wigner.rc");
    println!("cargo:rerun-if-changed=../../assets/wigner.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("../../assets/wigner.rc", embed_resource::NONE).manifest_optional().unwrap();
    }
}
