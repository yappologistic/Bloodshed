//! Compiles `engine/` with the Blood compiler and links it: a static library on Linux and macOS,
//! a DLL on Windows, where Blood has no static output.
use std::path::{Path, PathBuf};
use std::process::Command;

fn compiler() -> PathBuf {
    println!("cargo:rerun-if-env-changed=BLOOD");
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
    let (emit, file, kind) = match os.as_str() {
        "windows" => ("cdylib", "bloodshed_engine.dll", "dylib"),
        _ => ("staticlib", "libbloodshed_engine.a", "static"),
    };
    let library = out.join(file);
    let status = Command::new(compiler())
        .current_dir(&root)
        .args(["build", "bloodshed.abi", "--release", "--emit", emit, "--rt-prefix", "bs_rt", "-o"])
        .arg(&library)
        .status()
        .expect("the Blood compiler is needed to build the engine: https://blood-lang.org");
    assert!(status.success(), "the Blood engine did not build");
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib={kind}=bloodshed_engine");
    if os == "linux" {
        println!("cargo:rustc-link-lib=m");
    }
    println!("cargo:library={}", library.display());
}
