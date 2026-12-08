//! The one-time move from the old `config.json` to `app.toml` and
//! `cache.json` (PLAN §4.36.7). Runs before any window opens. The old file
//! is renamed to `config.json.bak` and kept, so going back to an older
//! version only takes renaming it back (ADR 0006, user 2026-12-08).

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;

use crate::appfile::{self, Writer};
use crate::launch::{Cache, Config, Location, Problem, Spot};
use crate::tray;

pub const LEGACY_NAME: &str = "config.json";
pub const BACKUP_NAME: &str = "config.json.bak";

/// `config.json` as every older shell wrote it.
#[derive(Deserialize)]
struct Legacy {
    #[serde(default)]
    last: Option<Location>,
    #[serde(default)]
    native: Spot,
    #[serde(default)]
    wsl: BTreeMap<String, Spot>,
    #[serde(default)]
    ui_lang: Option<String>,
    #[serde(default)]
    ui_theme: Option<String>,
}

/// What an old `config.json` becomes: the run locations as the shell holds
/// them in memory, the text of the new `app.toml` and the new `cache.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    pub config: Config,
    pub toml: String,
    pub cache: Cache,
}

/// Reads an old `config.json`. `ui_lang` / `ui_theme` were what the page
/// last showed, often only a detected value, so they go to the cache, never
/// to `[ui]`: there they would turn 「follow the system」 into a fixed
/// choice. A distribution name that could not be started is dropped.
pub fn from_legacy(text: &str) -> Result<Moved, String> {
    let legacy: Legacy = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let usable = |loc: &Location| Location::from_key(&loc.key()).is_some();
    let mut config = Config {
        last: legacy.last.filter(usable),
        native: legacy.native,
        wsl: BTreeMap::new(),
    };
    for (distro, spot) in legacy.wsl {
        if usable(&Location::Wsl {
            distro: distro.clone(),
        }) {
            config.wsl.insert(distro, spot);
        }
    }
    let toml = appfile::apply(None, &appfile::location_ops(&config), Writer::Shell)
        .map_err(|p| p.message)?
        .unwrap_or_else(|| appfile::HEADER.to_string());
    let mut cache = Cache {
        ui_theme_seen: legacy
            .ui_theme
            .filter(|t| matches!(t.as_str(), "dark" | "light")),
        ui_lang_seen: legacy.ui_lang.filter(|l| tray::is_lang(l)),
        ..Cache::default()
    };
    cache.note(&Location::Native, &config.native);
    for (distro, spot) in &config.wsl {
        let loc = Location::Wsl {
            distro: distro.clone(),
        };
        cache.note(&loc, spot);
    }
    Ok(Moved {
        config,
        toml,
        cache,
    })
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// `app.toml` is there already, or there was nothing to move.
    Nothing,
    Migrated,
    /// The old file was read, but writing a new one or renaming it failed
    /// (`problem`, for stderr). The run location is known all the same, so
    /// this start uses `moved` from memory instead of asking for it again.
    Partly {
        moved: Box<Moved>,
        problem: Problem,
    },
}

