//! crew desktop shell (DESIGN 15, PLAN §4.12, §4.31): pick where to run,
//! start `crew serve --stdio`, open the app's own crew page and carry its
//! `/api/*` requests and terminal streams to serve over the child's stdin /
//! stdout ([`backend`]). Closing the window hides it to the tray; the tray's
//! Quit (or closing the window when there is no tray) stops the child. No
//! business logic lives here: the shell moves bytes, never reads them.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod appfile;
mod appwatch;
mod backend;
mod browser;
mod child;
mod dev;
mod fonts;
mod launch;
mod migrate;
mod page;
mod reveal;
mod themedir;
mod tray;
mod update;
mod wire;

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::Value;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::webview::{NewWindowResponse, PageLoadEvent};
use tauri::{
    AppHandle, Emitter, Manager, RunEvent, State, Url, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder, WindowEvent,
};

use appfile::{AppFile, Writer};
use backend::{ApiReply, Backend, EventSink, Sink};
use child::Running;
use launch::{Cache, Location, Os, Problem, Spot};
use reveal::UiTheme;
use tray::{OnClose, Reopen, TrayTexts};

const MAIN: &str = "main";
/// The one recovery step the chooser page also offers (`asProblem` in
/// `desktop/ui/src/tauri.ts`). Closing the window only hides it while there
/// is a tray, so the sentence names both ways of quitting.
const REOPEN_HINT: &str = "quit crew from the tray menu (or close the window if there is no tray icon), then open it again";

/// The window showing the crew page (`app.html`); `capabilities/crew.json`
/// lists the commands it may call.
const CREW: &str = "crew";
/// Sent to the crew window when serve came back after a restart and passed
/// the hello check: the page refetches and reopens its terminals.
const BACKEND_RESTARTED: &str = "backend-restarted";
/// Sent to the crew window whenever [`page::Backend`] may have changed; the
/// page then asks `get_backend` (no payload, so a late event cannot carry an
/// old state).
const BACKEND_STATE: &str = "backend-state";
/// Sent to the crew window for every event serve pushes (PLAN §4.35.6); the
/// payload is the event frame's text, e.g. `{"topic":"staff"}`, unparsed.
const SERVE_EVENT: &str = "serve-event";
/// Sent to the crew window when `app.toml` changed outside the shell (PLAN
/// §4.36.5, §4.36.6); no payload: the page asks `get_app_config`. The
/// shell's own writes send nothing, the page has their view already.
const APP_CONFIG_CHANGED: &str = "app-config-changed";
/// Sent to the crew window when a scan of the `themes/` folder after the
/// watch saw something there found it different (ADR 0009 §3.9); no
/// payload: the page asks `get_themes`.
const THEMES_CHANGED: &str = "themes-changed";

struct Shell {
    /// `app.toml` (PLAN §4.36). Never held together with `inner` or `cache`
    /// (§4.36.4): a start remembers its location in `inner` first, lets go,
    /// then writes the file. Shared with the watch thread ([`appwatch`]).
    app_file: Arc<Mutex<AppFile>>,
    /// The user's theme files ([`themedir`]); its locks are its own, never
    /// held with the others. Shared with the themes watch thread.
    themes: Arc<themedir::ThemeDir>,
    cache: Mutex<CacheFile>,
    inner: Mutex<Inner>,
    /// Held while a background thread opens, shows or closes a window, so a
    /// start, a switch of location and the tray's 「打开窗口」 cannot overtake
    /// each other. Never taken on the main thread: building a window waits
    /// for it.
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

/// `cache.json` and what it holds ([`Cache`]).
struct CacheFile {
    path: PathBuf,
    cache: Cache,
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
}

struct Inner {
    /// The run locations: `[location]` of `app.toml` with the cached
    /// `found` / `path` filled in.
    config: launch::Config,
    /// Problem from reading app.toml or migrating config.json, from the last start, or from a
    /// `crew serve` that died. The crew window shows it with Retry; the
    /// chooser shows it when the user switches location from there.
    error: Option<Problem>,
    running: Option<Running>,
    /// A start in flight (its id and location). The crew window is already
    /// open and shows its skeleton meanwhile; clearing this cancels the start.
    starting: Option<(u64, Location)>,
    /// Set for a WSL start: how to bring `crew serve` back by itself.
    restart: Option<Restart>,
    /// Counts [`Inner::remember`]; with `recent`, a reload of `[location]`
    /// read from the file before a remember replays it on top
    /// ([`Shell::apply_location`]).
    remembered: u64,
    /// The last [`RECENT`] remembers, oldest first.
    recent: VecDeque<Remembered>,
}

/// How many remembers [`Inner`] keeps for a reload to replay. A reload's
/// read and write are microseconds apart; more than this in between does
/// not happen, and then the reload is dropped instead.
const RECENT: usize = 16;

/// A change a start or a probe made to the run locations in memory.
#[derive(Clone)]
enum Remembered {
    /// A start used this location as given.
    Start(Location, Spot),
    /// The WSL probe found a new login PATH for this location.
    LoginPath(Location, String),
}

impl Remembered {
    fn apply(&self, config: &mut launch::Config) {
        match self {
            Remembered::Start(loc, spot) => config.remember(loc, spot.clone()),
            Remembered::LoginPath(loc, path) => {
                let mut spot = config.spot(loc);
                spot.path = path.clone();
                config.remember(loc, spot);
            }
        }
    }
}

impl Inner {
    /// Records the location a start used, or a probe refreshed.
    fn remember(&mut self, change: Remembered) {
        change.apply(&mut self.config);
        self.recent.push_back(change);
        while self.recent.len() > RECENT {
            self.recent.pop_front();
        }
        self.remembered += 1;
    }

    /// What the crew page is told about serve ([`page::backend_view`]).
    fn backend_view(&self) -> page::Backend {
        let location = self
            .running
            .as_ref()
            .map(|r| r.location.clone())
            .or_else(|| self.starting.as_ref().map(|(_, l)| l.clone()))
            .or_else(|| self.restart.as_ref().map(|r| r.location.clone()))
            .or_else(|| self.config.last.clone());
        page::backend_view(
            self.running.is_some(),
            self.starting.is_some(),
            self.restart.is_some(),
            self.error.as_ref(),
            location,
        )
    }
}

impl Shell {
    /// Ends serve and whatever was about to bring it up: a start in flight
    /// sees it was cancelled, a W5 restart no longer happens.
    fn stop(&self) {
        let running = self.inner.lock().ok().and_then(|mut i| {
            i.starting = None;
            i.restart = None;
            i.running.take()
        });
        if let Some(r) = running {
            r.stop();
        }
    }

    /// The running serve's connection, or the reply the page gets instead:
    /// `restarting` while a start or a W5 restart is under way, `stopped`
    /// otherwise.
    fn backend(&self) -> Result<std::sync::Arc<Backend>, ApiReply> {
        let inner = self
            .inner
            .lock()
            .map_err(|_| ApiReply::unavailable("stopped"))?;
        match &inner.running {
            Some(r) => Ok(std::sync::Arc::clone(&r.backend)),
            None if inner.restart.is_some() || inner.starting.is_some() => {
                Err(ApiReply::unavailable("restarting"))
            }
            None => Err(ApiReply::unavailable("stopped")),
        }
    }

    /// Ends start `id` with `problem`; `false` when it was cancelled (or
    /// already ended), and then the problem is nobody's to show.
    fn fail_start(&self, id: u64, problem: Problem) -> bool {
        let Ok(mut inner) = self.inner.lock() else {
            return false;
        };
        if inner.starting.as_ref().is_some_and(|(s, _)| *s == id) {
            inner.starting = None;
            inner.error = Some(problem);
            return true;
        }
        false
    }
}

impl Shell {
    /// Writes what a start remembered for `loc`: the user's part to
    /// `app.toml`, `found` / `path` to `cache.json`. A failure only costs the
    /// next start (stderr says so); this start goes on.
    fn save_location(&self, loc: &Location, spot: &Spot) {
        if let Ok(mut file) = self.app_file.lock()
            && let Err(p) = file.write(&appfile::remember_ops(loc, spot), Writer::Shell)
        {
            eprintln!(
                "crew-desktop: the run location was not saved: {}\nhint: {}",
                p.message, p.hint
            );
        }
        self.update_cache(|c| c.note(loc, spot));
    }

