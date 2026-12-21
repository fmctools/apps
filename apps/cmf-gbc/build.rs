use std::{env, path::PathBuf, process::Command};

fn main() {
    if env::var("TARGET").unwrap() != "thumbv7em-none-eabi" {
        return;
    }
    for path in ["src/watch.c", "include", "vendor/TotalGB"] {
        println!("cargo:rerun-if-changed={path}");
    }
    let object = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("core.o");
    // Use the same freestanding Clang backend on the CI runner and Windows.
    let status = Command::new("uv")
        .args([
            "run",
            "--no-project",
            "--with",
            "ziglang==0.13.0",
            "python",
            "-m",
            "ziglang",
            "cc",
            "-target",
            "thumb-freestanding-eabi",
            "-mcpu=cortex_m4+no_movt",
            "-mfloat-abi=soft",
            "-O3",
            "-fomit-frame-pointer",
            "-fno-pic",
            "-std=c11",
            "-fwrapv",
            "-fno-strict-aliasing",
            "-ffreestanding",
            "-fno-stack-protector",
            "-ffunction-sections",
            "-fdata-sections",
            "-DNDEBUG",
            "-DGB_SINGLE_FILE=1",
            "-DGB_ENABLE_BUILTIN_PALETTE=0",
            "-DGB_ENABLE_FORCE_INLINE=1",
            "-Iinclude",
            "-Ivendor/TotalGB",
            "-c",
            "src/watch.c",
            "-o",
        ])
        .arg(&object)
        .status()
        .expect("uv is required to compile the TotalGB core");
    assert!(status.success(), "TotalGB compilation failed");
    println!("cargo:rustc-link-arg={}", object.display());
}
