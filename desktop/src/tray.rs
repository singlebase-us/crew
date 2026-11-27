//! Tray menu texts that follow the web page's language (proposal §3.3.1,
//! DESIGN 21). The texts come from the chooser page's dictionary through
//! `set_tray_texts`; the language comes from the page's `crew-lang` cookie.
//! Rust itself only carries the English default, and only looks values up:
//! nothing read from the cookie is shown or executed.
//!
//! Also the close-to-tray decisions (`on_close`, `reopen`), kept free of
//! Tauri so they can be unit tested.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::launch::Problem;

/// The cookie the web page writes when the user switches language
/// (`web/src/i18n/core.ts` `LANG_COOKIE`).
pub const LANG_COOKIE: &str = "crew-lang";
/// Same limit as `scripts/i18n.mjs` `TRAY_MAX_CHARS`, so a dictionary that
/// passes `check` always passes here.
pub const MAX_CHARS: usize = 40;
pub const MAX_LANGS: usize = 8;

/// The three tray items in one language.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrayTexts {
    pub open: String,
    pub choose: String,
    pub quit: String,
}

impl TrayTexts {
    /// Built-in default before the chooser sends a table, or when the page
    /// language has no entry in it (Q12).
    pub fn english() -> Self {
        TrayTexts {
            open: "Open window".to_string(),
            choose: "Switch location".to_string(),
            quit: "Quit".to_string(),
        }
    }
}

/// Language tag → texts, for every language the chooser has a translation of.
pub type Table = BTreeMap<String, TrayTexts>;

/// A language tag as the web page writes it (`zh-CN`, `en`): 2–16 ASCII
/// letters, digits or `-`.
pub fn is_lang(tag: &str) -> bool {
    (2..=16).contains(&tag.len()) && tag.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

/// Checks a whole `set_tray_texts` call; any bad entry rejects the table.
pub fn validate(lang: &str, texts: &Table) -> Result<(), Problem> {
    let hint = "this is a bug in the chooser page's tray dictionary; run node scripts/i18n.mjs check, the tray keeps its current texts";
    if !is_lang(lang) {
        return Err(Problem::new(
            format!("set_tray_texts: invalid language tag {lang:?}"),
            hint,
        ));
    }
    if texts.is_empty() || texts.len() > MAX_LANGS {
        return Err(Problem::new(
            format!(
                "set_tray_texts: the table has {} languages, expected 1 to {MAX_LANGS}",
                texts.len()
            ),
            hint,
        ));
    }
    for (tag, entry) in texts {
        if !is_lang(tag) {
            return Err(Problem::new(
                format!("set_tray_texts: invalid language tag {tag:?} in the table"),
                hint,
            ));
        }
        for (field, text) in [
            ("open", &entry.open),
            ("choose", &entry.choose),
            ("quit", &entry.quit),
        ] {
            let chars = text.chars().count();
            if chars == 0 || chars > MAX_CHARS || text.chars().any(char::is_control) {
                return Err(Problem::new(
                    format!(
                        "set_tray_texts: {tag}.{field} must be 1 to {MAX_CHARS} characters without control characters, got {chars}"
                    ),
                    hint,
                ));
            }
        }
    }
    Ok(())
}

/// The texts to show for `lang`; English when there is no table entry.
pub fn pick(texts: &Table, lang: Option<&str>) -> TrayTexts {
    lang.and_then(|l| texts.get(l))
        .cloned()
        .unwrap_or_else(TrayTexts::english)
}

/// `crew-lang` among the page's cookies, when it holds a well-formed tag.
pub fn lang_from_cookies<'a>(
    cookies: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Option<String> {
    cookies
        .into_iter()
        .find(|(name, _)| *name == LANG_COOKIE)
        .map(|(_, value)| value)
        .filter(|value| is_lang(value))
        .map(str::to_string)
}

/// Menu labels treat `&` as a mnemonic marker; `&&` shows a literal `&`.
pub fn menu_label(text: &str) -> String {
    text.replace('&', "&&")
}

/// What a window's close button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OnClose {
    /// Hide the window; the tray icon and `crew serve` keep running, and the
    /// tray (or a second launch) brings the window back. Only the tray's
    /// 「退出」 ends the shell.
    Hide,
    /// Let the window close. With no tray this is the last window, so the
    /// shell exits and stops `crew serve`: a hidden window with no tray icon
    /// would be a process the user cannot see or end.
    Close,
}

/// `has_tray`: the tray icon was actually built (not merely attempted).
pub fn on_close(has_tray: bool) -> OnClose {
    if has_tray {
        OnClose::Hide
    } else {
        OnClose::Close
    }
}

/// Which window the tray's 「打开窗口」, a left click on the tray icon, or a
/// second launch brings back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reopen {
    /// The crew serve page (hidden or minimized).
    Crew,
    /// The chooser window that already exists.
    Chooser,
    /// No window yet (a start from the saved choice within its quiet second,
    /// or a window that failed to open): open the chooser, which shows the
    /// progress or the form.
    NewChooser,
}

