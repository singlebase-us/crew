//! 员工记忆 `memory.toml`：数据模型、读写、注入过滤、额度。
//!
//! 空值规则按 Q6：可选字段没有值就省略，有值时 `created` / `until` 用 TOML 日期；
//! 为兼容手写文件，读取时把 `project = ""`、`until = ""` 等空字符串当作“无”。
//! 额度按 Q5：单条 300 字、总量 6000 字、最多 40 条，对全部条目计算（含 pinned）。
//!
//! 写操作（`add` / `update` / `retire`，以及 `memlog::undo`）都经过 `memlog::transact`：
//! 持 `StaffLock`、校验、扫描凭据、先追加日志再原子写（PLAN §3.2）。

use crate::error::{Error, Result};
use crate::infra::home::{CrewHome, StaffName};
use crate::infra::project::Project;
use crate::memlog::{self, Action, Actor, Applied, Change};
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

/// `add` 的输入。`created` 由调用方给出（通常是 [`today`]），便于测试。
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
                format!("记忆 {id} 的内容没有变化，未修改"),
                format!("用 crew mem {staff} list --all 核对当前内容"),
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
                "员工 {staff} 的记忆 {} 在读取之后已被别处修改，未写入",
                current.id
            ),
            format!("重新载入记忆列表（或 crew mem {staff} list --all）查看最新内容后再改"),
        )),
        _ => Ok(()),
    }
}