/// Moves `dir/config.json` to `app.toml` + `cache.json`, then renames it to
/// `config.json.bak`. An existing `app.toml` always wins and the old file is
/// not touched. Only an old file that cannot be read is an `Err` (the
/// chooser shows it). A later step that fails stops the move, and what was
/// written stays: without `app.toml` the next start tries again, with it the
/// next start skips this and `config.json` simply stays unread.
pub fn run(dir: &Path) -> Result<Outcome, Problem> {
    let app = dir.join(appfile::FILE_NAME);
    let legacy = dir.join(LEGACY_NAME);
    if app.exists() || !legacy.exists() {
        return Ok(Outcome::Nothing);
    }
    let old = |e: &dyn std::fmt::Display| {
        Problem::new(
            format!(
                "cannot read the old shell config file {}: {e}",
                legacy.display()
            ),
            "pick the run location again; the old file is left as it is",
        )
    };
    let text = std::fs::read_to_string(&legacy).map_err(|e| old(&e))?;
    let moved = from_legacy(&text).map_err(|e| old(&e))?;
    let kept =
        "config.json is left in place and no longer read; app.toml already holds the run location";
    let failed = if let Err(e) = appfile::write_atomic(&app, moved.toml.as_bytes()) {
        Some(Problem::new(
            format!("cannot write {}: {e}", app.display()),
            "check that the app's config folder is writable; this start uses the run location from config.json, and the next start tries the move again",
        ))
    } else if let Err(p) = appfile::save_cache(&dir.join(appfile::CACHE_NAME), &moved.cache) {
        Some(Problem::new(
            p.message,
            format!("{kept}; the next start finds crew in WSL again"),
        ))
    } else if let Err(e) = std::fs::rename(&legacy, dir.join(BACKUP_NAME)) {
        Some(Problem::new(
            format!("cannot rename {} to {BACKUP_NAME}: {e}", legacy.display()),
            kept,
        ))
    } else {
        None
    };
    Ok(match failed {
        None => Outcome::Migrated,
        Some(problem) => Outcome::Partly {
            moved: Box::new(moved),
            problem,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::appfile::{HEADER, Scratch};

    /// A `config.json` as the shell before app.toml wrote it (pretty JSON,
    /// every field present).
    const OLD: &str = r#"{
  "last": {
    "kind": "wsl",
    "distro": "Ubuntu-24.04"
  },
  "native": {
    "exe": "",
    "pinned": false,
    "found": "",
    "path": "",
    "workdir": "C:\\Users\\u"
  },
  "wsl": {
    "Ubuntu-24.04": {
      "exe": "/home/u/crew-rs/target/debug/crew",
      "pinned": true,
      "found": "/home/u/.cargo/bin/crew",
      "path": "/home/u/.local/bin:/usr/bin:/bin",
      "workdir": "~/work"
    },
    "Debian": {
      "exe": "",
      "pinned": false,
      "found": "/usr/local/bin/crew",
      "path": "",
      "workdir": ""
    }
  },
  "ui_lang": "zh-CN",
  "ui_theme": "light"
}"#;

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn config_json_moves_to_app_toml_and_cache_then_becomes_bak() {
        let dir = Scratch::new("migrate");
        std::fs::write(dir.0.join(LEGACY_NAME), OLD).unwrap();
        assert_eq!(run(&dir.0).unwrap(), Outcome::Migrated);
        assert_eq!(names(&dir.0), ["app.toml", "cache.json", "config.json.bak"]);
        let app = std::fs::read_to_string(dir.0.join(appfile::FILE_NAME)).unwrap();
        assert_eq!(
            app,
            format!(
                r#"{HEADER}
[location]
last = "wsl:Ubuntu-24.04"

[location.native]
workdir = 'C:\Users\u'

[location.wsl."Ubuntu-24.04"]
crew = "/home/u/crew-rs/target/debug/crew"
pinned = true
workdir = "~/work"
"#
            )
        );
        let cache = std::fs::read_to_string(dir.0.join(appfile::CACHE_NAME)).unwrap();
        assert_eq!(
            cache,
            r#"{
  "spots": {
    "wsl:Debian": {
      "found": "/usr/local/bin/crew",
      "path": ""
    },
    "wsl:Ubuntu-24.04": {
      "found": "/home/u/.cargo/bin/crew",
      "path": "/home/u/.local/bin:/usr/bin:/bin"
    }
  },
  "ui_theme_seen": "light",
  "ui_lang_seen": "zh-CN"
}"#
        );
        assert_eq!(
            std::fs::read_to_string(dir.0.join(BACKUP_NAME)).unwrap(),
            OLD
        );
        // Debian had only cached fields, so it has no table in app.toml, and
        // what the shell reads back is still what the old file held.
        let file = appfile::AppFile::load(dir.0.join(appfile::FILE_NAME));
        let (mut config, bad) = appfile::location_from(file.good_doc());
        assert!(bad.is_empty(), "{bad:?}");
        appfile::load_cache(&dir.0.join(appfile::CACHE_NAME))
            .0
            .fill(&mut config);
        let old: Config = serde_json::from_str(OLD).unwrap();
        assert_eq!(config, old);
        // A second run changes nothing.
        assert_eq!(run(&dir.0).unwrap(), Outcome::Nothing);
        assert_eq!(
            std::fs::read_to_string(dir.0.join(appfile::FILE_NAME)).unwrap(),
            app
        );
        assert_eq!(names(&dir.0), ["app.toml", "cache.json", "config.json.bak"]);
    }

    #[test]
    fn an_existing_app_toml_wins_over_config_json() {
        let dir = Scratch::new("migrate-both");
        let app = "# mine\n[location]\nlast = \"native\"\n";
        std::fs::write(dir.0.join(appfile::FILE_NAME), app).unwrap();
        std::fs::write(dir.0.join(LEGACY_NAME), OLD).unwrap();
        assert_eq!(run(&dir.0).unwrap(), Outcome::Nothing);
        assert_eq!(names(&dir.0), ["app.toml", "config.json"]);
        assert_eq!(
            std::fs::read_to_string(dir.0.join(appfile::FILE_NAME)).unwrap(),
            app
        );
        assert_eq!(
            std::fs::read_to_string(dir.0.join(LEGACY_NAME)).unwrap(),
            OLD
        );
        // Neither file: a first install, nothing to do.
        let empty = Scratch::new("migrate-none");
        assert_eq!(run(&empty.0).unwrap(), Outcome::Nothing);
        assert!(names(&empty.0).is_empty());
    }

    #[test]
    fn a_broken_config_json_is_left_alone_and_reported() {
        let dir = Scratch::new("migrate-broken");
        let broken = "{\"last\": {\"kind\": \"wsl\"";
        std::fs::write(dir.0.join(LEGACY_NAME), broken).unwrap();
        let p = run(&dir.0).unwrap_err();
        let legacy = dir.0.join(LEGACY_NAME);
        assert!(
            p.message.starts_with(&format!(
                "cannot read the old shell config file {}: ",
                legacy.display()
            )),
            "{p:?}"
        );
        assert_eq!(
            p.hint,
            "pick the run location again; the old file is left as it is"
        );
        assert_eq!(names(&dir.0), ["config.json"]);
        assert_eq!(std::fs::read_to_string(&legacy).unwrap(), broken);
    }

    #[test]
    fn the_page_language_copy_is_not_migrated_as_a_choice() {
        let Moved { toml, cache, .. } =
            from_legacy(r#"{"ui_lang": "en", "ui_theme": "dark", "last": {"kind": "native"}}"#)
                .unwrap();
        assert_eq!(toml, format!("{HEADER}\n[location]\nlast = \"native\"\n"));
        assert_eq!(
            (
                cache.ui_lang_seen.as_deref(),
                cache.ui_theme_seen.as_deref()
            ),
            (Some("en"), Some("dark"))
        );
        assert!(cache.spots.is_empty());
        // An empty old file still leaves an app.toml, so the move is done.
        let Moved { toml, cache, .. } = from_legacy("{}").unwrap();
        assert_eq!(toml, HEADER);
        assert_eq!(cache, Cache::default());
        // Values the shell would not have accepted stay behind.
        let Moved { toml, cache, .. } = from_legacy(
            r#"{"ui_lang": "<b>", "ui_theme": "pink", "last": {"kind": "wsl", "distro": "bad name"}, "wsl": {"bad name": {"exe": "/x"}}}"#,
        )
        .unwrap();
        assert_eq!(toml, HEADER);
        assert_eq!(cache, Cache::default());
        // A distro name past the page's 64-character key limit moves like
        // any other, and so do the locations next to it (review P2-2).
        let long = "d".repeat(65);
        let Moved { config, toml, .. } = from_legacy(&format!(
            r#"{{"last": {{"kind": "wsl", "distro": "{long}"}}, "native": {{"workdir": "/w"}}, "wsl": {{"{long}": {{"workdir": "~"}}, "Ubuntu": {{"exe": "/c"}}}}}}"#
        ))
        .unwrap();
        assert_eq!(
            config.last,
            Some(Location::Wsl {
                distro: long.clone()
            })
        );
        assert_eq!(
            toml,
            format!(
                "{HEADER}\n[location]\nlast = \"wsl:{long}\"\n\n[location.native]\nworkdir = \"/w\"\n\n[location.wsl.Ubuntu]\ncrew = \"/c\"\n\n[location.wsl.{long}]\nworkdir = \"~\"\n"
            )
        );
    }

    /// The old file was read but cache.json cannot be written (a folder of
    /// that name): the move stops, nothing asks for the location again, and
    /// the hint tells what really happens next (review P2-1).
    #[test]
    fn a_failed_write_after_reading_keeps_the_location_for_this_start() {
        let dir = Scratch::new("migrate-partly");
        std::fs::write(dir.0.join(LEGACY_NAME), OLD).unwrap();
        std::fs::create_dir(dir.0.join(appfile::CACHE_NAME)).unwrap();
        let Outcome::Partly { moved, problem } = run(&dir.0).unwrap() else {
            panic!("expected a partial move");
        };
        assert!(
            problem.message.starts_with(&format!(
                "cannot write {}",
                dir.0.join(appfile::CACHE_NAME).display()
            )),
            "{problem:?}"
        );
        assert_eq!(
            problem.hint,
            "config.json is left in place and no longer read; app.toml already holds the run location; the next start finds crew in WSL again"
        );
        let old: Config = serde_json::from_str(OLD).unwrap();
        assert_eq!(moved.config, old);
        assert_eq!(moved.cache.ui_lang_seen.as_deref(), Some("zh-CN"));
        assert!(dir.0.join(appfile::FILE_NAME).is_file());
        assert_eq!(
            std::fs::read_to_string(dir.0.join(LEGACY_NAME)).unwrap(),
            OLD
        );
        assert!(!dir.0.join(BACKUP_NAME).exists());
        // The next start finds app.toml and leaves config.json alone.
        assert_eq!(run(&dir.0).unwrap(), Outcome::Nothing);
    }

    /// app.toml itself cannot be written: this start still has the location
    /// from config.json, and the next start tries the move again.
    #[cfg(unix)]
    #[test]
    fn an_unwritable_folder_moves_nothing_and_still_knows_the_location() {
        use std::os::unix::fs::PermissionsExt;
        let dir = Scratch::new("migrate-readonly");
        std::fs::write(dir.0.join(LEGACY_NAME), OLD).unwrap();
        std::fs::set_permissions(&dir.0, std::fs::Permissions::from_mode(0o555)).unwrap();
        let probe = dir.0.join("probe");
        let writable = std::fs::write(&probe, "").is_ok();
        let outcome = run(&dir.0);
        std::fs::set_permissions(&dir.0, std::fs::Permissions::from_mode(0o755)).unwrap();
        if writable {
            // Running as root: the folder cannot be made read-only here.
            return;
        }
        let Ok(Outcome::Partly { moved, problem }) = outcome else {
            panic!("expected a partial move: {outcome:?}");
        };
        assert!(problem.message.starts_with("cannot write "), "{problem:?}");
        assert!(problem.hint.contains("the next start tries the move again"));
        assert_eq!(
            moved.config.last,
            serde_json::from_str::<Config>(OLD).unwrap().last
        );
        assert_eq!(names(&dir.0), ["config.json"]);
    }
}
