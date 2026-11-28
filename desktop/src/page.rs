//! What the shell tells the crew serve page, and the one address it takes
//! back (PLAN §4.12「设置页的运行位置」). The page has no IPC (no capability
//! lists the crew window), so the shell talks to it with plain web means:
//!
//! - an initialization script defines a frozen, data-only
//!   `window.__CREW_DESKTOP__` (where crew serve runs, and the switch address);
//! - the page's 「Switch location…」 navigates to [`SWITCH_PATH`] on its own
//!   origin; the shell cancels that navigation and shows the chooser.
//!
//! Neither grants the page anything: the script only carries values the page
//! could not misuse (crew serve knows its own platform anyway), and the
//! navigation does what the tray's 「切换运行位置」 used to do.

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
}

/// The initialization script for the crew window opened at `origin`.
///
/// Runs only in the main frame and only when the document is on `origin`,
/// so a page the window might end up on cannot read it.
pub fn script(location: &Location, origin: &Url) -> String {
    let data = Desktop {
        location,
        switch: SWITCH_PATH,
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
            r#"if (window.location.origin === "http://127.0.0.1:4317") { const d = {"location":{"kind":"wsl","distro":"Ubuntu"},"switch":"/.crew-desktop/switch-location"}; if (d !== null) { Object.freeze(d.location); Object.defineProperty(window, "__CREW_DESKTOP__", { value: Object.freeze(d) }); } }"#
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