    /// Changes the cache with `change` and writes it when that says it
    /// changed.
    fn update_cache(&self, change: impl FnOnce(&mut Cache) -> bool) {
        let Ok(mut file) = self.cache.lock() else {
            return;
        };
        if change(&mut file.cache)
            && let Err(p) = appfile::save_cache(&file.path, &file.cache)
        {
            eprintln!("crew-desktop: {}\nhint: {}", p.message, p.hint);
        }
    }

    /// Takes `[location]` from `app.toml` again after the watcher saw the
    /// file change (PLAN §4.36.6): the last document that parsed, with the
    /// cached `found` / `path` filled in, as at start. The three locks are
    /// taken one after another, never together (§4.36.4), so a start or a
    /// probe may remember a location in between; that is replayed on top.
    fn reload_location(&self) {
        if let Some(read) = self.read_location() {
            self.apply_location(read);
        }
    }

    /// The first half of [`Shell::reload_location`]: the remember counter,
    /// then `[location]` from the file and the cache.
    fn read_location(&self) -> Option<(u64, launch::Config)> {
        let remembered = self.inner.lock().ok()?.remembered;
        let (mut config, bad, path) = self.app_file.lock().ok().map(|f| {
            let (config, bad) = appfile::location_from(f.good_doc());
            (config, bad, f.path().display().to_string())
        })?;
        report_bad_location(&bad, &path);
        if let Ok(c) = self.cache.lock() {
            c.cache.fill(&mut config);
        }
        Some((remembered, config))
    }

    /// The second half: takes the read config, with the remembers made
    /// since the read replayed on top: a start's own write of the file is on
    /// its way, a probe's PATH only goes to the cache.
    fn apply_location(&self, (remembered, mut config): (u64, launch::Config)) {
        let Ok(mut inner) = self.inner.lock() else {
            return;
        };
        let missed = usize::try_from(inner.remembered - remembered).unwrap_or(usize::MAX);
        if missed > inner.recent.len() {
            return;
        }
        let skip = inner.recent.len() - missed;
        for change in inner.recent.iter().skip(skip) {
            change.apply(&mut config);
        }
        inner.config = config;
    }

    /// `(ui_lang, ui_theme)` for the chooser and the first frame
    /// ([`appfile::first_frame`]).
    fn ui_hints(&self) -> (Option<String>, Option<String>) {
        let hints = self
            .app_file
            .lock()
            .map(|f| appfile::ui_hints(f.good_doc()))
            .unwrap_or_default();
        let cache = self
            .cache
            .lock()
            .map(|c| c.cache.clone())
            .unwrap_or_default();
        appfile::first_frame(&hints, &cache)
    }
}

#[derive(Serialize)]
struct StateView {
    config: launch::Config,
    distros: Vec<String>,
    windows: bool,
    home: String,
    /// The crew next to the shell, when it exists (native default).
    bundled: Option<String>,
    /// `app.toml`, shown under 「高级」.
    config_path: String,
    /// Why the last start failed (or `crew serve` died), until the next start.
    error: Option<Problem>,
    /// The chooser's language: `ui.lang` of `app.toml`, else what the crew
    /// page last showed (`set_ui_lang`, `cache.json`).
    ui_lang: Option<String>,
    /// The chooser's theme: `ui.theme` when it is `dark` / `light`, else what
    /// the crew page last showed (`set_ui_theme`); the chooser paints in it
    /// instead of guessing from `prefers-color-scheme` ([`reveal`]).
    ui_theme: Option<String>,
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
    let mut env = match std::env::var("HC_SESSION") {
        Ok(raw) => launch::usable_session(&raw)
            .map(|v| vec![("HC_SESSION".to_string(), v)])
            .unwrap_or_default(),
        Err(_) => Vec::new(),
    };
    // Development builds only: keep crew serve off the real ~/.crew ([`dev`]).
    if let Some(home) = dev::crew_home() {
        env.push(("CREW_HOME".to_string(), home));
    }
    env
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
    let (ui_lang, ui_theme) = shell.ui_hints();
    let config_path = shell
        .app_file
        .lock()
        .map(|f| f.path().display().to_string())
        .unwrap_or_default();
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
        config_path,
        // Kept, not taken: the page can be reloaded to show it (a failed
        // start from the saved choice), and the next start clears it. A WSL
        // that does not answer takes that slot rather than leaving the
        // chooser loading forever (W4).
        error: inner.error.clone().or_else(|| listing.err()),
        ui_lang,
        ui_theme,
    })
}

/// The chooser page hands over the tray translations of every language it
/// has; the crew page later only says which language it switched to
/// ([`set_ui_lang`]). `lang` is the chooser's own language.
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

/// The crew page's terminal channels: output as raw bytes (an `ArrayBuffer`
/// in the page), events as JSON (PLAN §4.31.1).
struct PageSink {
    data: Channel<InvokeResponseBody>,
    events: Channel<Value>,
}

impl Sink for PageSink {
    fn data(&self, bytes: Vec<u8>) {
        let _ = self.data.send(InvokeResponseBody::Raw(bytes));
    }

    fn event(&self, event: Value) {
        let _ = self.events.send(event);
    }
}

/// Carries one `/api/*` request of the crew page to serve (PLAN §4.31.1).
/// Every outcome, the shell's own refusals included, is a normal reply.
#[tauri::command]
async fn api(
    shell: State<'_, Shell>,
    method: String,
    path: String,
    body: Option<String>,
    if_match: Option<String>,
) -> Result<ApiReply, ()> {
    let backend = match shell.backend() {
        Ok(b) => b,
        Err(reply) => return Ok(reply),
    };
    Ok(
        tauri::async_runtime::spawn_blocking(move || backend.api(&method, &path, body, if_match))
            .await
            .unwrap_or_else(|e| {
                ApiReply::made_up(
                    500,
                    &format!("the shell could not carry the request: {e}"),
                    REOPEN_HINT,
                    serde_json::json!({}),
                )
            }),
    )
}

#[tauri::command]
fn term_open(
    shell: State<'_, Shell>,
    path: String,
    on_data: Channel<InvokeResponseBody>,
    on_event: Channel<Value>,
) -> u32 {
    let sink = std::sync::Arc::new(PageSink {
        data: on_data,
        events: on_event,
    });
    match shell.backend() {
        Ok(backend) => backend.term_open(&path, sink),
        Err(_) => {
            sink.event(
                serde_json::json!({ "type": "closed", "code": 1012, "reason": "backend-stopped" }),
            );
            0
        }
    }
}

#[tauri::command]
fn term_input(shell: State<'_, Shell>, id: u32, data: Vec<u8>) {
    if let Ok(backend) = shell.backend() {
        backend.term_input(id, &data);
    }
}

#[tauri::command]
fn term_text(shell: State<'_, Shell>, id: u32, text: String) {
    if let Ok(backend) = shell.backend() {
        backend.term_text(id, &text);
    }
}

#[tauri::command]
fn term_ack(shell: State<'_, Shell>, id: u32, bytes: u32) {
    if let Ok(backend) = shell.backend() {
        backend.term_ack(id, bytes);
    }
}

/// Unknown or already ended ids are fine (PLAN §4.31.1).
#[tauri::command]
fn term_close(shell: State<'_, Shell>, id: u32) {
    if let Ok(backend) = shell.backend() {
        backend.term_close(id);
    }
}

