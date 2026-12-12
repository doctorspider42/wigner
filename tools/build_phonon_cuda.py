"""Osobna kompilacja Phonona dla RTX 20xx. Uruchom w x64 Native Tools z CUDA 12."""
import json
import os
from pathlib import Path
import shutil
import subprocess


ROOT = Path(__file__).resolve().parents[1]
BUILD = ROOT / "data/phonon-cuda"


def main():
    # Użyj dokładnie tej wersji ptts co zwykły syntezator, bez zmiany cache Cargo.
    cargo = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    src = next((cargo / "registry/src").glob("index.crates.io-*/ptts-0.8.4"))
    BUILD.mkdir(parents=True, exist_ok=True)
    shutil.copytree(src, BUILD / "ptts", dirs_exist_ok=True)
    synth = BUILD / "ptts/src/synth.rs"
    code = synth.read_text(encoding="utf-8")
    # sm_75 nie ma kerneli bf16. Zmieniamy wyłącznie wariant CUDA Q8.
    before = "xn::cuda_backend::q8::Q8<half::bf16>"
    if code.count(before) != 1:
        raise RuntimeError("Nieznana implementacja Q8 w ptts")
    synth.write_text(code.replace(before, before.replace("bf16", "f16")), encoding="utf-8")
    source = ROOT / "ui/crates/wigner-phonon/src/main.rs"
    (BUILD / "Cargo.toml").write_text(f"""
[package]
name = "wigner-phonon-cuda"
edition = "2024"
version = "0.1.0"
[[bin]]
name = "wigner-phonon-cuda"
path = {json.dumps(source.as_posix(), ensure_ascii=False)}
[dependencies]
ptts = {{ path = "ptts", default-features = false, features = ["hf", "cuda"] }}
xn = "=0.2.15"
serde_json = "1"
""", encoding="utf-8")
    env = os.environ.copy()
    env.setdefault("CUDA_COMPUTE_CAP", "75")
    env.setdefault("NVCC_PREPEND_FLAGS", "-std=c++17 -Xcompiler=/utf-8")
    subprocess.run(["cargo", "build", "--release", "-j", "5"], cwd=BUILD, env=env, check=True)
    target = Path(env.get("CARGO_TARGET_DIR", BUILD / "target"))
    shutil.copy2(target / "release/wigner-phonon-cuda.exe", BUILD / "wigner-phonon-cuda.exe")


if __name__ == "__main__":
    main()
