//! The user's theme files (ADR 0009 §3.9, DESIGN 15): the `themes/` folder
//! next to `app.toml`. The shell only picks files by name, size and count
//! and hands their bytes to the page as text; it never parses or checks
//! what is in them, the page does.
//!
//! The watch ([`crate::appwatch::spawn_themes`]) and `get_themes` both scan
//! the folder and record the result here; `revision` goes up whenever a
//! scan finds something different from the one before.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;

/// The folder's name inside the app's config folder.
pub const DIR_NAME: &str = "themes";
/// The largest file read (Zed's largest built-in theme is 82 KB, measured
/// 2026-12-09).
pub const MAX_FILE: u64 = 1 << 20;
/// The most bytes read in one scan, over all files.
pub const MAX_TOTAL: u64 = 8 << 20;
/// The most files read in one scan.
pub const MAX_FILES: usize = 64;
/// How long to wait before reading a file a second time (review P1-3: an
/// editor on Windows may hold the file locked for a moment while saving).
pub const RETRY_AFTER: Duration = Duration::from_millis(100);

/// Why a file in the folder has no text this time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Problem {
    /// Larger than [`MAX_FILE`].
    TooLarge,
    NotUtf8,
    /// Could not be read, twice.
    Unreadable,
    /// Past [`MAX_FILES`] files, or past [`MAX_TOTAL`] bytes; not read.
    OverLimit,
}

/// One file of the folder: its text, or why there is none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ThemeFile {
    pub name: String,
    pub text: Option<String>,
    pub problem: Option<Problem>,
}

/// What one scan found. `error` is why the folder itself could not be
/// listed; `files` is then empty.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Scan {
    pub files: Vec<ThemeFile>,
    pub error: Option<String>,
}

/// `get_themes`'s reply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct View {
    pub dir: String,
    pub revision: u64,
    pub files: Vec<ThemeFile>,
    pub error: Option<String>,
}

/// Whether a file name is one of the folder's theme files: ends in `.json`
/// (any ASCII case) and does not start with a dot (editors' swap and backup
/// files, `.DS_Store` and the like).
pub fn eligible_name(name: &str) -> bool {
    let b = name.as_bytes();
    !name.starts_with('.') && b.len() > 5 && b[b.len() - 5..].eq_ignore_ascii_case(b".json")
}

/// The eligible names in `dir`, in byte order. Names that are not UTF-8
/// cannot be told to the page and are left out.
fn names(dir: &Path) -> std::io::Result<Vec<String>> {
    let mut names: Vec<String> = std::fs::read_dir(dir)?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| eligible_name(n))
        .collect();
    names.sort();
    Ok(names)
}

/// What a name in the folder is, looked at through symlinks.
enum Kind {
    /// Gone, a dangling link, or not a regular file: not one of the files.
    Skip,
    /// A regular file of this size.
    File(u64),
    /// Its metadata could not be read (it may still be a file).
    Unknown,
}

fn kind(path: &Path) -> Kind {
    match std::fs::metadata(path) {
        Ok(m) if m.is_file() => Kind::File(m.len()),
        Ok(_) => Kind::Skip,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Kind::Skip,
        Err(_) => Kind::Unknown,
    }
}

/// The files the scan will read, in order (the first [`MAX_FILES`]
/// regular files), then the dangling symlinks among the eligible names: the
/// file one points to may appear later (review P2-1). The watch uses it to
/// find the folders symlinks point into.
pub fn files(dir: &Path) -> Vec<PathBuf> {
    let Ok(names) = names(dir) else {
        return Vec::new();
    };
    let paths: Vec<PathBuf> = names.into_iter().map(|n| dir.join(n)).collect();
    let mut out: Vec<PathBuf> = paths
        .iter()
        .filter(|p| !matches!(kind(p), Kind::Skip))
        .take(MAX_FILES)
        .cloned()
        .collect();
    out.extend(
        paths
            .into_iter()
            .filter(|p| {
                std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink())
                    && std::fs::metadata(p).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
            })
            .take(MAX_FILES),
    );
    out
}

