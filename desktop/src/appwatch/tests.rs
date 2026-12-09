use super::*;

use notify::event::{
    AccessKind, AccessMode, CreateKind, EventKind, Flag, ModifyKind, RemoveKind, RenameMode,
};
use serde_json::json;

use crate::appfile::{Op, Scratch, Writer};

/// `/cfg/app.toml` as the watch sees it, without touching the disk.
fn cfg() -> Targets {
    Targets {
        names: vec![OsString::from("app.toml")],
        dirs: vec![PathBuf::from("/cfg")],
        aliases: vec![(PathBuf::from("/cfg"), PathBuf::from("/cfg"))],
        pattern_dir: None,
        quiet: Vec::new(),
        unchecked: Vec::new(),
    }
}

fn event(kind: EventKind, path: &str) -> notify::Result<notify::Event> {
    Ok(notify::Event::new(kind).add_path(PathBuf::from(path)))
}

#[test]
fn only_app_toml_wakes_the_watcher() {
    let modify = EventKind::Modify(ModifyKind::Any);
    for other in [
        "/cfg/.app.toml.tmp-4242",
        "/cfg/cache.json",
        "/cfg/config.json",
        "/cfg/config.json.bak",
        "/cfg/app.toml.bak",
        "/cfg/app.toml~",
    ] {
        assert!(!cfg().counts(&event(modify, other)), "{other}");
    }
    for kind in [
        modify,
        EventKind::Create(CreateKind::File),
        EventKind::Remove(RemoveKind::File),
        EventKind::Modify(ModifyKind::Name(RenameMode::To)),
        EventKind::Any,
        EventKind::Other,
    ] {
        assert!(cfg().counts(&event(kind, "/cfg/app.toml")), "{kind:?}");
    }
    // A rename that names both ends: the temp file and app.toml.
    let both = notify::Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::Both)))
        .add_path(PathBuf::from("/cfg/.app.toml.tmp-1"))
        .add_path(PathBuf::from("/cfg/app.toml"));
    assert!(cfg().counts(&Ok(both)));
    // Lost events, a backend error and an event without paths may hide a
    // change to app.toml.
    let rescan = notify::Event::new(EventKind::Other).set_flag(Flag::Rescan);
    assert!(cfg().counts(&Ok(rescan)));
    assert!(cfg().counts(&Err(notify::Error::generic("boom"))));
    assert!(cfg().counts(&Ok(notify::Event::new(modify))));
    // The folder itself removed: the file went with it, and its watch is
    // to be set again.
    let gone = event(EventKind::Remove(RemoveKind::Folder), "/cfg");
    assert!(cfg().counts(&gone));
    assert_eq!(cfg().touched_dirs(&gone), [PathBuf::from("/cfg")]);
    assert!(
        cfg()
            .touched_dirs(&event(modify, "/cfg/app.toml"))
            .is_empty()
    );
}

#[test]
fn access_events_do_not_wake_the_watcher() {
    for kind in [
        AccessKind::Any,
        AccessKind::Read,
        AccessKind::Open(AccessMode::Any),
        AccessKind::Close(AccessMode::Write),
        AccessKind::Close(AccessMode::Read),
        AccessKind::Other,
    ] {
        let read = event(EventKind::Access(kind), "/cfg/app.toml");
        assert!(!cfg().counts(&read), "{kind:?}");
        let dir = event(EventKind::Access(kind), "/cfg");
        assert!(cfg().touched_dirs(&dir).is_empty(), "{kind:?}");
    }
}

