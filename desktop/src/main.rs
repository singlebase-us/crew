//! crew desktop shell (DESIGN 15, PLAN §4.12): pick where to run, start
//! `crew serve --port 0 --no-open`, open the printed address in the window,
//! stop the child when the window closes. No business logic lives here.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod child;
mod launch;

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

use serde::Serialize;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, RunEvent, State, Url, WebviewUrl, WebviewWindowBuilder};

use child::Running;
use launch::{Config, Location, Os, Problem};

const MAIN: &str = "main";
/// The one recovery step the chooser page also offers (`chooser.reopen_hint`):
/// closing the window stops the shell, so the same sentence works for both.
const REOPEN_HINT: &str = "close the window, then open it again";
/// The window showing the crew serve page; no capability lists it.
const CREW: &str = "crew";
const CONFIG_FILE: &str = "config.json";

struct Shell {
    config_path: PathBuf,
    inner: Mutex<Inner>,
    next_id: AtomicU64,
}

#[derive(Default)]
struct Inner {
    config: Config,
    /// Problem from reading the config file, or from a `crew serve` that died
    /// after the page was opened. Shown once by the chooser page.
    error: Option<Problem>,
    running: Option<Running>,
}

impl Shell {
    fn stop(&self) {
        let running = self.inner.lock().ok().and_then(|mut i| i.running.take());
        if let Some(r) = running {
            r.stop();
        }
    }
}

fn load_config(path: &Path) -> (Config, Option<Problem>) {
    match std::fs::read_to_string(path) {
        Ok(text) => match serde_json::from_str(&text) {
            Ok(c) => (c, None),
            Err(e) => (
                Config::default(),
                Some(Problem::new(
                    format!(
                        "cannot parse the shell config file: {}: {e}",
                        path.display()
                    ),
                    "fix this JSON file, or delete it and pick the run location again",
                )),
            ),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Config::default(), None),
        Err(e) => (
            Config::default(),
            Some(Problem::new(
                format!("cannot read the shell config file: {}: {e}", path.display()),
                "check the permissions on this file",
            )),
        ),
    }
}

/// Writes through a temp file + rename so a crash never leaves half a file.
fn save_config(path: &Path, config: &Config) -> Result<(), Problem> {
    let fail = |e: &dyn std::fmt::Display| {
        Problem::new(
            format!(
                "cannot write the shell config file: {}: {e}",
                path.display()
            ),
            "check that the shell config directory is writable; this start still uses what you entered",
        )
    };
    let dir = path
        .parent()
        .ok_or_else(|| fail(&"the path has no parent directory"))?;
    std::fs::create_dir_all(dir).map_err(|e| fail(&e))?;
    let text = serde_json::to_string_pretty(config).map_err(|e| fail(&e))?;
    let tmp = dir.join(format!(".{CONFIG_FILE}.tmp-{}", std::process::id()));
    std::fs::write(&tmp, text).map_err(|e| fail(&e))?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        fail(&e)
    })
}

#[derive(Serialize)]
struct StateView {
    config: Config,
    distros: Vec<String>,
    windows: bool,
    home: String,
    /// The crew next to the shell, when it exists (native default).
    bundled: Option<String>,
    config_path: String,
    error: Option<Problem>,
}

fn home() -> String {
    std::env::home_dir()
        .map(|h| h.display().to_string())
        .unwrap_or_default()
}

/// `launch::bundled_crew` for this process's own executable.
fn bundled_crew() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    launch::bundled_crew(exe.to_str()?, Os::current())
}

#[tauri::command]
async fn get_state(shell: State<'_, Shell>) -> Result<StateView, Problem> {
    let distros = tauri::async_runtime::spawn_blocking(child::list_distros)
        .await
        .unwrap_or_default();
    let mut inner = shell
        .inner
        .lock()
        .map_err(|_| Problem::new("shell state is corrupted", REOPEN_HINT))?;
    Ok(StateView {
        config: inner.config.clone(),
        distros,
        windows: cfg!(windows),
        home: home(),
        bundled: bundled_crew().filter(|b| Path::new(b).is_file()),
        config_path: shell.config_path.display().to_string(),
        error: inner.error.take(),
    })
}

#[tauri::command]
async fn start(
    app: AppHandle,
    location: Location,
    crew: String,
    workdir: String,
) -> Result<(), Problem> {
    tauri::async_runtime::spawn_blocking(move || start_blocking(&app, location, crew, workdir))
        .await
        .map_err(|e| Problem::new(format!("cannot start the task: {e}"), REOPEN_HINT))?
}

