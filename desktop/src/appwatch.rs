//! Hand edits of `app.toml` reach the page while the app runs (ADR 0006
//! decision 6, PLAN §4.36.6).
//!
//! `notify` watches the app's config folder, not the file: an atomic
//! replace (the shell's own writes, most editors' "write a new file, then
//! rename") would leave a watch on the old file behind. When `app.toml` is
//! a symlink, the folder of the file it points to is watched as well. An
//! event is only a reason to look; whether anything changed is decided by
//! the file's bytes ([`AppFile::refresh`]), which the shell also records for
//! its own writes, so those never echo back as a change. This knows nothing
//! about TOML.
//!
//! The debounce is written after `src/staff/watch.rs` (PLAN §4.35.4), and
//! the mount table reading after `src/infra/watch.rs`; the shell does not
//! depend on the main crate, so it cannot share that code.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::appfile::{self, AppFile};

/// How long the folder has to stay quiet after the last event that counts
/// before the file is read (an estimate, same as PLAN §4.35.4: an editor's
/// "delete, then create" lands well within it).
pub const QUIET: Duration = Duration::from_millis(150);
/// While events keep coming, the file is still read this long after the
/// first one.
pub const MAX_DELAY: Duration = Duration::from_secs(1);

/// File systems that report no file events (PLAN §4.35.5; 2026-12-07 WSL2's
/// `/mnt/c` reported none at all).
const BLIND_FILESYSTEMS: &[&str] = &["9p", "drvfs", "cifs", "smb3", "nfs", "nfs4"];

/// What is watched: the names of the files whose events count (`app.toml`,
/// and the file it links to) and their folders.
///
/// Files are matched by name, not by whole path: macOS's FSEvents reports
/// canonical paths (notify 8.2.2 `src/fsevent.rs`), which differ from the
/// watched ones when a folder on the way is a symlink (`/var` →
/// `/private/var`). For the same reason a folder's own events are matched
/// against its canonical form too (review P2-7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Targets {
    names: Vec<OsString>,
    dirs: Vec<PathBuf>,
    /// Every way an event may name a watched folder, with that folder:
    /// itself, and its canonical form when that differs.
    aliases: Vec<(PathBuf, PathBuf)>,
}

impl Targets {
    /// `path` and its folder; when `path` is a symlink, also the file it
    /// points to and that file's folder (unless it is the same folder).
    pub fn of(path: &Path) -> Targets {
        let mut names: Vec<OsString> = path.file_name().map(OsString::from).into_iter().collect();
        let mut dirs: Vec<PathBuf> = path.parent().map(Path::to_path_buf).into_iter().collect();
        if let Ok(real) = appfile::real_target(path)
            && real != path
        {
            if let Some(dir) = real.parent() {
                let same =
                    |d: &PathBuf| d == dir || std::fs::canonicalize(d).is_ok_and(|c| c == dir);
                if !dirs.iter().any(same) {
                    dirs.push(dir.to_path_buf());
                }
            }
            if let Some(name) = real.file_name()
                && !names.iter().any(|n| n == name)
            {
                names.push(name.to_os_string());
            }
        }
        let mut aliases = Vec::new();
        for dir in &dirs {
            aliases.push((dir.clone(), dir.clone()));
            if let Ok(real) = std::fs::canonicalize(dir)
                && real != *dir
            {
                aliases.push((real, dir.clone()));
            }
        }
        Targets {
            names,
            dirs,
            aliases,
        }
    }

    /// The watched folder `p` names, in whichever form.
    fn dir_of(&self, p: &Path) -> Option<&PathBuf> {
        self.aliases
            .iter()
            .find(|(alias, _)| alias == p)
            .map(|(_, dir)| dir)
    }

    /// Whether an event may mean the file changed. Reads (`Access`) never
    /// do: the shell reading the file produces them. A lost-events signal
    /// (`Rescan`, a backend error) or an event without paths may hide a
    /// change, so it counts; otherwise events naming one of the files do,
    /// not the shell's temp file or `cache.json`, and so do events on a
    /// watched folder itself (removed or moved away: the file went with it).
    pub fn counts(&self, event: &notify::Result<notify::Event>) -> bool {
        match event {
            Err(_) => true,
            Ok(event) if event.need_rescan() => true,
            Ok(event) if event.kind.is_access() => false,
            Ok(event) => {
                event.paths.is_empty()
                    || event.paths.iter().any(|p| {
                        p.file_name()
                            .is_some_and(|n| self.names.iter().any(|m| m == n))
                            || self.dir_of(p).is_some()
                    })
            }
        }
    }