/// Runs [`Round`], the state the watch thread runs on, over events at
/// `times` (milliseconds from the start) and returns when the file is read.
fn fires(times: &[u64]) -> Vec<u64> {
    let start = Instant::now();
    let at = |ms: u64| start + Duration::from_millis(ms);
    let ms = |t: Instant| t.duration_since(start).as_millis() as u64;
    let mut out = Vec::new();
    let mut round = Round::idle();
    let mut events = times.iter().copied().peekable();
    // The thread's clock: it wakes for an event or at the round's deadline.
    let mut now = start;
    loop {
        let next = events.peek().copied().map(at);
        match (round.wait(now), next) {
            (Wait::Due, _) => {
                out.push(ms(now));
                round = Round::idle();
            }
            (Wait::Until(due), Some(t)) if t < due => {
                events.next();
                now = t;
                round.event(now);
            }
            (Wait::Until(due), _) => now = due,
            (Wait::Idle, Some(t)) => {
                events.next();
                now = t;
                round.event(now);
            }
            (Wait::Idle, None) => return out,
        }
    }
}

#[test]
fn a_burst_fires_once_after_the_quiet_window() {
    // An atomic save: a few events within a millisecond or two.
    assert_eq!(fires(&[0, 1, 1, 2]), [152]);
    // An editor's delete, then create 100 ms later: still one read.
    assert_eq!(fires(&[0, 100]), [250]);
    // Two saves further apart than the quiet window: two reads.
    assert_eq!(fires(&[0, 400]), [150, 550]);
    // The watch starts with a round of its own.
    let now = Instant::now();
    assert_eq!(Round::started(now).wait(now), Wait::Until(now + QUIET));
    assert_eq!(Round::started(now).wait(now + QUIET), Wait::Due);
    assert_eq!(Round::idle().wait(now), Wait::Idle);
}

#[test]
fn a_steady_stream_fires_within_the_max_delay() {
    // An event every 100 ms for 2.5 s never leaves 150 ms of quiet; the
    // file is still read once a second, and once after the stream ends.
    let stream: Vec<u64> = (0..=25).map(|i| i * 100).collect();
    assert_eq!(fires(&stream), [1000, 2000, 2650]);
}

#[test]
fn blind_filesystems_and_network_shares_are_named() {
    const MOUNTINFO: &str = "\
22 1 8:32 / / rw,relatime shared:1 - ext4 /dev/sdc rw
60 22 0:50 / /mnt/c rw,noatime - 9p drvfs rw,aname=drvfs
61 22 0:51 / /mnt/cd rw - ext4 /dev/sdd rw
62 22 0:52 / /home/u/my\\040data rw - nfs4 srv:/x rw
";
    let of = |p: &str| fs_type_in(MOUNTINFO, Path::new(p));
    assert_eq!(of("/home/u/.config/app").as_deref(), Some("ext4"));
    assert_eq!(of("/mnt/c/Users/u/AppData").as_deref(), Some("9p"));
    // By components: `/mnt/cd` is not under `/mnt/c`.
    assert_eq!(of("/mnt/cd/x").as_deref(), Some("ext4"));
    assert_eq!(of("/home/u/my data/cfg").as_deref(), Some("nfs4"));
    assert_eq!(fs_type_in("", Path::new("/x")), None);

    assert_eq!(
        blind_reason(Some("9p"), "/mnt/c/cfg").as_deref(),
        Some("it is on 9p, which reports no file events")
    );
    assert_eq!(
        blind_reason(Some("nfs4"), "/home/u/my data/cfg").as_deref(),
        Some("it is on nfs4, which reports no file events")
    );
    assert_eq!(blind_reason(Some("ext4"), "/home/u/.config/x"), None);
    assert_eq!(blind_reason(None, r"C:\Users\u\AppData\Roaming\x"), None);
    let share = Some("it is on a network share, which may report no file events");
    assert_eq!(
        blind_reason(None, r"\\server\share\u\AppData\x").as_deref(),
        share
    );
    assert_eq!(
        blind_reason(None, r"\\?\UNC\server\share\x").as_deref(),
        share
    );
    // Long local paths and devices are not shares.
    assert_eq!(blind_reason(None, r"\\?\C:\Users\u\AppData\x"), None);
    assert_eq!(blind_reason(None, r"\\.\pipe\x"), None);
}

