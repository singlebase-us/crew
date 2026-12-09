use super::*;

use crate::appfile::Scratch;

fn write(dir: &Path, name: &str, bytes: &[u8]) {
    std::fs::write(dir.join(name), bytes).unwrap();
}

fn names_of(scan: &Scan) -> Vec<&str> {
    scan.files.iter().map(|f| f.name.as_str()).collect()
}

fn text(name: &str, text: &str) -> ThemeFile {
    ThemeFile {
        name: name.to_owned(),
        text: Some(text.to_owned()),
        problem: None,
    }
}

fn problem(name: &str, problem: Problem) -> ThemeFile {
    ThemeFile {
        name: name.to_owned(),
        text: None,
        problem: Some(problem),
    }
}

#[test]
fn only_json_files_on_the_first_level_are_picked() {
    for name in ["a.json", "One.JSON", "x.Json", "z y.json", "主题.json"] {
        assert!(eligible_name(name), "{name}");
    }
    for name in [
        ".json",
        ".hidden.json",
        "a.json~",
        "a.json.swp",
        "a.jsonc",
        "json",
        "a.toml",
    ] {
        assert!(!eligible_name(name), "{name}");
    }
    let dir = Scratch::new("themedir-filter");
    write(&dir.0, "b.json", b"{\"b\":1}");
    write(&dir.0, "A.JSON", b"{}");
    write(&dir.0, ".b.json.swp", b"x");
    write(&dir.0, ".a.json", b"x");
    write(&dir.0, "notes.txt", b"x");
    std::fs::create_dir(dir.0.join("dir.json")).unwrap();
    std::fs::create_dir(dir.0.join("sub")).unwrap();
    write(&dir.0.join("sub"), "deep.json", b"{}");
    let scan = scan(&dir.0);
    assert_eq!(scan.error, None);
    // Byte order: upper case first.
    assert_eq!(
        scan.files,
        [text("A.JSON", "{}"), text("b.json", "{\"b\":1}")]
    );
}

/// The page gets the file's bytes unchanged: no parsing, no trimming, not
/// even of a byte order mark or of text that is not JSON at all.
#[test]
fn the_text_is_the_files_bytes() {
    let dir = Scratch::new("themedir-bytes");
    let odd = "\u{feff}{ \"name\": \"x\", // comment\r\n\t}\n";
    write(&dir.0, "a.json", odd.as_bytes());
    write(&dir.0, "b.json", b"not json");
    write(&dir.0, "c.json", b"");
    write(&dir.0, "d.json", b"\xff\xfe{}");
    let scan = scan(&dir.0);
    assert_eq!(
        scan.files,
        [
            text("a.json", odd),
            text("b.json", "not json"),
            text("c.json", ""),
            problem("d.json", Problem::NotUtf8),
        ]
    );
}

#[test]
fn files_past_the_limits_are_named_but_not_read() {
    let dir = Scratch::new("themedir-limits");
    // One byte over the single-file limit; exactly at it is fine.
    write(&dir.0, "big.json", &vec![b' '; MAX_FILE as usize + 1]);
    write(&dir.0, "edge.json", &vec![b' '; MAX_FILE as usize]);
    let scan1 = scan(&dir.0);
    assert_eq!(scan1.files[0], problem("big.json", Problem::TooLarge));
    assert_eq!(scan1.files[1].problem, None);
    assert_eq!(
        scan1.files[1].text.as_deref().map(str::len),
        Some(MAX_FILE as usize)
    );

    // The total: eight 1 MiB files fill it; the ninth and a small one after
    // it are over it, an empty one still fits.
    let total = Scratch::new("themedir-total");
    for i in 0..9 {
        write(
            &total.0,
            &format!("t{i}.json"),
            &vec![b' '; MAX_FILE as usize],
        );
    }
    write(&total.0, "u-small.json", b"{}");
    write(&total.0, "v-empty.json", b"");
    let scan2 = scan(&total.0);
    let problems: Vec<_> = scan2.files.iter().map(|f| f.problem).collect();
    let mut want = vec![None; 8];
    want.extend([Some(Problem::OverLimit), Some(Problem::OverLimit), None]);
    assert_eq!(problems, want);

    // The count: files past the 64th are listed as over the limit.
    let many = Scratch::new("themedir-count");
    for i in 0..MAX_FILES + 2 {
        write(&many.0, &format!("{i:03}.json"), b"{}");
    }
    // Folders and other names do not take a place.
    std::fs::create_dir(many.0.join("000-dir.json")).unwrap();
    write(&many.0, "000.txt", b"");
    let scan3 = scan(&many.0);
    assert_eq!(scan3.files.len(), MAX_FILES + 2);
    assert!(scan3.files[..MAX_FILES].iter().all(|f| f.problem.is_none()));
    assert_eq!(
        scan3.files[MAX_FILES..],
        [
            problem("064.json", Problem::OverLimit),
            problem("065.json", Problem::OverLimit),
        ]
    );
    assert_eq!(files(&many.0).len(), MAX_FILES);
}