fn existing(memory: &Memory, staff: &StaffName, id: &str) -> Result<Entry> {
    memory.get(id).cloned().ok_or_else(|| {
        Error::not_found(
            format!("员工 {staff} 没有 id 为 {id} 的记忆"),
            format!("用 crew mem {staff} list --all 查看全部条目的 id"),
        )
    })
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
mod tests {
    use super::*;

    fn date(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn entry(id: &str, text: &str) -> Entry {
        Entry {
            id: id.to_owned(),
            text: text.to_owned(),
            project: None,
            source: None,
            created: date("2026-11-20"),
            until: None,
            pinned: false,
        }
    }

    const DESIGN_SAMPLE: &str = r#"
[[entry]]
id = "7f3a"
text = "本机 zsh 的 ls 被别名成不存在的 lsd，脚本里用 command ls。"
project = ""
source = "fe-dev, habimotion, 2026-11-20"
created = 2026-11-20
until = ""
pinned = false
"#;

    #[test]
    fn design_sample_with_empty_strings_parses() {
        let m = Memory::parse(DESIGN_SAMPLE).unwrap();
        assert_eq!(m.entries.len(), 1);
        let e = &m.entries[0];
        assert_eq!(e.id, "7f3a");
        assert_eq!(e.project, None);
        assert_eq!(e.until, None);
        assert_eq!(e.source.as_deref(), Some("fe-dev, habimotion, 2026-11-20"));
        assert_eq!(e.created, date("2026-11-20"));
        assert!(m.problems().is_empty());
    }

    #[test]
    fn expired_entries_not_injected() {
        let mut m = Memory::default();
        let mut past = entry("0001", "过期");
        past.until = Some(date("2026-11-21"));
        let mut last_day = entry("0002", "今天最后一天");
        last_day.until = Some(date("2026-11-22"));
        m.entries = vec![past, last_day, entry("0003", "不过期")];
        let project = Project::new("/x", "/x");
        let ids: Vec<&str> = m
            .for_injection(date("2026-11-22"), &project)
            .iter()
            .map(|e| e.id.as_str())
            .collect();
        assert_eq!(ids, ["0002", "0003"]);
    }

    #[test]
    fn project_filter_matches_worktrees() {
        let mut m = Memory::default();
        let mut main_repo = entry("0001", "写主仓库路径");
        main_repo.project = Some("/home/u/app".into());
        let mut wt_only = entry("0002", "只写这个 worktree");
        wt_only.project = Some("/home/u/app-wt/feat".into());
        let mut other = entry("0003", "其他项目");
        other.project = Some("/home/u/other".into());
        m.entries = vec![main_repo, wt_only, other, entry("0004", "所有项目")];

        let today = date("2026-11-22");
        let in_worktree = Project::new("/home/u/app-wt/feat/src", "/home/u/app");
        let ids: Vec<&str> = m
            .for_injection(today, &in_worktree)
            .iter()
            .map(|e| e.id.as_str())
            .collect();
        assert_eq!(ids, ["0001", "0002", "0004"]);

        let in_main = Project::new("/home/u/app", "/home/u/app");
        let ids: Vec<&str> = m
            .for_injection(today, &in_main)
            .iter()
            .map(|e| e.id.as_str())
            .collect();
        assert_eq!(ids, ["0001", "0004"]);
    }

    #[test]
    fn unknown_field_fails() {
        let text = "[[entry]]\nid = \"0001\"\ntext = \"a\"\ncreated = 2026-11-20\ntopic = \"x\"\n";
        let err = Memory::parse(text).unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Invalid);
        assert!(err.message().contains("topic"), "{}", err.message());
        assert!(!err.hint().is_empty());
        assert!(Memory::parse("[[entries]]\nid = \"0001\"\n").is_err());
    }

    #[test]
    fn roundtrip_preserves_order() {
        let mut a = entry("ff01", "第一条");
        a.project = Some("/home/u/app".into());
        a.source = Some("fe-dev, app, 2026-11-20".into());
        a.until = Some(date("2026-12-31"));
        a.pinned = true;
        let m = Memory {
            entries: vec![a, entry("0002", "第二条"), entry("abcd", "第三条")],
        };
        let text = m.to_toml().unwrap();
        assert_eq!(
            text,
            "[[entry]]\n\
             id = \"ff01\"\n\
             text = \"第一条\"\n\
             project = \"/home/u/app\"\n\
             source = \"fe-dev, app, 2026-11-20\"\n\
             created = 2026-11-20\n\
             until = 2026-12-31\n\
             pinned = true\n\
             \n\
             [[entry]]\n\
             id = \"0002\"\n\
             text = \"第二条\"\n\
             created = 2026-11-20\n\
             \n\
             [[entry]]\n\
             id = \"abcd\"\n\
             text = \"第三条\"\n\
             created = 2026-11-20\n"
        );
        assert_eq!(Memory::parse(&text).unwrap(), m);
        assert_eq!(Memory::default().to_toml().unwrap(), "");
        assert_eq!(Memory::parse("").unwrap(), Memory::default());
    }

    #[test]
    fn quota_counts_text_chars_not_bytes() {
        let m = Memory {
            entries: vec![entry("0001", "记忆"), entry("0002", "ab")],
        };
        assert_eq!("记忆".len(), 6);
        let q = m.quota();
        assert_eq!(
            q,
            Quota {
                entries: 2,
                chars: 4
            }
        );
        assert_eq!(q.chars_left(), TOTAL_MAX_CHARS - 4);
        assert_eq!(q.entries_left(), MAX_ENTRIES - 2);

        // 300 个汉字是 900 字节，仍在单条上限内；301 个就超。
        let ok = Memory {
            entries: vec![entry("0001", &"字".repeat(ENTRY_MAX_CHARS))],
        };
        assert!(ok.problems().is_empty());
        let long = Memory {
            entries: vec![entry("0001", &"字".repeat(ENTRY_MAX_CHARS + 1))],
        };
        let problems = long.problems();
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0].kind(), crate::ErrorKind::Refused);
    }

    #[test]
    fn total_and_count_limits_reported() {
        let entries: Vec<Entry> = (0..=MAX_ENTRIES)
            .map(|i| {
                entry(
                    &format!("{i:04x}"),
                    &"字".repeat(TOTAL_MAX_CHARS / MAX_ENTRIES),
                )
            })
            .collect();
        let m = Memory { entries };
        let q = m.quota();
        assert!(q.over());
        let messages: Vec<String> = m
            .problems()
            .iter()
            .map(|e| e.message().to_owned())
            .collect();
        assert_eq!(messages.len(), 2, "{messages:?}");
        assert!(messages[0].contains("条"));
        assert!(messages[1].contains("总量"));
    }

    #[test]
    fn problems_collects_all() {
        let m = Memory {
            entries: vec![entry("0001", "a"), entry("0001", "b"), entry("XYZ", " ")],
        };
        let messages: Vec<String> = m
            .problems()
            .iter()
            .map(|e| e.message().to_owned())
            .collect();
        assert_eq!(messages.len(), 3, "{messages:?}");
        assert!(messages[0].contains("重复"));
        assert!(messages[1].contains("不合法"));
        assert!(messages[2].contains("为空"));
    }

    #[test]
    fn dates_must_be_toml_dates() {
        let base = "[[entry]]\nid = \"0001\"\ntext = \"a\"\n";
        assert!(Memory::parse(&format!("{base}created = \"2026-11-20\"\n")).is_err());
        assert!(Memory::parse(&format!("{base}created = 2026-11-20T10:00:00\n")).is_err());
        assert!(
            Memory::parse(&format!(
                "{base}created = 2026-11-20\nuntil = \"2026-12-01\"\n"
            ))
            .is_err()
        );
        assert!(Memory::parse(&format!("{base}created = 2026-02-30\n")).is_err());
        let m =
            Memory::parse(&format!("{base}created = 2026-11-20\nuntil = 2026-12-01\n")).unwrap();
        assert_eq!(m.entries[0].until, Some(date("2026-12-01")));
    }

    #[test]
    fn parse_error_does_not_echo_text() {
        let text = "[[entry]]\nid = \"0001\"\ntext = sk-NOT-A-REAL-KEY\ncreated = 2026-11-20\n";
        let err = Memory::parse(text).unwrap_err();
        assert!(err.message().contains("第 3 行"), "{}", err.message());
        assert!(!err.render().contains("NOT-A-REAL-KEY"), "{}", err.render());
    }

    #[test]
    fn new_id_skips_existing() {
        let m = Memory {
            entries: vec![entry("00ab", "a")],
        };
        let mut seq = [0x00ab_u16, 0x00ab, 0x1f2e].into_iter();
        assert_eq!(m.new_id_with(|| seq.next().unwrap()), "1f2e");
        let id = m.new_id_with(random_u16s());
        assert!(is_valid_id(&id) && id != "00ab", "{id}");
    }

    #[test]
    fn load_missing_file_is_empty() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(
            Memory::load(&tmp.path().join("memory.toml")).unwrap(),
            Memory::default()
        );
    }

    use crate::memlog::tests::{Fixture, new_entry};
    use crate::memlog::undo;

    fn write_memory(f: &Fixture, m: &Memory) {
        std::fs::write(f.paths().memory_toml(), m.to_toml().unwrap()).unwrap();
    }

    fn filled(n: usize, chars: usize) -> Memory {
        let created = NaiveDate::from_ymd_opt(2026, 11, 20).unwrap();
        Memory {
            entries: (0..n)
                .map(|i| Entry {
                    id: format!("{i:04x}"),
                    text: "字".repeat(chars),
                    project: None,
                    source: None,
                    created,
                    until: None,
                    pinned: false,
                })
                .collect(),
        }
    }

    #[test]
    fn over_quota_add_refused_with_hint() {
        let f = Fixture::new();
        let human = Actor::Human;

        // 条数满了。
        write_memory(&f, &filled(MAX_ENTRIES, 10));
        let before = f.bytes();
        let err = f.add(&human, "第 41 条").unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Refused);
        assert!(err.hint().contains("retire"), "{}", err.hint());
        assert_eq!(f.bytes(), before);

        // 字数满了：39 条 × 150 字 = 5850，再加 151 字超过 6000。
        write_memory(&f, &filled(MAX_ENTRIES - 1, 150));
        let before = f.bytes();
        let err = f.add(&human, &"字".repeat(151)).unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Refused);
        assert!(err.hint().contains("retire"), "{}", err.hint());
        assert_eq!(f.bytes(), before);
        f.add(&human, &"字".repeat(150)).unwrap();

        // 单条超长。
        let err = f
            .add(&human, &"字".repeat(ENTRY_MAX_CHARS + 1))
            .unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Refused);

        // 已经超额（手工改过）时，retire 仍然可以执行。
        write_memory(&f, &filled(MAX_ENTRIES + 2, 200));
        retire(&f.home, &f.staff, &human, "0000").unwrap();
        assert_eq!(f.memory().entries.len(), MAX_ENTRIES + 1);
    }

    #[test]
    fn pinned_refused_for_staff_allowed_for_human() {
        let f = Fixture::new();
        let human = Actor::Human;
        let me = Actor::Staff(f.staff.clone());

        let mut pinned = new_entry("只有人能改");
        pinned.pinned = true;
        let err = add(&f.home, &f.staff, &me, pinned.clone()).unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Refused);
        assert!(err.message().contains("pinned"), "{}", err.message());
        assert!(!err.hint().is_empty());

        let added = add(&f.home, &f.staff, &human, pinned).unwrap();
        let id = added.id.clone();
        let before = f.bytes();
        for err in [
            update(&f.home, &f.staff, &me, &id, "员工改").unwrap_err(),
            retire(&f.home, &f.staff, &me, &id).unwrap_err(),
            undo(&f.home, &f.staff, &me, None).unwrap_err(),
        ] {
            assert_eq!(err.kind(), crate::ErrorKind::Refused, "{}", err.message());
        }
        assert_eq!(f.bytes(), before);

        update(&f.home, &f.staff, &human, &id, "人改").unwrap();
        assert_eq!(f.memory().get(&id).unwrap().text, "人改");
        assert!(f.memory().get(&id).unwrap().pinned);
        retire(&f.home, &f.staff, &human, &id).unwrap();

        // 员工照常写自己的非 pinned 条目。
        let own = f.add(&me, "员工自己的").unwrap();
        update(&f.home, &f.staff, &me, &own.id, "员工改自己的").unwrap();
    }

    #[test]
    fn credential_refused_nothing_written() {
        let f = Fixture::new();
        let human = Actor::Human;
        let kept = f.add(&human, "正常的一条").unwrap();
        let before = f.bytes();

        let err = f.add(&human, "key 是 sk-FAKE0000000000000000").unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Refused);
        assert!(!err.render().contains("sk-FAKE"), "{}", err.render());
        assert_eq!(f.bytes(), before);

        let mut in_source = new_entry("正常内容");
        in_source.source = Some("api_key: FAKEFAKE8".to_owned());
        assert!(add(&f.home, &f.staff, &human, in_source).is_err());
        assert_eq!(f.bytes(), before);

        let err = update(&f.home, &f.staff, &human, &kept.id, "token = FAKEFAKEFAKE").unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Refused);
        assert!(!err.render().contains("FAKEFAKEFAKE"), "{}", err.render());
        assert_eq!(f.bytes(), before);
    }

    #[test]
    fn update_and_retire_unknown_id_not_found() {
        let f = Fixture::new();
        let err = update(&f.home, &f.staff, &Actor::Human, "ffff", "x").unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::NotFound);
        assert!(err.hint().contains("list --all"), "{}", err.hint());
        let err = retire(&f.home, &f.staff, &Actor::Human, "ffff").unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::NotFound);
        assert_eq!(f.bytes(), (Vec::new(), Vec::new()));
    }

    #[test]
    fn add_rejects_relative_project_and_unchanged_update() {
        let f = Fixture::new();
        let mut rel = new_entry("x");
        rel.project = Some("app".to_owned());
        let err = add(&f.home, &f.staff, &Actor::Human, rel).unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Invalid);

        let added = f.add(&Actor::Human, "同样的内容").unwrap();
        let err = update(&f.home, &f.staff, &Actor::Human, &added.id, " 同样的内容 ").unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Invalid);
        assert_eq!(f.log().records.len(), 1);
    }

    #[test]
    fn stale_base_is_conflict_and_writes_nothing() {
        let f = Fixture::new();
        let added = f.add(&Actor::Human, "原文").unwrap();
        let before = f.bytes();
        let err = update_if(
            &f.home,
            &f.staff,
            &Actor::Human,
            &added.id,
            "新文",
            Some("旧的"),
        )
        .unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Conflict);
        let err = retire_if(&f.home, &f.staff, &Actor::Human, &added.id, Some("旧的")).unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Conflict);
        assert_eq!(f.bytes(), before);

        update_if(
            &f.home,
            &f.staff,
            &Actor::Human,
            &added.id,
            "新文",
            Some("原文"),
        )
        .unwrap();
        retire_if(&f.home, &f.staff, &Actor::Human, &added.id, Some("新文")).unwrap();
        assert!(f.memory().entries.is_empty());
    }
}
