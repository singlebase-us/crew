//! What the crew window may load and what the page is told (PLAN §4.31).
//!
//! The crew page is part of the app (`app.html` in `frontendDist`), loaded
//! from the app's own origin, and reaches crew serve only through the shell's
//! commands. So the window loads nothing but the app origin:
//!
//! - a navigation to the app origin stays (the page's own hash routes);
//! - an `http` / `https` page elsewhere goes to the system browser
//!   ([`crate::browser`]) and the window keeps the crew page (PLAN §4.12
//!   「外部链接」);
//! - anything else (`file:`, `javascript:`, custom schemes) is dropped.
//!
//! [`Desktop`] is what `get_desktop` returns; it replaces the old
//! `window.__CREW_DESKTOP__` initialization script. [`Backend`] is what
//! `get_backend` returns: the crew window opens before crew serve is up and
//! shows a skeleton of the main screen until it is (PLAN §4.12「启动」).

use serde::Serialize;
use tauri::Url;

use crate::backend::Build;
use crate::launch::{Location, Problem};

/// The crew page inside the app's `frontendDist` (the chooser is `index.html`).
pub const APP_PAGE: &str = "app.html";

/// The cookies the old crew serve page left on `http://127.0.0.1/`, read once
/// so the page can move its preferences to localStorage (PLAN §4.31.1).
pub const LEGACY_ORIGIN: &str = "http://127.0.0.1/";

/// `get_desktop`'s reply.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Desktop {
    pub location: Location,
    /// The crew window has no system frame, so the page draws the title bar
    /// and its buttons (PLAN §4.12「窗口控制」).
    pub frame: &'static str,
    /// From the running serve's hello; `None` while it is starting or gone.
    pub api: Option<u32>,
    pub build: Option<Build>,
    pub legacy_cookie: Option<String>,
    pub app_version: &'static str,
    pub app_updatable: bool,
}

/// Where the crew window's connection to crew serve stands (`get_backend`,
/// and the `backend-state` event that says it changed).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "phase", rename_all = "camelCase")]
pub enum Backend {
    /// A start, or a restart after serve exited (W5), is under way; the page
    /// shows its skeleton (or keeps its data with a reconnecting note).
    Connecting {
        location: Option<Location>,
        restart: bool,
    },
    /// Serve passed the hello check; `/api/*` reaches it.
    Ready { location: Option<Location> },
    /// No serve and none coming: the page shows the problem with retry and
    /// switch-location buttons instead of returning to the chooser.
    Failed {
        location: Option<Location>,
        problem: Problem,
    },
}

/// The shell's state as [`Backend`]. `starting` is a start in flight,
/// `restart` says a dead WSL serve is being brought back (W5).
pub fn backend_view(
    running: bool,
    starting: bool,
    restart: bool,
    error: Option<&Problem>,
    location: Option<Location>,
) -> Backend {
    if running {
        Backend::Ready { location }
    } else if starting || restart {
        Backend::Connecting {
            location,
            restart: restart && !starting,
        }
    } else {
        Backend::Failed {
            location,
            problem: error.cloned().unwrap_or_else(|| {
                Problem::new(
                    "crew serve is not running",
                    "press Retry, or Switch WSL environment…",
                )
            }),
        }
    }
}

/// The old page's preferences: only cookies named `crew-…`, as
/// `name=value; …`, or `None` when there are none.
pub fn legacy_cookie<'a>(cookies: impl IntoIterator<Item = (&'a str, &'a str)>) -> Option<String> {
    let kept: Vec<String> = cookies
        .into_iter()
        .filter(|(name, _)| name.starts_with("crew-"))
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    (!kept.is_empty()).then(|| kept.join("; "))
}

/// What the crew window does with a navigation.
#[derive(Debug, PartialEq, Eq)]
pub enum Navigation {
    /// The app's own origin: load it.
    Stay,
    /// An `http` / `https` page elsewhere: open it in the system browser and
    /// keep the crew page.
    Browser,
    /// Anything else: keep the crew page and do nothing.
    Ignore,
}

/// Whether `url` is the app's own origin: `tauri://localhost` on Linux and
/// macOS, `http://tauri.localhost` on Windows (`useHttpsScheme` stays off,
/// so the origin, and the page's localStorage with it, never changes).
pub fn is_app(url: &Url) -> bool {
    match url.scheme() {
        "tauri" => url.host_str() == Some("localhost"),
        "http" => url.host_str() == Some("tauri.localhost") && url.port().is_none(),
        _ => false,
    }
}

/// Whether `url` is on the vite dev server a development build loads its
/// pages from (`devUrl`, docs/dev/frontend.md); `None` outside development.
fn is_dev_server(url: &Url, dev: Option<&Url>) -> bool {
    dev.is_some_and(|d| d.origin() == url.origin())
}

/// Decides a navigation of the crew window. `dev` is the dev server of a
/// development build ([`crate::dev::server`]), `None` otherwise.
pub fn navigation(target: &Url, dev: Option<&Url>) -> Navigation {
    if is_app(target) || is_dev_server(target, dev) {
        Navigation::Stay
    } else if is_web(target) {
        Navigation::Browser
    } else {
        Navigation::Ignore
    }
}

/// Whether a new-window request (`window.open`, `target="_blank"`) goes to
/// the system browser. The window itself is never created either way.
pub fn new_window(target: &Url, dev: Option<&Url>) -> bool {
    is_web(target) && !is_app(target) && !is_dev_server(target, dev)
}