/// The page's view of `app.toml` behind the lock the shell keeps it in, a
/// watch for it, a channel with one message per `on_change` and one with
/// every warning.
fn watched_at(
    path: PathBuf,
) -> (
    Arc<Mutex<AppFile>>,
    mpsc::Receiver<()>,
    mpsc::Receiver<String>,
) {
    let file = Arc::new(Mutex::new(AppFile::load(path)));
    let (tx, rx) = mpsc::channel();
    let (wtx, wrx) = mpsc::channel();
    spawn(
        Arc::clone(&file),
        move || {
            let _ = tx.send(());
        },
        move |w| {
            let _ = wtx.send(w.to_owned());
        },
    )
    .unwrap();
    (file, rx, wrx)
}

fn watched(dir: &Path) -> (Arc<Mutex<AppFile>>, mpsc::Receiver<()>) {
    let (file, rx, _) = watched_at(dir.join(appfile::FILE_NAME));
    // The watch's own first round reads an unchanged file: no callback.
    (file, rx)
}

/// An editor's save: write a new file next to it, then rename it over.
fn hand_edit_at(path: &Path, text: &str) {
    let tmp = path.with_extension("swp");
    std::fs::write(&tmp, text).unwrap();
    std::fs::rename(&tmp, path).unwrap();
}

fn hand_edit(dir: &Path, text: &str) {
    hand_edit_at(&dir.join(appfile::FILE_NAME), text);
}

fn set(key: &str, value: serde_json::Value) -> Op {
    Op::Set {
        path: vec!["ui".to_owned(), key.to_owned()],
        value,
    }
}

const WAIT: Duration = Duration::from_secs(5);
const SILENCE: Duration = Duration::from_secs(2);

#[test]
fn own_write_sends_no_event() {
    let dir = Scratch::new("appwatch-own");
    let (file, rx) = watched(&dir.0);
    let view = file
        .lock()
        .unwrap()
        .write(&[set("lang", json!("en"))], Writer::Page)
        .unwrap();
    assert_eq!(view.revision, 2);
    file.lock()
        .unwrap()
        .write(&[set("theme", json!("dark"))], Writer::Page)
        .unwrap();
    // The shell reading the file again is no change either.
    assert!(!file.lock().unwrap().refresh());
    assert_eq!(rx.recv_timeout(SILENCE), Err(RecvTimeoutError::Timeout));
    assert_eq!(file.lock().unwrap().view().revision, 3);
    // The watch is alive: a hand edit right after does arrive.
    hand_edit(&dir.0, "[ui]\nlang = \"zh-CN\"\n");
    assert_eq!(rx.recv_timeout(WAIT), Ok(()));
    assert_eq!(file.lock().unwrap().view().revision, 4);
}

#[test]
fn a_hand_edit_reaches_the_callback_once() {
    let dir = Scratch::new("appwatch-edit");
    std::fs::write(dir.0.join(appfile::FILE_NAME), "[ui]\nlang = \"en\"\n").unwrap();
    let (file, rx) = watched(&dir.0);
    // Let the watch's own first round pass.
    std::thread::sleep(QUIET * 2);
    let sent = Instant::now();
    hand_edit(&dir.0, "# mine\n[ui]\nlang = \"zh-CN\"\n");
    assert_eq!(rx.recv_timeout(WAIT), Ok(()));
    eprintln!(
        "appwatch: hand edit reached the callback after {} ms",
        sent.elapsed().as_millis()
    );
    assert_eq!(rx.recv_timeout(SILENCE), Err(RecvTimeoutError::Timeout));
    let view = file.lock().unwrap().view();
    assert_eq!(view.revision, 2);
    assert_eq!(view.doc, Some(json!({"ui": {"lang": "zh-CN"}})));
    // Saving the same bytes again (only the timestamp moves) is no change.
    hand_edit(&dir.0, "# mine\n[ui]\nlang = \"zh-CN\"\n");
    assert_eq!(rx.recv_timeout(SILENCE), Err(RecvTimeoutError::Timeout));
    assert_eq!(file.lock().unwrap().view().revision, 2);
}