/// Reads at most one byte past [`MAX_FILE`], however large the file has
/// grown since its size was looked at.
fn read_capped(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(MAX_FILE + 1)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Scans `dir` with the real file system.
pub fn scan(dir: &Path) -> Scan {
    scan_with(dir, &mut read_capped, &mut std::thread::sleep)
}

/// The outcome of reading one file once.
enum Read1 {
    Gone,
    /// With the size its metadata gave, if any: the bytes it holds back
    /// from the total until it is read again.
    Failed(Option<u64>),
    Done(ThemeFile),
}

/// [`scan`] with the reading and the pause handed in (tests make a read
/// fail once). The listing is the real one.
///
/// Rules (ADR 0009 §3.9): the first [`MAX_FILES`] regular files are read,
/// the rest are `over_limit`; a file over [`MAX_FILE`] is `too_large`; a
/// file that would take the bytes read past [`MAX_TOTAL`] is `over_limit`.
/// A file that could not be read is read again once, after one
/// [`RETRY_AFTER`] pause for all of them; still failing it is `unreadable`,
/// gone by then it is left out.
pub fn scan_with(
    dir: &Path,
    read: &mut dyn FnMut(&Path) -> std::io::Result<Vec<u8>>,
    pause: &mut dyn FnMut(Duration),
) -> Scan {
    let names = match names(dir) {
        Ok(n) => n,
        Err(e) => {
            return Scan {
                files: Vec::new(),
                error: Some(format!("cannot read {}: {e}", dir.display())),
            };
        }
    };
    let mut total = 0u64;
    let mut once = |name: &str, total: &mut u64| -> Read1 {
        let path = dir.join(name);
        let size = match kind(&path) {
            Kind::Skip => return Read1::Gone,
            Kind::File(size) => Some(size),
            Kind::Unknown => None,
        };
        let file = |text: Option<String>, problem: Option<Problem>| ThemeFile {
            name: name.to_owned(),
            text,
            problem,
        };
        if size.is_some_and(|s| s > MAX_FILE) {
            return Read1::Done(file(None, Some(Problem::TooLarge)));
        }
        if size.is_some_and(|s| *total + s > MAX_TOTAL) {
            return Read1::Done(file(None, Some(Problem::OverLimit)));
        }
        let bytes = match read(&path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Read1::Gone,
            Err(_) => return Read1::Failed(size),
        };
        let len = bytes.len() as u64;
        if len > MAX_FILE {
            return Read1::Done(file(None, Some(Problem::TooLarge)));
        }
        if *total + len > MAX_TOTAL {
            return Read1::Done(file(None, Some(Problem::OverLimit)));
        }
        *total += len;
        Read1::Done(match String::from_utf8(bytes) {
            Ok(text) => file(Some(text), None),
            Err(_) => file(None, Some(Problem::NotUtf8)),
        })
    };
    // `Err` marks a file to read again, with the bytes kept for it: a file
    // locked for a moment keeps its place in the total, so the result does
    // not depend on which read failed (review P2-2).
    let mut slots: Vec<(String, Result<ThemeFile, u64>)> = Vec::new();
    let mut counted = 0;
    for name in names {
        if counted >= MAX_FILES {
            if !matches!(kind(&dir.join(&name)), Kind::Skip) {
                slots.push((
                    name.clone(),
                    Ok(ThemeFile {
                        name,
                        text: None,
                        problem: Some(Problem::OverLimit),
                    }),
                ));
            }
            continue;
        }
        match once(&name, &mut total) {
            Read1::Gone => continue,
            Read1::Failed(size) => {
                let kept = size.filter(|s| total + s <= MAX_TOTAL).unwrap_or(0);
                total += kept;
                slots.push((name, Err(kept)));
            }
            Read1::Done(f) => slots.push((name, Ok(f))),
        }
        counted += 1;
    }
    let mut files = Vec::with_capacity(slots.len());
    let again = slots.iter().any(|(_, f)| f.is_err());
    if again {
        pause(RETRY_AFTER);
    }
    for (name, slot) in slots {
        match slot {
            Ok(f) => files.push(f),
            Err(kept) => {
                total -= kept;
                match once(&name, &mut total) {
                    Read1::Gone => {}
                    Read1::Failed(_) => files.push(ThemeFile {
                        name,
                        text: None,
                        problem: Some(Problem::Unreadable),
                    }),
                    Read1::Done(f) => files.push(f),
                }
            }
        }
    }
    Scan { files, error: None }
}

/// The folder and the last scan's result. Scans run one at a time
/// (`scanning`), so a slow scan cannot record an older state over a newer
/// one; `last` is only held to compare and record, never while reading.
pub struct ThemeDir {
    dir: PathBuf,
    scanning: Mutex<()>,
    last: Mutex<Option<(Scan, u64)>>,
}

/// The outcome of [`ThemeDir::refresh`].
pub struct Refreshed {
    pub view: View,
    /// The scan differs from an earlier one. The first scan is no change:
    /// nobody has seen anything yet.
    pub changed: bool,
}

impl ThemeDir {
    pub fn new(dir: PathBuf) -> ThemeDir {
        ThemeDir {
            dir,
            scanning: Mutex::new(()),
            last: Mutex::new(None),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Scans the folder and records the result; `Err` when the shell's
    /// state is corrupted (a thread panicked holding a lock).
    pub fn refresh(&self) -> Result<Refreshed, String> {
        self.refresh_with(&mut || scan(&self.dir))
    }

    fn refresh_with(&self, scan: &mut dyn FnMut() -> Scan) -> Result<Refreshed, String> {
        const CORRUPT: &str = "the shell state is corrupted";
        let _one = self.scanning.lock().map_err(|_| CORRUPT)?;
        let now = scan();
        let mut last = self.last.lock().map_err(|_| CORRUPT)?;
        let (revision, changed) = match last.as_ref() {
            None => (1, false),
            Some((before, revision)) if *before == now => (*revision, false),
            Some((_, revision)) => (revision + 1, true),
        };
        let view = View {
            dir: self.dir.display().to_string(),
            revision,
            files: now.files.clone(),
            error: now.error.clone(),
        };
        *last = Some((now, revision));
        Ok(Refreshed { view, changed })
    }
}

#[cfg(test)]
mod tests;