/// Review P1-3: a file locked for a moment (an editor saving it on Windows)
/// is read again once, after one pause for the whole scan.
#[test]
fn an_unreadable_file_is_read_again_once() {
    let dir = Scratch::new("themedir-retry");
    write(&dir.0, "a.json", b"{\"a\":1}");
    write(&dir.0, "b.json", b"{\"b\":1}");
    write(&dir.0, "c.json", b"{\"c\":1}");
    let mut calls: Vec<String> = Vec::new();
    let mut pauses = Vec::new();
    // `a` fails once, `b` always, `c` never.
    let scan = scan_with(
        &dir.0,
        &mut |p: &Path| {
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            let first = !calls.contains(&name);
            calls.push(name.clone());
            match name.as_str() {
                "a.json" if first => Err(std::io::Error::other("sharing violation")),
                "b.json" => Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied)),
                _ => std::fs::read(p),
            }
        },
        &mut |d| pauses.push(d),
    );
    assert_eq!(
        scan.files,
        [
            text("a.json", "{\"a\":1}"),
            problem("b.json", Problem::Unreadable),
            text("c.json", "{\"c\":1}"),
        ]
    );
    assert_eq!(calls, ["a.json", "b.json", "c.json", "a.json", "b.json"]);
    assert_eq!(pauses, [RETRY_AFTER]);

    // Nothing failed: no pause. Gone by the second read: left out.
    let mut pauses = Vec::new();
    let mut tries = 0;
    let scan = scan_with(
        &dir.0,
        &mut |p: &Path| {
            if p.ends_with("a.json") {
                tries += 1;
                return Err(if tries == 1 {
                    std::io::Error::other("locked")
                } else {
                    std::io::Error::from(std::io::ErrorKind::NotFound)
                });
            }
            Ok(b"{}".to_vec())
        },
        &mut |d| pauses.push(d),
    );
    assert_eq!(names_of(&scan), ["b.json", "c.json"]);
    assert_eq!(pauses, [RETRY_AFTER]);
    let mut pauses = Vec::new();
    scan_with(&dir.0, &mut |_| Ok(Vec::new()), &mut |d| pauses.push(d));
    assert!(pauses.is_empty());
}

#[test]
fn a_folder_that_cannot_be_read_is_an_error() {
    let dir = Scratch::new("themedir-missing");
    let missing = dir.0.join(DIR_NAME);
    let scan = scan(&missing);
    assert!(scan.files.is_empty());
    let error = scan.error.unwrap();
    assert!(
        error.starts_with(&format!("cannot read {}: ", missing.display())),
        "{error}"
    );
    assert!(files(&missing).is_empty());
}

/// Symlinks are followed: a link to a file is that file, a dangling link
/// is no file.
#[cfg(unix)]
#[test]
fn symlinks_are_followed() {
    let root = Scratch::new("themedir-links");
    let themes = root.0.join(DIR_NAME);
    let dots = root.0.join("dotfiles");
    std::fs::create_dir(&themes).unwrap();
    std::fs::create_dir(&dots).unwrap();
    write(&dots, "mine.json", b"{\"mine\":1}");
    std::os::unix::fs::symlink(dots.join("mine.json"), themes.join("a.json")).unwrap();
    std::os::unix::fs::symlink(dots.join("gone.json"), themes.join("b.json")).unwrap();
    std::os::unix::fs::symlink(&dots, themes.join("c.json")).unwrap();
    assert_eq!(scan(&themes).files, [text("a.json", "{\"mine\":1}")]);
    // The watch also gets the dangling link: its file may appear later.
    assert_eq!(
        files(&themes),
        [themes.join("a.json"), themes.join("b.json")]
    );
}