/// Review P2-1: a write within the quiet window after a hand edit reads the
/// edit in first; the watcher still reports it.
#[test]
fn a_write_right_after_a_hand_edit_still_reaches_the_callback() {
    let dir = Scratch::new("appwatch-write-after-edit");
    std::fs::write(dir.0.join(appfile::FILE_NAME), "[ui]\nlang = \"en\"\n").unwrap();
    let (file, rx) = watched(&dir.0);
    std::thread::sleep(QUIET * 2);
    hand_edit(
        &dir.0,
        "[ui]\nlang = \"en\"\n[location]\nlast = \"native\"\n",
    );
    let view = file
        .lock()
        .unwrap()
        .write(&[set("theme", json!("dark"))], Writer::Page)
        .unwrap();
    assert_eq!(
        view.doc,
        Some(json!({"ui": {"lang": "en", "theme": "dark"}, "location": {"last": "native"}}))
    );
    assert_eq!(rx.recv_timeout(WAIT), Ok(()));
    assert_eq!(rx.recv_timeout(SILENCE), Err(RecvTimeoutError::Timeout));
}

#[test]
fn a_deleted_file_reads_as_empty() {
    let dir = Scratch::new("appwatch-delete");
    let path = dir.0.join(appfile::FILE_NAME);
    std::fs::write(&path, "[ui]\nlang = \"en\"\n").unwrap();
    let (file, rx) = watched(&dir.0);
    std::fs::remove_file(&path).unwrap();
    assert_eq!(rx.recv_timeout(WAIT), Ok(()));
    assert_eq!(rx.recv_timeout(SILENCE), Err(RecvTimeoutError::Timeout));
    let view = file.lock().unwrap().view();
    assert!(!view.exists);
    assert_eq!(view.doc, Some(json!({})));
    assert_eq!(view.error, None);
    assert_eq!(view.revision, 2);
}

/// Review nit-2: an edit made after the start read the file but before the
/// watch was set is seen by the watch's first round.
#[test]
fn an_edit_before_the_watch_started_is_not_missed() {
    let dir = Scratch::new("appwatch-before");
    let path = dir.0.join(appfile::FILE_NAME);
    std::fs::write(&path, "[ui]\nlang = \"en\"\n").unwrap();
    let file = Arc::new(Mutex::new(AppFile::load(path.clone())));
    std::fs::write(&path, "[ui]\nlang = \"zh-CN\"\n").unwrap();
    let (tx, rx) = mpsc::channel();
    spawn(
        Arc::clone(&file),
        move || {
            let _ = tx.send(());
        },
        |_| {},
    )
    .unwrap();
    assert_eq!(rx.recv_timeout(WAIT), Ok(()));
    assert_eq!(rx.recv_timeout(SILENCE), Err(RecvTimeoutError::Timeout));
    assert_eq!(
        file.lock().unwrap().view().doc,
        Some(json!({"ui": {"lang": "zh-CN"}}))
    );
}

/// Review P2-2: the config folder removed and made again within a round is
/// watched again; still gone after the round, it gets one stderr line.
#[test]
fn a_removed_folder_is_watched_again_or_reported() {
    let root = Scratch::new("appwatch-folder");
    let dir = root.0.join("cfg");
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join(appfile::FILE_NAME);
    std::fs::write(&path, "[ui]\nlang = \"en\"\n").unwrap();
    let (file, rx, warnings) = watched_at(path.clone());
    std::thread::sleep(QUIET * 2);

    std::fs::remove_dir_all(&dir).unwrap();
    std::fs::create_dir(&dir).unwrap();
    assert_eq!(rx.recv_timeout(WAIT), Ok(()));
    assert!(!file.lock().unwrap().view().exists);
    hand_edit_at(&path, "[ui]\nlang = \"zh-CN\"\n");
    assert_eq!(rx.recv_timeout(WAIT), Ok(()));
    assert_eq!(
        file.lock().unwrap().view().doc,
        Some(json!({"ui": {"lang": "zh-CN"}}))
    );
    assert_eq!(warnings.try_recv(), Err(mpsc::TryRecvError::Empty));

    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(rx.recv_timeout(WAIT), Ok(()));
    assert_eq!(
        warnings.recv_timeout(WAIT).as_deref(),
        Ok(cannot_watch(&dir, "the folder does not exist").as_str())
    );
    assert_eq!(rx.recv_timeout(SILENCE), Err(RecvTimeoutError::Timeout));
}

