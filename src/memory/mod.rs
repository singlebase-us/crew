//! 员工记忆 `memory.toml`：数据模型、读写、注入过滤、额度。
//!
//! 空值规则按 Q6：可选字段没有值就省略，有值时 `created` / `until` 用 TOML 日期；
//! 为兼容手写文件，读取时把 `project = ""`、`until = ""` 等空字符串当作“无”。
//! 额度按 PLAN §4.19：有标题的条目正文 800 字、没有标题的 300 字（正文要整段注入），
//! 标题 60 字，最多 80 条；总量按注入成本算（有标题且没置顶的条目按标题字数，其余按正文字数）。
//!
//! 写操作（`add` / `update` / `retire`，以及 `memlog::undo`）都经过 `memlog::transact`：
//! 持 `StaffLock`、校验、扫描凭据、先追加日志再原子写（PLAN §3.2）。

pub mod log;
mod ops;
pub mod search;
pub mod similar;

pub use ops::{AddOutcome, Edit, NewEntry, add, get, retire, retire_if, update, update_if};

use crate::error::{Error, Result};
use crate::infra::project::Project;
use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::HashSet;
use std::hash::{BuildHasher, Hasher};
use std::path::Path;

/// 有标题的条目 `text` 的字数上限（按 Unicode 字符计）。
pub const ENTRY_MAX_CHARS: usize = 800;
/// 没有标题的条目 `text` 的字数上限：正文会被整段注入，所以更短。
pub const UNTITLED_MAX_CHARS: usize = 300;
/// `title` 的字数上限；标题是注入时先看到的那一行。
pub const TITLE_MAX_CHARS: usize = 60;
/// 注入成本之和的上限：有标题且没置顶的条目按标题字数算，其余按正文字数算（PLAN §4.19）。
pub const INJECT_MAX_CHARS: usize = 6000;
/// 条目数上限。
pub const MAX_ENTRIES: usize = 80;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    /// 4 位小写 hex，同一员工内唯一。
    pub id: String,
    /// 标题：一行说明什么时候用这条记忆、要做什么；旧条目可能没有，`None` 时不落盘。
    #[serde(
        default,
        deserialize_with = "empty_str_as_none",
        skip_serializing_if = "Option::is_none"
    )]
    pub title: Option<String>,
    pub text: String,
    /// 只在该项目路径下注入（规则同 profile 的 `projects`）；`None` 表示所有项目。
    #[serde(
        default,
        deserialize_with = "empty_str_as_none",
        skip_serializing_if = "Option::is_none"
    )]
    pub project: Option<String>,
    /// 自由文本：谁在什么情况下记的。
    #[serde(
        default,
        deserialize_with = "empty_str_as_none",
        skip_serializing_if = "Option::is_none"
    )]
    pub source: Option<String>,
    #[serde(with = "toml_date")]
    pub created: NaiveDate,
    /// 有效期最后一天（含当天）；`None` 表示不过期。
    #[serde(
        default,
        with = "toml_date_opt",
        skip_serializing_if = "Option::is_none"
    )]
    pub until: Option<NaiveDate>,
    /// true 时只有人能改（Q7）。
    #[serde(default, skip_serializing_if = "is_false")]
    pub pinned: bool,
}

impl Entry {
    /// `text` 的字数（Unicode 字符数），单条额度按它计算。
    pub fn chars(&self) -> usize {
        self.text.chars().count()
    }

    /// 本条正文的字数上限：有标题 800，没有标题 300。
    pub fn max_chars(&self) -> usize {
        if self.title.is_some() {
            ENTRY_MAX_CHARS
        } else {
            UNTITLED_MAX_CHARS
        }
    }

    /// 注入时占用的字数（额度按它算）：有标题且没置顶按标题字数，其余按正文字数。
    pub fn inject_chars(&self) -> usize {
        match &self.title {
            Some(title) if !self.pinned => title.chars().count(),
            _ => self.chars(),
        }
    }

    /// `today` 是否已过有效期（`until` 当天仍有效）。
    pub fn expired(&self, today: NaiveDate) -> bool {
        self.until.is_some_and(|until| today > until)
    }

    /// 是否适用于当前项目：没写 `project`，或项目路径覆盖 cwd / 项目根。
    pub fn applies_to(&self, project: &Project) -> bool {
        self.project.as_deref().is_none_or(|p| project.matches(p))
    }
}

/// 额度用量。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quota {
    pub entries: usize,
    pub chars: usize,
}

impl Quota {
    pub fn entries_left(&self) -> usize {
        MAX_ENTRIES.saturating_sub(self.entries)
    }

    pub fn chars_left(&self) -> usize {
        INJECT_MAX_CHARS.saturating_sub(self.chars)
    }

