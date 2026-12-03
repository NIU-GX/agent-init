fn main() {
    println!("cargo:rerun-if-env-changed=SKILL_INDEX_URL");
    println!("cargo:rerun-if-env-changed=SKILL_PUBLIC_KEY_FILE");
    let destination =
        std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("skill-public-key.pem");
    let public_key = std::env::var("SKILL_PUBLIC_KEY_FILE")
        .ok()
        .filter(|path| !path.trim().is_empty())
        .map(|path| {
            println!("cargo:rerun-if-changed={path}");
            std::fs::read(path).expect("cannot read Skill publishing public key")
        })
        .unwrap_or_default();
    std::fs::write(destination, public_key).expect("cannot initialize Skill publishing public key");
    println!("cargo:rerun-if-changed=icons/icon.ico");
    println!("cargo:rerun-if-changed=icons/32x32.png");
    println!("cargo:rerun-if-changed=resources/pi");
    println!("cargo:rerun-if-changed=../skills");
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(&["setup_execute"])),
    )
    .expect("failed to build application permissions")
}
