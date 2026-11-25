//! 记忆改动日志 `memory.log`（JSONL）与记忆写操作的事务。
//!
//! 每次写记忆都走 [`transact`]：持员工锁 → 读 memory.toml 与日志 → 计算改动 →
//! 校验（身份与 pinned、单条长度、额度、凭据）→ 先追加日志 → 再原子替换 memory.toml。
//! 崩溃时最多留下一条“有日志、没生效”的记录；undo 前会核对当前状态，所以不会误改。
//!
//! 每条记录都带改动前后的完整条目，undo 只是“把 after 换回 before”，
//! 对 add / update / retire / undo 自身一视同仁，所以 undo 也能再被 undo。

use crate::error::{Error, Result};
use crate::infra::fsutil::{self, StaffLock};
use crate::infra::home::{CrewHome, StaffName, StaffPaths, is_valid_staff_name};
use crate::infra::secrets;
use crate::memory::{
    ENTRY_MAX_CHARS, Entry, MAX_ENTRIES, Memory, TOTAL_MAX_CHARS, is_valid_id, random_u16s,
};
use chrono::NaiveDate;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::HashSet;
use std::path::Path;

/// 谁在写（Q7）：上岗会话里 env 包装注入 `CREW_STAFF`，有它就是员工模式，否则是人。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Actor {
    Human,
    Staff(StaffName),
}

impl Actor {
    /// 从进程环境的 `CREW_STAFF` 判断身份；空值视为未设置。
    pub fn from_env() -> Result<Self> {
        let value = std::env::var("CREW_STAFF").ok();
        Self::from_value(value.as_deref())
    }

    /// 纯函数版本，便于测试。
    pub fn from_value(crew_staff: Option<&str>) -> Result<Self> {
        match crew_staff.filter(|v| !v.is_empty()) {
            None => Ok(Actor::Human),
            Some(name) if is_valid_staff_name(name) => Ok(Actor::Staff(StaffName::parse(name)?)),
            Some(name) => Err(Error::invalid(
                format!("环境变量 CREW_STAFF={name:?} 不是合法的员工名"),
                "上岗会话里由 crew run 设置它；手工操作时 unset CREW_STAFF",
            )),
        }
    }

    /// 写进日志 `by` 字段的值。
    pub fn label(&self) -> &str {
        match self {
            Actor::Human => "human",
            Actor::Staff(name) => name.as_str(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Add,
    Update,
    Retire,
    Undo,
}

/// 日志里的条目快照。日期写成 `YYYY-MM-DD` 字符串（JSON 没有日期类型），所有字段都写出。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    id: String,
    text: String,
    project: Option<String>,
    source: Option<String>,
    #[serde(with = "ymd")]
    created: NaiveDate,
    #[serde(with = "ymd_opt")]
    until: Option<NaiveDate>,
    pinned: bool,
}

impl From<Entry> for Snapshot {
    fn from(e: Entry) -> Self {
        Snapshot {
            id: e.id,
            text: e.text,
            project: e.project,
            source: e.source,
            created: e.created,
            until: e.until,
            pinned: e.pinned,
        }
    }
}

impl From<Snapshot> for Entry {
    fn from(s: Snapshot) -> Self {
        Entry {
            id: s.id,
            text: s.text,
            project: s.project,
            source: s.source,
            created: s.created,
            until: s.until,
            pinned: s.pinned,
        }
    }
}

/// `memory.log` 的一行。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    /// `YYYYMMDD-HHMMSS-xxxx`，本员工日志内唯一。
    pub op: String,
    /// 本地时间 RFC 3339（带时区偏移）。
    pub ts: String,
    /// 员工名或 `human`。
    pub by: String,
    pub action: Action,
    /// 被改动的记忆 id。
    pub id: String,
    #[serde(with = "entry_opt")]
    pub before: Option<Entry>,
    #[serde(with = "entry_opt")]
    pub after: Option<Entry>,
    pub undo_of: Option<String>,
}

/// 读出的日志。无法解析的行（例如崩溃留下的残行）记下行号后跳过，不阻断写操作。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Log {
    pub records: Vec<Record>,
    pub bad_lines: Vec<usize>,
}

