//! crew desktop shell (DESIGN 15, PLAN §4.12): pick where to run, start
//! `crew serve --port 0 --no-open`, open the printed address in the window.
//! Closing the window hides it to the tray; the tray's Quit (or closing the
//! window when there is no tray) stops the child. No business logic lives here.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod browser;
mod child;
mod launch;
mod page;
mod tray;

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::webview::{Cookie, NewWindowResponse, PageLoadEvent};
use tauri::{
    AppHandle, Manager, RunEvent, State, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    WindowEvent,
};

use child::Running;
use launch::{Config, Location, Os, Problem};
use tray::{OnClose, Reopen, TrayTexts};

const MAIN: &str = "main";
/// The one recovery step the chooser page also offers (`asProblem` in
/// `desktop/ui/src/tauri.ts`). Closing the window only hides it while there
/// is a tray, so the sentence names both ways of quitting.
const REOPEN_HINT: &str = "quit crew from the tray menu (or close the window if there is no tray icon), then open it again";

/// Set while the crew window is being replaced after a restart. The window
/// list is empty for a moment, and the shell must not read that as the user
/// closing everything.
static RESTARTING: AtomicBool = AtomicBool::new(false);
/// The window showing the crew serve page; no capability lists it.
const CREW: &str = "crew";
const CONFIG_FILE: &str = "config.json";
/// How long a start from the saved choice may run with no window before the
/// chooser shows its 「正在启动…」: a fast start shows only the crew window,
/// a slow one (a cold WSL distro) must not look like the app did nothing.
const QUIET_START: Duration = Duration::from_millis(1000);

struct Shell {
    config_path: PathBuf,
    inner: Mutex<Inner>,
    /// Held while a background thread opens, shows or reloads a window, so
    /// the delayed 「正在启动…」 and the crew window cannot overtake each other
    /// (a chooser popping up after the crew window opened would never close).
    /// Never taken on the main thread: building a window waits for it.
    windows: Mutex<()>,
    next_id: AtomicU64,
    tray: Mutex<Tray>,
    /// Set once the tray icon is built. Its own flag rather than `Tray`'s
    /// lock: the close handler runs on the main thread, and a thread holding
    /// that lock may be waiting for the main thread to change a menu text.
    has_tray: AtomicBool,
}

/// The tray's menu items, in menu order.
struct TrayItems {
    open: MenuItem<tauri::Wry>,
    quit: MenuItem<tauri::Wry>,
}

/// What the tray shows and what it can switch to (proposal §3.3.1).
#[derive(Default)]
struct Tray {
    /// The menu items; `None` when the platform has no tray.
    items: Option<TrayItems>,
    /// Every translation the chooser page sent; empty until it does.
    texts: tray::Table,
    /// The language the items were last set for.
    lang: Option<String>,
}

impl Tray {
    /// Shows `lang`'s texts (English when the table lacks it).
    fn show(&mut self, lang: &str) {
        self.lang = Some(lang.to_string());
        let TrayTexts { open, quit } = tray::pick(&self.texts, Some(lang));
        if let Some(items) = &self.items {
            for (item, text) in [(&items.open, open), (&items.quit, quit)] {
                if let Err(e) = item.set_text(tray::menu_label(&text)) {
                    eprintln!(
                        "crew-desktop: cannot change the tray menu text: {e}\nhint: the tray keeps its previous language until the next page load"
                    );
                }
            }
        }
    }
}

/// What a `crew serve` that died can be started again with (W5): the same
/// resolved binary, working directory, login PATH and session.
#[derive(Clone)]
struct Restart {
    location: Location,
    crew: String,
    workdir: String,
    path: String,
    env: Vec<(String, String)>,
    exit_on_stdin_close: bool,
}

struct Inner {
    config: Config,
    /// Problem from reading the config file, or from a `crew serve` that died
    /// after the page was opened. Shown once by the chooser page.
    error: Option<Problem>,
    running: Option<Running>,
    /// A start from the saved choice whose crew window is not open yet; the
    /// chooser shows its progress instead of the form while it is set.
    starting: Option<(u64, Location)>,
    /// Set for a WSL start: how to bring `crew serve` back by itself.
    restart: Option<Restart>,
}

impl Shell {
    fn stop(&self) {
        let running = self.inner.lock().ok().and_then(|mut i| i.running.take());
        if let Some(r) = running {
            r.stop();
        }
    }

    /// Ends start `id`; `false` when it was cancelled (or already ended).
    fn finish_start(&self, id: u64) -> bool {
        let Ok(mut inner) = self.inner.lock() else {
            return false;
        };
        if inner.starting.as_ref().is_some_and(|(s, _)| *s == id) {
            inner.starting = None;
            return true;
        }
        false
    }

