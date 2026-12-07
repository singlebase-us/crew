//! 员工数据变了没有（PLAN §4.35.4）：监听哪些路径、哪些 [`Change`] 算数、去抖、指纹，以及跑这些的
//! 线程 [`spawn`]。系统事件只是「醒来」的理由，推不推由指纹定：这样同时挡住 serve 自己读文件的
//! 自激、一次原子写的多条事件和 Windows 粗粒度的事件种类。它不是轮询：只在系统报了算数的事件
//! 之后才走一次目录。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant, SystemTime};

use crate::error::{Error, ErrorKind, Result};
use crate::infra::home::CrewHome;
use crate::infra::watch::{self, Change, ChangeKind, WatchError, Watcher};

/// 最后一条算数的事件之后安静这么久才算指纹（估算：一次原子写的 4 条事件相隔不到 1 ms）。
pub const QUIET: Duration = Duration::from_millis(150);
/// 事件持续不断时，从第一条算起最迟这么久也算一次。
pub const MAX_DELAY: Duration = Duration::from_secs(1);

/// 不报文件事件的文件系统（§4.35.5；2026-12-07 实测 WSL2 的 `/mnt/c` 一条都没有）。
const BLIND_FILESYSTEMS: &[&str] = &["9p", "drvfs", "cifs", "smb3", "nfs", "nfs4"];

/// 监听范围：`<CREW_HOME>` 不递归、`staff/` 递归；根目录上只有 `staff` 与 `config.toml` 算数。
#[derive(Debug, Clone)]
pub struct Scope {
    staff: PathBuf,
    config: PathBuf,
}

impl Scope {
    pub fn new(home: &CrewHome) -> Scope {
        Scope {
            staff: home.staff_root(),
            config: home.config_toml(),
        }
    }

    /// 这条事件要不要叫醒去抖。`Access` 一律不算（serve 读文件、持锁都会产生）；没带路径的
    /// 非 `Access` 事件说不清是哪里，按算数处理。
    pub fn counts(&self, change: &Change) -> bool {
        match change.kind {
            ChangeKind::Access => false,
            ChangeKind::Rescan => true,
            ChangeKind::Other => {
                change.paths.is_empty()
                    || change
                        .paths
                        .iter()
                        .any(|p| p.starts_with(&self.staff) || *p == self.config)
            }
        }
    }
}

impl Scope {
    /// 这条事件是不是 `staff/` 本身（建、删、改名，根目录监听报的）：`staff/` 被删再建时，旧的
    /// 递归监听跟着旧目录没了，要重新加上，哪怕去抖期间它一直「存在」。
    pub fn touches_staff_dir(&self, change: &Change) -> bool {
        change.kind != ChangeKind::Access && change.paths.contains(&self.staff)
    }
}

/// 去抖的期限（纯函数）：`first` 是这一轮第一条算数的事件，`last` 是最近一条。已经到期返回
/// `None`（现在就算），否则返回该醒来的时刻。
pub fn deadline(first: Instant, last: Instant, now: Instant) -> Option<Instant> {
    let due = (last + QUIET).min(first + MAX_DELAY);
    (now < due).then_some(due)
}

/// 指纹里的一项：目录只记名字（Windows 上目录的修改时间因子项变化滞后更新，会单独报事件）。
#[derive(Debug, Clone, PartialEq, Eq)]
enum Entry {
    Dir,
    File {
        len: u64,
        modified: Option<SystemTime>,
    },
}

/// `staff/`（递归）与 `config.toml` 的「相对路径、是否目录、长度、修改时间」。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Fingerprint(BTreeMap<String, Entry>);

