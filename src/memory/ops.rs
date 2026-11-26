//! 记忆的写操作 add / update / retire：都经过 [`memlog::transact`]，由 `memory` 用 `pub use` 导出。

use super::{Entry, Memory};
use crate::error::{Error, Result};
use crate::infra::home::{CrewHome, StaffName};
use crate::memory::log::{self as memlog, Action, Actor, Applied, Change};
use chrono::NaiveDate;

/// `add` 的输入。`created` 由调用方给出（通常是 [`today`](super::today)），便于测试。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewEntry {
    pub text: String,
    pub project: Option<String>,
    pub source: Option<String>,
    pub created: NaiveDate,
    pub until: Option<NaiveDate>,
    pub pinned: bool,
}

/// 新增一条记忆，返回 op 与新条目。校验与落盘顺序见 [`memlog::transact`]。
pub fn add(home: &CrewHome, staff: &StaffName, actor: &Actor, new: NewEntry) -> Result<Applied> {
    memlog::transact(home, staff, actor, |memory, log| {
        let id = memlog::new_entry_id(memory, log);
        Ok(Change {
            action: Action::Add,
            id: id.clone(),
            before: None,
            after: Some(Entry {
                id,
                title: None,
                text: new.text.trim().to_owned(),
                project: new.project.filter(|p| !p.is_empty()),
                source: new.source.filter(|s| !s.is_empty()),
                created: new.created,
                until: new.until,
                pinned: new.pinned,
            }),
            undo_of: None,
        })
    })
}

/// 改写一条记忆的内容，其余字段不变。
pub fn update(
    home: &CrewHome,
    staff: &StaffName,
    actor: &Actor,
    id: &str,
    text: &str,
) -> Result<Applied> {
    update_if(home, staff, actor, id, text, None)
}

/// 同 [`update`]；`base` 给出时，条目当前内容必须等于它（调用方读取时看到的原文），
/// 否则返回 `Conflict`，什么都不写。网页编辑用它避免覆盖别处刚做的修改。
pub fn update_if(
    home: &CrewHome,
    staff: &StaffName,
    actor: &Actor,
    id: &str,
    text: &str,
    base: Option<&str>,
) -> Result<Applied> {
    memlog::transact(home, staff, actor, |memory, _| {
        let before = existing(memory, staff, id)?;
        check_base(&before, staff, base)?;
        let text = text.trim();
        if before.text == text {
            return Err(Error::invalid(
                format!("content of memory {id} is unchanged, nothing written"),
                format!("run crew mem {staff} list --all to check the current content"),
            ));
        }
        let mut after = before.clone();
        after.text = text.to_owned();
        Ok(Change {
            action: Action::Update,
            id: id.to_owned(),
            before: Some(before),
            after: Some(after),
            undo_of: None,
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
        })
    })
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
