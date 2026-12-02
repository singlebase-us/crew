//! What the shell tells the crew serve page, and the one address it takes
//! back (PLAN §4.12「设置页的运行位置」). The page has no IPC for shell
//! commands (no capability grants them to the crew window), so the shell
//! talks to it with plain web means:
//!
//! - an initialization script defines a frozen, data-only
//!   `window.__CREW_DESKTOP__` (where crew serve runs, the switch address, and
//!   whether the window has a system frame);
//! - the page's 「Switch location…」 navigates to [`SWITCH_PATH`] on its own
//!   origin; the shell cancels that navigation and shows the chooser.
//!
//! Neither grants the page anything beyond what it needs: the script only
//! carries values the page could not misuse (crew serve knows its own platform
//! anyway), and the navigation does what the tray's 「切换运行位置」 used to do.
//! The one capability the crew window does get is window control, and it comes
//! from `capabilities/crew.json`, not from here (PLAN §4.12「窗口控制」).
//!
//! Links out of the page (PLAN §4.12「外部链接」): a `window.open` or a
//! navigation away from the crew serve origin never loads in the window; an
//! `http` / `https` one goes to the system browser ([`crate::browser`]),
//! anything else (`file:`, `javascript:`, custom schemes) is dropped.

use serde::Serialize;
use tauri::Url;

use crate::launch::Location;

/// Reserved path on the crew serve origin. crew serve itself has no such
/// route, so in a plain browser the address would only be a 404.
pub const SWITCH_PATH: &str = "/.crew-desktop/switch-location";

#[derive(Serialize)]
struct Desktop<'a> {
    location: &'a Location,
    switch: &'a str,
    /// 2026-12-02: the crew window has no system frame, so the page draws the
    /// title bar and its buttons (PLAN §4.12「窗口控制」). A plain browser has
    /// no such data and draws nothing.
    frame: &'static str,
}

/// The initialization script for the crew window opened at `origin`.
///
/// Runs only in the main frame and only when the document is on `origin`,
/// so a page the window might end up on cannot read it.
pub fn script(location: &Location, origin: &Url) -> String {
    let data = Desktop {
        location,
        switch: SWITCH_PATH,
        frame: "custom",
    };
    // JSON is a JavaScript expression; serde escapes every string, so a
    // distro name cannot break out of it.
    let data = serde_json::to_string(&data).unwrap_or_else(|_| "null".to_string());
    let origin = serde_json::to_string(&origin.origin().ascii_serialization()).unwrap_or_default();
    format!(
        "if (window.location.origin === {origin}) {{ const d = {data}; if (d !== null) {{ Object.freeze(d.location); Object.defineProperty(window, \"__CREW_DESKTOP__\", {{ value: Object.freeze(d) }}); }} }}"
    )
}

/// Whether a navigation of the crew window is the page asking to switch:
/// [`SWITCH_PATH`] on the same origin as the crew serve page.
pub fn is_switch(target: &Url, origin: &Url) -> bool {
    target.origin() == origin.origin() && target.path() == SWITCH_PATH
}

/// Whether the crew window, currently on `current`, must be sent to `next`
/// (W5, PLAN §4.12「serve 退出后自动重启」). A restarted `crew serve` binds a
/// new `--port 0` port and mints a new token, so the page left on the old
/// address can only fail; the window follows the new address instead.
pub fn follows_restart(current: Option<&Url>, next: &Url) -> bool {
    current.is_none_or(|c| c.as_str() != next.as_str())
}

/// What the crew window does with a navigation.
#[derive(Debug, PartialEq, Eq)]
pub enum Navigation {
    /// Same origin as the crew serve page: load it.
    Stay,
    /// The page asks to switch location ([`is_switch`]).
    Switch,
    /// An `http` / `https` page elsewhere: open it in the system browser and
    /// keep the crew page.
    Browser,
    /// Anything else: keep the crew page and do nothing.
    Ignore,
}

/// Decides a navigation of the crew window opened at `origin`. Only the
/// crew serve origin itself ever loads in the window.
pub fn navigation(target: &Url, origin: &Url) -> Navigation {
    if is_switch(target, origin) {
        Navigation::Switch
    } else if target.origin() == origin.origin() {
        Navigation::Stay
    } else if is_web(target) {
        Navigation::Browser
    } else {
        Navigation::Ignore
    }
}