    /// The watched folders an event is about themselves (removed, moved):
    /// their watch is gone with the old folder and has to be set again.
    pub fn touched_dirs(&self, event: &notify::Result<notify::Event>) -> Vec<PathBuf> {
        match event {
            Ok(event) if !event.kind.is_access() => event
                .paths
                .iter()
                .filter_map(|p| self.dir_of(p).cloned())
                .collect(),
            _ => Vec::new(),
        }
    }
}

/// The debounce (a pure function): `first` is the round's first event that
/// counted, `last` the latest one. `None` when the round is due now,
/// otherwise when to wake up.
pub fn deadline(first: Instant, last: Instant, now: Instant) -> Option<Instant> {
    let due = (last + QUIET).min(first + MAX_DELAY);
    (now < due).then_some(due)
}

/// One debounce round: the first and the latest event that counted. The
/// watch thread runs on it, and so do the timeline tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Round(Option<(Instant, Instant)>);

/// What the watch thread does next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wait {
    /// No round: wait for an event however long it takes.
    Idle,
    /// Wait for an event until then, and read the file if none comes.
    Until(Instant),
    /// Read the file now.
    Due,
}

impl Round {
    /// No round: the file was read, the next event starts a new one.
    pub fn idle() -> Round {
        Round(None)
    }

    /// A round as if an event had come at `now`: the watch starts with one,
    /// so an edit made between the start's read of the file and the watch
    /// being set is not missed.
    pub fn started(now: Instant) -> Round {
        Round(Some((now, now)))
    }

    /// An event that counts came at `now`.
    pub fn event(&mut self, now: Instant) {
        self.0 = Some((self.0.map_or(now, |(first, _)| first), now));
    }

    pub fn wait(&self, now: Instant) -> Wait {
        match self.0 {
            None => Wait::Idle,
            Some((first, last)) => match deadline(first, last, now) {
                None => Wait::Due,
                Some(due) => Wait::Until(due),
            },
        }
    }
}

/// The folders under watch, kept in step with [`Targets`] after every round.
struct Watching<W: notify::Watcher> {
    watcher: W,
    path: PathBuf,
    targets: Targets,
    watched: BTreeSet<PathBuf>,
    touched: BTreeSet<PathBuf>,
}

impl<W: notify::Watcher> Watching<W> {
    /// Watches `dir` again from scratch; warns when it cannot, or when the
    /// file system it is on reports no events.
    fn add(&mut self, dir: &Path, warn: &dyn Fn(&str)) -> Result<(), String> {
        let _ = self.watcher.unwatch(dir);
        self.watched.remove(dir);
        if !dir.is_dir() {
            return Err("the folder does not exist".to_owned());
        }
        self.watcher
            .watch(dir, notify::RecursiveMode::NonRecursive)
            .map_err(|e| e.to_string())?;
        self.watched.insert(dir.to_path_buf());
        if let Some(reason) = blind(dir) {
            warn(&cannot_watch(dir, &reason));
        }
        Ok(())
    }

    /// After a round: the symlink may point elsewhere now, and a folder that
    /// was removed and made again needs a new watch. A folder that is still
    /// gone gets one stderr line; nothing polls for it to come back.
    fn sync(&mut self, warn: &dyn Fn(&str)) {
        let want = Targets::of(&self.path);
        for dir in self.watched.clone() {
            if !want.dirs.contains(&dir) {
                let _ = self.watcher.unwatch(&dir);
                self.watched.remove(&dir);
            }
        }
        for dir in &want.dirs {
            if (!self.watched.contains(dir) || self.touched.contains(dir))
                && let Err(reason) = self.add(dir, warn)
            {
                warn(&cannot_watch(dir, &reason));
            }
        }
        self.touched.clear();
        self.targets = want;
    }
}

