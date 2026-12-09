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
//! The same watch, in its folder mode ([`spawn_themes`]), follows the
//! `themes/` folder (ADR 0009 §3.9): every theme file in it, the folders
//! of the files its symlinks point to, and the config folder above it, so
//! the folder removed and made again is watched again.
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
use crate::themedir;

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
/// and the file it links to) and their folders; in the folder mode, also
/// every theme file name in the `themes/` folder.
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
    /// The folder mode's `themes/`: any theme file name in it counts.
    pattern_dir: Option<PathBuf>,
    /// Folders that may be missing without a warning: the folder mode
    /// watches the config folder for them to come back.
    quiet: Vec<PathBuf>,
    /// Folders not checked for a blind file system: the `app.toml` watch
    /// already warns about the config folder.
    unchecked: Vec<PathBuf>,
}

/// What a watch follows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Watch {
    /// `app.toml` (or wherever its symlink points).
    File(PathBuf),
    /// The `themes/` folder.
    Themes(PathBuf),
}

impl Watch {
    fn targets(&self) -> Targets {
        match self {
            Watch::File(path) => Targets::of(path),
            Watch::Themes(dir) => Targets::of_themes(dir),
        }
    }

    fn cannot_watch(&self, dir: &Path, reason: &str) -> String {
        match self {
            Watch::File(_) => cannot_watch(dir, reason),
            Watch::Themes(_) => cannot_watch_themes(dir, reason),
        }
    }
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
        Targets::new(names, dirs)
    }

    /// The folder mode: the config folder above `themes` (for `themes`
    /// itself being made again), `themes`, and for each theme file in it
    /// that is a symlink, the file it points to and that file's folder
    /// (review P2-5: dotfiles). Only the files a scan reads are looked at
    /// ([`themedir::files`]).
    pub fn of_themes(themes: &Path) -> Targets {
        let mut names: Vec<OsString> = themes.file_name().map(OsString::from).into_iter().collect();
        let parent: Vec<PathBuf> = themes.parent().map(Path::to_path_buf).into_iter().collect();
        let mut dirs = parent.clone();
        dirs.push(themes.to_path_buf());
        for file in themedir::files(themes) {
            let linked = std::fs::symlink_metadata(&file).is_ok_and(|m| m.file_type().is_symlink());
            let Some(real) = linked.then(|| appfile::real_target(&file).ok()).flatten() else {
                continue;
            };
            // A dangling link's folder is watched when it exists, so the
            // file appearing there is seen; a missing folder is not
            // (nothing polls for it).
            if let Some(dir) = real.parent().filter(|d| d.is_dir()) {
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
        let mut targets = Targets::new(names, dirs);
        targets.pattern_dir = Some(themes.to_path_buf());
        targets.quiet = parent
            .iter()
            .cloned()
            .chain([themes.to_path_buf()])
            .collect();
        targets.unchecked = parent;
        targets
    }

    fn new(names: Vec<OsString>, dirs: Vec<PathBuf>) -> Targets {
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
            pattern_dir: None,
            quiet: Vec::new(),
            unchecked: Vec::new(),
        }
    }

    /// Whether `p` names a theme file in the folder mode's `themes/`.
    fn is_theme_file(&self, p: &Path) -> bool {
        let Some(themes) = &self.pattern_dir else {
            return false;
        };
        p.parent().and_then(|d| self.dir_of(d)) == Some(themes)
            && p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(themedir::eligible_name)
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
                            || self.is_theme_file(p)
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
    watch: Watch,
    targets: Targets,
    watched: BTreeSet<PathBuf>,
    touched: BTreeSet<PathBuf>,
}

impl<W: notify::Watcher> Watching<W> {
    /// Watches `dir` again from scratch; warns when it cannot, or when the
    /// file system it is on reports no events.
    fn add(&mut self, dir: &Path, check_blind: bool, warn: &dyn Fn(&str)) -> Result<(), String> {
        let _ = self.watcher.unwatch(dir);
        self.watched.remove(dir);
        if !dir.is_dir() {
            return Err("the folder does not exist".to_owned());
        }
        self.watcher
            .watch(dir, notify::RecursiveMode::NonRecursive)
            .map_err(|e| e.to_string())?;
        self.watched.insert(dir.to_path_buf());
        if let Some(reason) = check_blind.then(|| blind(dir)).flatten() {
            warn(&self.watch.cannot_watch(dir, &reason));
        }
        Ok(())
    }

    /// After a round: the symlink may point elsewhere now, and a folder that
    /// was removed and made again needs a new watch. A folder that is still
    /// gone gets one stderr line; nothing polls for it to come back.
    fn sync(&mut self, warn: &dyn Fn(&str)) {
        let want = self.watch.targets();
        for dir in self.watched.clone() {
            if !want.dirs.contains(&dir) {
                let _ = self.watcher.unwatch(&dir);
                self.watched.remove(&dir);
            }
        }
        for dir in &want.dirs {
            if (!self.watched.contains(dir) || self.touched.contains(dir))
                && let Err(reason) = self.add(dir, !want.unchecked.contains(dir), warn)
                && !want.quiet.contains(dir)
            {
                warn(&self.watch.cannot_watch(dir, &reason));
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
    let mut seen = 0;
    start(
        Watch::File(path),
        "app-toml-watch",
        move || {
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
        },
        warn,
    )
}

/// Starts watching the `themes/` folder (ADR 0009 §3.9) on a thread of its
/// own: after every quiet round, `on_round` runs (it scans the folder and
/// decides whether anything changed; the watch knows nothing about theme
/// files beyond their names). `themes` may be missing: the config folder
/// above it is watched for it to come back. An `Err` is the reason the
/// config folder cannot be watched; changes then show at the next start or
/// the page's next `get_themes`.
pub fn spawn_themes(
    themes: PathBuf,
    on_round: impl FnMut() + Send + 'static,
    warn: impl Fn(&str) + Send + 'static,
) -> Result<(), String> {
    start(Watch::Themes(themes), "themes-watch", on_round, warn)
}

/// The watch thread both modes share: the first folder of the targets must
/// be watchable, the others are warned about unless quiet.
fn start(
    watch: Watch,
    name: &str,
    mut on_round: impl FnMut() + Send + 'static,
    warn: impl Fn(&str) + Send + 'static,
) -> Result<(), String> {
    let targets = watch.targets();
    let Some(dir) = targets.dirs.first().cloned() else {
        return Err(match &watch {
            Watch::File(p) | Watch::Themes(p) => format!("{} has no parent folder", p.display()),
        });
    };
    let (tx, rx) = mpsc::channel();
    // The callback runs on notify's own thread and only hands the event on.
    let watcher = notify::recommended_watcher(move |event| {
        let _ = tx.send(event);
    })
    .map_err(|e| e.to_string())?;
    let mut watching = Watching {
        watcher,
        watch,
        targets: targets.clone(),
        watched: BTreeSet::new(),
        touched: BTreeSet::new(),
    };
    watching.add(&dir, !targets.unchecked.contains(&dir), &warn)?;
    for extra in &targets.dirs[1..] {
        if let Err(reason) = watching.add(extra, !targets.unchecked.contains(extra), &warn)
            && !targets.quiet.contains(extra)
        {
            warn(&watching.watch.cannot_watch(extra, &reason));
        }
    }
    std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(move || {
            let mut round = Round::started(Instant::now());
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
                        on_round();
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

/// The same for the `themes/` folder or a folder its symlinks point into.
pub fn cannot_watch_themes(dir: &Path, reason: &str) -> String {
    format!(
        "crew-desktop: cannot watch {} for changes to theme files: {reason}\nhint: theme files changed outside the app apply when the page is reloaded or the app restarts",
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