impl Log {
    /// 读取日志；文件不存在视为空日志。
    pub fn load(path: &Path) -> Result<Self> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(Error::io("读取", path, e, "检查 memory.log 的权限")),
        };
        Ok(Self::parse(&text))
    }

    pub fn parse(text: &str) -> Self {
        let mut log = Log::default();
        for (index, line) in text.lines().enumerate() {
            if line.trim().is_empty() {
                continue;
            }
            match serde_json::from_str::<Record>(line) {
                Ok(record) => log.records.push(record),
                Err(_) => log.bad_lines.push(index + 1),
            }
        }
        log
    }

    pub fn get(&self, op: &str) -> Option<&Record> {
        self.records.iter().find(|r| r.op == op)
    }

    /// 日志里出现过的全部记忆 id。新 id 要避开它们：退役条目的 id 若被复用，
    /// 之后 undo 那次 retire 就会和新条目撞 id。
    pub fn used_ids(&self) -> HashSet<&str> {
        self.records.iter().map(|r| r.id.as_str()).collect()
    }

    /// 每条记录当前是否处于“已撤销”状态。undo 记录总在被撤销的记录之后，
    /// 所以从后往前扫：处理到某条记录时，撤销它的记录都已经处理过。
    pub fn undone(&self) -> HashSet<&str> {
        let mut undone = HashSet::new();
        for record in self.records.iter().rev() {
            if record.action == Action::Undo
                && !undone.contains(record.op.as_str())
                && let Some(target) = record.undo_of.as_deref()
            {
                undone.insert(target);
            }
        }
        undone
    }

    /// 省略 op 时 undo 的目标：最近一条尚未撤销的非 undo 操作。
    /// 连续 undo 会一步步往回退；要重做，就显式 undo 那条 undo 记录。
    pub fn default_undo_target(&self) -> Option<&Record> {
        let undone = self.undone();
        self.records
            .iter()
            .rev()
            .find(|r| r.action != Action::Undo && !undone.contains(r.op.as_str()))
    }
}

/// 一次写操作要做的改动：把 `id` 从 `before` 变成 `after`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub action: Action,
    pub id: String,
    pub before: Option<Entry>,
    pub after: Option<Entry>,
    pub undo_of: Option<String>,
}

/// 写操作成功后的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Applied {
    pub op: String,
    pub action: Action,
    pub id: String,
    /// 改动后的条目；retire（以及撤销 add）后为 `None`。
    pub entry: Option<Entry>,
}

/// 记忆写操作的唯一入口。`plan` 根据当前记忆和日志算出改动，其余步骤在这里统一完成。
pub fn transact(
    home: &CrewHome,
    staff: &StaffName,
    actor: &Actor,
    plan: impl FnOnce(&Memory, &Log) -> Result<Change>,
) -> Result<Applied> {
    if let Actor::Staff(me) = actor
        && me != staff
    {
        return Err(Error::refused(
            format!("员工 {me} 不能修改员工 {staff} 的记忆"),
            "员工只能写自己的记忆；确需修改请由人来操作（不在上岗会话里运行 crew mem）",
        ));
    }
    let lock = StaffLock::acquire(home, staff)?;
    let paths = home.staff(staff);
    let memory = Memory::load(&paths.memory_toml())?;
    let log = Log::load(&paths.memory_log())?;

    let change = plan(&memory, &log)?;
    check_actor(actor, &change)?;
    let next = apply(&memory, &change)?;
    check_written_entry(change.after.as_ref())?;
    check_quota(&memory, &next)?;

    let record = Record {
        op: new_op_id(&log),
        ts: chrono::Local::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, false),
        by: actor.label().to_owned(),
        action: change.action,
        id: change.id.clone(),
        before: change.before,
        after: change.after.clone(),
        undo_of: change.undo_of,
    };
    commit(&paths, &lock, &record, &next)?;
    Ok(Applied {
        op: record.op,
        action: record.action,
        id: change.id,
        entry: change.after,
    })
}