/// Starts watching for changes to `file` on a thread of its own. After every
/// quiet round the thread reads the file under `file`'s lock; when that read
/// or one made by a write since found bytes the shell had not seen
/// ([`AppFile::outside_changes`]), `on_change` runs (after the lock is let
/// go). Problems found later (a folder removed, a blind file system) go to
/// `warn` as a whole stderr text. The thread lives as long as the process.
/// An `Err` is the reason the config folder cannot be watched; edits then
/// apply at the next start, and nothing polls instead.
pub fn spawn(
    file: Arc<Mutex<AppFile>>,
    on_change: impl Fn() + Send + 'static,
    warn: impl Fn(&str) + Send + 'static,
) -> Result<(), String> {
    let path = file
        .lock()
        .map_err(|_| "the shell state is corrupted")?
        .path()
        .to_path_buf();
    let targets = Targets::of(&path);
    let Some(dir) = targets.dirs.first().cloned() else {
        return Err(format!("{} names no file in a folder", path.display()));
    };
    let (tx, rx) = mpsc::channel();
    // The callback runs on notify's own thread and only hands the event on.
    let watcher = notify::recommended_watcher(move |event| {
        let _ = tx.send(event);
    })
    .map_err(|e| e.to_string())?;
    let mut watching = Watching {
        watcher,
        path,
        targets: targets.clone(),
        watched: BTreeSet::new(),
        touched: BTreeSet::new(),
    };
    watching.add(&dir, &warn)?;
    for extra in &targets.dirs[1..] {
        if let Err(reason) = watching.add(extra, &warn) {
            warn(&cannot_watch(extra, &reason));
        }
    }
    std::thread::Builder::new()
        .name("app-toml-watch".to_owned())
        .spawn(move || {
            let mut round = Round::started(Instant::now());
            let mut seen = 0;
            loop {
                let next = match round.wait(Instant::now()) {
                    Wait::Idle => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
                    Wait::Due => Err(RecvTimeoutError::Timeout),
                    Wait::Until(due) => {
                        rx.recv_timeout(due.saturating_duration_since(Instant::now()))
                    }
                };
                match next {
                    Ok(event) => {
                        watching
                            .touched
                            .extend(watching.targets.touched_dirs(&event));
                        if watching.targets.counts(&event) {
                            round.event(Instant::now());
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {
                        round = Round::idle();
                        // Watch again first: a write after this read then
                        // has its event.
                        watching.sync(&warn);
                        let outside = file.lock().map(|mut f| {
                            f.refresh();
                            f.outside_changes()
                        });
                        if let Ok(outside) = outside
                            && outside != seen
                        {
                            seen = outside;
                            on_change();
                        }
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        })
        .map(|_| ())
        .map_err(|e| format!("cannot start the watch thread: {e}"))
}

/// The stderr text for a folder that cannot be watched, or whose events
/// will not come (PLAN §4.36.6, §4.36.8).
pub fn cannot_watch(dir: &Path, reason: &str) -> String {
    format!(
        "crew-desktop: cannot watch {} for changes to app.toml: {reason}\nhint: edits made outside the app apply at the next start",
        dir.display()
    )
}

/// Why `dir` will get no file events, when that can be told in advance.
fn blind(dir: &Path) -> Option<String> {
    let fs = if cfg!(target_os = "linux") {
        std::fs::read_to_string("/proc/self/mountinfo")
            .ok()
            .and_then(|m| fs_type_in(&m, dir))
    } else {
        None
    };
    blind_reason(fs.as_deref(), &dir.to_string_lossy())
}

/// The pure part of [`blind`]: `fs` is the file system type `dir` is on
/// (Linux only). A UNC path (`\\server\share\…`, `\\?\UNC\…`) is a network
/// share; `\\?\C:\…` and `\\.\…` are local.
pub fn blind_reason(fs: Option<&str>, dir: &str) -> Option<String> {
    let unc = dir.starts_with(r"\\?\UNC\")
        || (dir.starts_with(r"\\") && !dir.starts_with(r"\\?\") && !dir.starts_with(r"\\.\"));
    if unc {
        return Some("it is on a network share, which may report no file events".to_owned());
    }
    let fs = fs.filter(|fs| BLIND_FILESYSTEMS.contains(fs))?;
    Some(format!("it is on {fs}, which reports no file events"))
}

/// The file system type of the longest mount point that holds `path`
/// (compared by path components: `/mnt/c` is not a prefix of `/mnt/cd`).
/// Lines as in proc(5): the 5th field is the mount point (spaces and the
/// like written as `\040`), the first field after ` - ` the type.
pub fn fs_type_in(mountinfo: &str, path: &Path) -> Option<String> {
    let mut best: Option<(usize, &str)> = None;
    for line in mountinfo.lines() {
        let Some((head, tail)) = line.split_once(" - ") else {
            continue;
        };
        let Some(mount) = head.split(' ').nth(4) else {
            continue;
        };
        let Some(fs) = tail.split(' ').next() else {
            continue;
        };
        let mount = PathBuf::from(unescape_mount(mount));
        if path.starts_with(&mount) {
            let depth = mount.components().count();
            if best.is_none_or(|(d, _)| depth >= d) {
                best = Some((depth, fs));
            }
        }
    }
    best.map(|(_, fs)| fs.to_owned())
}

/// mountinfo writes a space, tab, newline or backslash in a mount point as
/// a three-digit octal escape.
fn unescape_mount(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\'
            && let Some(code) = bytes
                .get(i + 1..i + 4)
                .and_then(|d| std::str::from_utf8(d).ok())
                .and_then(|d| u8::from_str_radix(d, 8).ok())
        {
            out.push(code);
            i += 4;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests;
