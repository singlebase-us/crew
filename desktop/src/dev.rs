//! Developer mode (docs/dev/frontend.md): only in a development build, i.e.
//! `cargo build` without `tauri/custom-protocol` (`tauri::is_dev()`). The
//! installer builds with `custom-protocol` (`scripts/desktop-installer.sh`),
//! so none of this exists for users.
//!
//! - The pages come from the vite dev server named by `devUrl`
//!   (`desktop/tauri.dev.conf.json`, merged at build time through
//!   `TAURI_CONFIG` by `make app-dev`); [`server`] is that origin, which the
//!   crew window may navigate to.
//! - `CREW_DEV_CREW`: the crew executable to start, used when the chooser
//!   leaves the path empty (a path inside the distro for WSL). `make app-dev`
//!   points it at this worktree's build, never at `~/.cargo/bin/crew`.
//! - `CREW_DEV_HOME`: passed to crew serve as `CREW_HOME`, so development
//!   does not touch the real `~/.crew`.
//! - `CREW_DEV_MOCK=1`: open the crew window at once, without starting crew
//!   serve; the page talks to the mock backend (`web/dev/mock`).

use tauri::{AppHandle, Url};

fn var(name: &str) -> Option<String> {
    if !tauri::is_dev() {
        return None;
    }
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

/// The dev server the pages come from; `None` outside development.
pub fn server(app: &AppHandle) -> Option<Url> {
    if !tauri::is_dev() {
        return None;
    }
    app.config().build.dev_url.clone()
}

pub fn crew() -> Option<String> {
    var("CREW_DEV_CREW")
}

pub fn crew_home() -> Option<String> {
    var("CREW_DEV_HOME")
}

pub fn mock() -> bool {
    var("CREW_DEV_MOCK").as_deref() == Some("1")
}

#[cfg(test)]
mod tests {
    /// Everything in this module hangs on the installer building with
    /// `tauri/custom-protocol` (`tauri::is_dev()` is false then): without it
    /// the installed app would load pages from a dev server and honour the
    /// `CREW_DEV_*` variables.
    #[test]
    fn the_installer_builds_without_development_mode() {
        let script = include_str!("../../scripts/desktop-installer.sh");
        let build = script
            .lines()
            .find(|line| line.contains("-p crew-desktop") && line.contains(" build "))
            .expect("the installer builds crew-desktop");
        assert!(
            build.contains("--release") && build.contains("--features tauri/custom-protocol"),
            "the installer must build crew-desktop with --release and tauri/custom-protocol: {build}"
        );
    }
}