/// Review P2-4: `app.toml` linked to a file in another folder (dotfiles):
/// edits of that file arrive too, and the shell's writes through the link
/// still send nothing.
#[cfg(unix)]
#[test]
fn an_edit_of_the_symlink_target_reaches_the_callback() {
    let root = Scratch::new("appwatch-link");
    let cfg = root.0.join("cfg");
    let dots = root.0.join("dotfiles");
    std::fs::create_dir(&cfg).unwrap();
    std::fs::create_dir(&dots).unwrap();
    let target = dots.join("crew-app.toml");
    std::fs::write(&target, "[ui]\nlang = \"en\"\n").unwrap();
    let link = cfg.join(appfile::FILE_NAME);
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let targets = Targets::of(&link);
    assert_eq!(
        targets.names,
        [OsString::from("app.toml"), OsString::from("crew-app.toml")]
    );
    assert_eq!(
        targets.dirs,
        [cfg.clone(), std::fs::canonicalize(&dots).unwrap()]
    );

    let (file, rx, warnings) = watched_at(link.clone());
    std::thread::sleep(QUIET * 2);
    file.lock()
        .unwrap()
        .write(&[set("theme", json!("dark"))], Writer::Page)
        .unwrap();
    assert_eq!(rx.recv_timeout(SILENCE), Err(RecvTimeoutError::Timeout));
    hand_edit_at(&target, "[ui]\nlang = \"zh-CN\"\n");
    assert_eq!(rx.recv_timeout(WAIT), Ok(()));
    assert_eq!(
        file.lock().unwrap().view().doc,
        Some(json!({"ui": {"lang": "zh-CN"}}))
    );
    assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(warnings.try_recv(), Err(mpsc::TryRecvError::Empty));
    // Not a link: one folder, one file.
    let plain = Scratch::new("appwatch-plain");
    let plain_path = plain.0.join(appfile::FILE_NAME);
    let plain_targets = Targets::of(&plain_path);
    assert_eq!(plain_targets.names, [OsString::from("app.toml")]);
    assert_eq!(plain_targets.dirs, std::slice::from_ref(&plain.0));
}

#[test]
fn a_folder_that_is_gone_cannot_be_watched() {
    let dir = Scratch::new("appwatch-gone");
    let file = Arc::new(Mutex::new(AppFile::load(
        dir.0.join("missing").join(appfile::FILE_NAME),
    )));
    assert_eq!(
        spawn(file, || {}, |_| {}),
        Err("the folder does not exist".to_owned())
    );
    let text = cannot_watch(Path::new("/cfg"), "No such file or directory");
    assert_eq!(
        text,
        "crew-desktop: cannot watch /cfg for changes to app.toml: No such file or directory\nhint: edits made outside the app apply at the next start"
    );
}

