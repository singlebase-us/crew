//! 记忆检索（PLAN §4.4 T4.2）：只读，不写任何文件，也不持锁。
//!
//! 匹配规则：条目正文和检索词都按 Unicode 小写比较，所有词都是子串才算命中
//! （多词是 AND）。默认只搜 `memory.toml` 里还在的条目；`all` 时再带上日志里
//! 已退役、已撤销的条目，用 [`Status`] 标明它们的状态。

use crate::memory::log::{Action, Log};
use crate::memory::{Entry, Memory};

/// 命中条目的状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// 还在 `memory.toml` 里（可能已过期，`until` 也一起返回）。
    Active,
    /// 已退役：最后一次改动是未撤销的 retire。
    Retired,
    /// 已撤销：撤销 add 后条目不在文件里，或撤销了 retire。
    Undone,
}

impl Status {
    /// `--json` 与 MCP 输出里的值。
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Active => "active",
            Status::Retired => "retired",
            Status::Undone => "undone",
        }
    }
}

/// 一条命中：条目快照（历史条目是最后一次改动时的内容）加状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub entry: Entry,
    pub status: Status,
}

/// 按 `words` 检索。`all` 为假时只看 `memory.toml`，为真时再带上日志里的历史条目。
/// 没有检索词时返回空：不给「搜空串等于列出全部」这种用法。
pub fn search(memory: &Memory, log: &Log, words: &[String], all: bool) -> Vec<Hit> {
    if words.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<Hit> = memory
        .entries
        .iter()
        .filter(|entry| matches(entry, words))
        .map(|entry| Hit {
            entry: entry.clone(),
            status: Status::Active,
        })
        .collect();
    if all {
        hits.extend(
            history(memory, log)
                .into_iter()
                .filter(|hit| matches(&hit.entry, words)),
        );
    }
    hits
}

/// 已不在 `memory.toml` 里的条目。按日志顺序扫描，同一 id 取最后一次改动的状态；
/// 还在文件里的 id 由上面那一路负责，这里跳过。
fn history(memory: &Memory, log: &Log) -> Vec<Hit> {
    let undone = log.undone();
    let mut hits: Vec<Hit> = Vec::new();
    for record in &log.records {
        if memory.get(&record.id).is_some() {
            continue;
        }
        // 只认「改动之后这个 id 不在文件里」的记录：retire 留下 before，
        // 撤销 add / 撤销 undo 留下 before；撤销 retire 会把条目放回文件，不看。
        let (status, snapshot) = match (record.action, undone.contains(record.op.as_str())) {
            (Action::Retire, false) => (Status::Retired, record.before.as_ref()),
            (Action::Add, true) => (Status::Undone, record.after.as_ref()),
            (Action::Undo, false) => (Status::Undone, record.before.as_ref()),
            _ => continue,
        };
        let Some(entry) = snapshot else { continue };
        let hit = Hit {
            entry: entry.clone(),
            status,
        };
        match hits.iter_mut().find(|hit| hit.entry.id == entry.id) {
            Some(slot) => *slot = hit,
            None => hits.push(hit),
        }
    }
    hits
}

/// 所有词都出现在正文里（大小写不敏感的子串）。
fn matches(entry: &Entry, words: &[String]) -> bool {
    let mut text = entry.text.to_lowercase();
    if let Some(title) = entry.title.as_deref() {
        text.push('\n');
        text.push_str(&title.to_lowercase());
    }
    words.iter().all(|word| text.contains(&word.to_lowercase()))
}

#[cfg(test)]
mod tests;