/// 撤销一条操作；`op` 为 `None` 时撤销最近一条尚未撤销的非 undo 操作。
/// 只有条目当前内容等于该操作的 `after` 时才执行，否则拒绝。
pub fn undo(
    home: &CrewHome,
    staff: &StaffName,
    actor: &Actor,
    op: Option<&str>,
) -> Result<Applied> {
    transact(home, staff, actor, |memory, log| {
        let target = match op {
            Some(op) => log.get(op).ok_or_else(|| {
                Error::not_found(
                    format!("员工 {staff} 的记忆日志里没有操作 {op}"),
                    format!("用 crew mem {staff} log 查看可撤销的操作"),
                )
            })?,
            None => log.default_undo_target().ok_or_else(|| {
                Error::not_found(
                    format!("员工 {staff} 没有可撤销的记忆操作"),
                    format!("用 crew mem {staff} log 查看日志"),
                )
            })?,
        };
        let current = memory.get(&target.id);
        if current != target.after.as_ref() {
            return Err(Error::refused(
                format!(
                    "记忆 {} 在操作 {} 之后又被改过（或该操作没有生效），不能撤销",
                    target.id, target.op
                ),
                format!("先用 crew mem {staff} log 查看之后的操作，必要时先撤销更晚的那条"),
            ));
        }
        Ok(Change {
            action: Action::Undo,
            id: target.id.clone(),
            before: target.after.clone(),
            after: target.before.clone(),
            undo_of: Some(target.op.clone()),
        })
    })
}

/// Q7：员工模式下不能改 pinned 条目，也不能新增 pinned 条目；人不受限。
fn check_actor(actor: &Actor, change: &Change) -> Result<()> {
    let touches_pinned = [&change.before, &change.after]
        .into_iter()
        .flatten()
        .any(|e| e.pinned);
    if matches!(actor, Actor::Staff(_)) && touches_pinned {
        return Err(Error::refused(
            format!(
                "记忆 {} 是 pinned 条目，员工不能修改或新增 pinned 条目",
                change.id
            ),
            "pinned 条目只能由人修改；需要调整请在报告里提出，由 Commander 或用户处理",
        ));
    }
    Ok(())
}

/// 在内存里应用改动，并核对 `before` 与当前状态一致。
fn apply(memory: &Memory, change: &Change) -> Result<Memory> {
    let mut next = memory.clone();
    let pos = next.entries.iter().position(|e| e.id == change.id);
    if pos.map(|i| &next.entries[i]) != change.before.as_ref() {
        return Err(Error::refused(
            format!("记忆 {} 的当前内容与预期不符，未修改", change.id),
            "重新读取后再试（可能有另一个操作刚刚改过它）",
        ));
    }
    match (pos, &change.after) {
        (Some(i), Some(after)) => next.entries[i] = after.clone(),
        (Some(i), None) => {
            next.entries.remove(i);
        }
        (None, Some(after)) => next.entries.push(after.clone()),
        (None, None) => {}
    }
    Ok(next)
}

/// 新写入的条目：格式、单条长度、项目路径、凭据。
fn check_written_entry(entry: Option<&Entry>) -> Result<()> {
    let Some(e) = entry else {
        return Ok(());
    };
    if !is_valid_id(&e.id) {
        return Err(Error::invalid(
            format!("记忆 id {:?} 不合法", e.id),
            "id 必须是 4 位小写十六进制",
        ));
    }
    if e.text.trim().is_empty() {
        return Err(Error::invalid(
            "记忆内容为空",
            "写一句能改变以后做法的具体经验",
        ));
    }
    let chars = e.chars();
    if chars > ENTRY_MAX_CHARS {
        return Err(Error::refused(
            format!("记忆有 {chars} 字，超过单条上限 {ENTRY_MAX_CHARS} 字"),
            "改短后再写，只保留能改变以后做法的要点",
        ));
    }
    if let Some(project) = e.project.as_deref()
        && !Path::new(project).is_absolute()
    {
        return Err(Error::invalid(
            format!("记忆的 project {project:?} 不是绝对路径"),
            "project 写项目根的绝对路径，例如 /home/u/app",
        ));
    }
    let fields = [
        Some(e.text.as_str()),
        e.project.as_deref(),
        e.source.as_deref(),
    ];
    let text = fields.into_iter().flatten().collect::<Vec<_>>().join("\n");
    secrets::check(&text, "记忆")
}

