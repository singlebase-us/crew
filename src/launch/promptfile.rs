//! 原生 Windows 上 pi、claude 的系统提示文件（PLAN §3.6、DESIGN 第 17 条）。
//!
//! Windows 的整条命令行只有 32767 个 UTF-16 码元，系统提示不能放在 argv 里，改成写进
//! `<temp_dir>\crew\<kind>-<instance>-<pid>-<unix_ms>.md`，argv 只传路径。文件寿命等于实例寿命：
//! 没有常驻服务，由下一次 `crew run` 按 [`stale`] 的规则顺带清理。
//!
//! 只用 std，所有平台都编译；只有 `agent::prompt_via_file` 为真时才被调用，
//! 文件名、清理规则这些判断因此在 Linux 的 `cargo test` 里也能测到。

use crate::error::{Error, Result};
use crate::infra::fsutil;
use crate::infra::secrets;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// 临时目录下放提示文件的子目录名。
pub const DIR_NAME: &str = "crew";
/// `hc` 类文件的宽限期：并发的另一次 `crew run` 可能已经写了文件、还没在 hc 登记名字。
pub const HC_GRACE: Duration = Duration::from_secs(10 * 60);
/// `dry` 类文件保留多久：这段时间里 dry-run 打印的 argv 可以直接复制运行。
pub const DRY_TTL: Duration = Duration::from_secs(60 * 60);

/// 文件由哪种 `crew run` 写下，决定清理规则。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// 派活：agent 跑在 hc 终端里。
    Hc,
    /// 前台交互：crew spawn + wait。
    Fg,
    /// `--dry-run`：只打印 argv。
    Dry,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Kind::Hc => "hc",
            Kind::Fg => "fg",
            Kind::Dry => "dry",
        }
    }

    fn parse(s: &str) -> Option<Kind> {
        match s {
            "hc" => Some(Kind::Hc),
            "fg" => Some(Kind::Fg),
            "dry" => Some(Kind::Dry),
            _ => None,
        }
    }
}

/// 文件名的各段：`<kind>-<instance>-<pid>-<unix_ms>.md`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileName {
    pub kind: Kind,
    /// 实例名，只含 `[a-z0-9_-]`（PLAN §3.4），可能带 `-`。
    pub instance: String,
    /// 写文件的 crew 进程号。
    pub pid: u32,
    /// 写入时刻（Unix 毫秒）。
    pub unix_ms: u64,
}

impl FileName {
    pub fn render(&self) -> String {
        format!(
            "{}-{}-{}-{}.md",
            self.kind.as_str(),
            self.instance,
            self.pid,
            self.unix_ms
        )
    }

    /// 从两端解析：第一段是 kind，最后两段是 pid 和 unix_ms，中间是实例名。
    /// 不是 crew 写的样子就返回 `None`，清理时不碰。
    pub fn parse(name: &str) -> Option<FileName> {
        let stem = name.strip_suffix(".md")?;
        let (kind, rest) = stem.split_once('-')?;
        let kind = Kind::parse(kind)?;
        let (rest, unix_ms) = rest.rsplit_once('-')?;
        let (instance, pid) = rest.rsplit_once('-')?;
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        if !digits(pid) || !digits(unix_ms) {
            return None;
        }
        let instance_ok = !instance.is_empty()
            && instance.len() <= crate::launch::naming::NAME_MAX
            && instance
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
        if !instance_ok {
            return None;
        }
        Some(FileName {
            kind,
            instance: instance.to_owned(),
            pid: pid.parse().ok()?,
            unix_ms: unix_ms.parse().ok()?,
        })
    }
}

/// 目录里的一个文件：路径和修改时间（读不到 mtime 的文件不列出）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: PathBuf,
    pub mtime: SystemTime,
}