/// 算指纹。只用 `read_dir` 与 `DirEntry::metadata`（原生 Windows 上元数据来自目录枚举，不逐个
/// 打开文件）；名字以 `.` 开头的条目（`.lock`、`fsutil` 的 `.<名字>.tmp-*`）不算。`staff/`、
/// `config.toml` 不存在就不记；走到一半目录没了（例如 `crew delete`）是错误。
pub fn fingerprint(home: &CrewHome) -> std::io::Result<Fingerprint> {
    let mut entries = BTreeMap::new();
    match std::fs::metadata(home.config_toml()) {
        Ok(meta) => {
            entries.insert("config.toml".to_owned(), entry_of(&meta));
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let staff = home.staff_root();
    match std::fs::symlink_metadata(&staff) {
        Ok(meta) if meta.is_dir() => {
            entries.insert("staff".to_owned(), Entry::Dir);
            walk(&staff, "staff", &mut entries)?;
        }
        Ok(meta) => {
            entries.insert("staff".to_owned(), entry_of(&meta));
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    Ok(Fingerprint(entries))
}

fn walk(dir: &Path, rel: &str, entries: &mut BTreeMap<String, Entry>) -> std::io::Result<()> {
    for item in std::fs::read_dir(dir)? {
        let item = item?;
        let name = item.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') {
            continue;
        }
        let path = format!("{rel}/{name}");
        // `DirEntry::metadata` 不跟随符号链接：链接本身记成一个文件，不走进去。
        let meta = item.metadata()?;
        if meta.is_dir() {
            entries.insert(path.clone(), Entry::Dir);
            walk(&item.path(), &path, entries)?;
        } else {
            entries.insert(path, entry_of(&meta));
        }
    }
    Ok(())
}

fn entry_of(meta: &std::fs::Metadata) -> Entry {
    if meta.is_dir() {
        Entry::Dir
    } else {
        Entry::File {
            len: meta.len(),
            modified: meta.modified().ok(),
        }
    }
}

/// 上一次推送时的指纹；`None` 是「未知」（还没算成功过，或上次算失败）。
#[derive(Debug, Default)]
pub struct Baseline(Option<Fingerprint>);

impl Baseline {
    pub fn new(start: std::io::Result<Fingerprint>) -> Baseline {
        Baseline(start.ok())
    }

    /// 这次算出的指纹要不要推：和基准相同不推；不同就推并记下；算失败照样推，基准记成未知，
    /// 下一次算成功一定再推（多推一次只是页面多取一次）。
    pub fn should_send(&mut self, now: std::io::Result<Fingerprint>) -> bool {
        match now {
            Ok(fp) if self.0.as_ref() == Some(&fp) => false,
            Ok(fp) => {
                self.0 = Some(fp);
                true
            }
            Err(_) => {
                self.0 = None;
                true
            }
        }
    }
}

/// `CREW_HOME` 在不报文件事件的文件系统上时给一条警告（只在 Linux 上查得出），否则 `None`。
pub fn blind_filesystem(home: &CrewHome) -> Option<Error> {
    let fs = watch::fs_type(home.root())?;
    BLIND_FILESYSTEMS.contains(&fs.as_str()).then(|| {
        Error::new(
            ErrorKind::External,
            format!(
                "{} is on {fs}, which reports no file events; the app's staff list will not follow outside changes",
                home.root().display()
            ),
            "keep CREW_HOME on the file system of the system crew runs in, not on a Windows drive or network share (docs/DESIGN.md item 14)",
        )
    })
}

/// 起一条线程（`crew-watch`）监听 `home`：员工数据真的变了就调 `on_change`；中途加不上 `staff/`
/// 的监听时调 `on_warning`。起监听失败返回错误（调用方照常服务，不重试、不退回轮询）。
/// 线程随进程结束。
pub fn spawn(
    home: &CrewHome,
    on_change: impl Fn() + Send + 'static,
    on_warning: impl Fn(&Error) + Send + 'static,
) -> Result<()> {
    let (tx, rx) = mpsc::channel();
    let mut watcher = Watcher::start(tx).map_err(|e| cannot_watch(home.root(), &e))?;
    watcher
        .add(home.root(), false)
        .map_err(|e| cannot_watch(home.root(), &e))?;
    let staff = home.staff_root();
    let mut staff_watched = false;
    if staff.is_dir() {
        watcher
            .add(&staff, true)
            .map_err(|e| cannot_watch(&staff, &e))?;
        staff_watched = true;
    }
    let mut baseline = Baseline::new(fingerprint(home));
    let scope = Scope::new(home);
    let home = home.clone();
    let spawned = std::thread::Builder::new()
        .name("crew-watch".to_owned())
        .spawn(move || {
            let mut round: Option<(Instant, Instant)> = None;
            let mut staff_touched = false;
            loop {
                let next = match round {
                    None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
                    Some((first, last)) => match deadline(first, last, Instant::now()) {
                        None => Err(RecvTimeoutError::Timeout),
                        Some(due) => rx.recv_timeout(due.saturating_duration_since(Instant::now())),
                    },
                };
                match next {
                    Ok(change) => {
                        staff_touched |= scope.touches_staff_dir(&change);
                        if scope.counts(&change) {
                            let now = Instant::now();
                            round = Some((round.map_or(now, |(first, _)| first), now));
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {
                        round = None;
                        // 先补上 / 去掉 `staff/` 的递归监听再算指纹：之后的写入一定有事件。
                        let exists = staff.is_dir();
                        if exists && (!staff_watched || std::mem::take(&mut staff_touched)) {
                            watcher.remove(&staff);
                            match watcher.add(&staff, true) {
                                Ok(()) => staff_watched = true,
                                Err(e) => on_warning(&cannot_watch(&staff, &e)),
                            }
                        } else if !exists && staff_watched {
                            watcher.remove(&staff);
                            staff_watched = false;
                        }
                        staff_touched = false;
                        if baseline.should_send(fingerprint(&home)) {
                            on_change();
                        }
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        });
    spawned.map(|_| ()).map_err(|e| {
        Error::new(
            ErrorKind::External,
            format!("cannot start the staff watch thread ({e}); the app's staff list will not follow outside changes"),
            "the system is out of threads; close some programs and restart the crew app",
        )
    })
}

fn cannot_watch(path: &Path, e: &WatchError) -> Error {
    let hint = if e.limit {
        "the inotify limit is used up; raise fs.inotify.max_user_instances or fs.inotify.max_user_watches with sysctl, then restart the crew app"
    } else {
        "check that the directory exists and is readable, then restart the crew app"
    };
    Error::new(
        ErrorKind::External,
        format!(
            "cannot watch {} for staff changes ({e}); the app's staff list will not follow outside changes",
            path.display()
        ),
        hint,
    )
}

#[cfg(test)]
mod tests;
