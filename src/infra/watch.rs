//! 文件事件（PLAN §4.35.3）：`notify` 的唯一使用处。按给定目录（递归 / 不递归）起系统监听，
//! 把 `notify::Event` 换成 crew 自己的 [`Change`]；不知道「员工」是什么，什么算数由上层
//! （`staff::watch`）判断。另有 [`fs_type`]：路径所在挂载的文件系统类型，用来提前说明
//! 9P / drvfs / 网络盘上收不到事件（§4.35.5）。
//!
//! 换掉 `notify`（或某平台换后端）只改这个文件；上层测试不需要真实的文件事件。

use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

use notify::Watcher as _;

/// 事件的种类，只分上层要区分的三种。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    /// 打开、读、关闭（含写后关闭）：内容没变，serve 自己读文件、持锁也会产生（§4.35.4）。
    Access,
    /// 建、改、删、改名，以及后端说不清的种类。
    Other,
    /// 后端丢了事件（inotify 队列溢出等），要整体重看一遍。
    Rescan,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub kind: ChangeKind,
    /// 涉及的路径，以起监听时给的目录为前缀；`Rescan` 可能为空。
    pub paths: Vec<PathBuf>,
}

/// 起不了监听、加不上目录。`limit` 为真表示撞上了系统的监听数上限（inotify 的
/// `max_user_instances` / `max_user_watches`），上层据此给 hint。
#[derive(Debug)]
pub struct WatchError {
    pub message: String,
    pub limit: bool,
}

impl std::fmt::Display for WatchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// 一个系统监听；丢掉它就停。回调跑在 `notify` 自己的线程上，只把 [`Change`] 送进通道。
pub struct Watcher {
    inner: notify::RecommendedWatcher,
}

impl Watcher {
    /// 起监听（还没有目录）；事件送进 `tx`，接收端没了就静静丢掉。
    pub fn start(tx: Sender<Change>) -> Result<Watcher, WatchError> {
        let inner = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            let _ = tx.send(change_of(event));
        })
        .map_err(watch_error)?;
        Ok(Watcher { inner })
    }

    /// 加一个目录：`recursive` 时连同以后新建的子目录。
    pub fn add(&mut self, dir: &Path, recursive: bool) -> Result<(), WatchError> {
        let mode = if recursive {
            notify::RecursiveMode::Recursive
        } else {
            notify::RecursiveMode::NonRecursive
        };
        self.inner.watch(dir, mode).map_err(watch_error)
    }

    /// 去掉一个目录（目录已经没了、本来就没在监听都不算错）。
    pub fn remove(&mut self, dir: &Path) {
        let _ = self.inner.unwatch(dir);
    }
}

/// `notify` 的事件 → [`Change`]。后端报错也当「要重看」：宁可多看一次，不能漏。
fn change_of(event: notify::Result<notify::Event>) -> Change {
    match event {
        Ok(event) => {
            let kind = if event.need_rescan() {
                ChangeKind::Rescan
            } else if event.kind.is_access() {
                ChangeKind::Access
            } else {
                ChangeKind::Other
            };
            Change {
                kind,
                paths: event.paths,
            }
        }
        Err(e) => Change {
            kind: ChangeKind::Rescan,
            paths: e.paths,
        },
    }
}

fn watch_error(e: notify::Error) -> WatchError {
    let limit = match &e.kind {
        notify::ErrorKind::MaxFilesWatch => true,
        notify::ErrorKind::Io(io) => is_limit(io),
        _ => false,
    };
    WatchError {
        message: e.to_string(),
        limit,
    }
}

/// inotify 的实例数（`EMFILE`）或监听数（`ENOSPC`）用完。
#[cfg(target_os = "linux")]
fn is_limit(e: &std::io::Error) -> bool {
    matches!(e.raw_os_error(), Some(24 | 28))
}

#[cfg(not(target_os = "linux"))]
fn is_limit(_: &std::io::Error) -> bool {
    false
}

/// `path` 所在挂载的文件系统类型（例如 `ext4`、`9p`）；只在 Linux 上读 `/proc/self/mountinfo`，
/// 读不到或别的平台是 `None`。
pub fn fs_type(path: &Path) -> Option<String> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let mountinfo = std::fs::read_to_string("/proc/self/mountinfo").ok()?;
    fs_type_in(&mountinfo, path)
}

/// 纯函数：按最长的挂载点前缀（按路径分段比，`/mnt/c` 不是 `/mnt/cd` 的前缀）在 mountinfo 里找类型。
/// 行格式见 proc(5)：第 5 列是挂载点（空格等写成 `\040`），` - ` 之后第一列是类型。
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

/// mountinfo 把挂载点里的空格、制表、换行、反斜杠写成三位八进制转义。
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
mod tests {
    use super::*;
    use notify::event::{AccessKind, AccessMode, CreateKind, EventKind, Flag, ModifyKind};

    const MOUNTINFO: &str = "\
22 1 8:32 / / rw,relatime shared:1 - ext4 /dev/sdc rw
60 22 0:50 / /mnt/c rw,noatime - 9p drvfs rw,aname=drvfs
61 22 0:51 / /mnt/cd rw - ext4 /dev/sdd rw
62 22 0:52 / /home/u/my\\040data rw - tmpfs none rw
";

    #[test]
    fn fs_type_comes_from_the_longest_mount_prefix() {
        let of = |p: &str| fs_type_in(MOUNTINFO, Path::new(p));
        assert_eq!(of("/home/u/.crew").as_deref(), Some("ext4"));
        assert_eq!(of("/mnt/c/Users/u/.crew").as_deref(), Some("9p"));
        assert_eq!(of("/mnt/c").as_deref(), Some("9p"));
        // 分段比，`/mnt/cd` 不归 `/mnt/c`。
        assert_eq!(of("/mnt/cd/x").as_deref(), Some("ext4"));
        assert_eq!(of("/home/u/my data/.crew").as_deref(), Some("tmpfs"));
        assert_eq!(fs_type_in("", Path::new("/x")), None);
    }

    #[test]
    fn event_kinds_map_to_access_other_and_rescan() {
        let event = |kind: EventKind| notify::Event::new(kind).add_path(PathBuf::from("/h/staff"));
        let read = change_of(Ok(event(EventKind::Access(AccessKind::Open(
            AccessMode::Any,
        )))));
        assert_eq!(read.kind, ChangeKind::Access);
        assert_eq!(read.paths, [PathBuf::from("/h/staff")]);
        let closed = change_of(Ok(event(EventKind::Access(AccessKind::Close(
            AccessMode::Write,
        )))));
        assert_eq!(closed.kind, ChangeKind::Access);
        for kind in [
            EventKind::Create(CreateKind::File),
            EventKind::Modify(ModifyKind::Any),
            EventKind::Any,
            EventKind::Other,
        ] {
            assert_eq!(
                change_of(Ok(event(kind))).kind,
                ChangeKind::Other,
                "{kind:?}"
            );
        }
        let overflow = notify::Event::new(EventKind::Other).set_flag(Flag::Rescan);
        assert_eq!(change_of(Ok(overflow)).kind, ChangeKind::Rescan);
        let failed = change_of(Err(notify::Error::generic("boom")));
        assert_eq!(failed.kind, ChangeKind::Rescan);
    }
}
