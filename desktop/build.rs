fn main() {
    // Shared CARGO_TARGET_DIR across worktrees: rebuild when the worktree changes
    // (see .cargo/config.toml at the repository root).
    println!("cargo:rerun-if-env-changed=BUILD_WORKTREE_ROOT");
    // Declaring the app commands makes Tauri check them against
    // capabilities/: only the local chooser page may call them, the remote
    // `crew serve` page gets no IPC at all (PLAN §4.12).
    let attrs =
        tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(&[
            "get_state",
            "start",
            "set_tray_texts",
        ]));
    if let Err(e) = tauri_build::try_build(attrs) {
        eprintln!("crew-desktop build: {e:#}");
        std::process::exit(1);
    }
}