/// Review P2-7: macOS's FSEvents reports canonical paths. A config folder
/// reached through a symlink still has its file's events and its own
/// removal counted when they come in canonical form.
#[cfg(unix)]
#[test]
fn events_in_canonical_form_still_count() {
    let root = Scratch::new("appwatch-canonical");
    let real = root.0.join("real");
    std::fs::create_dir(&real).unwrap();
    let via = root.0.join("via");
    std::os::unix::fs::symlink(&real, &via).unwrap();
    let targets = Targets::of(&via.join(appfile::FILE_NAME));
    assert_eq!(targets.dirs, std::slice::from_ref(&via));
    let canonical = std::fs::canonicalize(&via).unwrap();
    assert_ne!(canonical, via);

    let modify = EventKind::Modify(ModifyKind::Any);
    let edit = |dir: &Path| Ok(notify::Event::new(modify).add_path(dir.join(appfile::FILE_NAME)));
    assert!(targets.counts(&edit(&via)));
    assert!(targets.counts(&edit(&canonical)));
    let other = Ok(notify::Event::new(modify).add_path(canonical.join("cache.json")));
    assert!(!targets.counts(&other));
    let gone =
        Ok(notify::Event::new(EventKind::Remove(RemoveKind::Folder)).add_path(canonical.clone()));
    assert!(targets.counts(&gone));
    // Watched again under the path it was watched by.
    assert_eq!(targets.touched_dirs(&gone), std::slice::from_ref(&via));
}

/// The folder mode (ADR 0009 §3.9): any theme file name in `themes/`
/// counts, other names there and other folders' files do not; the config
/// folder's events count only for `themes` itself.
#[test]
fn theme_files_wake_the_themes_watcher() {
    let root = Scratch::new("appwatch-themes-names");
    let themes = root.0.join(crate::themedir::DIR_NAME);
    std::fs::create_dir(&themes).unwrap();
    let targets = Targets::of_themes(&themes);
    assert_eq!(targets.dirs, [root.0.clone(), themes.clone()]);
    assert_eq!(targets.quiet, [root.0.clone(), themes.clone()]);
    assert_eq!(targets.unchecked, std::slice::from_ref(&root.0));
    let at = |p: &Path, kind| Ok(notify::Event::new(kind).add_path(p.to_path_buf()));
    let modify = EventKind::Modify(ModifyKind::Any);
    for name in ["one.json", "Two.JSON", "new.json"] {
        assert!(targets.counts(&at(&themes.join(name), modify)), "{name}");
        let read = EventKind::Access(AccessKind::Open(AccessMode::Any));
        assert!(!targets.counts(&at(&themes.join(name), read)), "{name}");
    }
    for name in [".one.json.swp", "one.json~", "notes.txt", ".hidden.json"] {
        assert!(!targets.counts(&at(&themes.join(name), modify)), "{name}");
    }
    // In the config folder: app.toml, cache.json and a stray JSON file are
    // not theme files; `themes` coming and going is.
    for name in ["app.toml", "cache.json", "one.json"] {
        assert!(!targets.counts(&at(&root.0.join(name), modify)), "{name}");
    }
    let made = at(&themes, EventKind::Create(CreateKind::Folder));
    assert!(targets.counts(&made));
    assert_eq!(targets.touched_dirs(&made), std::slice::from_ref(&themes));
    // A theme file in some other folder is not one.
    assert!(!targets.counts(&at(&root.0.join("x").join("one.json"), modify)));
}

/// A themes watch whose round scans the folder like the shell does.
struct ThemesWatch {
    dir: Arc<crate::themedir::ThemeDir>,
    /// One message per scan that found a change: its revision.
    changes: mpsc::Receiver<u64>,
    /// One message per round, changed or not (review P1-1: a round woken
    /// by the scans' own reads finds no change, so only counting rounds
    /// shows it).
    rounds: mpsc::Receiver<()>,
    warnings: mpsc::Receiver<String>,
}