    pub fn over(&self) -> bool {
        self.entries > MAX_ENTRIES || self.chars > INJECT_MAX_CHARS
    }
}

/// 一个员工的全部记忆，顺序即文件中的顺序。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Memory {
    #[serde(rename = "entry", default, skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<Entry>,
}

impl Memory {
    /// 解析 memory.toml 文本。只检查结构（字段、类型）；内容问题用 [`Memory::problems`] 汇总。
    pub fn parse(text: &str) -> Result<Self> {
        toml::from_str(text).map_err(|e| {
            Error::toml_parse(
                "memory.toml",
                text,
                &e,
                "fix the memory.toml fields as documented in docs/DESIGN.md (delete optional fields with no value), then run crew lint",
            )
        })
    }

    /// 读取文件；文件不存在视为没有记忆。
    pub fn load(path: &Path) -> Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text).map_err(|e| e.context(path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(Error::io("read", path, e, "check permissions on the file")),
        }
    }

    /// 序列化成 memory.toml 文本，条目顺序与字段顺序保持不变，可选字段为空时省略。
    pub fn to_toml(&self) -> Result<String> {
        toml::to_string(self).map_err(|e| {
            Error::invalid(
                format!("failed to serialize memory.toml: {e}"),
                "this is an internal crew error; report it together with the command that triggered it",
            )
        })
    }

    pub fn get(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }

    /// 上岗时注入的条目：未过期，且 `project` 为空或覆盖当前项目。保持文件顺序。
    pub fn for_injection(&self, today: NaiveDate, project: &Project) -> Vec<&Entry> {
        self.entries
            .iter()
            .filter(|e| !e.expired(today) && e.applies_to(project))
            .collect()
    }

    /// 不带项目渲染时可注入的条目（Commander 的预渲染提示，PLAN §4.20 第三步）：
    /// 未过期、且没写 `project` 的。
    pub fn for_injection_without_project(&self, today: NaiveDate) -> Vec<&Entry> {
        self.entries
            .iter()
            .filter(|e| !e.expired(today) && e.project.is_none())
            .collect()
    }

    /// 额度用量，对全部条目计算（Q5），字数按注入成本算。
    pub fn quota(&self) -> Quota {
        Quota {
            entries: self.entries.len(),
            chars: self.entries.iter().map(Entry::inject_chars).sum(),
        }
    }

    /// 内容层面的全部问题（不在第一处就停），供 lint 汇总和写入前校验。
    pub fn problems(&self) -> Vec<Error> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for e in &self.entries {
            if !is_valid_id(&e.id) {
                out.push(Error::invalid(
                    format!("memory id {:?} is not valid", e.id),
                    "ids are 4 lowercase hex digits, e.g. 7f3a; when writing an entry by hand, pick an id that is not used yet",
                ));
            } else if !seen.insert(e.id.as_str()) {
                out.push(Error::invalid(
                    format!("memory id {} is used twice", e.id),
                    "give one of them an unused 4-digit hex id",
                ));
            }
            if e.text.trim().is_empty() {
                out.push(Error::invalid(
                    format!("text of memory {} is empty", e.id),
                    "fill in the text, or delete this entry",
                ));
            }
            let chars = e.chars();
            let limit = e.max_chars();
            if chars > limit {
                let limit_name = if e.title.is_some() {
                    "the per-entry limit"
                } else {
                    "the limit for entries without a title"
                };
                out.push(Error::refused(
                    format!(
                        "memory {} is {chars} characters, over {limit_name} of {limit}",
                        e.id
                    ),
                    "shorten this entry, keeping only the points that change what you do next time",
                ));
            }
            if let Some(title) = e.title.as_deref()
                && let Some(problem) = title_problem(&e.id, title)
            {
                out.push(problem);
            }
        }
        let q = self.quota();
        if q.entries > MAX_ENTRIES {
            out.push(Error::refused(
                format!(
                    "memory has {} entries, over the limit of {MAX_ENTRIES}",
                    q.entries
                ),
                "retire outdated entries with crew mem <staff> retire <id> first",
            ));
        }
        if q.chars > INJECT_MAX_CHARS {
            out.push(Error::refused(
                format!("memory would total {} characters across all entries, over the limit of {INJECT_MAX_CHARS}", q.chars),
                "retire outdated entries with crew mem <staff> retire <id> first, or shorten the long titles and texts",
            ));
        }
        out
    }

    /// 用给定的随机源生成 id，直到不与已有 id 冲突。
    pub fn new_id_with(&self, next: impl FnMut() -> u16) -> String {
        self.new_id_with_filter(next, |_| true)
    }

    /// 同 [`Memory::new_id_with`]，另外要求 `allowed(id)` 为真（例如避开日志里出现过的 id）。
    pub fn new_id_with_filter(
        &self,
        mut next: impl FnMut() -> u16,
        allowed: impl Fn(&str) -> bool,
    ) -> String {
        loop {
            let id = format!("{:04x}", next());
            if self.get(&id).is_none() && allowed(&id) {
                return id;
            }
        }
    }
}

