//! 最近启动过的员工（`~/.crew/recent.json`，PLAN §4.34）：每次 `crew run` 记一笔，光敲 `crew` 的
//! 选择器把最近用过的排在前面（照 sshm 的连接历史）。
//!
//! 格式：`{"version": 1, "runs": [{"staff": "fe-dev", "at": "2026-12-03T16:40:00+08:00"}, …]}`，
//! 新的在前，每个员工只留最近一次，最多 [`LIMIT`] 条。只是排序用的提示：文件坏了按空表读、
//! 下次记录时整个重写，不报错挡住 `crew run`。

use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::infra::fsutil::{self, FileLock};
use crate::infra::home::CrewHome;
use crate::infra::secrets;

/// 最多记多少个员工：选择器只用它排序，比在职员工多就够了。
pub const LIMIT: usize = 50;

const VERSION: u32 = 1;

/// 一次启动。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Run {
    pub staff: String,
    /// RFC 3339 本地时间，秒精度。
    pub at: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct File {
    version: u32,
    runs: Vec<Run>,
}

/// 最近启动过的员工，新的在前。文件不存在、读不了或格式不对时返回空表。
pub fn load(home: &CrewHome) -> Vec<Run> {
    std::fs::read_to_string(home.recent_json())
        .ok()
        .and_then(|text| parse(&text))
        .unwrap_or_default()
}

fn parse(text: &str) -> Option<Vec<Run>> {
    let file: File = serde_json::from_str(text).ok()?;
    (file.version == VERSION).then_some(file.runs)
}

/// 记下 `staff` 刚被启动：挪到最前，去掉它旧的那条，超过 [`LIMIT`] 的丢掉。
/// 读、改、写在 `recent.lock` 里完成，两个终端同时 `crew run` 不会丢掉对方那一笔。
pub fn record(home: &CrewHome, staff: &str) -> Result<()> {
    let at = chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false);
    let _lock = FileLock::acquire(&home.recent_lock(), "recent.json")?;
    let runs = push(load(home), staff, &at);
    let text = serde_json::to_string_pretty(&File {
        version: VERSION,
        runs,
    })
    .map_err(crate::view::json_error)?;
    secrets::check(&text, "recent.json")?;
    fsutil::write_atomic(&home.recent_json(), format!("{text}\n").as_bytes())
}

/// 纯函数：`staff` 放到最前、去重、截到 [`LIMIT`]。
pub fn push(runs: Vec<Run>, staff: &str, at: &str) -> Vec<Run> {
    let mut out = vec![Run {
        staff: staff.to_owned(),
        at: at.to_owned(),
    }];
    out.extend(runs.into_iter().filter(|run| run.staff != staff));
    out.truncate(LIMIT);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(staff: &str, at: &str) -> Run {
        Run {
            staff: staff.into(),
            at: at.into(),
        }
    }

    #[test]
    fn push_moves_the_staff_to_the_front_once() {
        let runs = vec![run("a", "1"), run("b", "2"), run("c", "3")];
        assert_eq!(
            push(runs, "b", "9"),
            [run("b", "9"), run("a", "1"), run("c", "3")]
        );
    }

    #[test]
    fn push_keeps_at_most_the_limit() {
        let runs: Vec<Run> = (0..LIMIT).map(|i| run(&format!("s{i}"), "0")).collect();
        let out = push(runs, "new", "1");
        assert_eq!(out.len(), LIMIT);
        assert_eq!(out[0].staff, "new");
        assert_eq!(out[LIMIT - 1].staff, format!("s{}", LIMIT - 2));
    }

    #[test]
    fn a_broken_or_foreign_file_reads_as_empty() {
        assert_eq!(parse("not json"), None);
        assert_eq!(parse(r#"{"version": 2, "runs": []}"#), None);
        assert_eq!(
            parse(r#"{"version": 1, "runs": [{"staff": "a", "at": "1"}]}"#),
            Some(vec![run("a", "1")])
        );
    }

    #[test]
    fn record_writes_newest_first_and_survives_a_broken_file() {
        let dir = tempfile::tempdir().unwrap();
        let home = CrewHome::at(dir.path()).unwrap();
        std::fs::write(home.recent_json(), "garbage").unwrap();
        record(&home, "a").unwrap();
        record(&home, "b").unwrap();
        record(&home, "a").unwrap();
        let names: Vec<String> = load(&home).into_iter().map(|r| r.staff).collect();
        assert_eq!(names, ["a", "b"]);
    }
}