/// 该删的文件。`live_names` 是 `hc ls` 的本机终端名，只有派活模式拿得到；
/// `None` 时不判断 `hc` 类。时钟和进程存活都从参数传入。
///
/// | kind | 删除条件 |
/// |---|---|
/// | `hc` | 实例名不在 `live_names` 里，并且 mtime 早于 `now - HC_GRACE` |
/// | `fg` | 文件名里的 pid 已经不在运行 |
/// | `dry` | mtime 早于 `now - DRY_TTL` |
pub fn stale(
    entries: &[Entry],
    live_names: Option<&[String]>,
    is_alive: impl Fn(u32) -> bool,
    now: SystemTime,
) -> Vec<PathBuf> {
    let older_than = |mtime: SystemTime, age: Duration| {
        now.duration_since(mtime).is_ok_and(|elapsed| elapsed > age)
    };
    entries
        .iter()
        .filter(|entry| {
            let Some(name) = entry
                .path
                .file_name()
                .and_then(|n| n.to_str())
                .and_then(FileName::parse)
            else {
                return false;
            };
            match name.kind {
                Kind::Hc => live_names.is_some_and(|live| {
                    !live.contains(&name.instance) && older_than(entry.mtime, HC_GRACE)
                }),
                Kind::Fg => !is_alive(name.pid),
                Kind::Dry => older_than(entry.mtime, DRY_TTL),
            }
        })
        .map(|entry| entry.path.clone())
        .collect()
}

/// `temp` 不在 `home` 之下时的警告（照常启动，用户决定）。路径按分量比较，不分大小写
/// （只在原生 Windows 上调用）。
pub fn outside_profile_warning(temp: &Path, home: &Path) -> Option<String> {
    let key = |c: Component| c.as_os_str().to_string_lossy().to_lowercase();
    let mut temp_parts = temp.components().map(key);
    let inside = home
        .components()
        .map(key)
        .all(|part| temp_parts.next().as_ref() == Some(&part));
    if inside {
        return None;
    }
    // Windows 的 temp_dir() 带结尾的 `\`；按分量重组去掉它，报错里的路径和用户设的一致。
    let shown: PathBuf = temp.components().collect();
    Some(format!(
        "crew: the temp directory {} is not under the user profile, so other users may be able to read the system prompt file\nhint: point TEMP and TMP back at %USERPROFILE%\\AppData\\Local\\Temp",
        shown.display()
    ))
}

/// 写文件之前对完整系统提示做凭据扫描。命中时只报段名和模式名，不回显原文。
pub fn check_secrets(staff: &str, system: &str) -> Result<()> {
    let Some(hit) = secrets::scan(system).into_iter().next() else {
        return Ok(());
    };
    let section = system
        .lines()
        .take(hit.line)
        .filter(|line| line.starts_with("## "))
        .last()
        .map_or("protocol", section_label);
    Err(Error::refused(
        format!(
            "the system prompt for staff {staff} (the {section} section) looks like it contains {}, so the prompt file was not written",
            hit.pattern
        ),
        "find it and fix it with crew lint, then retry",
    ))
}

/// 系统提示的二级标题（`prompt::system_prompt`）对应的段名。
fn section_label(title: &str) -> &'static str {
    let title = title.trim_start_matches("## ");
    if title.starts_with("你的档案") {
        "profile"
    } else if title.starts_with("你的记忆") {
        "memory"
    } else if title.starts_with("上次交接") {
        "handoff"
    } else if title.starts_with("本次会话") {
        "session"
    } else {
        "protocol"
    }
}

/// 提示文件所在目录：`<temp>/crew`。
pub fn dir(temp: &Path) -> PathBuf {
    temp.join(DIR_NAME)
}

/// 列出目录里的文件（不递归）。目录不存在或读不了时返回空：清理只是顺带的事。
pub fn scan(dir: &Path) -> Vec<Entry> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    read.filter_map(|entry| {
        let entry = entry.ok()?;
        let meta = entry.metadata().ok()?;
        if !meta.is_file() {
            return None;
        }
        Some(Entry {
            path: entry.path(),
            mtime: meta.modified().ok()?,
        })
    })
    .collect()
}

