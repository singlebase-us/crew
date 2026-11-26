//! 记忆的写操作 add / update / retire 与只读的 get：写操作都经过 [`memlog::transact`]，
//! 由 `memory` 用 `pub use` 导出。

use super::similar::{self, Candidate};
use super::{Entry, Memory};
use crate::error::{Error, Result};
use crate::infra::home::{CrewHome, StaffName};
use crate::memory::log::{self as memlog, Action, Actor, Applied, Change};
use chrono::NaiveDate;
use std::collections::HashSet;

/// `add` 的输入。`created` 由调用方给出（通常是 [`today`](super::today)），便于测试。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewEntry {
    /// 一行标题：什么时候用这条记忆、要做什么。必填（PLAN §4.19）。
    pub title: String,
    pub text: String,
    pub project: Option<String>,
    pub source: Option<String>,
    pub created: NaiveDate,
    pub until: Option<NaiveDate>,
    pub pinned: bool,
}

/// `add` 的结果：写进去了，或者因为与已有条目相似而没有写（带上要核对的候选）。
#[derive(Debug, Clone)]
pub enum AddOutcome {
    Added(Applied),
    Similar(Vec<Candidate>),
}

/// `update_if` 的字段输入：`None` 表示不改，至少要给一项。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Edit {
    pub text: Option<String>,
    /// 标题一旦设了就不能清空（清空会把正文额度从 800 降到 300）。
    pub title: Option<String>,
    /// `Some("")` 表示清除项目（Q6：空串等于没有值）。
    pub project: Option<String>,
    /// `None` 不改；`Some(None)` 清除有效期；`Some(Some(date))` 设定。
    pub until: Option<Option<NaiveDate>>,
    pub base: Option<String>,
}

/// 新增一条记忆：持锁算相似度、查重，再落盘（校验与落盘顺序见 [`memlog::transact`]）。
///
/// [`CANDIDATE_THRESHOLD`](similar::CANDIDATE_THRESHOLD) 以上的候选只要有一个没在 `not_same_as`
/// 里列出来就整体拒绝：什么都不写，日志也不追加。`not_same_as` 本身不落盘。
pub fn add(
    home: &CrewHome,
    staff: &StaffName,
    actor: &Actor,
    new: NewEntry,
    not_same_as: &[String],
) -> Result<AddOutcome> {
    let mut too_similar = Vec::new();
    let result = memlog::transact(home, staff, actor, |memory, log| {
        let id = memlog::new_entry_id(memory, log);
        let entry = Entry {
            id,
            title: Some(new.title.trim().to_owned()),
            text: new.text.trim().to_owned(),
            project: new.project.filter(|p| !p.is_empty()),
            source: new.source.filter(|s| !s.is_empty()),
            created: new.created,
            until: new.until,
            pinned: new.pinned,
        };
        too_similar = uncovered_candidates(&entry, memory, not_same_as);
        if !too_similar.is_empty() {
            return Err(Error::refused(
                "memory is too similar to existing entries, nothing written",
                "update one of them instead (crew mem <staff> update <id>), or add again with --not-same-as listing the ids if this really is a different thing",
            ));
        }
        Ok(Change {
            action: Action::Add,
            id: entry.id.clone(),
            before: None,
            after: Some(entry),
            undo_of: None,
            note: None,
        })
    });
    match result {
        Ok(applied) => Ok(AddOutcome::Added(applied)),
        // `crew::Error` 只带 message 和 hint，装不下候选列表；候选由闭包外的变量带回，由调用方渲染。
        Err(_) if !too_similar.is_empty() => Ok(AddOutcome::Similar(too_similar)),
        Err(error) => Err(error),
    }
}

/// 改写一条记忆的正文，其余字段不变。
pub fn update(
    home: &CrewHome,
    staff: &StaffName,
    actor: &Actor,
    id: &str,
    text: &str,
) -> Result<Applied> {
    update_if(
        home,
        staff,
        actor,
        id,
        Edit {
            text: Some(text.to_owned()),
            ..Edit::default()
        },
    )
}