/// Download and start the app installer (ADR 0012 §3.7).
#[tauri::command]
async fn update_app(app: AppHandle, version: String) -> Result<(), Problem> {
    tauri::async_runtime::spawn_blocking(move || {
        update::run(&version)?;
        app.exit(0);
        Ok(())
    })
    .await
    .map_err(|e| {
        Problem::new(
            format!("could not run the update: {e}"),
            "try again, or install the app from the release page",
        )
    })?
}

/// Where serve runs and what it said hello with, plus the old page's
/// preferences for a one-time move to localStorage (PLAN §4.31.1).
#[tauri::command]
async fn get_desktop(
    shell: State<'_, Shell>,
    window: tauri::WebviewWindow,
) -> Result<page::Desktop, Problem> {
    // Answered before serve is up too: the crew window opens first and
    // shows its skeleton (PLAN §4.12「启动」); `api` / `build` come later.
    let (location, hello) = {
        let inner = shell
            .inner
            .lock()
            .map_err(|_| Problem::new("shell state is corrupted", REOPEN_HINT))?;
        let hello = inner.running.as_ref().map(|r| r.hello.clone());
        let location = match inner.backend_view() {
            page::Backend::Connecting { location, .. }
            | page::Backend::Ready { location }
            | page::Backend::Failed { location, .. } => location,
        };
        (location.unwrap_or(Location::Native), hello)
    };
    // Off the main thread: reading cookies from an event handler deadlocks on
    // Windows.
    let legacy_cookie = tauri::async_runtime::spawn_blocking(move || {
        let url = Url::parse(page::LEGACY_ORIGIN).ok()?;
        let cookies = window.cookies_for_url(url).ok()?;
        page::legacy_cookie(cookies.iter().map(|c| (c.name(), c.value())))
    })
    .await
    .ok()
    .flatten();
    Ok(page::Desktop {
        location,
        frame: "custom",
        api: hello.as_ref().map(|h| h.api),
        build: hello.map(|h| h.build),
        legacy_cookie,
        app_version: env!("CARGO_PKG_VERSION"),
        app_updatable: update::is_app_updatable(),
    })
}

/// Where the connection to serve stands ([`page::Backend`]); asked on load
/// and after every `backend-state` event.
#[tauri::command]
fn get_backend(shell: State<'_, Shell>) -> Result<page::Backend, Problem> {
    shell
        .inner
        .lock()
        .map(|inner| inner.backend_view())
        .map_err(|_| Problem::new("shell state is corrupted", REOPEN_HINT))
}

/// The crew window's Retry after a failed start or a serve that died:
/// starts the saved choice again in the same window.
#[tauri::command]
async fn retry_start(app: AppHandle) -> Result<(), Problem> {
    tauri::async_runtime::spawn_blocking(move || {
        let saved = app
            .state::<Shell>()
            .inner
            .lock()
            .map_err(|_| Problem::new("shell state is corrupted", REOPEN_HINT))?
            .config
            .saved_start();
        let Some((location, crew, workdir)) = saved else {
            return Err(Problem::new(
                "no run location is saved",
                "press Switch WSL environment… and pick one",
            ));
        };
        launch(&app, location, crew, workdir)
    })
    .await
    .map_err(|e| Problem::new(format!("cannot start the task: {e}"), REOPEN_HINT))?
}

#[tauri::command]
fn switch_location(app: AppHandle) {
    switch_location_now(&app);
}

/// The crew page switched language: the tray follows, and the language is
/// kept in `cache.json` (`ui_lang_seen`) for the chooser and the next start.
#[tauri::command]
fn set_ui_lang(shell: State<'_, Shell>, lang: String) -> Result<(), Problem> {
    tray::check_lang(&lang)?;
    if let Ok(mut t) = shell.tray.lock()
        && t.lang.as_deref() != Some(lang.as_str())
    {
        t.show(&lang);
    }
    remember_ui_lang(&shell, &lang);
    Ok(())
}

/// The font families installed here, for the settings page's font pickers
/// ([`fonts`]). Off the main thread: the first call runs a system tool.
#[tauri::command]
async fn list_fonts() -> Vec<String> {
    tauri::async_runtime::spawn_blocking(fonts::installed)
        .await
        .unwrap_or_default()
}

/// The crew page has rendered its first screen: show its window now
/// ([`reveal`]). Called once per page load; a window already shown, or one
/// started in the tray, stays as it is.
#[tauri::command]
fn page_ready(window: WebviewWindow, reveals: State<'_, Reveals>) {
    let waiting = reveals
        .0
        .lock()
        .ok()
        .and_then(|map| map.get(window.label()).cloned());
    if let Some(reveal) = waiting {
        show_once(&window, &reveal);
    }
}

/// The crew page's theme changed (or it started): the crew window's
/// background follows at once, and the theme is kept in `cache.json`
/// (`ui_theme_seen`) so the next start opens the window in that colour
/// before the page has painted ([`reveal`]).
#[tauri::command]
fn set_ui_theme(app: AppHandle, shell: State<'_, Shell>, theme: String) -> Result<(), Problem> {
    let Some(parsed) = UiTheme::parse(&theme) else {
        return Err(Problem::new(
            format!("set_ui_theme: unknown theme {theme:?}"),
            "the crew page sends dark or light; reinstall the app if this keeps happening",
        ));
    };
    if let Some(w) = app.get_webview_window(CREW) {
        let _ = w.set_background_color(Some(reveal::crew_background(parsed)));
    }
    shell.update_cache(|c| {
        let tag = Some(parsed.tag().to_string());
        let changed = c.ui_theme_seen != tag;
        c.ui_theme_seen = tag;
        changed
    });
    Ok(())
}

/// `app.toml` as the crew page reads it (PLAN §4.36.5): the page alone
/// interprets the fields.
#[tauri::command]
fn get_app_config(shell: State<'_, Shell>) -> Result<appfile::View, Problem> {
    shell
        .app_file
        .lock()
        .map(|f| f.view())
        .map_err(|_| Problem::new("shell state is corrupted", REOPEN_HINT))
}

/// The theme files in the app's `themes/` folder, as text the shell has
/// not looked into (ADR 0009 §3.9). Off the main thread: it reads up to
/// 8 MiB and may wait 100 ms to read a locked file again.
#[tauri::command]
async fn get_themes(shell: State<'_, Shell>) -> Result<themedir::View, Problem> {
    let themes = Arc::clone(&shell.themes);
    tauri::async_runtime::spawn_blocking(move || themes.refresh())
        .await
        .map_err(|e| Problem::new(format!("cannot start the task: {e}"), REOPEN_HINT))?
        .map(|r| r.view)
        .map_err(|e| Problem::new(e, REOPEN_HINT))
}

/// The crew page changes keys of `app.toml` (never `[location]`); the reply
/// is the view after the write. A batch that breaks a rule, or a file with a
/// syntax error, is refused with nothing written. Off the main thread: the
/// write fsyncs, which on a slow or redirected `%APPDATA%` would stall the
/// window. The page keeps at most one call in flight (PLAN §4.36.6), so
/// calls cannot overtake each other.
///
/// `set_ui_lang` and `set_ui_theme` stay synchronous although they write
/// `cache.json`: they write only when the value changed (page start, the
/// user switching), and run in order on the main thread, so two quick
/// switches can never leave the older one in the cache.
#[tauri::command]
async fn set_app_config(app: AppHandle, ops: Value) -> Result<appfile::View, Problem> {
    let ops = appfile::ops_from_json(&ops)?;
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<Shell>()
            .app_file
            .lock()
            .map_err(|_| Problem::new("shell state is corrupted", REOPEN_HINT))?
            .write(&ops, Writer::Page)
    })
    .await
    .map_err(|e| Problem::new(format!("cannot start the task: {e}"), REOPEN_HINT))?
}