    fn is_starting(&self, id: u64) -> bool {
        self.inner
            .lock()
            .is_ok_and(|i| i.starting.as_ref().is_some_and(|(s, _)| *s == id))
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
    /// Why the last start failed (or `crew serve` died), until the next start.
    error: Option<Problem>,
    /// A start from the saved choice still running: the chooser shows only
    /// its progress, not the form.
    starting: Option<Location>,
    /// The web page's last language, for the chooser page (it cannot read
    /// the page's cookie: different origin).
    ui_lang: Option<String>,
}

fn home() -> String {
    std::env::home_dir()
        .map(|h| h.display().to_string())
        .unwrap_or_default()
}

/// `launch::bundled_crew` for this process's own executable.
/// The host's `HC_SESSION`, passed on when the shell itself runs in an
/// isolated session (W8): WSL does not inherit the host's variables, so
/// without this a shell that started inside `HC_SESSION=crew-x` would serve
/// the default session instead.
fn session_env() -> Vec<(String, String)> {
    match std::env::var("HC_SESSION") {
        Ok(raw) => launch::usable_session(&raw)
            .map(|v| vec![("HC_SESSION".to_string(), v)])
            .unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

fn bundled_crew() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    launch::bundled_crew(exe.to_str()?, Os::current())
}

#[tauri::command]
async fn get_state(shell: State<'_, Shell>) -> Result<StateView, Problem> {
    let listing = tauri::async_runtime::spawn_blocking(child::list_distros_within)
        .await
        .unwrap_or_else(|e| {
            Err(Problem::new(
                format!("cannot ask WSL for its distributions: {e}"),
                REOPEN_HINT,
            ))
        });
    let distros = listing.clone().unwrap_or_default();
    let inner = shell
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
        // Kept, not taken: the page can be reloaded to show it (a failed
        // start from the saved choice), and the next start clears it. A WSL
        // that does not answer takes that slot rather than leaving the
        // chooser loading forever (W4).
        error: inner.error.clone().or_else(|| listing.err()),
        starting: inner.starting.as_ref().map(|(_, loc)| loc.clone()),
        ui_lang: inner.config.ui_lang.clone(),
    })
}

/// The chooser page hands over the tray translations of every language it
/// has, because later language switches happen in the remote page, which
/// has no IPC (proposal §3.3.1). `lang` is the chooser's own language.
#[tauri::command]
async fn set_tray_texts(
    shell: State<'_, Shell>,
    lang: String,
    texts: tray::Table,
) -> Result<(), Problem> {
    tray::validate(&lang, &texts)?;
    let mut tray = shell
        .tray
        .lock()
        .map_err(|_| Problem::new("shell state is corrupted", REOPEN_HINT))?;
    tray.texts = texts;
    tray.show(&lang);
    Ok(())
}

#[tauri::command]
async fn start(
    app: AppHandle,
    location: Location,
    crew: String,
    workdir: String,
) -> Result<(), Problem> {
    tauri::async_runtime::spawn_blocking(move || {
        start_blocking(&app, location, crew, workdir, None)
    })
    .await
    .map_err(|e| Problem::new(format!("cannot start the task: {e}"), REOPEN_HINT))?
}

/// Starts the saved choice with no window showing, so the user sees only
/// the crew window; the chooser appears after [`QUIET_START`] with the
/// progress, or at once with the reason when the start fails.
fn start_saved(app: AppHandle, id: u64, location: Location, crew: String, workdir: String) {
    let timer = app.clone();
    thread::spawn(move || {
        thread::sleep(QUIET_START);
        let shell = timer.state::<Shell>();
        let Ok(_windows) = shell.windows.lock() else {
            return;
        };
        if shell.is_starting(id) {
            show_chooser(&timer, false);
        }
    });
    thread::spawn(move || {
        let Err(p) = start_blocking(&app, location, crew, workdir, Some(id)) else {
            return;
        };
        eprintln!("crew-desktop: {}\nhint: {}", p.message, p.hint);
        let shell = app.state::<Shell>();
        let Ok(_windows) = shell.windows.lock() else {
            return;
        };
        if !shell.finish_start(id) {
            return;
        }
        if let Ok(mut inner) = shell.inner.lock() {
            inner.error = Some(p);
        }
        // A chooser already showing the progress read its state before the
        // failure; reloading makes it read the reason.
        if let Some(w) = app.get_webview_window(MAIN) {
            let _ = w.reload();
        }
        show_chooser(&app, false);
    });
}

/// When a WSL start fails, a distro that is no longer installed is the more
/// useful reason. Listed only on failure: `wsl.exe -l` costs about 0.1 s.
fn explain_wsl(location: &Location, p: Problem) -> Problem {
    match location {
        Location::Wsl { distro } => launch::check_distro(distro, &child::list_distros())
            .err()
            .unwrap_or(p),
        Location::Native => p,
    }
}