/// 随机 u16 序列，用于记忆 id 和日志 op 的随机后缀。`RandomState` 每个进程用随机种子，
/// 足以避开人工挑选的值；调用方遇到冲突会重抽，不需要密码学强度。
pub(crate) fn random_u16s() -> impl FnMut() -> u16 {
    let state = std::hash::RandomState::new();
    let mut n = 0u64;
    move || {
        n += 1;
        let mut h = state.build_hasher();
        h.write_u64(n);
        h.finish() as u16
    }
}

/// 记忆 id：恰好 4 位小写十六进制。
pub fn is_valid_id(id: &str) -> bool {
    id.len() == 4
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// 标题写错时返回第一个问题：不能为空、不能多行、不超过 [`TITLE_MAX_CHARS`]。
/// 写入口（`memlog::transact`）和 lint 的 `problems()` 共用这一处规则。
pub(crate) fn title_problem(id: &str, title: &str) -> Option<Error> {
    if title.trim().is_empty() {
        return Some(Error::invalid(
            format!("title of memory {id} is empty"),
            format!(
                "write one line, at most {TITLE_MAX_CHARS} characters, saying when this memory applies and what to do"
            ),
        ));
    }
    if title.contains('\n') {
        return Some(Error::invalid(
            format!("title of memory {id} spans several lines"),
            "keep the title to one line; put the details in the text",
        ));
    }
    let chars = title.chars().count();
    if chars > TITLE_MAX_CHARS {
        return Some(Error::refused(
            format!(
                "title of memory {id} is {chars} characters, over the limit of {TITLE_MAX_CHARS}"
            ),
            "shorten the title to a one-line summary of when to use this memory",
        ));
    }
    None
}

/// 本地日期，用于 `created` 和过期判断。
pub fn today() -> NaiveDate {
    chrono::Local::now().date_naive()
}

fn is_false(b: &bool) -> bool {
    !*b
}

fn empty_str_as_none<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let s = String::deserialize(d)?;
    Ok((!s.is_empty()).then_some(s))
}

fn to_toml_datetime(date: NaiveDate) -> Result<toml::value::Datetime, String> {
    let year =
        u16::try_from(date.year()).map_err(|_| format!("year {} is out of range", date.year()))?;
    Ok(toml::value::Datetime {
        date: Some(toml::value::Date {
            year,
            month: date.month() as u8,
            day: date.day() as u8,
        }),
        time: None,
        offset: None,
    })
}

fn from_toml_datetime(dt: &toml::value::Datetime) -> Result<NaiveDate, String> {
    match (dt.date, dt.time, dt.offset) {
        (Some(d), None, None) => {
            NaiveDate::from_ymd_opt(i32::from(d.year), u32::from(d.month), u32::from(d.day))
                .ok_or_else(|| format!("date {dt} does not exist"))
        }
        _ => Err(format!(
            "{dt} is not a plain date; write it as a TOML date such as 2026-11-20"
        )),
    }
}

/// 必填日期字段：TOML 日期 ↔ `NaiveDate`。
mod toml_date {
    use super::*;

    pub fn serialize<S: Serializer>(date: &NaiveDate, s: S) -> Result<S::Ok, S::Error> {
        to_toml_datetime(*date)
            .map_err(serde::ser::Error::custom)?
            .serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<NaiveDate, D::Error> {
        let dt = toml::value::Datetime::deserialize(d)?;
        from_toml_datetime(&dt).map_err(serde::de::Error::custom)
    }
}

/// 可选日期字段：缺省或 `""` 为 `None`，否则必须是 TOML 日期。
mod toml_date_opt {
    use super::*;

    pub fn serialize<S: Serializer>(date: &Option<NaiveDate>, s: S) -> Result<S::Ok, S::Error> {
        match date {
            Some(date) => toml_date::serialize(date, s),
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<NaiveDate>, D::Error> {
        match toml::Value::deserialize(d)? {
            toml::Value::Datetime(dt) => from_toml_datetime(&dt)
                .map(Some)
                .map_err(serde::de::Error::custom),
            toml::Value::String(s) if s.is_empty() => Ok(None),
            other => Err(serde::de::Error::custom(format!(
                "expected a TOML date (e.g. 2026-12-31) or nothing, got {}",
                other.type_str()
            ))),
        }
    }
}

#[cfg(test)]
mod tests;