/// The chooser's Start: opens the crew window at once (its skeleton) and
/// connects in the background; a failure shows in the crew window.
#[tauri::command]
async fn start(
    app: AppHandle,
    location: Location,
    crew: String,
    workdir: String,
) -> Result<(), Problem> {
    tauri::async_runtime::spawn_blocking(move || launch(&app, location, crew, workdir))
        .await
        .map_err(|e| Problem::new(format!("cannot start the task: {e}"), REOPEN_HINT))?
}

/// Starts serve at `location` behind the crew window: the window opens now
/// (hidden until its page has painted the skeleton, [`reveal`]) and the page
/// follows [`page::Backend`] until serve is ready or the start failed. Only
/// opening the window can fail here; the start's own failures go to the page.
/// Runs off the main thread: it waits for `windows`.
fn launch(
    app: &AppHandle,
    location: Location,
    crew: String,
    workdir: String,
) -> Result<(), Problem> {
    let shell = app.state::<Shell>();
    let _windows = shell
        .windows
        .lock()
        .map_err(|_| Problem::new("shell state is corrupted", REOPEN_HINT))?;
    shell.stop();
    let id = shell.next_id.fetch_add(1, Ordering::Relaxed);
    if let Ok(mut inner) = shell.inner.lock() {
        inner.error = None;
        inner.starting = Some((id, location.clone()));
    }
    let title = match &location {
        Location::Native => "crew".to_string(),
        Location::Wsl { distro } => format!("crew (WSL: {distro})"),
    };
    match app.get_webview_window(CREW) {
        Some(w) => {
            let _ = w.set_title(&title);
            tell_page(app);
        }
        None => {
            if let Err(p) = open_crew_window(app, &title, true) {
                if let Ok(mut inner) = shell.inner.lock() {
                    inner.starting = None;
                }
                return Err(p);
            }
        }
    }
    let app = app.clone();
    thread::spawn(move || {
        let Err(p) = start_blocking(&app, location, crew, workdir, id) else {
            return;
        };
        eprintln!("crew-desktop: {}\nhint: {}", p.message, p.hint);
        if app.state::<Shell>().fail_start(id, p) {
            tell_page(&app);
        }
    });
    Ok(())
}

/// Tells the crew page that [`page::Backend`] changed; with no crew window
/// (it failed to open, or was closed without a tray) the chooser shows the
/// problem instead.
fn tell_page(app: &AppHandle) {
    if app.get_webview_window(CREW).is_none() {
        let failed = app
            .state::<Shell>()
            .inner
            .lock()
            .is_ok_and(|i| matches!(i.backend_view(), page::Backend::Failed { .. }));
        if failed {
            show_chooser(app, false);
        }
        return;
    }
    if let Err(e) = app.emit_to(CREW, BACKEND_STATE, ()) {
        eprintln!("crew-desktop: cannot tell the page how crew serve is doing: {e}");
    }
}

/// Carries serve's pushed events to the crew window as [`SERVE_EVENT`].
struct PageEvents {
    app: AppHandle,
}

impl EventSink for PageEvents {
    fn event(&self, payload: String) {
        // No crew window (only the tray is left): the page refetches
        // everything when the window opens again.
        if self.app.get_webview_window(CREW).is_none() {
            eprintln!("crew-desktop: dropped an event from crew serve; the crew window is closed");
            return;
        }
        if let Err(e) = self.app.emit_to(CREW, SERVE_EVENT, payload) {
            eprintln!("crew-desktop: cannot pass an event from crew serve to the page: {e}");
        }
    }
}