fn is_web(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https") && url.host().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new_window_plain(url: &Url) -> bool {
        new_window(url, None)
    }

    #[test]
    fn a_development_build_stays_on_its_dev_server_only() {
        let dev = Url::parse("http://127.0.0.1:5173/").unwrap();
        let at = |s: &str| Url::parse(s).unwrap();
        assert_eq!(
            navigation(&at("http://127.0.0.1:5173/app.html"), Some(&dev)),
            Navigation::Stay
        );
        assert_eq!(
            navigation(&at("http://127.0.0.1:5174/"), Some(&dev)),
            Navigation::Browser
        );
        assert_eq!(
            navigation(&at("http://127.0.0.1:5173/app.html"), None),
            Navigation::Browser
        );
        assert!(!new_window(
            &at("http://127.0.0.1:5173/app.html"),
            Some(&dev)
        ));
    }

    #[test]
    fn only_the_app_origin_loads_and_only_http_goes_to_the_browser() {
        let nav = |s: &str| navigation(&Url::parse(s).unwrap(), None);
        assert_eq!(nav("tauri://localhost/app.html"), Navigation::Stay);
        assert_eq!(nav("tauri://localhost/app.html#term/t1"), Navigation::Stay);
        assert_eq!(nav("http://tauri.localhost/app.html"), Navigation::Stay);
        assert_eq!(nav("https://example.com/a?b=1"), Navigation::Browser);
        // The old crew serve address is just another web page now.
        assert_eq!(nav("http://127.0.0.1:4317/"), Navigation::Browser);
        assert_eq!(nav("http://tauri.localhost:8080/"), Navigation::Browser);
        assert_eq!(nav("https://tauri.localhost/"), Navigation::Browser);
        for other in [
            "tauri://evil/app.html",
            "file:///C:/Windows/System32/calc.exe",
            "javascript:alert(1)",
            "data:text/html,<b>x</b>",
            "about:blank",
            "vscode://file/x",
            "ms-settings:display",
            "ftp://example.com/",
            "mailto:a@example.com",
        ] {
            assert_eq!(nav(other), Navigation::Ignore, "{other}");
        }
    }

    #[test]
    fn new_windows_go_to_the_browser_only_for_http() {
        let at = |s: &str| Url::parse(s).unwrap();
        assert!(new_window_plain(&at("https://example.com/")));
        assert!(new_window_plain(&at("http://127.0.0.1:4317/")));
        for other in [
            "http://tauri.localhost/app.html",
            "tauri://localhost/app.html",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "about:blank",
            "vscode://file/x",
            "blob:http://tauri.localhost/1234",
        ] {
            assert!(!new_window_plain(&at(other)), "{other}");
        }
    }

    #[test]
    fn the_legacy_cookie_keeps_only_crew_preferences() {
        let cookies = [
            ("crew-lang", "zh-CN"),
            ("crew_token_4317", "secret"),
            ("crew-term", "%7B%7D"),
            ("other", "x"),
        ];
        assert_eq!(
            legacy_cookie(cookies).as_deref(),
            Some("crew-lang=zh-CN; crew-term=%7B%7D")
        );
        assert_eq!(legacy_cookie([("crew_token_1", "t")]), None);
        assert_eq!(legacy_cookie([]), None);
    }

    #[test]
    fn desktop_serializes_in_camel_case() {
        let d = Desktop {
            location: Location::Wsl {
                distro: "Ubuntu".into(),
            },
            frame: "custom",
            api: Some(2),
            build: Some(Build {
                version: "0.0.1".into(),
                commit: "abc".into(),
            }),
            legacy_cookie: None,
            app_version: "0.0.1",
            app_updatable: false,
        };
        assert_eq!(
            serde_json::to_value(&d).unwrap(),
            serde_json::json!({
                "location": { "kind": "wsl", "distro": "Ubuntu" },
                "frame": "custom",
                "api": 2,
                "build": { "version": "0.0.1", "commit": "abc" },
                "legacyCookie": null,
                "appVersion": "0.0.1",
                "appUpdatable": false,
            })
        );
    }

    #[test]
    fn backend_view_is_ready_connecting_or_failed() {
        let ubuntu = || {
            Some(Location::Wsl {
                distro: "Ubuntu".into(),
            })
        };
        assert_eq!(
            backend_view(true, false, true, None, ubuntu()),
            Backend::Ready { location: ubuntu() }
        );
        assert_eq!(
            backend_view(false, true, false, None, ubuntu()),
            Backend::Connecting {
                location: ubuntu(),
                restart: false
            }
        );
        // A W5 restart keeps the page's data; a fresh start (Retry) does not.
        assert_eq!(
            backend_view(false, false, true, None, ubuntu()),
            Backend::Connecting {
                location: ubuntu(),
                restart: true
            }
        );
        assert_eq!(
            backend_view(false, true, true, None, ubuntu()),
            Backend::Connecting {
                location: ubuntu(),
                restart: false
            }
        );
        let p = Problem::new("crew serve exited (exit code 1)", "read the stderr");
        assert_eq!(
            backend_view(false, false, false, Some(&p), ubuntu()),
            Backend::Failed {
                location: ubuntu(),
                problem: p.clone()
            }
        );
        let Backend::Failed { problem, .. } = backend_view(false, false, false, None, None) else {
            panic!("no serve and no start is a failure");
        };
        assert!(problem.hint.contains("Retry"));
        assert_eq!(
            serde_json::to_value(backend_view(false, false, false, Some(&p), None)).unwrap(),
            serde_json::json!({
                "phase": "failed",
                "location": null,
                "problem": {
                    "message": "crew serve exited (exit code 1)",
                    "hint": "read the stderr",
                    "stderr": [],
                    "open_advanced": false,
                },
            })
        );
        assert_eq!(
            serde_json::to_value(backend_view(false, false, true, None, None)).unwrap(),
            serde_json::json!({ "phase": "connecting", "location": null, "restart": true })
        );
    }
}
