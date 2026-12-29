//! Compiles `engine/` with the Blood compiler and links it: a static library on Linux and macOS,
//! a DLL on Windows, where Blood has no static output. The DLL's imports are declared in
//! `src/blood.rs`, so there is nothing to link here; it only has to be beside the program.
use std::path::{Path, PathBuf};
use std::process::Command;

fn compiler() -> PathBuf {
    println!("cargo:rerun-if-env-changed=BLOOD");
    println!("cargo:rerun-if-env-changed=BLOOD_CPU");
    if let Some(path) = std::env::var_os("BLOOD") {
        return path.into();
    }
    let home = std::env::var_os("HOME").map(|h| Path::new(&h).join(".blood/bin/blood"));
    home.filter(|p| p.exists()).unwrap_or_else(|| "blood".into())
}

fn main() {
    // For checking the shell's own crates on a machine without the Blood compiler. Nothing that
    // reaches the engine will link.
    println!("cargo:rerun-if-env-changed=BLOODSHED_SKIP_ENGINE");
    if std::env::var_os("BLOODSHED_SKIP_ENGINE").is_some_and(|v| v == "1") {
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../engine");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap();
    println!("cargo:rerun-if-changed={}", root.display());
    let (emit, file) = match os.as_str() {
        "windows" => ("cdylib", "bloodshed_engine.dll"),
        _ => ("staticlib", "libbloodshed_engine.a"),
    };
    let library = out.join(file);
    let status = Command::new(compiler())
        .current_dir(&root)
        .args(["build", "bloodshed.abi", "--release", "--emit", emit, "--rt-prefix", "bs_rt", "-o"])
        .arg(&library)
        .status()
        .expect("the Blood compiler is needed to build the engine: https://blood-lang.org");
    assert!(status.success(), "the Blood engine did not build");
    // On Windows this puts the DLL on the path of `cargo run` and `cargo test`.
    println!("cargo:rustc-link-search=native={}", out.display());
    if os == "windows" {
        // A program started by itself needs the DLL next to it, in the folder that holds `build`.
        let build = out.ancestors().find(|p| p.file_name().is_some_and(|n| n == "build")).expect("cargo's layout");
        std::fs::copy(&library, build.with_file_name(file)).expect("the engine must be copied beside the program");
    } else {
        println!("cargo:rustc-link-lib=static=bloodshed_engine");
        if os == "linux" {
            println!("cargo:rustc-link-lib=m");
        }
    }
    println!("cargo:library={}", library.display());
}