/// `auto` is the id of a start from the saved choice ([`start_saved`]).
fn start_blocking(
    app: &AppHandle,
    location: Location,
    crew: String,
    workdir: String,
    auto: Option<u64>,
) -> Result<(), Problem> {
    let shell = app.state::<Shell>();
    shell.stop();
    if let Ok(mut inner) = shell.inner.lock() {
        inner.error = None;
    }
    if let Location::Wsl { distro } = &location {
        launch::check_distro_name(distro)?;
        // A cold Windows boot has no distro running yet: starting it here,
        // with its own 60 s budget, keeps the 10 s address deadline for
        // `crew serve` itself (W3). The chooser shows its usual progress.
        eprintln!("crew-desktop: starting WSL ({distro})");
        child::prewarm(distro).map_err(|p| explain_wsl(&location, p))?;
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
    // A distro that is gone gets no config entry.
    let resolved = match (resolved, &location) {
        (Err(p), Location::Wsl { distro }) => {
            launch::check_distro(distro, &child::list_distros())?;
            Err(p)
        }
        (r, _) => r,
    };
    // Saved whatever the outcome, so a wrong path is still shown next time.
    // The location saved before this start says whether WSL is being left
    // (D3: only the switch away from WSL stops the keep-awake client).
    let (previous_last, save_result) = {
        let mut inner = shell
            .inner
            .lock()
            .map_err(|_| Problem::new("shell state is corrupted", REOPEN_HINT))?;
        let previous_last = inner.config.last.clone();
        inner.config.remember(&location, spot.clone());
        (
            previous_last,
            save_config(&shell.config_path, &inner.config),
        )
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

    let env = session_env();
    let id = shell.next_id.fetch_add(1, Ordering::Relaxed);
    let running = child::start(
        &location,
        &resolved.exe,
        &spot.workdir,
        &resolved.path,
        &env,
        id,
        resolved.exit_on_stdin_close,
    )
    .map_err(|p| explain_wsl(&location, p))?;
    let url = Url::parse(&running.url)
        .map_err(|e| Problem::new(format!("unexpected address: {e}"), "check crew is crew-rs"))?;
    if let Ok(mut inner) = shell.inner.lock() {
        inner.running = Some(running);
        // Only WSL restarts by itself (W5); native starts stay as they were.
        inner.restart = match &location {
            Location::Wsl { .. } => Some(Restart {
                location: location.clone(),
                crew: resolved.exe.clone(),
                workdir: spot.workdir.clone(),
                path: resolved.path.clone(),
                env: env.clone(),
                exit_on_stdin_close: resolved.exit_on_stdin_close,
            }),
            Location::Native => None,
        };
    }
    match &location {
        // One keep-awake client per distro, so closing the shell does not let
        // WSL idle the distro (and hc core with it) out from under the agents
        // (W1). It outlives this process on purpose; a native start stops it.
        Location::Wsl { distro } => {
            if let Err(p) = child::ensure_keep_awake(distro) {
                eprintln!(
                    "crew-desktop: {}\nhint: closing the shell may let WSL stop the distribution after about 15 seconds and end the staff terminals; run `wsl.exe -d {distro} --exec sh -c 'tail -f /dev/null'` by hand to keep it up",
                    p.message
                );
            }
            refresh_login_path(app, &location, &resolved.path);
        }
        Location::Native => {
            if let Some(distro) = keep_awake_to_stop(previous_last.as_ref(), &location) {
                stop_keep_awake(&distro);
            }
        }
    }
    let title = match &location {
        Location::Native => "crew".to_string(),
        Location::Wsl { distro } => format!("crew (WSL: {distro})"),
    };
    let opened = {
        let _windows = shell
            .windows
            .lock()
            .map_err(|_| Problem::new("shell state is corrupted", REOPEN_HINT))?;
        // Ended only once the window is open, so a failure still reaches
        // `start_saved`'s error path.
        open_crew_window(app, url, &title, &location, true)
            .inspect(|()| auto.into_iter().for_each(|a| _ = shell.finish_start(a)))
    };
    opened.inspect_err(|_| shell.stop())?;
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
///
/// The page learns `location` and the switch address from [`page::script`],
/// and switches by navigating there ([`page::is_switch`]); see `page`.
/// Links out of the page open in the system browser, never in this window
/// ([`page::navigation`], [`page::new_window`]).
fn open_crew_window(
    app: &AppHandle,
    url: Url,
    title: &str,
    location: &Location,
    visible: bool,
) -> Result<(), Problem> {
    if let Some(old) = app.get_webview_window(CREW) {
        let _ = old.destroy();
    }
    // The page changes its title whenever it switches language, so a title
    // change or a finished load is the cue to re-read `crew-lang`.
    let restored = AtomicBool::new(false);
    let script = page::script(location, &url);
    let (handle, origin) = (app.clone(), url.clone());
    let mut builder = WebviewWindowBuilder::new(app, CREW, WebviewUrl::External(url))
        // Tauri installs its own drag-and-drop handler on every webview by
        // default, to report dropped files as `DragDropEvent`s. That handler
        // replaces WebView2's on Windows and connects GTK's on Linux, and it
        // swallows the page's own HTML5 drag and drop: the workspace lets you
        // drag a sidebar row or a tab with the mouse, and without this the
        // drag never starts (user report 2026-12-01, tab drags dead in the
        // desktop app). No `DragDropEvent` is handled anywhere in this shell,
        // so nothing is lost.
        .disable_drag_drop_handler()
        .initialization_script(script)
        .on_navigation(move |target| match page::navigation(target, &origin) {
            page::Navigation::Stay => true,
            page::Navigation::Switch => {
                switch_location(&handle);
                false
            }
            page::Navigation::Browser => {
                open_in_browser(target);
                false
            }
            page::Navigation::Ignore => false,
        })
        .on_new_window(|target, _features| {
            if page::new_window(&target) {
                open_in_browser(&target);
            }
            NewWindowResponse::Deny
        })
        .title(title)
        // 2026-12-02 用户拍板：不要系统边框，标题栏与窗口按钮由网页自己画
        // （PLAN §4.12「窗口控制」）。tao 对无装饰窗口自己处理边缘缩放与
        // 最大化时的 `WM_NCCALCSIZE`，所以这里不需要额外的 window proc。
        .decorations(false)
        .inner_size(1200.0, 800.0)
        .min_inner_size(640.0, 420.0)
        // A window the user sent to the tray stays there: a serve restart in
        // the background must not pop it back up.
        .visible(visible)
        .on_document_title_changed(|window, _title| follow_page_lang(window, false))
        .on_page_load(move |window, payload| {
            if payload.event() == PageLoadEvent::Finished {
                let first = !restored.swap(true, Ordering::Relaxed);
                follow_page_lang(window, first);
            }
        });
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

/// Sends the crew window to a restarted `crew serve` (W5): the new address
/// has a new port and a new token, so the page left on the old one can only
/// fail. Navigating the old window would keep its init script bound to the
/// old origin, so the window is reopened on the new address instead.
fn follow_restart(app: &AppHandle, url: &str, location: &Location) {
    let Ok(url) = Url::parse(url) else {
        eprintln!("crew-desktop: crew serve reported an unexpected address: {url}");
        return;
    };
    let title = match location {
        Location::Native => "crew".to_string(),
        Location::Wsl { distro } => format!("crew (WSL: {distro})"),
    };
    let old = app.get_webview_window(CREW);
    let current = old.as_ref().and_then(|w| w.url().ok());
    if !page::follows_restart(current.as_ref(), &url) {
        return;
    }
    // Closing the window only hides it while there is a tray, so a restart
    // has to bring it back the way the user left it.
    let visible = old
        .as_ref()
        .and_then(|w| w.is_visible().ok())
        .unwrap_or(true);
    // A webview is destroyed on the event loop, and its label only frees up
    // once that happened, so the old window goes out first and this thread
    // waits for it before opening the new one. The shell would exit on an
    // empty window list, hence the flag.
    RESTARTING.store(true, Ordering::SeqCst);
    let closers = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(old) = closers.get_webview_window(CREW) {
            let _ = old.destroy();
        }
    });
    for _ in 0..50 {
        if app.get_webview_window(CREW).is_none() {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    let mut last = None;
    let mut opened = false;
    for _ in 0..50 {
        match open_crew_window(app, url.clone(), &title, location, visible) {
            Ok(()) => {
                opened = true;
                break;
            }
            Err(p) => {
                last = Some(p);
                thread::sleep(Duration::from_millis(100));
            }
        }
    }
    RESTARTING.store(false, Ordering::SeqCst);
    if let Some(p) = last.filter(|_| !opened) {
        eprintln!("crew-desktop: {}\nhint: {}", p.message, p.hint);
    }
}

fn open_in_browser(url: &Url) {
    if let Err(e) = browser::open(url) {
        // Only the origin: the query may carry a crew serve `?token=`.
        let site = url.origin().ascii_serialization();
        eprintln!(
            "crew-desktop: cannot open a link to {site} in the system browser: {e}\nhint: copy the link from the terminal into a browser"
        );
    }
}

/// Reads the page's `crew-lang` cookie on its own thread (on Windows,
/// reading cookies from an event handler deadlocks) and switches the tray
/// and `ui_lang` to it. Idempotent: a repeated cue reads the same cookie.
///
/// `first` is the window's first finished load: if the cookie is gone but
/// the shell remembers a language, it is written back and the page reloaded
/// once, so the page does not fall back to the system language.
fn follow_page_lang(window: WebviewWindow, first: bool) {
    thread::spawn(move || {
        let Ok(mut origin) = window.url() else {
            return;
        };
        if !matches!(origin.scheme(), "http" | "https") {
            return;
        }
        origin.set_path("/");
        origin.set_query(None);
        origin.set_fragment(None);
        let cookies = match window.cookies_for_url(origin.clone()) {
            Ok(c) => c,
            Err(e) => {
                eprintln!(
                    "crew-desktop: cannot read the page cookies: {e}\nhint: the tray keeps its current language"
                );
                return;
            }
        };
        let found = tray::lang_from_cookies(cookies.iter().map(|c| (c.name(), c.value())));
        let shell = window.state::<Shell>();
        let Some(lang) = found else {
            if first {
                restore_page_lang(&window, &shell, &origin);
            }
            return;
        };
        if let Ok(mut t) = shell.tray.lock()
            && t.lang.as_deref() != Some(lang.as_str())
        {
            t.show(&lang);
        }
        remember_ui_lang(&shell, &lang);
    });
}

fn remember_ui_lang(shell: &Shell, lang: &str) {
    let Ok(mut inner) = shell.inner.lock() else {
        return;
    };
    if inner.config.ui_lang.as_deref() == Some(lang) {
        return;
    }
    inner.config.ui_lang = Some(lang.to_string());
    if let Err(p) = save_config(&shell.config_path, &inner.config) {
        eprintln!("crew-desktop: {}\nhint: {}", p.message, p.hint);
    }
}

/// Writes the remembered `ui_lang` back as the page's cookie and reloads.
/// Runs only for the first load of a window, so it cannot loop.
fn restore_page_lang(window: &WebviewWindow, shell: &Shell, origin: &Url) {
    let Some(lang) = shell
        .inner
        .lock()
        .ok()
        .and_then(|i| i.config.ui_lang.clone())
    else {
        return;
    };
    let Some(host) = origin.host_str() else {
        return;
    };
    // Same attributes as the page's own `rememberLang` (web/src/i18n/I18nProvider.tsx).
    let cookie = Cookie::build((tray::LANG_COOKIE, lang))
        .domain(host.to_string())
        .path("/")
        .same_site(tauri::webview::cookie::SameSite::Strict)
        .max_age(tauri::webview::cookie::time::Duration::days(365))
        .build();
    let result = window.set_cookie(cookie).and_then(|()| window.reload());
    if let Err(e) = result {
        eprintln!(
            "crew-desktop: cannot restore the page language: {e}\nhint: switch the language once in the page"
        );
    }
}

/// The settings page's 「Switch location…」: stops crew serve and shows the
/// chooser's form. On its own thread under `windows`: it is called from the
/// crew window's navigation handler, and it destroys that window.
fn switch_location(app: &AppHandle) {
    let app = app.clone();
    thread::spawn(move || {
        let shell = app.state::<Shell>();
        let Ok(_windows) = shell.windows.lock() else {
            return;
        };
        shell.stop();
        show_chooser(&app, true);
    });
}

/// Brings back the local chooser window (and closes the crew window).
fn show_chooser(app: &AppHandle, choose: bool) {
    let window = match app.get_webview_window(MAIN) {
        // `choose` needs the form: an open chooser may still be showing the
        // progress of an earlier start.
        Some(w) if choose => {
            if let Ok(mut url) = w.url() {
                url.set_query(Some("choose=1"));
                let _ = w.navigate(url);
            }
            Some(w)
        }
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

/// Brings the shell's window back (the tray's 「打开窗口」, a left click on
/// the tray icon, a second launch). Runs on its own thread under `windows`,
/// like the delayed chooser, so it cannot race a crew window being opened.
fn reopen_window(app: &AppHandle) {
    let app = app.clone();
    thread::spawn(move || {
        let shell = app.state::<Shell>();
        let Ok(_windows) = shell.windows.lock() else {
            return;
        };
        let crew = app.get_webview_window(CREW);
        let chooser = app.get_webview_window(MAIN);
        let window = match tray::reopen(crew.is_some(), chooser.is_some()) {
            Reopen::Crew => crew,
            Reopen::Chooser => chooser,
            Reopen::NewChooser => {
                show_chooser(&app, false);
                return;
            }
        };
        if let Some(w) = window {
            let _ = w.unminimize();
            let _ = w.show();
            let _ = w.set_focus();
        }
    });
}

/// Probes the login shell PATH again in the background (W2) and saves what it
/// finds for the next start. The cached PATH stays in use now, so the start is
/// not delayed and a slow or broken login shell cannot block it.
fn refresh_login_path(app: &AppHandle, location: &Location, cached: &str) {
    let Location::Wsl { distro } = location else {
        return;
    };
    let (app, location, distro, cached) = (
        app.clone(),
        location.clone(),
        distro.clone(),
        cached.to_string(),
    );
    thread::spawn(move || {
        let Ok(probe) = child::probe_wsl(&distro) else {
            return;
        };
        if !launch::login_path_changed(&cached, probe.path.as_deref()) {
            return;
        }
        let Some(fresh) = probe.path else {
            return;
        };
        let shell = app.state::<Shell>();
        let saved = {
            let Ok(mut inner) = shell.inner.lock() else {
                return;
            };
            let mut spot = inner.config.spot(&location);
            spot.path = fresh;
            inner.config.remember(&location, spot);
            inner.config.clone()
        };
        if let Err(p) = save_config(&shell.config_path, &saved) {
            eprintln!("crew-desktop: {}\nhint: {}", p.message, p.hint);
            return;
        }
        eprintln!(
            "crew-desktop: the login shell PATH in {distro} changed; the next start will use it"
        );
    });
}

/// The distro whose keep-awake client a start must stop: only the switch
/// away from WSL gets here (W1, D3). `wsl.exe -d <distro> --exec` boots a
/// distro that is not running, so a native start must not walk every distro
/// the shell once tried just to find no client in them.
fn keep_awake_to_stop(previous_last: Option<&Location>, next: &Location) -> Option<String> {
    match (previous_last, next) {
        (Some(Location::Wsl { distro }), Location::Native) => Some(distro.clone()),
        _ => None,
    }
}

/// Stops crew's keep-awake client when a WSL start is replaced by a native
/// one (W1): from then on WSL may idle out like any other time.
fn stop_keep_awake(distro: &str) {
    let distro = distro.to_owned();
    thread::spawn(move || {
        if let Err(p) = child::stop_keep_awake(&distro) {
            eprintln!("crew-desktop: {}\nhint: {}", p.message, p.hint);
        }
    });
}

/// Delays before each automatic restart of `crew serve` in WSL mode (W5);
/// three failed attempts bring the chooser back with the reason.
const RESTART_DELAYS_MS: [u64; 3] = [1000, 2000, 5000];

/// How long a restarted `crew serve` has to keep running before the retry
/// count is forgotten (D4): three failures in a row still stop the retries,
/// but a serve that survived this long earns a fresh set of three.
const RESTART_STABLE: Duration = Duration::from_secs(60);

/// The retry count a restarted serve has earned back: a serve that kept
/// running for [`RESTART_STABLE`] starts over with three tries (D4), while
/// quick repeated exits still run out.
fn tries_after_uptime(tries: usize, ran: Duration) -> usize {
    if ran >= RESTART_STABLE { 0 } else { tries }
}

/// The wait before restart attempt `tries` (0-based), or `None` when the
/// shell has tried enough and should show the chooser instead.
fn restart_delay(tries: usize) -> Option<Duration> {
    RESTART_DELAYS_MS
        .get(tries)
        .map(|ms| Duration::from_millis(*ms))
}

/// Notices a `crew serve` that dies while its page is open. In WSL mode it
/// brings the child back by itself a few times — the distro may have been
/// restarted under it — and only then shows the chooser with the reason.
fn watch(app: AppHandle, first: u64) {
    let mut id = first;
    let mut tries = 0usize;
    let mut restarted = Instant::now();
    thread::spawn(move || {
        loop {
            thread::sleep(Duration::from_millis(500));
            tries = tries_after_uptime(tries, restarted.elapsed());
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
                let restart = inner.restart.clone();
                inner.running = None;
                drop(inner);
                if let (Some(delay), Some(r)) = (restart_delay(tries), restart) {
                    eprintln!("crew-desktop: crew serve exited ({status}); restarting it");
                    thread::sleep(delay);
                    tries += 1;
                    let shell = app.state::<Shell>();
                    let Ok(inner) = shell.inner.lock() else {
                        return;
                    };
                    // Someone pressed Start or switched location meanwhile.
                    if inner.running.is_some() {
                        return;
                    }
                    drop(inner);
                    let shell = app.state::<Shell>();
                    let next = shell.next_id.fetch_add(1, Ordering::Relaxed);
                    match child::start(
                        &r.location,
                        &r.crew,
                        &r.workdir,
                        &r.path,
                        &r.env,
                        next,
                        r.exit_on_stdin_close,
                    ) {
                        Ok(running) => {
                            let url = running.url.clone();
                            if let Ok(mut inner) = shell.inner.lock() {
                                if inner.running.is_some() {
                                    running.stop();
                                    return;
                                }
                                inner.running = Some(running);
                            }
                            // The new serve bound a new port and minted a new
                            // token: the window left on the old address shows
                            // a page that cannot connect (D1).
                            follow_restart(&app, &url, &r.location);
                            restarted = Instant::now();
                            id = next;
                            continue;
                        }
                        Err(p) => {
                            let shell = app.state::<Shell>();
                            if let Ok(mut inner) = shell.inner.lock() {
                                inner.error = Some(Problem::new(
                                    format!(
                                        "crew serve exited ({status}) and could not be restarted: {}",
                                        p.message
                                    ),
                                    p.hint,
                                )
                                .with_stderr(p.stderr.into_iter().chain(tail).take(20).collect()));
                            }
                            show_chooser(&app, false);
                            return;
                        }
                    }
                }
                let shell = app.state::<Shell>();
                if let Ok(mut inner) = shell.inner.lock() {
                    inner.error = Some(
                        Problem::new(
                            format!("crew serve exited ({status})"),
                            "read the stderr below, fix it, then press Start to try again",
                        )
                        .with_stderr(tail),
                    );
                }
                show_chooser(&app, false);
                return;
            }
        }
    });
}

fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    // Built-in English until the chooser page sends its translations (Q12).
    // The run location is switched from the web page's settings, not here
    // (PLAN §4.12).
    let TrayTexts { open, quit } = TrayTexts::english();
    let open = MenuItem::with_id(app, "open", open, true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", quit, true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit])?;
    if let Ok(mut t) = app.state::<Shell>().tray.lock() {
        t.items = Some(TrayItems {
            open: open.clone(),
            quit: quit.clone(),
        });
    }
    let mut tray = TrayIconBuilder::with_id("crew")
        .tooltip("crew")
        .menu(&menu)
        // Left click brings the window back, right click opens the menu
        // (Windows, macOS; Linux trays only have the menu, hence 「打开窗口」).
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|icon, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                reopen_window(icon.app_handle());
            }
        })
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => reopen_window(app),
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
            reopen_window(app);
        }))
        .on_window_event(|window, event| {
            let WindowEvent::CloseRequested { api, .. } = event else {
                return;
            };
            let has_tray = window.state::<Shell>().has_tray.load(Ordering::Relaxed);
            if tray::on_close(has_tray) == OnClose::Hide {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![get_state, start, set_tray_texts])
        .setup(|app| {
            let dir = app.path().app_config_dir()?;
            let config_path = dir.join(CONFIG_FILE);
            let (config, error) = load_config(&config_path);
            // The chooser window is not created from tauri.conf.json
            // (`create: false`): with a saved choice it would flash up
            // before the crew window replaces it.
            let saved = error.is_none().then(|| config.saved_start()).flatten();
            let id = 1;
            app.manage(Shell {
                config_path,
                inner: Mutex::new(Inner {
                    config,
                    error,
                    running: None,
                    starting: saved.as_ref().map(|(loc, _, _)| (id, loc.clone())),
                    restart: None,
                }),
                windows: Mutex::new(()),
                next_id: AtomicU64::new(id + 1),
                tray: Mutex::new(Tray::default()),
                has_tray: AtomicBool::new(false),
            });
            match setup_tray(app.handle()) {
                Ok(()) => app.state::<Shell>().has_tray.store(true, Ordering::Relaxed),
                // A missing tray (e.g. no StatusNotifier host) must not stop the window.
                Err(e) => eprintln!("crew-desktop: the tray is unavailable: {e}\nhint: closing the window quits the shell"),
            }
            match saved {
                Some((loc, crew, workdir)) => {
                    start_saved(app.handle().clone(), id, loc, crew, workdir);
                }
                None => show_chooser(app.handle(), false),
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
    app.run(|app, event| match event {
        RunEvent::ExitRequested { api, .. } if RESTARTING.load(Ordering::SeqCst) => {
            api.prevent_exit();
        }
        RunEvent::Exit => app.state::<Shell>().stop(),
        _ => {}
    });
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use std::time::Duration;

    use super::{Location, RESTART_STABLE, keep_awake_to_stop, restart_delay, tries_after_uptime};

    use serde_json::Value;

    /// W5: three attempts, 1 s then 2 s then 5 s, and no more; the fourth
    /// failure brings the chooser back with the reason.
    #[test]
    fn restart_delay_grows_to_five_seconds_and_stops_after_three() {
        let delays: Vec<u64> = (0..5)
            .map(|t| restart_delay(t).map(|d| d.as_millis() as u64).unwrap_or(0))
            .collect();
        assert_eq!(delays, vec![1000, 2000, 5000, 0, 0]);
    }

    #[test]
    fn a_serve_that_kept_running_earns_its_retries_back() {
        assert_eq!(tries_after_uptime(3, Duration::from_secs(59)), 3);
        assert_eq!(tries_after_uptime(3, RESTART_STABLE), 0);
        assert_eq!(tries_after_uptime(1, Duration::from_secs(120)), 0);
        assert_eq!(tries_after_uptime(0, Duration::ZERO), 0);
    }

    #[test]
    fn the_keep_awake_client_is_stopped_only_when_wsl_is_left() {
        let ubuntu = Location::Wsl {
            distro: "Ubuntu".into(),
        };
        assert_eq!(
            keep_awake_to_stop(Some(&ubuntu), &Location::Native),
            Some("Ubuntu".to_string())
        );
        // A native start that follows another native start boots nothing
        // (D3: `wsl.exe -d <distro> --exec` would start the distro).
        assert_eq!(
            keep_awake_to_stop(Some(&Location::Native), &Location::Native),
            None
        );
        assert_eq!(keep_awake_to_stop(None, &Location::Native), None);
        // A WSL start keeps the client running on purpose (W1).
        assert_eq!(keep_awake_to_stop(Some(&ubuntu), &ubuntu), None);
        assert_eq!(keep_awake_to_stop(Some(&Location::Native), &ubuntu), None);
    }

    /// PLAN §4.12: the local chooser window `main` gets the shell's own
    /// commands, the crew serve page gets window control and nothing else.
    #[test]
    fn capabilities_grant_the_windows_the_least_they_need() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut files: Vec<String> = std::fs::read_dir(dir.join("capabilities"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        files.sort();
        assert_eq!(
            files,
            ["crew.json", "main.json"],
            "a third capability file could grant the crew window more than window control"
        );

        let cap: Value = serde_json::from_str(include_str!("../capabilities/main.json")).unwrap();
        assert_eq!(cap["windows"], serde_json::json!(["main"]));
        assert!(cap.get("remote").is_none(), "remote pages must get no IPC");
        assert!(cap.get("webviews").is_none());
        let mut perms: Vec<&str> = cap["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p.as_str().unwrap())
            .collect();
        perms.sort_unstable();
        assert_eq!(
            perms,
            ["allow-get-state", "allow-set-tray-texts", "allow-start"]
        );

        // The crew window draws its own title bar (PLAN §4.12「窗口控制」), so
        // it needs window control and nothing else.
        let crew: Value = serde_json::from_str(include_str!("../capabilities/crew.json")).unwrap();
        assert_eq!(crew["windows"], serde_json::json!(["crew"]));
        assert!(crew.get("webviews").is_none());
        assert_eq!(
            crew["remote"]["urls"],
            serde_json::json!(["http://127.0.0.1:*"]),
            "only the loopback origin crew serve binds may use window control"
        );
        let mut perms: Vec<&str> = crew["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p.as_str().unwrap())
            .collect();
        perms.sort_unstable();
        assert_eq!(
            perms,
            [
                "core:window:allow-close",
                "core:window:allow-internal-toggle-maximize",
                "core:window:allow-is-maximized",
                "core:window:allow-minimize",
                "core:window:allow-start-dragging",
                "core:window:allow-toggle-maximize",
            ],
            "the crew window gets window control only, never a shell command"
        );

        // Capabilities can also be inlined in tauri.conf.json; there must be none.
        let conf: Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        assert!(conf["app"]["security"].get("capabilities").is_none());
    }

    /// The workspace drags rows, tabs and panes with the page's own HTML5 drag
    /// and drop (PLAN §4.26 WK5). Tauri installs a drag-and-drop handler on
    /// every webview by default and that handler swallows the page's drags —
    /// on Windows it replaces WebView2's, on Linux it connects GTK's (user
    /// report 2026-12-01: tab drags dead in the desktop app, fine in a
    /// browser). The crew window is built in code, so `tauri.conf.json` cannot
    /// turn it off for it; this guards the builder call.
    #[test]
    fn the_crew_window_leaves_html5_drag_and_drop_to_the_page() {
        let source = include_str!("main.rs");
        let start = source
            .find("fn open_crew_window")
            .expect("the crew window builder moved; update this test");
        let rest = &source[start..];
        let end = rest[1..].find("\nfn ").map_or(rest.len(), |at| at + 1);
        let builder = &rest[..end];
        assert!(
            builder.contains(".disable_drag_drop_handler()"),
            "the crew window must disable Tauri's drag-and-drop handler, or the workspace cannot drag anything"
        );
        assert!(
            builder.contains(".decorations(false)"),
            "the crew window must drop the system frame: the page draws the title bar and its buttons (PLAN §4.12「窗口控制」)"
        );
        assert!(
            builder.contains(".visible(visible)"),
            "the crew window must honour the visibility it is opened with, or a restart pops a hidden window back up"
        );
    }

    #[test]
    fn a_restart_opens_the_window_with_the_visibility_it_had() {
        let source = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/main.rs"))
            .expect("the shell source");
        let start = source
            .find("fn follow_restart")
            .expect("follow_restart moved; update this test");
        let rest = &source[start..];
        let end = rest[1..].find("\nfn ").map_or(rest.len(), |at| at + 1);
        let body = &rest[..end];
        assert!(
            body.contains("is_visible()"),
            "a restart must read the visibility of the window it replaces"
        );
        assert!(
            body.contains("open_crew_window(app, url.clone(), &title, location, visible)"),
            "a restart must pass the old visibility to the new window"
        );
    }
}