/// 额度按全部条目计算（Q5）。只拒绝让用量增加并因此超限的改动：
/// 手工改超额的文件里，retire 和改短仍然可以执行。
fn check_quota(before: &Memory, after: &Memory) -> Result<()> {
    let (old, new) = (before.quota(), after.quota());
    if new.entries > MAX_ENTRIES && new.entries > old.entries {
        return Err(Error::refused(
            format!("记忆已有 {} 条，达到上限 {MAX_ENTRIES} 条", old.entries),
            "先用 crew mem <员工> retire <id> 退役过时的条目，再新增",
        ));
    }
    if new.chars > TOTAL_MAX_CHARS && new.chars > old.chars {
        return Err(Error::refused(
            format!(
                "写入后记忆共 {} 字，超过总量上限 {TOTAL_MAX_CHARS} 字（当前 {} 字）",
                new.chars, old.chars
            ),
            "先用 crew mem <员工> retire <id> 退役过时的条目，或把长条目改短",
        ));
    }
    Ok(())
}

/// 先追加日志，再原子替换 memory.toml。`_lock` 让调用方在类型上必须持锁。
fn commit(paths: &StaffPaths, _lock: &StaffLock, record: &Record, next: &Memory) -> Result<()> {
    let line = serde_json::to_string(record).map_err(|e| {
        Error::invalid(
            format!("记忆日志序列化失败：{e}"),
            "这是 crew 的内部错误，请带上触发它的命令报告问题",
        )
    })?;
    let text = next.to_toml()?;
    fsutil::append_line(&paths.memory_log(), &line)?;
    fsutil::write_atomic(&paths.memory_toml(), text.as_bytes())
}

fn new_op_id(log: &Log) -> String {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let used: HashSet<&str> = log.records.iter().map(|r| r.op.as_str()).collect();
    let mut next = random_u16s();
    loop {
        let op = format!("{stamp}-{:04x}", next());
        if !used.contains(op.as_str()) {
            return op;
        }
    }
}

/// 生成新记忆 id：避开当前条目与日志里出现过的全部 id。
pub fn new_entry_id(memory: &Memory, log: &Log) -> String {
    let used = log.used_ids();
    memory.new_id_with_filter(random_u16s(), |id| !used.contains(id))
}

mod ymd {
    use super::*;

    pub fn serialize<S: Serializer>(date: &NaiveDate, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&date.format("%Y-%m-%d").to_string())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<NaiveDate, D::Error> {
        let s = String::deserialize(d)?;
        NaiveDate::parse_from_str(&s, "%Y-%m-%d").map_err(serde::de::Error::custom)
    }
}

mod ymd_opt {
    use super::*;

    pub fn serialize<S: Serializer>(date: &Option<NaiveDate>, s: S) -> Result<S::Ok, S::Error> {
        match date {
            Some(date) => ymd::serialize(date, s),
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<NaiveDate>, D::Error> {
        Option::<String>::deserialize(d)?
            .map(|s| NaiveDate::parse_from_str(&s, "%Y-%m-%d").map_err(serde::de::Error::custom))
            .transpose()
    }
}

mod entry_opt {
    use super::*;

    pub fn serialize<S: Serializer>(entry: &Option<Entry>, s: S) -> Result<S::Ok, S::Error> {
        entry.clone().map(Snapshot::from).serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Entry>, D::Error> {
        Ok(Option::<Snapshot>::deserialize(d)?.map(Entry::from))
    }
}

#[cfg(test)]
pub(crate) mod tests;