fn start_blocking(
    app: &AppHandle,
    location: Location,
    crew: String,
    workdir: String,
) -> Result<(), Problem> {
    let shell = app.state::<Shell>();
    shell.stop();
    if let Location::Wsl { distro } = &location {
        launch::check_distro(distro, &child::list_distros())?;
    }
    let os = Os::current();
    // An empty crew path means 「自动」; a typed one is pinned (PLAN §4.12).
    let mut typed = launch::clean_path(&crew);
    if location == Location::Native && !typed.is_empty() {
        typed = launch::resolve_native_exe(&typed, os, |p| Path::new(p).is_file());
    }
    let mut workdir = launch::clean_path(&workdir);
    if workdir.is_empty() {
        workdir = launch::default_workdir(&location, &home());
    }
    let mut spot = shell
        .inner
        .lock()
        .map_err(|_| Problem::new("shell state is corrupted", REOPEN_HINT))?
        .config
        .spot(&location);
    spot.apply_input(&typed, &workdir);

    let resolved = match launch::check_workdir(&location, &spot.workdir, os) {
        Err(p) => Err(p),
        Ok(()) => {
            let (r, cache) = launch::resolve_crew(
                &location,
                &spot,
                bundled_crew().as_deref(),
                os,
                |p| Path::new(p).is_file(),
                |exe, path| child::check_crew(&location, exe, &workdir, path),
                || match &location {
                    Location::Wsl { distro } => child::probe_wsl(distro),
                    Location::Native => Ok(launch::Probe::default()),
                },
            );
            spot.found = cache.found;
            spot.path = cache.path;
            r
        }
    };
    // Saved whatever the outcome, so a wrong path is still shown next time.
    let save_result = {
        let mut inner = shell
            .inner
            .lock()
            .map_err(|_| Problem::new("shell state is corrupted", REOPEN_HINT))?;
        inner.config.remember(&location, spot.clone());
        save_config(&shell.config_path, &inner.config)
    };
    if let Err(p) = save_result {
        eprintln!("crew-desktop: {}\nhint: {}", p.message, p.hint);
    }
    let resolved = resolved?;
    eprintln!(
        "crew-desktop: using {} ({:?})",
        resolved.exe, resolved.source
    );
    if matches!(location, Location::Wsl { .. }) && resolved.path.is_empty() {
        eprintln!(
            "crew-desktop: no login shell PATH, so crew serve only has the default wsl.exe PATH\nhint: when hc or an agent lives under ~/.local/bin, the web page reports it as missing; check that the login shell starts within 10 seconds, or point CREW_HC at hc"
        );
    }

    let id = shell.next_id.fetch_add(1, Ordering::Relaxed);
    let running = child::start(
        &location,
        &resolved.exe,
        &spot.workdir,
        &resolved.path,
        id,
        resolved.exit_on_stdin_close,
    )?;
    let url = Url::parse(&running.url)
        .map_err(|e| Problem::new(format!("unexpected address: {e}"), "check crew is crew-rs"))?;
    if let Ok(mut inner) = shell.inner.lock() {
        inner.running = Some(running);
    }
    let title = match &location {
        Location::Native => "crew".to_string(),
        Location::Wsl { distro } => format!("crew (WSL: {distro})"),
    };
    open_crew_window(app, url, &title).inspect_err(|_| shell.stop())?;
    watch(app.clone(), id);
    Ok(())
}

/// Opens the crew serve page in its own window, then closes the chooser.
///
/// A fresh window, not a navigation of the chooser: crew serve swaps the
/// `?token=` for a `SameSite=Strict` cookie and redirects to `/`, and WebKit
/// treats a navigation started from the local `tauri://` page as cross-site,
/// so the cookie would be withheld and the page would answer 401. A first
/// load has no initiator. It also keeps the remote page in a window that no
/// capability mentions.
fn open_crew_window(app: &AppHandle, url: Url, title: &str) -> Result<(), Problem> {
    if let Some(old) = app.get_webview_window(CREW) {
        let _ = old.destroy();
    }
    let mut builder = WebviewWindowBuilder::new(app, CREW, WebviewUrl::External(url))
        .title(title)
        .inner_size(1200.0, 800.0)
        .min_inner_size(640.0, 420.0);
    if let Some(icon) = app.default_window_icon() {
        builder = builder
            .icon(icon.clone())
            .map_err(|e| Problem::new(format!("invalid window icon: {e}"), "rebuild the shell"))?;
    }
    builder
        .build()
        .map_err(|e| Problem::new(format!("cannot open the window: {e}"), REOPEN_HINT))?;
    if let Some(chooser) = app.get_webview_window(MAIN) {
        let _ = chooser.destroy();
    }
    Ok(())
}

