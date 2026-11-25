//! 员工记忆 `memory.toml`：数据模型、读写、注入过滤、额度。
//!
//! 空值规则按 Q6：可选字段没有值就省略，有值时 `created` / `until` 用 TOML 日期；
//! 为兼容手写文件，读取时把 `project = ""`、`until = ""` 等空字符串当作“无”。
//! 额度按 Q5：单条 300 字、总量 6000 字、最多 40 条，对全部条目计算（含 pinned）。
//!
//! 写操作（`add` / `update` / `retire`，以及 `memlog::undo`）都经过 `memlog::transact`：
//! 持 `StaffLock`、校验、扫描凭据、先追加日志再原子写（PLAN §3.2）。

pub mod log;
mod ops;

pub use ops::{NewEntry, add, retire, retire_if, update, update_if};

use crate::error::{Error, Result};
use crate::infra::project::Project;
use chrono::{Datelike, NaiveDate};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::HashSet;
use std::hash::{BuildHasher, Hasher};
use std::path::Path;

/// 单条记忆 `text` 的字数上限（按 Unicode 字符计）。
pub const ENTRY_MAX_CHARS: usize = 300;
/// 全部条目 `text` 字数之和的上限。
pub const TOTAL_MAX_CHARS: usize = 6000;
/// 条目数上限。
pub const MAX_ENTRIES: usize = 40;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    /// 4 位小写 hex，同一员工内唯一。
    pub id: String,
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
    /// `text` 的字数（Unicode 字符数），额度按它计算。
    pub fn chars(&self) -> usize {
        self.text.chars().count()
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
        TOTAL_MAX_CHARS.saturating_sub(self.chars)
    }

    pub fn over(&self) -> bool {
        self.entries > MAX_ENTRIES || self.chars > TOTAL_MAX_CHARS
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
                "按 docs/DESIGN.md 的 memory.toml 字段修正（可选字段没有值就删掉），然后运行 crew lint",
            )
        })
    }

    /// 读取文件；文件不存在视为没有记忆。
    pub fn load(path: &Path) -> Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text).map_err(|e| e.context(path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(Error::io("读取", path, e, "检查文件权限")),
        }
    }

    /// 序列化成 memory.toml 文本，条目顺序与字段顺序保持不变，可选字段为空时省略。
    pub fn to_toml(&self) -> Result<String> {
        toml::to_string(self).map_err(|e| {
            Error::invalid(
                format!("memory.toml 序列化失败：{e}"),
                "这是 crew 的内部错误，请带上触发它的命令报告问题",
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

    /// 额度用量，对全部条目计算（Q5）。
    pub fn quota(&self) -> Quota {
        Quota {
            entries: self.entries.len(),
            chars: self.entries.iter().map(Entry::chars).sum(),
        }
    }

    /// 内容层面的全部问题（不在第一处就停），供 lint 汇总和写入前校验。
    pub fn problems(&self) -> Vec<Error> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for e in &self.entries {
            if !is_valid_id(&e.id) {
                out.push(Error::invalid(
                    format!("记忆 id {:?} 不合法", e.id),
                    "id 必须是 4 位小写十六进制，例如 7f3a；手写条目时换一个不重复的 id",
                ));
            } else if !seen.insert(e.id.as_str()) {
                out.push(Error::invalid(
                    format!("记忆 id {} 重复", e.id),
                    "给其中一条换一个不重复的 4 位十六进制 id",
                ));
            }
            if e.text.trim().is_empty() {
                out.push(Error::invalid(
                    format!("记忆 {} 的 text 为空", e.id),
                    "填写内容，或删除这一条",
                ));
            }
            let chars = e.chars();
            if chars > ENTRY_MAX_CHARS {
                out.push(Error::refused(
                    format!(
                        "记忆 {} 有 {chars} 字，超过单条上限 {ENTRY_MAX_CHARS} 字",
                        e.id
                    ),
                    "把这一条拆短，只保留能改变以后做法的要点",
                ));
            }
        }
        let q = self.quota();
        if q.entries > MAX_ENTRIES {
            out.push(Error::refused(
                format!("记忆共 {} 条，超过上限 {MAX_ENTRIES} 条", q.entries),
                "先用 crew mem <员工> retire <id> 退役过时的条目",
            ));
        }
        if q.chars > TOTAL_MAX_CHARS {
            out.push(Error::refused(
                format!("记忆共 {} 字，超过总量上限 {TOTAL_MAX_CHARS} 字", q.chars),
                "先用 crew mem <员工> retire <id> 退役过时的条目，或把长条目改短",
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
    let year = u16::try_from(date.year()).map_err(|_| format!("年份 {} 超出范围", date.year()))?;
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
                .ok_or_else(|| format!("日期 {dt} 不存在"))
        }
        _ => Err(format!(
            "{dt} 不是纯日期，应写成 2026-11-20 这样的 TOML 日期"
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
                "应为 TOML 日期（例如 2026-12-31）或省略，实际是 {}",
                other.type_str()
            ))),
        }
    }
}

#[cfg(test)]
mod tests;
