fn main() {
    stage_windows_hook_sidecar();
    tauri_build::build()
}

fn stage_windows_hook_sidecar() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let Ok(target_triple) = std::env::var("TARGET") else {
        return;
    };
    let manifest_dir = std::path::PathBuf::from(
        std::env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".into()),
    );
    let binaries_dir = manifest_dir.join("binaries");
    let sidecar_path = binaries_dir.join(format!("toprail-hook-{target_triple}.exe"));

    if let Ok(out_dir) = std::env::var("OUT_DIR") {
        // `OUT_DIR` is `<target_dir>/build/<pkg-hash>/out`; walk up 3 levels to `<target_dir>`.
        let out_path = std::path::PathBuf::from(out_dir);
        if let Some(target_dir) = out_path
            .parent()
            .and_then(|p| p.parent())
            .and_then(|p| p.parent())
        {
            let built_hook = target_dir.join("toprail-hook.exe");
            println!("cargo:rerun-if-changed={}", built_hook.display());
            if let Ok(meta) = std::fs::metadata(&built_hook) {
                if meta.is_file() && meta.len() > 0 {
                    let _ = std::fs::create_dir_all(&binaries_dir);
                    let _ = std::fs::copy(&built_hook, &sidecar_path);
                    return;
                }
            }
        }
    }

    // Ensure `cargo check` / `cargo clippy` / `cargo test` on Windows succeed even before
    // `toprail-hook-cli` has been built into `binaries/`. Never overwrite an existing real binary.
    if !sidecar_path.is_file() {
        let _ = std::fs::create_dir_all(&binaries_dir);
        let _ = std::fs::write(&sidecar_path, b"");
    }
}