/// Brings back the local chooser window (and closes the crew window).
fn show_chooser(app: &AppHandle, choose: bool) {
    let window = match app.get_webview_window(MAIN) {
        Some(w) => Some(w),
        None => app
            .config()
            .app
            .windows
            .iter()
            .find(|w| w.label == MAIN)
            .and_then(|conf| {
                let mut conf = conf.clone();
                if choose {
                    conf.url = WebviewUrl::App("index.html?choose=1".into());
                }
                WebviewWindowBuilder::from_config(app, &conf)
                    .and_then(|b| b.build())
                    .inspect_err(|e| {
                        eprintln!(
                            "crew-desktop: cannot open the chooser window: {e}\nhint: {REOPEN_HINT}"
                        )
                    })
                    .ok()
            }),
    };
    if let Some(w) = window {
        let _ = w.show();
        let _ = w.set_focus();
    }
    if let Some(crew) = app.get_webview_window(CREW) {
        let _ = crew.destroy();
    }
}

/// Notices a `crew serve` that dies while its page is open and brings the
/// chooser back with the reason instead of leaving a dead page.
fn watch(app: AppHandle, id: u64) {
    thread::spawn(move || {
        loop {
            thread::sleep(Duration::from_millis(500));
            let shell = app.state::<Shell>();
            let Ok(mut inner) = shell.inner.lock() else {
                return;
            };
            let Some(running) = inner.running.as_mut() else {
                return;
            };
            if running.id != id {
                return;
            }
            if let Some(status) = running.exited() {
                let tail = running.stderr_tail();
                inner.running = None;
                inner.error = Some(
                    Problem::new(
                        format!("crew serve exited ({status})"),
                        "read the stderr below, fix it, then press Start to try again",
                    )
                    .with_stderr(tail),
                );
                drop(inner);
                show_chooser(&app, false);
                return;
            }
        }
    });
}

fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let choose = MenuItem::with_id(app, "choose", "Switch location", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&choose, &quit])?;
    let mut tray = TrayIconBuilder::with_id("crew")
        .tooltip("crew")
        .menu(&menu)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "choose" => {
                app.state::<Shell>().stop();
                show_chooser(app, true);
            }
            "quit" => app.exit(0),
            _ => {}
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

/// A release build has no console (`windows_subsystem`), so stderr is lost;
/// a startup failure (typically no WebView2 runtime) is shown in a message box.
#[cfg(windows)]
fn alert(text: &str) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(
            hwnd: *mut std::ffi::c_void,
            text: *const u16,
            caption: *const u16,
            kind: u32,
        ) -> i32;
    }
    let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (text, caption) = (wide(text), wide("crew"));
    const MB_ICONERROR: u32 = 0x10;
    // SAFETY: both buffers are NUL-terminated UTF-16 that outlive the call,
    // and a null owner window is allowed.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            caption.as_ptr(),
            MB_ICONERROR,
        );
    }
}

#[cfg(not(windows))]
fn alert(_text: &str) {}

fn main() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            let w = app
                .get_webview_window(CREW)
                .or_else(|| app.get_webview_window(MAIN));
            if let Some(w) = w {
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
            }
        }))
        .invoke_handler(tauri::generate_handler![get_state, start])
        .setup(|app| {
            let dir = app.path().app_config_dir()?;
            let config_path = dir.join(CONFIG_FILE);
            let (config, error) = load_config(&config_path);
            app.manage(Shell {
                config_path,
                inner: Mutex::new(Inner {
                    config,
                    error,
                    running: None,
                }),
                next_id: AtomicU64::new(1),
            });
            if let Err(e) = setup_tray(app.handle()) {
                // A missing tray (e.g. no StatusNotifier host) must not stop the window.
                eprintln!("crew-desktop: the tray is unavailable: {e}\nhint: closing the window quits the shell");
            }
            Ok(())
        })
        .build(tauri::generate_context!());
    let app = match app {
        Ok(a) => a,
        Err(e) => {
            let text = format!(
                "the crew desktop shell failed to start: {e}\nhint: on Windows, check that the WebView2 runtime is installed (https://developer.microsoft.com/microsoft-edge/webview2/); on Linux, check that webkit2gtk-4.1 is installed"
            );
            eprintln!("crew-desktop: {text}");
            alert(&text);
            std::process::exit(1);
        }
    };
    app.run(|app, event| {
        if let RunEvent::Exit = event {
            app.state::<Shell>().stop();
        }
    });
}