/// 按 [`stale`] 删除过期文件，返回删除失败的警告（只写 stderr，不影响上岗）。
pub fn cleanup(dir: &Path, live_names: Option<&[String]>, now: SystemTime) -> Vec<String> {
    stale(
        &scan(dir),
        live_names,
        crate::infra::sys::process_alive,
        now,
    )
    .into_iter()
    .filter_map(|path| {
        fsutil::remove_file(&path)
            .err()
            .map(|e| format!("crew: failed to clean up stale system prompt files: {e}"))
    })
    .collect()
}

/// 本进程这次要写的提示文件的绝对路径，不碰文件系统。先定路径、后写文件：路径要先拼进 argv
/// 算命令行预算，超了就什么都不写（PLAN §4.11 第 5 项）。
pub fn path(dir: &Path, kind: Kind, instance: &str) -> Result<PathBuf> {
    let unix_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
    let name = FileName {
        kind,
        instance: instance.to_owned(),
        pid: std::process::id(),
        unix_ms,
    };
    std::path::absolute(dir.join(name.render()))
        .map_err(|e| Error::io("resolve", dir, e, "set TEMP to an absolute path and retry"))
}

/// 把系统提示写到 [`path`] 给出的新文件（已存在就失败）。目录不存在就创建。
pub fn write(path: &Path, system: &str) -> Result<()> {
    if let Some(dir) = path.parent() {
        fsutil::create_dir_all(dir)?;
    }
    fsutil::write_private_new(path, system.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, age: Duration, now: SystemTime) -> Entry {
        Entry {
            path: PathBuf::from("/t/crew").join(name),
            mtime: now - age,
        }
    }

    fn names(paths: &[PathBuf]) -> Vec<String> {
        paths
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect()
    }

    fn min(n: u64) -> Duration {
        Duration::from_secs(n * 60)
    }

    #[test]
    fn name_roundtrip_with_dashes() {
        for (kind, instance) in [
            (Kind::Hc, "fe-dev-crew-rs-2"),
            (Kind::Fg, "a"),
            (Kind::Dry, "be_dev--x"),
        ] {
            let name = FileName {
                kind,
                instance: instance.to_owned(),
                pid: 4242,
                unix_ms: 1_763_900_000_123,
            };
            let rendered = name.render();
            assert_eq!(FileName::parse(&rendered), Some(name), "{rendered}");
        }
        assert_eq!(
            FileName::parse("hc-fe-dev-crew-rs-2-4242-1763900000123.md").unwrap(),
            FileName {
                kind: Kind::Hc,
                instance: "fe-dev-crew-rs-2".to_owned(),
                pid: 4242,
                unix_ms: 1_763_900_000_123,
            }
        );
    }

    #[test]
    fn unparsable_names_untouched() {
        let now = SystemTime::now();
        let old = min(24 * 60);
        let bad = [
            "notes.md",
            "hc-fe-dev-1-2.txt",
            "xx-fe-dev-1-2.md",
            "hc--1-2.md",
            "hc-fe-dev-1.md",
            "hc-fe-dev-a-2.md",
            "hc-fe-dev-1-.md",
            "hc-Fe-Dev-1-2.md",
            "hc-fe dev-1-2.md",
            "fg-fe-dev-x-2.md",
            "dry-fe-dev-1-2.md.bak",
        ];
        for name in bad {
            assert_eq!(FileName::parse(name), None, "{name}");
        }
        let entries: Vec<Entry> = bad.iter().map(|n| entry(n, old, now)).collect();
        assert!(stale(&entries, Some(&[]), |_| false, now).is_empty());
    }

    #[test]
    fn stale_hc_needs_dead_and_grace() {
        let now = SystemTime::now();
        let entries = [
            entry("hc-dead-old-1-1.md", min(11), now),
            entry("hc-dead-new-1-1.md", min(9), now),
            entry("hc-live-old-1-1.md", min(11), now),
        ];
        let live = vec!["live-old".to_owned()];
        assert_eq!(
            names(&stale(&entries, Some(&live), |_| true, now)),
            ["hc-dead-old-1-1.md"]
        );
        // 没有 hc ls 结果（dry-run、前台）时不碰 hc 类。
        assert!(stale(&entries, None, |_| false, now).is_empty());
        // 时钟回拨（mtime 在将来）不算过期。
        let future = [Entry {
            path: PathBuf::from("/t/crew/hc-x-1-1.md"),
            mtime: now + min(30),
        }];
        assert!(stale(&future, Some(&[]), |_| true, now).is_empty());
    }

    #[test]
    fn stale_fg_by_pid() {
        let now = SystemTime::now();
        let entries = [
            entry("fg-a-100-1.md", Duration::ZERO, now),
            entry("fg-b-200-1.md", min(600), now),
        ];
        let removed = stale(&entries, None, |pid| pid == 200, now);
        assert_eq!(names(&removed), ["fg-a-100-1.md"]);
        assert_eq!(
            names(&stale(
                &entries,
                Some(&["a".to_owned()]),
                |pid| pid == 200,
                now
            )),
            ["fg-a-100-1.md"],
            "fg 只看 pid，不看 hc 的在线名单"
        );
    }

    #[test]
    fn stale_dry_after_hour() {
        let now = SystemTime::now();
        let entries = [
            entry("dry-a-1-1.md", min(61), now),
            entry("dry-b-1-1.md", min(59), now),
        ];
        assert_eq!(
            names(&stale(&entries, None, |_| false, now)),
            ["dry-a-1-1.md"]
        );
    }

    #[test]
    fn temp_outside_profile_warns() {
        let home = Path::new("/users/me");
        assert_eq!(
            outside_profile_warning(Path::new("/users/me/appdata/local/temp"), home),
            None
        );
        assert_eq!(
            outside_profile_warning(Path::new("/Users/ME/AppData/Local/Temp"), home),
            None,
            "按分量比较、不分大小写"
        );
        assert_eq!(
            outside_profile_warning(Path::new("/tmp/"), home),
            outside_profile_warning(Path::new("/tmp"), home),
            "结尾的分隔符不出现在警告里"
        );
        for temp in ["/tmp", "/users/me2/temp", "/users"] {
            let warning = outside_profile_warning(Path::new(temp), home).unwrap();
            // Windows 上按分量重组后分隔符是 `\`。
            let shown = Path::new(temp).components().collect::<PathBuf>();
            let shown = shown.display();
            assert_eq!(
                warning,
                format!(
                    "crew: the temp directory {shown} is not under the user profile, so other users may be able to read the system prompt file\nhint: point TEMP and TMP back at %USERPROFILE%\\AppData\\Local\\Temp"
                )
            );
        }
    }

    #[test]
    fn secret_hit_reports_section_not_text() {
        let token = format!("ghp_{}", "a".repeat(36));
        let system = format!("## 成员规程\n\n规程\n\n## 你的记忆\n\n- [1] 令牌 {token}\n");
        let err = check_secrets("fe-dev", &system).unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Refused);
        assert!(
            err.message().contains("memory section"),
            "{}",
            err.message()
        );
        assert!(!err.message().contains(&token));
        assert_eq!(err.hint(), "find it and fix it with crew lint, then retry");
        assert!(check_secrets("fe-dev", "## 成员规程\n\n干净\n").is_ok());
    }

    #[test]
    fn write_then_cleanup_dry_keeps_fresh() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = dir(tmp.path());
        let path = path(&dir, Kind::Dry, "fe-dev-x").unwrap();
        assert!(!path.exists(), "只定路径，不写文件");
        write(&path, "提示").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "提示");
        let parsed = FileName::parse(path.file_name().unwrap().to_str().unwrap()).unwrap();
        assert_eq!(parsed.pid, std::process::id());
        assert!(cleanup(&dir, None, SystemTime::now()).is_empty());
        assert!(path.exists());
        assert!(cleanup(&dir, None, SystemTime::now() + min(61)).is_empty());
        assert!(!path.exists());
    }
}
