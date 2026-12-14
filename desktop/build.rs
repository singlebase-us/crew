fn main() {
    // Shared CARGO_TARGET_DIR across worktrees: rebuild when the worktree changes
    // (see .cargo/config.toml at the repository root).
    println!("cargo:rerun-if-env-changed=BUILD_WORKTREE_ROOT");
    // tauri-build embeds icons/icon.ico in the Windows exe, and generate_context! embeds the
    // bundle icons as the window / tray icon, but tauri-build only watches the config files: after
    // an icon-only change the exe kept the old icons (2026-12-09). Watching the folder reruns this
    // script, which also recompiles the crate and so refreshes the embedded window / tray icon.
    println!("cargo:rerun-if-changed=icons");
    // Declaring the app commands makes Tauri check them against
    // capabilities/: the chooser (`main`) gets its three, the crew page
    // (`crew`) the ones that carry its requests and streams (PLAN §4.31.1).
    let attrs =
        tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(&[
            "get_state",
            "start",
            "set_tray_texts",
            "api",
            "term_open",
            "term_input",
            "term_text",
            "term_ack",
            "term_close",
            "get_desktop",
            "update_app",
            "get_backend",
            "retry_start",
            "switch_location",
            "set_ui_lang",
            "set_ui_theme",
            "list_fonts",
            "page_ready",
            "get_app_config",
            "set_app_config",
            "get_themes",
        ]));
    if let Err(e) = tauri_build::try_build(attrs) {
        eprintln!("crew-desktop build: {e:#}");
        std::process::exit(1);
    }
}