impl ThemesWatch {
    fn start(themes: &Path) -> ThemesWatch {
        let dir = Arc::new(crate::themedir::ThemeDir::new(themes.to_path_buf()));
        // The page's first `get_themes`.
        dir.refresh().unwrap();
        let (tx, changes) = mpsc::channel();
        let (rtx, rounds) = mpsc::channel();
        let (wtx, warnings) = mpsc::channel();
        let scanning = Arc::clone(&dir);
        spawn_themes(
            themes.to_path_buf(),
            move || {
                let r = scanning.refresh().unwrap();
                if r.changed {
                    let _ = tx.send(r.view.revision);
                }
                let _ = rtx.send(());
            },
            move |w| {
                let _ = wtx.send(w.to_owned());
            },
        )
        .unwrap();
        let watch = ThemesWatch {
            dir,
            changes,
            rounds,
            warnings,
        };
        // The watch's own first round: it reads the folder, nothing changed.
        assert_eq!(watch.rounds_within(SILENCE), 1);
        watch
    }

    /// The rounds run within `d` from now (and any not counted yet).
    fn rounds_within(&self, d: Duration) -> usize {
        std::thread::sleep(d);
        self.rounds.try_iter().count()
    }

    /// `act` changes the folder: exactly one round follows, and it finds
    /// the change as `revision`. The scan reads every theme file; a watch
    /// woken by those reads would run a round every 150 ms.
    fn one_round(&self, revision: u64, act: impl FnOnce()) {
        act();
        assert_eq!(self.changes.recv_timeout(WAIT), Ok(revision));
        assert_eq!(self.rounds_within(SILENCE), 1);
    }

    /// `act` is no reason to look: no round at all.
    fn no_round(&self, act: impl FnOnce()) {
        act();
        assert_eq!(self.rounds_within(SILENCE), 0);
        assert_eq!(self.changes.try_recv(), Err(mpsc::TryRecvError::Empty));
    }
}

/// Real inotify: adding, editing and removing a theme file each run one
/// round; the scans' own reads (`Access`) do not wake the watch again, and
/// other files in the folder or the config folder wake it not at all.
#[test]
fn a_theme_file_change_reaches_the_callback_once() {
    let root = Scratch::new("appwatch-themes-edit");
    let themes = root.0.join(crate::themedir::DIR_NAME);
    std::fs::create_dir(&themes).unwrap();
    let watch = ThemesWatch::start(&themes);

    watch.one_round(2, || std::fs::write(themes.join("one.json"), "{}").unwrap());
    watch.one_round(3, || {
        hand_edit_at(&themes.join("one.json"), "{\"name\":\"one\"}")
    });
    watch.no_round(|| {
        std::fs::write(themes.join("notes.txt"), "x").unwrap();
        std::fs::write(root.0.join("app.toml"), "[ui]\n").unwrap();
        std::fs::write(root.0.join("cache.json"), "{}").unwrap();
    });
    // Reading the files, as the page's `get_themes` does, is no reason
    // either.
    watch.no_round(|| {
        watch.dir.refresh().unwrap();
        std::fs::read(themes.join("one.json")).unwrap();
    });
    watch.one_round(4, || std::fs::remove_file(themes.join("one.json")).unwrap());
    assert!(watch.dir.refresh().unwrap().view.files.is_empty());
    assert_eq!(watch.warnings.try_recv(), Err(mpsc::TryRecvError::Empty));
}

/// Real inotify: `themes/` removed, then made again a while later, is
/// watched again through the config folder's watch, without a warning.
#[test]
fn a_removed_themes_folder_is_watched_again() {
    let root = Scratch::new("appwatch-themes-folder");
    let themes = root.0.join(crate::themedir::DIR_NAME);
    std::fs::create_dir(&themes).unwrap();
    std::fs::write(themes.join("one.json"), "{}").unwrap();
    let watch = ThemesWatch::start(&themes);

    watch.one_round(2, || std::fs::remove_dir_all(&themes).unwrap());
    assert!(watch.dir.refresh().unwrap().view.error.is_some());
    // Made again well after that round: nothing polls, the config folder's
    // watch sees it.
    watch.one_round(3, || std::fs::create_dir(&themes).unwrap());
    watch.one_round(4, || std::fs::write(themes.join("two.json"), "{}").unwrap());
    assert_eq!(
        watch.dir.refresh().unwrap().view.files[0].name,
        "two.json".to_owned()
    );
    assert_eq!(watch.warnings.try_recv(), Err(mpsc::TryRecvError::Empty));
}