/// 同 [`update`]，按 [`Edit`] 改任意几项（至少一项）。`base` 给出时，条目当前正文必须等于它
/// （调用方读取时看到的原文），否则返回 `Conflict`，什么都不写。网页编辑用它避免覆盖别处刚做的修改。
///
/// 只改正文、没给标题时，结果的 `note` 里提醒核对标题：标题才是注入时先看到的那一行。
pub fn update_if(
    home: &CrewHome,
    staff: &StaffName,
    actor: &Actor,
    id: &str,
    edit: Edit,
) -> Result<Applied> {
    memlog::transact(home, staff, actor, |memory, _| {
        let before = existing(memory, staff, id)?;
        check_base(&before, staff, edit.base.as_deref())?;
        let mut after = before.clone();
        let mut text_changed = false;
        let mut title_changed = false;
        let mut changed = false;
        if let Some(text) = edit.text.as_deref() {
            let text = text.trim();
            if before.text != text {
                after.text = text.to_owned();
                text_changed = true;
            }
        }
        if let Some(title) = edit.title.as_deref() {
            let title = title.trim();
            if title.is_empty() {
                return Err(Error::invalid(
                    format!("title of memory {id} would be empty, nothing written"),
                    "a title cannot be cleared once set; write a new title instead",
                ));
            }
            if before.title.as_deref() != Some(title) {
                after.title = Some(title.to_owned());
                title_changed = true;
            }
        }
        if let Some(project) = edit.project.as_deref() {
            let project = project.trim();
            let project = (!project.is_empty()).then(|| project.to_owned());
            if before.project != project {
                after.project = project;
                changed = true;
            }
        }
        if let Some(until) = edit.until
            && before.until != until
        {
            after.until = until;
            changed = true;
        }
        let changed = changed || text_changed || title_changed;
        if !changed {
            return Err(Error::invalid(
                format!("fields of memory {id} are unchanged, nothing written"),
                format!(
                    "run crew mem {staff} show {id} to check the current fields, then change the one that is wrong"
                ),
            ));
        }
        let note = (text_changed && !title_changed).then(|| match after.title.is_some() {
            true => format!(
                "text changed but the title was not checked; run crew mem {staff} show {id} and update --title if it no longer matches"
            ),
            false => format!(
                "text changed but this memory still has no title; set one with crew mem {staff} update {id} --title <title>"
            ),
        });
        Ok(Change {
            action: Action::Update,
            id: id.to_owned(),
            before: Some(before),
            after: Some(after),
            undo_of: None,
            note,
        })
    })
}

/// 退役（删除）一条记忆；日志里保留原文，可以 undo。
pub fn retire(home: &CrewHome, staff: &StaffName, actor: &Actor, id: &str) -> Result<Applied> {
    retire_if(home, staff, actor, id, None)
}

/// 同 [`retire`]，`base` 的含义见 [`update_if`]。
pub fn retire_if(
    home: &CrewHome,
    staff: &StaffName,
    actor: &Actor,
    id: &str,
    base: Option<&str>,
) -> Result<Applied> {
    memlog::transact(home, staff, actor, |memory, _| {
        let before = existing(memory, staff, id)?;
        check_base(&before, staff, base)?;
        Ok(Change {
            action: Action::Retire,
            id: id.to_owned(),
            before: Some(before),
            after: None,
            undo_of: None,
            note: None,
        })
    })
}

/// 按 id 取若干条完整记忆（`crew mem show` 用）；员工会话里也能用，只读。
/// 1–10 个 id；只要有一个不存在就整体报 not found。
pub fn get(home: &CrewHome, staff: &StaffName, ids: &[String]) -> Result<Vec<Entry>> {
    let paths = home.staff(staff);
    let memory = Memory::load(&paths.memory_toml())?;
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for id in ids {
        if !seen.insert(id.as_str()) {
            continue;
        }
        let entry = memory.get(id).cloned().ok_or_else(|| {
            Error::not_found(
                format!("staff {staff} has no memory with id {id}"),
                format!(
                    "run crew mem {staff} search <word> --all to find it, or crew mem {staff} log to see the entries that were retired"
                ),
            )
        })?;
        out.push(entry);
    }
    Ok(out)
}

/// 与 `not_same_as` 无关的相似条目：有一个没核对过，整条 add 就要拒绝。
/// 日志里已退役的 id 不在 `memory.entries` 里，自然不算候选。
///
/// 过滤在截断之前：判定看的是全部候选里有没有漏网的，截断只决定这一轮给调用方看几条。
fn uncovered_candidates(entry: &Entry, memory: &Memory, not_same_as: &[String]) -> Vec<Candidate> {
    let mut uncovered: Vec<Candidate> =
        similar::candidates(entry, &memory.entries, similar::CANDIDATE_THRESHOLD)
            .into_iter()
            .filter(|c| !not_same_as.contains(&c.id))
            .collect();
    uncovered.truncate(similar::MAX_CANDIDATES);
    uncovered
}

fn check_base(current: &Entry, staff: &StaffName, base: Option<&str>) -> Result<()> {
    match base {
        Some(base) if base.trim() != current.text => Err(Error::conflict(
            format!(
                "memory {} of staff {staff} was modified elsewhere after it was read, nothing written",
                current.id
            ),
            format!(
                "reload the memory list (or run crew mem {staff} list --all) to see the latest content, then edit again"
            ),
        )),
        _ => Ok(()),
    }
}

fn existing(memory: &Memory, staff: &StaffName, id: &str) -> Result<Entry> {
    memory.get(id).cloned().ok_or_else(|| {
        Error::not_found(
            format!("staff {staff} has no memory with id {id}"),
            format!("run crew mem {staff} list --all to see the ids of all entries"),
        )
    })
}
