//! Gives the Windows program its icon (resource 1), its version and its manifest. Nothing to do on
//! other systems, where the packages carry these.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging");
    let (icon, manifest) = (folder.join("icon/bloodshed.ico"), folder.join("windows/bloodshed.manifest"));
    println!("cargo:rerun-if-changed={}", icon.display());
    println!("cargo:rerun-if-changed={}", manifest.display());
    let mut resource = winresource::WindowsResource::new();
    resource.set("ProductName", "Bloodshed").set("FileDescription", "Bloodshed").set("LegalCopyright", "GPL-3.0-only");
    resource.set_manifest_file(manifest.to_str().expect("the source folder has a plain name"));
    if icon.exists() {
        resource.set_icon_with_id(icon.to_str().expect("the source folder has a plain name"), "1");
    } else {
        println!("cargo:warning=packaging/icon/bloodshed.ico is missing, so the program has no icon");
    }
    resource.compile().expect("the Windows SDK's resource compiler is needed");
}
