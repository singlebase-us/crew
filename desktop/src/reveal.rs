//! Windows appear only once their page has painted (user report 2026-12-03:
//! every start flashed a white block and a black block for about half a
//! second before the crew page showed up).
//!
//! The flash was the window being shown at creation: WebView2 paints its
//! default white before the first frame of the page, and the undecorated
//! window around it is black until the webview covers it. Like Clash Verge
//! Rev (`src-tauri/src/utils/resolve/window.rs`: `.visible(false)` and
//! `window.show()` on `PageLoadEvent::Finished`), a window is now created
//! hidden, with a background in the page's own colour, and shown when its
//! page has painted; [`FALLBACK`] later it is shown anyway, so a page that
//! never finishes loading cannot leave the user with no window.
//!
//! For the crew page, a finished load is too early: the page is still empty
//! then (React renders after a few IPC round trips), so a light window showed
//! a blank rectangle for 70–100 ms (2026-12-03). The page calls `page_ready`
//! once its first render is committed, and that shows the window; a finished
//! load only starts [`AFTER_LOAD`], for a page that never says it is ready
//! (an older page, a render that threw).

use std::time::Duration;

use tauri::utils::config::Color;

/// Show the window this long after creating it even if the page has not
/// reported a finished load (a missing asset, a hung webview).
pub const FALLBACK: Duration = Duration::from_secs(5);

/// How long after a finished load the crew window waits for `page_ready`.
pub const AFTER_LOAD: Duration = Duration::from_secs(2);

/// The crew page's theme as it reported it (`set_ui_theme`), or the system's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiTheme {
    Dark,
    Light,
}

impl UiTheme {
    /// The tag `set_ui_theme` and the config file use.
    pub fn parse(tag: &str) -> Option<UiTheme> {
        match tag {
            "dark" => Some(UiTheme::Dark),
            "light" => Some(UiTheme::Light),
            _ => None,
        }
    }

    pub fn tag(self) -> &'static str {
        match self {
            UiTheme::Dark => "dark",
            UiTheme::Light => "light",
        }
    }

    pub fn window_theme(self) -> tauri::Theme {
        match self {
            UiTheme::Dark => tauri::Theme::Dark,
            UiTheme::Light => tauri::Theme::Light,
        }
    }

    pub fn of_system(theme: tauri::Theme) -> UiTheme {
        match theme {
            tauri::Theme::Light => UiTheme::Light,
            _ => UiTheme::Dark,
        }
    }
}

/// `--bg` of the crew page: `editor.background` of the built-in crew themes
/// (`web/src/theme/schemes/crew.json`, ADR 0009).
pub fn crew_background(theme: UiTheme) -> Color {
    match theme {
        UiTheme::Dark => Color(0x0B, 0x0C, 0x0E, 255),
        UiTheme::Light => Color(0xF6, 0xF7, 0xF9, 255),
    }
}

/// `--bg` of the chooser (`desktop/ui/src/app.css`), which follows the system.
pub fn chooser_background(theme: UiTheme) -> Color {
    match theme {
        UiTheme::Dark => Color(0x16, 0x1A, 0x22, 255),
        UiTheme::Light => Color(0xF6, 0xF7, 0xF9, 255),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(c: Color) -> String {
        format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2)
    }

    /// The window background must be the colour the page paints first, or
    /// the gap the page has not covered yet is a different colour.
    #[test]
    fn backgrounds_match_the_page_stylesheets() {
        let crew: serde_json::Value =
            serde_json::from_str(include_str!("../../web/src/theme/schemes/crew.json")).unwrap();
        let themes = crew["themes"].as_array().unwrap();
        for theme in [UiTheme::Dark, UiTheme::Light] {
            let found = themes
                .iter()
                .find(|t| t["appearance"] == theme.tag())
                .unwrap_or_else(|| panic!("crew.json has no {} theme", theme.tag()));
            let bg = found["style"]["editor.background"].as_str().unwrap();
            assert_eq!(
                bg.to_ascii_lowercase(),
                hex(crew_background(theme)),
                "{}",
                theme.tag()
            );
        }
        let ui = include_str!("../ui/src/app.css").to_ascii_lowercase();
        for color in [
            chooser_background(UiTheme::Dark),
            chooser_background(UiTheme::Light),
        ] {
            let decl = format!("--bg: {};", hex(color));
            assert!(ui.contains(&decl), "{decl} is not in the stylesheet");
        }
    }

    #[test]
    fn theme_tags_round_trip_and_reject_others() {
        for theme in [UiTheme::Dark, UiTheme::Light] {
            assert_eq!(UiTheme::parse(theme.tag()), Some(theme));
        }
        assert_eq!(UiTheme::parse("system"), None);
        assert_eq!(UiTheme::parse("Dark"), None);
    }
}