/// Review P2-5, real inotify: a theme file linked into another folder
/// (dotfiles); editing the file it points to runs one round, other files
/// in that folder none, and a link added later is followed too.
#[cfg(unix)]
#[test]
fn an_edit_of_a_linked_theme_reaches_the_callback() {
    let root = Scratch::new("appwatch-themes-link");
    let themes = root.0.join(crate::themedir::DIR_NAME);
    let dots = root.0.join("dotfiles");
    let more = root.0.join("more");
    for d in [&themes, &dots, &more] {
        std::fs::create_dir(d).unwrap();
    }
    std::fs::write(dots.join("mine.json"), "{}").unwrap();
    std::os::unix::fs::symlink(dots.join("mine.json"), themes.join("mine.json")).unwrap();
    let targets = Targets::of_themes(&themes);
    assert_eq!(
        targets.dirs,
        [
            root.0.clone(),
            themes.clone(),
            std::fs::canonicalize(&dots).unwrap()
        ]
    );
    assert_eq!(
        targets.names,
        [OsString::from("themes"), OsString::from("mine.json")]
    );

    let watch = ThemesWatch::start(&themes);
    watch.one_round(2, || hand_edit_at(&dots.join("mine.json"), "{\"v\":2}"));
    watch.no_round(|| std::fs::write(dots.join("other.json"), "{}").unwrap());

    // A new link: its own event brings the round that watches its folder.
    std::fs::write(more.join("late.json"), "{}").unwrap();
    watch.one_round(3, || {
        std::os::unix::fs::symlink(more.join("late.json"), themes.join("late.json")).unwrap()
    });
    watch.one_round(4, || hand_edit_at(&more.join("late.json"), "{\"v\":3}"));
    assert_eq!(watch.warnings.try_recv(), Err(mpsc::TryRecvError::Empty));
}

/// Review P2-1, real inotify: a theme link whose file does not exist yet
/// (dotfiles not checked out) has its folder watched, so the file showing
/// up there is seen.
#[cfg(unix)]
#[test]
fn a_dangling_theme_link_is_seen_when_its_file_appears() {
    let root = Scratch::new("appwatch-themes-dangling");
    let themes = root.0.join(crate::themedir::DIR_NAME);
    let dots = root.0.join("dotfiles");
    std::fs::create_dir(&themes).unwrap();
    std::fs::create_dir(&dots).unwrap();
    std::os::unix::fs::symlink(dots.join("later.json"), themes.join("later.json")).unwrap();
    // Its folder does not exist either: nothing to watch, no warning.
    std::os::unix::fs::symlink(root.0.join("nowhere/x.json"), themes.join("x.json")).unwrap();
    let targets = Targets::of_themes(&themes);
    assert_eq!(targets.dirs, [root.0.clone(), themes.clone(), dots.clone()]);

    let watch = ThemesWatch::start(&themes);
    assert!(watch.dir.refresh().unwrap().view.files.is_empty());
    watch.one_round(2, || hand_edit_at(&dots.join("later.json"), "{}"));
    assert_eq!(
        watch.dir.refresh().unwrap().view.files[0].name,
        "later.json".to_owned()
    );
    assert_eq!(watch.warnings.try_recv(), Err(mpsc::TryRecvError::Empty));
}

#[test]
fn the_themes_warning_names_the_folder() {
    assert_eq!(
        cannot_watch_themes(
            Path::new("/cfg/themes"),
            "it is on 9p, which reports no file events"
        ),
        "crew-desktop: cannot watch /cfg/themes for changes to theme files: it is on 9p, which reports no file events\nhint: theme files changed outside the app apply when the page is reloaded or the app restarts"
    );
}