/// Whether a new-window request (`window.open`, `target="_blank"`) goes to
/// the system browser. The window itself is never created either way: the
/// crew page has no use for a second in-app window. Same-origin `http`
/// links go too (a crew serve URL with `?token=` signs in there; without it
/// the browser shows crew serve's own 401 hint).
pub fn new_window(target: &Url) -> bool {
    is_web(target)
}

fn is_web(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https") && url.host().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn origin() -> Url {
        Url::parse("http://127.0.0.1:4317/?token=abc").unwrap()
    }

    #[test]
    fn script_carries_location_and_switch_path_for_its_origin_only() {
        let wsl = Location::Wsl {
            distro: "Ubuntu".into(),
        };
        assert_eq!(
            script(&wsl, &origin()),
            r#"if (window.location.origin === "http://127.0.0.1:4317") { const d = {"location":{"kind":"wsl","distro":"Ubuntu"},"switch":"/.crew-desktop/switch-location","frame":"custom"}; if (d !== null) { Object.freeze(d.location); Object.defineProperty(window, "__CREW_DESKTOP__", { value: Object.freeze(d) }); } }"#
        );
        assert!(script(&Location::Native, &origin()).contains(r#"{"location":{"kind":"native"},"#));
    }

    #[test]
    fn script_escapes_the_distro_name() {
        let odd = Location::Wsl {
            distro: "a\"};alert(1);//".into(),
        };
        let s = script(&odd, &origin());
        assert!(s.contains(r#""distro":"a\"};alert(1);//""#), "{s}");
    }

    #[test]
    fn a_restarted_serve_needs_a_new_window() {
        let old = Url::parse("http://127.0.0.1:4317/?token=abc").unwrap();
        // A restart binds a new port and mints a new token, so the page left
        // on the old address cannot connect (D1).
        let next = Url::parse("http://127.0.0.1:4318/?token=def").unwrap();
        assert!(follows_restart(Some(&old), &next));
        assert!(follows_restart(None, &next));
        assert!(!follows_restart(Some(&old), &old));
    }

    #[test]
    fn only_the_crew_origin_loads_and_only_http_goes_to_the_browser() {
        let at = |s: &str| Url::parse(s).unwrap();
        let nav = |s: &str| navigation(&at(s), &origin());
        assert_eq!(nav("http://127.0.0.1:4317/"), Navigation::Stay);
        assert_eq!(nav("http://127.0.0.1:4317/#term/t1"), Navigation::Stay);
        assert_eq!(
            nav("http://127.0.0.1:4317/.crew-desktop/switch-location"),
            Navigation::Switch
        );
        assert_eq!(nav("https://example.com/a?b=1"), Navigation::Browser);
        assert_eq!(nav("http://127.0.0.1:5173/"), Navigation::Browser);
        assert_eq!(nav("http://localhost:4317/"), Navigation::Browser);
        assert_eq!(nav("https://127.0.0.1:4317/"), Navigation::Browser);
        for other in [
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
        assert!(new_window(&at("https://example.com/")));
        assert!(new_window(&at("http://127.0.0.1:4317/?token=abc")));
        for other in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "about:blank",
            "vscode://file/x",
            "blob:http://127.0.0.1:4317/1234",
        ] {
            assert!(!new_window(&at(other)), "{other}");
        }
    }

    #[test]
    fn switch_is_the_reserved_path_on_the_same_origin() {
        let at = |s: &str| Url::parse(s).unwrap();
        assert!(is_switch(
            &at("http://127.0.0.1:4317/.crew-desktop/switch-location"),
            &origin()
        ));
        assert!(is_switch(
            &at("http://127.0.0.1:4317/.crew-desktop/switch-location?x=1#y"),
            &origin()
        ));
        assert!(!is_switch(&at("http://127.0.0.1:4317/"), &origin()));
        assert!(!is_switch(
            &at("http://127.0.0.1:4318/.crew-desktop/switch-location"),
            &origin()
        ));
        assert!(!is_switch(
            &at("http://localhost:4317/.crew-desktop/switch-location"),
            &origin()
        ));
        assert!(!is_switch(
            &at("https://example.com/.crew-desktop/switch-location"),
            &origin()
        ));
    }
}