/// The snapshot comparison: `revision` starts at 1 and goes up only when a
/// scan differs from the one before, and the first scan is no change.
#[test]
fn the_revision_moves_only_when_the_folder_changed() {
    let dir = Scratch::new("themedir-revision");
    let themes = ThemeDir::new(dir.0.clone());
    let first = themes.refresh().unwrap();
    assert_eq!((first.view.revision, first.changed), (1, false));
    assert_eq!(first.view.dir, dir.0.display().to_string());
    assert!(first.view.files.is_empty());
    let same = themes.refresh().unwrap();
    assert_eq!((same.view.revision, same.changed), (1, false));

    write(&dir.0, "a.json", b"{}");
    let added = themes.refresh().unwrap();
    assert_eq!((added.view.revision, added.changed), (2, true));
    assert_eq!(added.view.files, [text("a.json", "{}")]);
    // Same bytes saved again: no change.
    write(&dir.0, "a.json", b"{}");
    assert!(!themes.refresh().unwrap().changed);
    // A problem appearing is a change, and so is it going away.
    let mut flaky = || Scan {
        files: vec![problem("a.json", Problem::Unreadable)],
        error: None,
    };
    let locked = themes.refresh_with(&mut flaky).unwrap();
    assert_eq!((locked.view.revision, locked.changed), (3, true));
    let back = themes.refresh().unwrap();
    assert_eq!((back.view.revision, back.changed), (4, true));
    std::fs::remove_file(dir.0.join("a.json")).unwrap();
    let removed = themes.refresh().unwrap();
    assert_eq!((removed.view.revision, removed.changed), (5, true));
    assert!(removed.view.files.is_empty());
}

/// `get_themes`'s JSON as the page reads it (ADR 0009 §3.9).
#[test]
fn the_view_serializes_as_the_page_expects() {
    let view = View {
        dir: "/cfg/themes".to_owned(),
        revision: 3,
        files: vec![
            text("a.json", "{}"),
            problem("b.json", Problem::TooLarge),
            problem("c.json", Problem::NotUtf8),
            problem("d.json", Problem::Unreadable),
            problem("e.json", Problem::OverLimit),
        ],
        error: None,
    };
    assert_eq!(
        serde_json::to_value(&view).unwrap(),
        serde_json::json!({
            "dir": "/cfg/themes",
            "revision": 3,
            "files": [
                {"name": "a.json", "text": "{}", "problem": null},
                {"name": "b.json", "text": null, "problem": "too_large"},
                {"name": "c.json", "text": null, "problem": "not_utf8"},
                {"name": "d.json", "text": null, "problem": "unreadable"},
                {"name": "e.json", "text": null, "problem": "over_limit"},
            ],
            "error": null,
        })
    );
}

/// Review P2-2: a file read again keeps its place in the total. Near the
/// 8 MiB limit, the locked first file is still read and the last one is
/// over the limit, the same as when nothing was locked.
#[test]
fn a_file_read_again_keeps_its_place_in_the_total() {
    let dir = Scratch::new("themedir-retry-total");
    for name in ["a", "b", "c", "d", "e", "f", "g", "h", "i"] {
        write(
            &dir.0,
            &format!("{name}.json"),
            &vec![b' '; MAX_FILE as usize],
        );
    }
    let problems =
        |scan: &Scan| -> Vec<Option<Problem>> { scan.files.iter().map(|f| f.problem).collect() };
    let mut want = vec![None; 8];
    want.push(Some(Problem::OverLimit));
    assert_eq!(problems(&scan(&dir.0)), want);
    let mut first = true;
    let locked = scan_with(
        &dir.0,
        &mut |p: &Path| {
            if p.ends_with("a.json") && std::mem::take(&mut first) {
                return Err(std::io::Error::other("sharing violation"));
            }
            std::fs::read(p)
        },
        &mut |_| {},
    );
    assert_eq!(problems(&locked), want);
}