pub fn reopen(crew_open: bool, chooser_open: bool) -> Reopen {
    match (crew_open, chooser_open) {
        (true, _) => Reopen::Crew,
        (false, true) => Reopen::Chooser,
        (false, false) => Reopen::NewChooser,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> Table {
        let mut t = Table::new();
        t.insert(
            "zh-CN".into(),
            TrayTexts {
                open: "打开窗口".into(),
                choose: "切换运行位置".into(),
                quit: "退出".into(),
            },
        );
        t.insert("en".into(), TrayTexts::english());
        t
    }

    #[test]
    fn pick_falls_back_to_english() {
        let english = TrayTexts {
            open: "Open window".into(),
            choose: "Switch location".into(),
            quit: "Quit".into(),
        };
        assert_eq!(TrayTexts::english(), english);
        assert_eq!(pick(&Table::new(), None), english);
        assert_eq!(pick(&table(), Some("fr")), english);
        assert_eq!(pick(&table(), None), english);
        assert_eq!(pick(&table(), Some("zh-CN")).quit, "退出");
    }

    #[test]
    fn validate_accepts_dictionary_table() {
        assert_eq!(validate("zh-CN", &table()), Ok(()));
        // The page language may lack a translation; pick() then uses English.
        assert_eq!(validate("fr", &table()), Ok(()));
    }

    #[test]
    fn validate_rejects_bad_table() {
        let with = |tag: &str, choose: &str| {
            let mut t = table();
            t.insert(
                tag.into(),
                TrayTexts {
                    open: "Open window".into(),
                    choose: choose.into(),
                    quit: "Quit".into(),
                },
            );
            t
        };
        assert!(validate("e", &table()).is_err(), "tag too short");
        assert!(validate("en;x", &table()).is_err(), "bad tag character");
        assert!(validate("en", &Table::new()).is_err(), "empty table");
        assert!(
            validate("en", &with("e n", "x")).is_err(),
            "bad tag in table"
        );
        assert!(validate("en", &with("fr", "")).is_err(), "empty text");
        assert!(validate("en", &with("fr", "a\nb")).is_err(), "control char");
        let mut many = table();
        for i in 0..MAX_LANGS {
            many.insert(format!("x{i}"), TrayTexts::english());
        }
        assert!(validate("en", &many).is_err(), "too many languages");
    }

    #[test]
    fn validate_rejects_text_over_40_chars() {
        let at_limit = "切".repeat(MAX_CHARS);
        let mut t = table();
        t.insert(
            "fr".into(),
            TrayTexts {
                open: "Open window".into(),
                choose: at_limit.clone(),
                quit: "Quit".into(),
            },
        );
        assert_eq!(
            validate("fr", &t),
            Ok(()),
            "40 characters (not bytes) is fine"
        );
        t.insert(
            "fr".into(),
            TrayTexts {
                open: "Open window".into(),
                choose: format!("{at_limit}x"),
                quit: "Quit".into(),
            },
        );
        let err = validate("fr", &t).expect_err("41 characters");
        assert_eq!(
            err.message,
            "set_tray_texts: fr.choose must be 1 to 40 characters without control characters, got 41"
        );
        assert!(err.hint.contains("scripts/i18n.mjs check"));
    }

    #[test]
    fn table_rejects_unknown_fields() {
        let ok: Table =
            serde_json::from_str(r#"{"en":{"open":"o","choose":"a","quit":"b"}}"#).unwrap();
        assert_eq!(ok["en"].open, "o");
        assert_eq!(ok["en"].quit, "b");
        assert!(
            serde_json::from_str::<Table>(r#"{"en":{"open":"o","choose":"a","quit":"b","x":"c"}}"#)
                .is_err()
        );
        // A chooser page from before close-to-tray sends no `open`.
        assert!(serde_json::from_str::<Table>(r#"{"en":{"choose":"a","quit":"b"}}"#).is_err());
    }

    #[test]
    fn lang_from_cookies_reads_crew_lang() {
        let jar = [("crew_session", "s3cret"), ("crew-lang", "en")];
        assert_eq!(lang_from_cookies(jar), Some("en".to_string()));
        assert_eq!(lang_from_cookies([("crew-langx", "en")]), None);
        assert_eq!(lang_from_cookies([("crew-lang", "<script>")]), None);
        assert_eq!(lang_from_cookies([]), None);
    }

    #[test]
    fn validate_checks_open_text() {
        let mut t = table();
        t.insert(
            "fr".into(),
            TrayTexts {
                open: String::new(),
                ..TrayTexts::english()
            },
        );
        let err = validate("fr", &t).expect_err("empty open");
        assert_eq!(
            err.message,
            "set_tray_texts: fr.open must be 1 to 40 characters without control characters, got 0"
        );
    }

    #[test]
    fn close_hides_only_with_tray() {
        assert_eq!(on_close(true), OnClose::Hide);
        assert_eq!(on_close(false), OnClose::Close);
    }

    #[test]
    fn reopen_prefers_crew_window_then_chooser() {
        assert_eq!(reopen(true, false), Reopen::Crew);
        assert_eq!(reopen(true, true), Reopen::Crew);
        assert_eq!(reopen(false, true), Reopen::Chooser);
        assert_eq!(reopen(false, false), Reopen::NewChooser);
    }

    #[test]
    fn menu_label_escapes_mnemonic() {
        assert_eq!(menu_label("Q&A"), "Q&&A");
        assert_eq!(menu_label("Quit"), "Quit");
    }
}
