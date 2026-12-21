use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=compile.py");
    println!("cargo:rerun-if-changed=icon.svg");
    println!("cargo:rerun-if-changed=icon.png");
    println!("cargo:rerun-if-env-changed=WP2_ICON");
    println!("cargo:rerun-if-env-changed=CMF_DOOM_SOURCE");
    if env::var("TARGET").unwrap() != "thumbv7em-none-eabi" {
        return;
    }
    // Keep the SDK ABI marker visible outside the compressed game.
    println!("cargo:rustc-link-arg=--undefined=WP2_ABI_MINOR");
    println!("cargo:rerun-if-changed=../../Makefile");
    if let Some(path) = env::var_os("CMF_DOOM_SOURCE") {
        println!("cargo:rerun-if-changed={}", PathBuf::from(path).display());
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let status = Command::new("uv")
        .args([
            "run",
            "--no-project",
            "--python",
            "3.12",
            "--with",
            "ziglang==0.13.0",
            "--with",
            "pyelftools==0.33",
            "python",
            "-B",
            "compile.py",
        ])
        .arg(&out)
        .status()
        .expect("uv is required for the CMF Doom source build");
    assert!(status.success(), "CMF Doom compilation failed");
}