fn page_events(app: &AppHandle) -> Arc<dyn EventSink> {
    Arc::new(PageEvents { app: app.clone() })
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

/// Start `start` of [`launch`], on its own thread. `Ok` also when the start
/// was cancelled meanwhile (the serve it got is stopped again).
fn start_blocking(
    app: &AppHandle,
    location: Location,
    crew: String,
    workdir: String,
    start: u64,
) -> Result<(), Problem> {
    let shell = app.state::<Shell>();
    if let Location::Wsl { distro } = &location {
        launch::check_distro_name(distro)?;
        // A cold Windows boot has no distro running yet: starting it here,
        // with its own 60 s budget, keeps the 10 s address deadline for
        // `crew serve` itself (W3). The crew window shows its skeleton.
        eprintln!("crew-desktop: starting WSL ({distro})");
        child::prewarm(distro).map_err(|p| explain_wsl(&location, p))?;
    }
    let os = Os::current();
    // An empty crew path means 「自动」; a typed one is pinned (PLAN §4.12).
    let mut typed = launch::clean_path(&crew);
    // A development build runs this worktree's crew when none is typed
    // ([`dev`]). Only for this start: it is not the user's input, so it is
    // never pinned or saved into the config.
    let dev_crew = if typed.is_empty() { dev::crew() } else { None };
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
            let mut candidate = spot.clone();
            if let Some(dev_crew) = &dev_crew {
                candidate.exe = dev_crew.clone();
                candidate.pinned = true;
            }
            let (r, cache) = launch::resolve_crew(
                &location,
                &candidate,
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
    let previous_last = {
        let mut inner = shell
            .inner
            .lock()
            .map_err(|_| Problem::new("shell state is corrupted", REOPEN_HINT))?;
        let previous_last = inner.config.last.clone();
        inner.remember(Remembered::Start(location.clone(), spot.clone()));
        previous_last
    };
    shell.save_location(&location, &spot);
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
        page_events(app),
    )
    .map_err(|p| explain_wsl(&location, p))?;
    // PLAN §4.31.3: the api levels must be equal, or the page would talk to a
    // serve it does not understand. The crew window shows how to update.
    if let Err(p) = launch::check_api(&location, backend::EXPECTED_API, &running.hello) {
        running.stop();
        return Err(p);
    }
    {
        let mut inner = shell
            .inner
            .lock()
            .map_err(|_| Problem::new("shell state is corrupted", REOPEN_HINT))?;
        // Switched location (or started again) meanwhile: this serve is
        // nobody's.
        if inner.starting.as_ref().is_none_or(|(s, _)| *s != start) {
            drop(inner);
            running.stop();
            return Ok(());
        }
        inner.starting = None;
        inner.running = Some(running);
        // Only WSL restarts by itself (W5); native starts stay as they were.
        inner.restart = match &location {
            Location::Wsl { .. } => Some(Restart {
                location: location.clone(),
                crew: resolved.exe.clone(),
                workdir: spot.workdir.clone(),
                path: resolved.path.clone(),
                env: env.clone(),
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
    tell_page(app);
    watch(app.clone(), id);
    Ok(())
}

/// Opens the crew page (`app.html`, part of the app) in its own window; the
/// chooser closes once the crew window is on screen ([`Reveal`]). The page reaches crew serve only through the shell's
/// commands; links out of it open in the system browser, never in this
/// window ([`page::navigation`], [`page::new_window`]).
fn open_crew_window(app: &AppHandle, title: &str, visible: bool) -> Result<(), Problem> {
    if let Some(old) = app.get_webview_window(CREW) {
        let _ = old.destroy();
    }
    let shown = Arc::new(Reveal {
        replaces_chooser: true,
        ..Reveal::default()
    });
    let on_load = Arc::clone(&shown);
    if let Ok(mut map) = app.state::<Reveals>().0.lock() {
        if visible {
            map.insert(CREW.to_string(), Arc::clone(&shown));
        } else {
            map.remove(CREW);
        }
    }
    let saved = saved_theme(app);
    let dev_server = dev::server(app);
    let dev_new_window = dev_server.clone();
    let mut builder = WebviewWindowBuilder::new(app, CREW, WebviewUrl::App(page::APP_PAGE.into()))
        // Tauri installs its own drag-and-drop handler on every webview by
        // default, to report dropped files as `DragDropEvent`s. That handler
        // replaces WebView2's on Windows and connects GTK's on Linux, and it
        // swallows the page's own HTML5 drag and drop: the workspace lets you
        // drag a sidebar row or a tab with the mouse, and without this the
        // drag never starts (user report 2026-12-01, tab drags dead in the
        // desktop app). No `DragDropEvent` is handled anywhere in this shell,
        // so nothing is lost.
        .disable_drag_drop_handler()
        // The terminal's context menu pastes with `navigator.clipboard.readText()`
        // (web/src/term/clipboard.ts). WebView2 and WebKitGTK refuse it unless the
        // webview allows clipboard access: on Windows wry then answers WebView2's
        // clipboard-read permission request with allow, on Linux it sets
        // `javascript-can-access-clipboard`. A web API, so no Tauri capability and
        // no CSP change; only this window, the chooser page does not get it. The
        // window only ever shows the app's own page (`on_navigation` above sends
        // everything else to the browser).
        .enable_clipboard_access()
        .on_navigation(
            move |target| match page::navigation(target, dev_server.as_ref()) {
                page::Navigation::Stay => true,
                page::Navigation::Browser => {
                    open_in_browser(target);
                    false
                }
                page::Navigation::Ignore => false,
            },
        )
        .on_new_window(move |target, _features| {
            if page::new_window(&target, dev_new_window.as_ref()) {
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
        // Hidden until the page has rendered (`page_ready`), then shown
        // unless the user had sent the window to the tray ([`reveal`]); a
        // finished load is only the fallback.
        .visible(false)
        .on_page_load(move |window, payload| {
            if visible && payload.event() == PageLoadEvent::Finished {
                let reveal = Arc::clone(&on_load);
                thread::spawn(move || {
                    thread::sleep(reveal::AFTER_LOAD);
                    if !reveal.shown.load(Ordering::SeqCst) {
                        eprintln!(
                            "crew-desktop: the crew page loaded but did not report ready; showing the window"
                        );
                        show_once(&window, &reveal);
                    }
                });
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder
            .icon(icon.clone())
            .map_err(|e| Problem::new(format!("invalid window icon: {e}"), "rebuild the shell"))?;
    }
    if let Some(theme) = saved {
        builder = builder.background_color(reveal::crew_background(theme));
    }
    let window = builder
        .build()
        .map_err(|e| Problem::new(format!("cannot open the window: {e}"), REOPEN_HINT))?;
    let theme = saved.unwrap_or_else(|| system_theme(&window));
    let _ = window.set_background_color(Some(reveal::crew_background(theme)));
    if visible {
        show_later(window, shown);
    } else if let Some(chooser) = app.get_webview_window(MAIN) {
        let _ = chooser.destroy();
    }
    Ok(())
}

/// The hidden windows waiting for `page_ready`, by label.
#[derive(Default)]
struct Reveals(Mutex<HashMap<String, Arc<Reveal>>>);

/// One hidden window waiting for its page ([`reveal`]).
#[derive(Default)]
struct Reveal {
    shown: AtomicBool,
    /// The crew window takes the chooser's place: the chooser stays up until
    /// the crew window is on screen, so a start from the chooser never leaves
    /// the screen empty in between.
    replaces_chooser: bool,
}

/// Shows `window` the first time this is called for it.
fn show_once(window: &WebviewWindow, reveal: &Reveal) {
    if reveal.shown.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = window.show();
    let _ = window.set_focus();
    if reveal.replaces_chooser
        && let Some(chooser) = window.app_handle().get_webview_window(MAIN)
    {
        let _ = chooser.destroy();
    }
}

/// The [`reveal::FALLBACK`]: shows `window` if its page has not done so yet.
///
/// A window destroyed before then (serve exited, the user switched location)
/// counts as done: the fallback must not act on it later, or `show_once`
/// would close a chooser opened after it and leave no window at all.
fn show_later(window: WebviewWindow, reveal: Arc<Reveal>) {
    let on_destroy = Arc::clone(&reveal);
    window.on_window_event(move |event| {
        if matches!(event, WindowEvent::Destroyed) {
            on_destroy.shown.store(true, Ordering::SeqCst);
        }
    });
    thread::spawn(move || {
        thread::sleep(reveal::FALLBACK);
        if !reveal.shown.load(Ordering::SeqCst) {
            eprintln!(
                "crew-desktop: the page did not finish loading in time; showing the window anyway"
            );
            show_once(&window, &reveal);
        }
    });
}

fn system_theme(window: &WebviewWindow) -> UiTheme {
    window
        .theme()
        .map(UiTheme::of_system)
        .unwrap_or(UiTheme::Dark)
}

/// The theme for the first frame: `ui.theme` of `app.toml` when fixed,
/// else what the crew page last showed (`set_ui_theme`).
fn saved_theme(app: &AppHandle) -> Option<UiTheme> {
    let (_, theme) = app.state::<Shell>().ui_hints();
    theme.as_deref().and_then(UiTheme::parse)
}

fn open_in_browser(url: &Url) {
    if let Err(e) = browser::open(url) {
        // Only the origin: the query is the page's business.
        let site = url.origin().ascii_serialization();
        eprintln!(
            "crew-desktop: cannot open a link to {site} in the system browser: {e}\nhint: copy the link from the terminal into a browser"
        );
    }
}

fn remember_ui_lang(shell: &Shell, lang: &str) {
    shell.update_cache(|c| {
        let changed = c.ui_lang_seen.as_deref() != Some(lang);
        c.ui_lang_seen = Some(lang.to_string());
        changed
    });
}

/// The settings page's 「Switch location…」 (`switch_location`): stops crew
/// serve and shows the chooser's form. On its own thread under `windows`: it
/// destroys the crew window that called it.
fn switch_location_now(app: &AppHandle) {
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
                // Hidden until its page has painted, like the crew window ([`reveal`]).
                conf.visible = false;
                // The chooser has no theme setting of its own: it takes the crew
                // page's (`set_ui_theme`) when there is one. An explicit window
                // theme also fixes what the page sees as `prefers-color-scheme`;
                // left to WebView2's own guess it changed while the chooser was
                // open (dark, a light frame on Start, dark again; 2026-12-03).
                let saved = saved_theme(app);
                if let Some(theme) = saved {
                    conf.theme = Some(theme.window_theme());
                    conf.background_color = Some(reveal::chooser_background(theme));
                }
                let shown = Arc::new(Reveal::default());
                let on_load = Arc::clone(&shown);
                let built = WebviewWindowBuilder::from_config(app, &conf)
                    .map(|b| {
                        b.on_page_load(move |window, payload| {
                            if payload.event() == PageLoadEvent::Finished {
                                show_once(&window, &on_load);
                            }
                        })
                    })
                    .and_then(|b| b.build())
                    .inspect_err(|e| {
                        eprintln!(
                            "crew-desktop: cannot open the chooser window: {e}\nhint: {REOPEN_HINT}"
                        )
                    })
                    .ok();
                if let Some(w) = &built {
                    let theme = saved.unwrap_or_else(|| system_theme(w));
                    let _ = w.set_background_color(Some(reveal::chooser_background(theme)));
                    show_later(w.clone(), shown);
                }
                // Shown by its own page load, not here.
                None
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
/// like [`launch`], so it cannot race a crew window being opened.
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
        let spot = {
            let Ok(mut inner) = shell.inner.lock() else {
                return;
            };
            inner.remember(Remembered::LoginPath(location.clone(), fresh));
            inner.config.spot(&location)
        };
        // Only the cache: the user's app.toml is not rewritten behind their
        // back (PLAN §4.36.2).
        shell.update_cache(|c| c.note(&location, &spot));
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
/// restarted under it — and only then tells the crew window it failed (the
/// page shows the reason with Retry; PLAN §4.12「启动」).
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
                let backend = std::sync::Arc::clone(&running.backend);
                let restart = inner.restart.clone();
                // The page's streams end now; with a restart coming, the page
                // waits for `backend-restarted` to reopen them.
                let reason = if restart_delay(tries).is_some() && restart.is_some() {
                    "backend-restarted"
                } else {
                    "backend-stopped"
                };
                backend.end_streams(reason);
                inner.running = None;
                if reason == "backend-stopped" {
                    inner.restart = None;
                }
                drop(inner);
                if let (Some(delay), Some(r)) = (restart_delay(tries), restart) {
                    // The page keeps its data and notes the reconnect.
                    tell_page(&app);
                    eprintln!("crew-desktop: crew serve exited ({status}); restarting it");
                    thread::sleep(delay);
                    tries += 1;
                    let shell = app.state::<Shell>();
                    let Ok(inner) = shell.inner.lock() else {
                        return;
                    };
                    // Someone pressed Start or switched location meanwhile.
                    if inner.running.is_some()
                        || inner.starting.is_some()
                        || inner.restart.is_none()
                    {
                        return;
                    }
                    drop(inner);
                    let shell = app.state::<Shell>();
                    let next = shell.next_id.fetch_add(1, Ordering::Relaxed);
                    let started = child::start(
                        &r.location,
                        &r.crew,
                        &r.workdir,
                        &r.path,
                        &r.env,
                        next,
                        page_events(&app),
                    )
                    .and_then(|running| {
                        // The crew in the distro may have been replaced while
                        // it was down (PLAN §4.31.3).
                        match launch::check_api(&r.location, backend::EXPECTED_API, &running.hello)
                        {
                            Ok(()) => Ok(running),
                            Err(p) => {
                                running.stop();
                                Err(p)
                            }
                        }
                    });
                    match started {
                        Ok(running) => {
                            if let Ok(mut inner) = shell.inner.lock() {
                                if inner.running.is_some()
                                    || inner.starting.is_some()
                                    || inner.restart.is_none()
                                {
                                    drop(inner);
                                    running.stop();
                                    return;
                                }
                                inner.running = Some(running);
                            }
                            tell_page(&app);
                            // Nothing to reopen: the page is local and its
                            // next `api` call reaches the new serve. It only
                            // has to refetch and reopen its terminals.
                            if let Err(e) = app.emit_to(CREW, BACKEND_RESTARTED, ()) {
                                eprintln!(
                                    "crew-desktop: cannot tell the page that crew serve restarted: {e}"
                                );
                            }
                            restarted = Instant::now();
                            id = next;
                            continue;
                        }
                        Err(p) => {
                            let shell = app.state::<Shell>();
                            if let Ok(mut inner) = shell.inner.lock() {
                                // Superseded by a Start or a switch meanwhile.
                                if inner.starting.is_some() || inner.restart.is_none() {
                                    return;
                                }
                                inner.restart = None;
                                inner.error = Some(Problem::new(
                                    format!(
                                        "crew serve exited ({status}) and could not be restarted: {}",
                                        p.message
                                    ),
                                    p.hint,
                                )
                                .with_stderr(p.stderr.into_iter().chain(tail).take(20).collect()));
                            }
                            tell_page(&app);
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
                tell_page(&app);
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

/// Reads the app's settings at start (PLAN §4.36.7, §4.36.8): migrates an
/// old `config.json` first, then reads `app.toml` and `cache.json`. An old
/// file that cannot be read, or an `app.toml` that cannot be used, opens the
/// chooser with the problem; a start still works, but is only saved once the
/// file is fixed. A move that read the old file but could not finish only
/// goes to stderr, and this start uses what it read (PLAN §4.36.7).
fn load_settings(dir: &Path) -> (AppFile, CacheFile, launch::Config, Option<Problem>) {
    if let Err(e) = std::fs::create_dir_all(dir) {
        eprintln!(
            "crew-desktop: cannot create {}: {e}\nhint: check the permissions on its parent folder; settings are not saved until then",
            dir.display()
        );
    }
    let (mut error, partly) = match migrate::run(dir) {
        Ok(migrate::Outcome::Partly { moved, problem }) => {
            eprintln!("crew-desktop: {}\nhint: {}", problem.message, problem.hint);
            (None, Some(*moved))
        }
        Ok(_) => (None, None),
        Err(p) => {
            eprintln!("crew-desktop: {}\nhint: {}", p.message, p.hint);
            (Some(p), None)
        }
    };
    let app_file = AppFile::load(dir.join(appfile::FILE_NAME));
    let cache_path = dir.join(appfile::CACHE_NAME);
    let (mut cache, cache_error) = appfile::load_cache(&cache_path);
    if let Some(e) = cache_error.filter(|_| partly.is_none()) {
        eprintln!(
            "crew-desktop: {e}\nhint: it only holds what the app can find again; the next start rewrites it"
        );
    }
    let view = app_file.view();
    if let Some(e) = &view.error {
        let message = match (e.line, e.column) {
            (Some(line), Some(column)) => format!(
                "{} has a syntax error at line {line}, column {column}: {}",
                view.path, e.message
            ),
            _ => format!("cannot read {}: {}", view.path, e.message),
        };
        error.get_or_insert(Problem::new(
            message,
            "fix the file or delete it, then pick the run location again; until then the location you pick is not saved",
        ));
    }
    let (mut config, bad) = appfile::location_from(app_file.good_doc());
    report_bad_location(&bad, &view.path);
    cache.fill(&mut config);
    if let Some(moved) = partly {
        config = moved.config;
        cache = moved.cache;
    }
    (
        app_file,
        CacheFile {
            path: cache_path,
            cache,
        },
        config,
        error,
    )
}

/// One stderr line per bad `[location]` field (PLAN §4.36.8).
fn report_bad_location(bad: &[String], path: &str) {
    for b in bad {
        eprintln!(
            "crew-desktop: app.toml: {b}; the default is used\nhint: fix that line in {path}"
        );
    }
}

/// Follows hand edits of `app.toml` (PLAN §4.36.6): a change updates the
/// shell's `[location]` and tells the crew window. The first-frame hints are
/// read from the file's last good document whenever they are needed, so
/// they follow without more work here.
fn watch_app_file(app: &AppHandle) {
    let file = Arc::clone(&app.state::<Shell>().app_file);
    let dir = file
        .lock()
        .ok()
        .and_then(|f| f.path().parent().map(Path::to_path_buf))
        .unwrap_or_default();
    let handle = app.clone();
    let started = appwatch::spawn(
        file,
        move || {
            handle.state::<Shell>().reload_location();
            if handle.get_webview_window(CREW).is_some()
                && let Err(e) = handle.emit_to(CREW, APP_CONFIG_CHANGED, ())
            {
                eprintln!(
                    "crew-desktop: cannot tell the page that app.toml changed: {e}\nhint: the page shows the change after it reloads"
                );
            }
        },
        |warning| eprintln!("{warning}"),
    );
    if let Err(reason) = started {
        eprintln!("{}", appwatch::cannot_watch(&dir, &reason));
    }
}

/// Follows the `themes/` folder (ADR 0009 §3.9): after the watch saw
/// something, the folder is scanned, and when that differs from the last
/// scan the crew window is told.
fn watch_themes(app: &AppHandle) {
    let themes = Arc::clone(&app.state::<Shell>().themes);
    let dir = themes.dir().to_path_buf();
    let handle = app.clone();
    let started = appwatch::spawn_themes(
        dir.clone(),
        move || match themes.refresh() {
            Ok(r) if r.changed => {
                if handle.get_webview_window(CREW).is_some()
                    && let Err(e) = handle.emit_to(CREW, THEMES_CHANGED, ())
                {
                    eprintln!(
                        "crew-desktop: cannot tell the page that theme files changed: {e}\nhint: the page shows the change after it reloads"
                    );
                }
            }
            Ok(_) => {}
            Err(e) => eprintln!(
                "crew-desktop: cannot scan {}: {e}\nhint: {REOPEN_HINT}",
                dir.display()
            ),
        },
        |warning| eprintln!("{warning}"),
    );
    if let Err(reason) = started {
        eprintln!(
            "{}",
            appwatch::cannot_watch_themes(app.state::<Shell>().themes.dir(), &reason)
        );
    }
}

/// Makes the `themes/` folder so the user finds where to put theme files
/// (ADR 0009 §3.8); the shell works without it.
fn make_themes_dir(dir: &Path) {
    if let Err(e) = std::fs::create_dir_all(dir) {
        eprintln!(
            "crew-desktop: cannot create {}: {e}\nhint: create it by hand to add theme files; the built-in themes work without it",
            dir.display()
        );
    }
}

fn main() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            reopen_window(app);
        }))
        .on_window_event(|window, event| {
            // The crew page is gone (switch location, restart of the shell's
            // windows): its terminal streams have nobody to deliver to.
            if let WindowEvent::Destroyed = event
                && window.label() == CREW
                && let Ok(backend) = window.state::<Shell>().backend()
            {
                backend.close_all_streams();
            }
            let WindowEvent::CloseRequested { api, .. } = event else {
                return;
            };
            let has_tray = window.state::<Shell>().has_tray.load(Ordering::Relaxed);
            if tray::on_close(has_tray) == OnClose::Hide {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_state,
            start,
            set_tray_texts,
            api,
            term_open,
            term_input,
            term_text,
            term_ack,
            term_close,
            get_desktop,
            update_app,
            get_backend,
            retry_start,
            switch_location,
            set_ui_lang,
            set_ui_theme,
            list_fonts,
            page_ready,
            get_app_config,
            set_app_config,
            get_themes
        ])
        .manage(Reveals::default())
        .setup(|app| {
            let dir = dev::app_dir(app.path().app_config_dir()?);
            let (app_file, cache, config, error) = load_settings(&dir);
            let themes_dir = dir.join(themedir::DIR_NAME);
            make_themes_dir(&themes_dir);
            // The chooser window is not created from tauri.conf.json
            // (`create: false`): with a saved choice the crew window opens
            // straight away and shows its skeleton while serve starts.
            let saved = error.is_none().then(|| config.saved_start()).flatten();
            app.manage(Shell {
                app_file: Arc::new(Mutex::new(app_file)),
                themes: Arc::new(themedir::ThemeDir::new(themes_dir)),
                cache: Mutex::new(cache),
                inner: Mutex::new(Inner {
                    config,
                    error,
                    running: None,
                    starting: None,
                    restart: None,
                    remembered: 0,
                    recent: VecDeque::new(),
                }),
                windows: Mutex::new(()),
                next_id: AtomicU64::new(1),
                tray: Mutex::new(Tray::default()),
                has_tray: AtomicBool::new(false),
            });
            watch_app_file(app.handle());
            watch_themes(app.handle());
            match setup_tray(app.handle()) {
                Ok(()) => app.state::<Shell>().has_tray.store(true, Ordering::Relaxed),
                // A missing tray (e.g. no StatusNotifier host) must not stop the window.
                Err(e) => eprintln!("crew-desktop: the tray is unavailable: {e}\nhint: closing the window quits the shell"),
            }
            if dev::mock() {
                // Development only: the page runs on the mock backend, no crew serve.
                if let Err(p) = open_crew_window(app.handle(), "crew (mock)", true) {
                    eprintln!("crew-desktop: {}\nhint: {}", p.message, p.hint);
                }
                return Ok(());
            }
            match saved {
                Some((loc, crew, workdir)) => {
                    // Off the main thread: `launch` waits for `windows`.
                    let app = app.handle().clone();
                    thread::spawn(move || {
                        if let Err(p) = launch(&app, loc, crew, workdir) {
                            eprintln!("crew-desktop: {}\nhint: {}", p.message, p.hint);
                            if let Ok(mut inner) = app.state::<Shell>().inner.lock() {
                                inner.error = Some(p);
                            }
                            show_chooser(&app, false);
                        }
                    });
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
    app.run(|app, event| {
        if let RunEvent::Exit = event {
            app.state::<Shell>().stop();
        }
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

    /// PLAN §4.12, §4.31: the chooser window `main` gets its three commands,
    /// the crew page its own set; neither gets the other's.
    /// A move from config.json that read the old file but could not write
    /// cache.json does not open the chooser: the location is known (AT1
    /// review P2-1).
    #[test]
    fn a_partly_moved_config_json_does_not_open_the_chooser() {
        let dir = std::env::temp_dir().join(format!("crew-desktop-partly-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(crate::appfile::CACHE_NAME)).unwrap();
        std::fs::write(
            dir.join(crate::migrate::LEGACY_NAME),
            r#"{"last": {"kind": "wsl", "distro": "Ubuntu"}, "wsl": {"Ubuntu": {"exe": "/c", "found": "/f", "path": "/p"}}, "ui_theme": "dark"}"#,
        )
        .unwrap();
        let (_, cache, config, error) = super::load_settings(&dir);
        let saved = config.saved_start();
        let found = config
            .spot(&Location::Wsl {
                distro: "Ubuntu".into(),
            })
            .found;
        let theme = cache.cache.ui_theme_seen.clone();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(error, None);
        assert_eq!(
            saved,
            Some((
                Location::Wsl {
                    distro: "Ubuntu".into()
                },
                String::new(),
                String::new()
            ))
        );
        assert_eq!(found, "/f");
        assert_eq!(theme.as_deref(), Some("dark"));
    }

    /// The shell state `setup` builds, for a folder holding app.toml.
    fn shell_for(dir: &Path) -> super::Shell {
        let (app_file, cache, config, error) = super::load_settings(dir);
        super::Shell {
            app_file: std::sync::Arc::new(std::sync::Mutex::new(app_file)),
            themes: std::sync::Arc::new(super::themedir::ThemeDir::new(
                dir.join(super::themedir::DIR_NAME),
            )),
            cache: std::sync::Mutex::new(cache),
            inner: std::sync::Mutex::new(super::Inner {
                config,
                error,
                running: None,
                starting: None,
                restart: None,
                remembered: 0,
                recent: std::collections::VecDeque::new(),
            }),
            windows: std::sync::Mutex::new(()),
            next_id: std::sync::atomic::AtomicU64::new(1),
            tray: std::sync::Mutex::new(super::Tray::default()),
            has_tray: std::sync::atomic::AtomicBool::new(false),
        }
    }

    /// PLAN §4.36.6: after the watcher saw a hand edit, the shell's
    /// `[location]` is the file's, with the cached `found` / `path` filled
    /// in; a syntax error keeps the last good one; what a start or the PATH
    /// probe remembered between the reload's read and write is replayed on
    /// top, without dropping the hand edit (review P2-6).
    #[test]
    fn a_hand_edit_of_the_location_reaches_the_shell_and_replays_what_was_remembered_meanwhile() {
        let dir = crate::appfile::Scratch::new("reload-location");
        let app_toml = dir.0.join(crate::appfile::FILE_NAME);
        std::fs::write(&app_toml, "[location]\nlast = \"native\"\n").unwrap();
        std::fs::write(
            dir.0.join(crate::appfile::CACHE_NAME),
            r#"{"spots": {"wsl:Ubuntu": {"found": "/f", "path": "/p"}}}"#,
        )
        .unwrap();
        let shell = shell_for(&dir.0);
        let ubuntu = Location::Wsl {
            distro: "Ubuntu".into(),
        };
        let config = || shell.inner.lock().unwrap().config.clone();
        assert_eq!(config().last, Some(Location::Native));

        let edit = |text: &str| {
            std::fs::write(&app_toml, text).unwrap();
            assert!(shell.app_file.lock().unwrap().refresh());
            shell.reload_location();
        };
        edit("[location]\nlast = \"wsl:Ubuntu\"\n[location.wsl.Ubuntu]\nworkdir = \"~/w\"\n");
        let spot = config().spot(&ubuntu);
        assert_eq!(config().last, Some(ubuntu.clone()));
        assert_eq!(
            (
                spot.workdir.as_str(),
                spot.found.as_str(),
                spot.path.as_str()
            ),
            ("~/w", "/f", "/p")
        );

        // Half-saved: the shell stays on the last document that parsed.
        edit("[location\n");
        assert_eq!(config().last, Some(ubuntu.clone()));

        // Between the reload's read and its write, a start remembers Native
        // and the probe a new PATH for Ubuntu (which, as before, also makes
        // it the last location in memory): both land on top of the edit.
        std::fs::write(&app_toml, "[location.wsl.Ubuntu]\nworkdir = \"~/hand\"\n").unwrap();
        assert!(shell.app_file.lock().unwrap().refresh());
        let read = shell.read_location().unwrap();
        assert_eq!(read.1.last, None);
        {
            let mut inner = shell.inner.lock().unwrap();
            let native = crate::launch::Spot {
                workdir: "~/n".into(),
                ..Default::default()
            };
            inner.remember(super::Remembered::Start(Location::Native, native));
            inner.remember(super::Remembered::LoginPath(ubuntu.clone(), "/p2".into()));
        }
        shell.apply_location(read);
        let spot = config().spot(&ubuntu);
        assert_eq!(config().last, Some(ubuntu.clone()));
        assert_eq!(
            (spot.workdir.as_str(), spot.path.as_str()),
            ("~/hand", "/p2")
        );
        assert_eq!(config().native.workdir, "~/n");

        // More remembers than are kept: the reload is dropped, memory stays.
        let read = shell.read_location().unwrap();
        {
            let mut inner = shell.inner.lock().unwrap();
            for _ in 0..=super::RECENT {
                inner.remember(super::Remembered::Start(
                    Location::Native,
                    crate::launch::Spot::default(),
                ));
            }
        }
        shell.apply_location(read);
        assert_eq!(config().last, Some(Location::Native));

        // Deleted: no saved location any more (PLAN §4.36.8).
        std::fs::remove_file(&app_toml).unwrap();
        assert!(shell.app_file.lock().unwrap().refresh());
        shell.reload_location();
        assert_eq!(config().last, None);
        assert_eq!(config().spot(&ubuntu).found, "/f");
    }

    /// Review P2-1: a page write right after a hand edit of `[location]`
    /// reads the edit in first; the watch still reloads the shell's copy.
    #[test]
    fn a_hand_edit_of_the_location_followed_by_a_page_write_reaches_the_shell() {
        use std::sync::Arc;
        use std::time::Duration;
        let dir = crate::appfile::Scratch::new("edit-then-write");
        let app_toml = dir.0.join(crate::appfile::FILE_NAME);
        std::fs::write(&app_toml, "[location]\nlast = \"native\"\n").unwrap();
        let shell = Arc::new(shell_for(&dir.0));
        let (tx, rx) = std::sync::mpsc::channel();
        let watching = Arc::clone(&shell);
        crate::appwatch::spawn(
            Arc::clone(&shell.app_file),
            move || {
                watching.reload_location();
                let _ = tx.send(());
            },
            |_| {},
        )
        .unwrap();
        std::thread::sleep(crate::appwatch::QUIET * 2);
        let tmp = dir.0.join("app.toml.swp");
        std::fs::write(&tmp, "[location]\nlast = \"wsl:Ubuntu\"\n").unwrap();
        std::fs::rename(&tmp, &app_toml).unwrap();
        let op = crate::appfile::Op::Set {
            path: vec!["ui".into(), "lang".into()],
            value: serde_json::json!("en"),
        };
        shell
            .app_file
            .lock()
            .unwrap()
            .write(&[op], crate::appfile::Writer::Page)
            .unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(()));
        assert_eq!(
            shell.inner.lock().unwrap().config.last,
            Some(Location::Wsl {
                distro: "Ubuntu".into()
            })
        );
    }

    /// `CREW_DEV_APP_DIR` moves app.toml only in a development build; the
    /// installed app always uses the app config folder (PLAN §4.36.2).
    #[test]
    fn the_app_file_lives_in_the_config_dir_unless_dev_overrides_it() {
        use std::path::PathBuf;
        let config = PathBuf::from("/home/u/.config/dev.herdrcrew.desktop");
        let dev = std::env::temp_dir().join("crew-dev-app-dir");
        let var = Some(dev.display().to_string());
        assert_eq!(
            crate::dev::pick_app_dir(false, var.clone(), config.clone()),
            config
        );
        assert_eq!(crate::dev::pick_app_dir(true, var, config.clone()), dev);
        assert_eq!(crate::dev::pick_app_dir(true, None, config.clone()), config);
        assert_eq!(
            crate::dev::pick_app_dir(true, Some("  ".into()), config.clone()),
            config
        );
        let relative = crate::dev::pick_app_dir(true, Some("app-dir".into()), config);
        assert!(relative.is_absolute(), "{}", relative.display());
        assert!(relative.ends_with("app-dir"));
    }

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
            "a third capability file could grant a window more than it needs"
        );

        let cap: Value = serde_json::from_str(include_str!("../capabilities/main.json")).unwrap();
        assert_eq!(cap["windows"], serde_json::json!(["main"]));
        assert!(
            cap.get("remote").is_none(),
            "no remote origin may call the chooser's commands"
        );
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

        // The crew page is local (PLAN §4.31): no remote origin, window control
        // for its own title bar, the commands that carry its requests and
        // streams, and the event listener for `backend-restarted`. Never the
        // chooser's commands.
        let crew: Value = serde_json::from_str(include_str!("../capabilities/crew.json")).unwrap();
        assert_eq!(crew["windows"], serde_json::json!(["crew"]));
        assert!(crew.get("webviews").is_none());
        assert!(
            crew.get("remote").is_none(),
            "only the app's own page may call these"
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
                "allow-api",
                "allow-get-app-config",
                "allow-get-backend",
                "allow-get-desktop",
                "allow-get-themes",
                "allow-list-fonts",
                "allow-page-ready",
                "allow-retry-start",
                "allow-set-app-config",
                "allow-set-ui-lang",
                "allow-set-ui-theme",
                "allow-switch-location",
                "allow-term-ack",
                "allow-term-close",
                "allow-term-input",
                "allow-term-open",
                "allow-term-text",
                "allow-update-app",
                "core:event:allow-listen",
                "core:event:allow-unlisten",
                "core:webview:allow-set-webview-zoom",
                "core:window:allow-close",
                "core:window:allow-internal-toggle-maximize",
                "core:window:allow-is-maximized",
                "core:window:allow-minimize",
                "core:window:allow-start-dragging",
                "core:window:allow-toggle-maximize",
            ],
            "the crew window gets its own commands, window control, page zoom and the event listener only"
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
            builder.contains(".visible(false)")
                && builder.contains("PageLoadEvent::Finished")
                && builder.contains("reveal::AFTER_LOAD"),
            "the crew window must stay hidden until its page reports ready, a finished load only as the fallback (reveal), or every start flashes a blank window"
        );
        assert!(
            builder.contains(".enable_clipboard_access()"),
            "the crew window must allow clipboard reads, or Paste in the terminal's context menu is refused"
        );
    }

    /// Clipboard access is for the crew page only: the chooser and every other
    /// window keep the webview default (no reads).
    #[test]
    fn only_the_crew_window_may_read_the_clipboard() {
        let source = include_str!("main.rs");
        let tests = source.find("#[cfg(test)]").unwrap_or(source.len());
        let code = &source[..tests];
        assert_eq!(
            code.matches(".enable_clipboard_access()").count(),
            1,
            "enable_clipboard_access must appear once, in open_crew_window"
        );
        let start = code
            .find("fn open_crew_window")
            .expect("the crew window builder moved");
        let at = code.find(".enable_clipboard_access()").unwrap_or(0);
        let next = code[start + 1..]
            .find("\nfn ")
            .map_or(code.len(), |n| start + 1 + n);
        assert!(
            start < at && at < next,
            "enable_clipboard_access is outside open_crew_window"
        );
    }
}
