//! 汇报关系与「在干什么」（DESIGN 第 32 条、PLAN §4.33）：都是 hc 终端上的标签，crew 每次现读。
//!
//! - `crew.reports_to=<实例名>`：汇报对象。存名字不存地址（revive 换地址不换名字，`hc send` 收名字）；
//!   目标没有名字时存 `@<地址>`。
//! - `crew.liaison=<实例名>[,…]`：本任务的同级对接人，只记在被派活的一端。
//! - `crew.doing=<一句话>`：在干什么。
//!
//! 这里只有纯函数（解析、校验、回退），调用 hc 的部分在 `hc` 模块的 `report_*` 函数里。

use super::{Claim, TerminalInfo};
use crate::error::{Error, Result};
use crate::infra::secrets;
use crate::infra::width::width;
use serde::Serialize;
use serde_json::{Map, Value, json};

pub const REPORTS_TO_LABEL: &str = "crew.reports_to";
pub const LIAISON_LABEL: &str = "crew.liaison";
pub const DOING_LABEL: &str = "crew.doing";

/// `crew.reports_to` 的特殊值：向本项目当前的 Commander 汇报（用户 2026-12-03）。Commander 的终端常常没有
/// 实例名（用户在自己的终端里 `crew run` 起的前台会话），按地址存的话 revive / 重开就断了；存这个符号，
/// 读的时候按 `crew.project` 现找（[`commander_for`]）。`^` 不会出现在 hc 终端名里，不会和实例名撞。
pub const COMMANDER_TARGET: &str = "^commander";

/// 一个 Commander 终端：派活人或 revive 的执行者是本项目 Commander 时，`crew dispatch` / `revive`
/// 默认存 [`COMMANDER_TARGET`]。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commander {
    pub address: String,
    /// 它的 `crew.project`。
    pub project: String,
}

/// `crew.doing` 最宽这么多列（中日韩字符算 2 列，[`crate::infra::width`]）：一个短语，约 16 个汉字或
/// 32 个英文字符（用户 2026-12-03：「员工只需要简单写 doing 即可」）。只约束员工自己写的 doing
/// （`--doing`、`crew doing`、MCP `crew_doing`）；派活时从任务标题取的那一句不截断（用户 2026-12-09：
/// 左栏不再显示「…」，放不下由界面右端渐变淡出）。按列计而不是按字符数：中文比英文宽一倍。
pub const DOING_MAX_COLUMNS: usize = 32;

/// 一个在线终端（`hc ls --json` 的地址与名字，远端已去掉）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Live {
    pub address: String,
    pub name: Option<String>,
}

impl Live {
    fn named(&self) -> Option<&str> {
        self.name.as_deref().filter(|n| !n.is_empty())
    }
}

/// 派活时定下的汇报对象：`label` 写进 `crew.reports_to`，`send_to` 渲染进规程的 `{report_to}`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub label: String,
    pub send_to: String,
}

impl Target {
    /// 一个在线终端作汇报对象：有名字用名字，没有就 `@<地址>`（规程里写地址本身）。
    pub fn of(live: &Live) -> Target {
        match live.named() {
            Some(name) => Target {
                label: name.to_owned(),
                send_to: name.to_owned(),
            },
            None => Target {
                label: format!("@{}", live.address),
                send_to: live.address.clone(),
            },
        }
    }

    /// 没有在线名单可查时（`--dry-run`）照原样用：像地址的当地址，其余当名字。
    pub fn unchecked(value: &str) -> Target {
        let address = value.strip_prefix('@').unwrap_or(value);
        if value.starts_with('@') || looks_like_address(value) {
            Target {
                label: format!("@{address}"),
                send_to: address.to_owned(),
            }
        } else {
            Target {
                label: value.to_owned(),
                send_to: value.to_owned(),
            }
        }
    }
}

/// hc 地址的样子：`t` 加若干字母数字（本机），或带 `/` 的远端地址。
fn looks_like_address(value: &str) -> bool {
    value.contains('/')
        || (value.len() >= 2
            && value.starts_with('t')
            && value[1..].bytes().all(|b| b.is_ascii_alphanumeric()))
}

/// `--report-to` / `--liaison` / `crew report-to` 的目标：在线终端的名字或地址（`@<地址>` 也认）。
/// 找不到就拒绝：派给一个不存在的汇报对象，回报只会发丢。`what` 是给人看的参数名。
pub fn target(value: &str, live: &[Live], what: &str) -> Result<Target> {
    find(value, live, what).map(Target::of)
}

/// 目标没有名字、只能按 `@地址` 记的时候给的警告（revive 会换地址，关系会断）。
pub fn by_address_warning(target: &Target) -> Option<String> {
    target.label.starts_with('@').then(|| {
        format!(
            "crew: hc terminal {} has no name, so the relation is stored by address and breaks when that terminal is revived\nhint: pass the instance name of a named terminal (crew brief lists them)",
            target.send_to
        )
    })
}

/// 按名字（优先）或地址（可带 `@`）找在岗终端；找不到就拒绝。`what` 写进错误信息。
pub fn find<'a>(value: &str, live: &'a [Live], what: &str) -> Result<&'a Live> {
    let value = value.trim();
    let address = value.strip_prefix('@').unwrap_or(value);
    let found = live
        .iter()
        .find(|t| t.named() == Some(value))
        .or_else(|| live.iter().find(|t| t.address == address));
    found.ok_or_else(|| {
        Error::refused(
            format!(
                "{what} {value} is not a live hc terminal (no terminal has this name or address)"
            ),
            "run crew brief (or hc ls) to see the instances on duty, and pass one of their names",
        )
    })
}

/// 汇报对象按名字找不到时怎么回退（PLAN §4.33.1）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// 标签指向的实例在线。
    Label,
    /// 标签指向的实例不在了，退到本项目的 Commander 实例。
    Commander,
    /// 也没有 Commander 实例，退到启动者（hc `parent`）。
    Parent,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Label => "label",
            Source::Commander => "commander",
            Source::Parent => "parent",
        }
    }
}

/// 解析后的汇报对象。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Resolved {
    /// 实例名；没有名字的终端是 `None`。
    pub name: Option<String>,
    pub address: String,
    pub source: Source,
}

impl Resolved {
    pub fn to_json(&self) -> Value {
        json!({ "name": self.name, "address": self.address, "source": self.source.as_str() })
    }
}

/// 读的时候解析汇报对象（纯函数）。`label` 是这个实例的 `crew.reports_to`；没有这个标签就是 `None`
/// （迁移期的旧实例：不连线、不维护）。标签是 [`COMMANDER_TARGET`] 时就是 `commander`（本项目当前的
/// Commander 终端），`source` 记为 `label`。指向的实例不在线时依次退到 `commander`、`parent`（hc 的启动者），
/// 都没有就是 `None`。`self_address` 防止退回到自己。
pub fn resolve(
    label: Option<&str>,
    live: &[Live],
    commander: Option<&str>,
    parent: Option<&str>,
    self_address: &str,
) -> Option<Resolved> {
    let label = label.map(str::trim).filter(|l| !l.is_empty())?;
    let address = label.strip_prefix('@');
    let found = if label == COMMANDER_TARGET {
        commander.and_then(|c| live.iter().find(|t| t.address == c))
    } else {
        match address {
            Some(address) => live.iter().find(|t| t.address == address),
            None => live.iter().find(|t| t.named() == Some(label)),
        }
    };
    let at = |address: &str, source: Source| {
        let name = live
            .iter()
            .find(|t| t.address == address)
            .and_then(|t| t.named().map(str::to_owned));
        Resolved {
            name,
            address: address.to_owned(),
            source,
        }
    };
    if let Some(found) = found.filter(|t| t.address != self_address) {
        return Some(at(&found.address, Source::Label));
    }
    let alive = |a: &&str| *a != self_address && live.iter().any(|t| t.address == *a);
    if let Some(commander) = commander.filter(alive) {
        return Some(at(commander, Source::Commander));
    }
    parent.filter(alive).map(|p| at(p, Source::Parent))
}

/// `crew.liaison` 的值拆成名字列表。
pub fn liaisons(label: Option<&str>) -> Vec<String> {
    label
        .unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

/// 校验并整理一条 `crew.doing`：换行变空格、连续空白并成一个、去掉首尾空白；宽过
/// [`DOING_MAX_COLUMNS`] 拒绝（不截断：短语要由写的人自己挑词）；凭据命中拒绝（只报模式名，
/// 不回显）。空串表示「摘掉」。
pub fn clean_doing(text: &str) -> Result<String> {
    let cleaned = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let columns = width(&cleaned);
    if columns > DOING_MAX_COLUMNS {
        return Err(Error::invalid(
            format!(
                "doing is {columns} columns wide, over the limit of {DOING_MAX_COLUMNS} (a CJK character counts as 2)"
            ),
            format!(
                "Keep doing to a short phrase of at most {DOING_MAX_COLUMNS} columns, e.g. \"fixing tab flash\"; details go in your report"
            ),
        ));
    }
    if cleaned.chars().any(char::is_control) {
        return Err(Error::invalid(
            "doing contains control characters",
            "write plain text on one line",
        ));
    }
    secrets::check(&cleaned, "crew.doing")?;
    Ok(cleaned)
}

/// `hc ls --json`（可以带 `--all`）里还活着的本机终端：`state` 不是 `finished`，地址不是远端的。
pub fn live_of(listed: &Value) -> Vec<Live> {
    listed
        .get("terminals")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|t| t.get("state").and_then(Value::as_str) != Some("finished"))
        .filter_map(|t| {
            let address = t.get("address").and_then(Value::as_str)?;
            (!super::is_remote_address(address)).then(|| Live {
                address: address.to_owned(),
                name: t
                    .get("name")
                    .and_then(Value::as_str)
                    .filter(|n| !n.is_empty())
                    .map(str::to_owned),
            })
        })
        .collect()
}

/// 一个实例的汇报关系与「在干什么」：`crew brief`、`/api/instances`、协作图共用（PLAN §4.33）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Relation {
    pub doing: Option<String>,
    pub reports_to: Option<Resolved>,
    pub liaisons: Vec<String>,
}

impl Relation {
    /// `info` 是这个终端的 `hc get`；`commander` 是同项目的 Commander 实例地址（[`commander_for`]），
    /// `parent` 是 hc 的启动者地址。
    pub fn of(
        info: &TerminalInfo,
        live: &[Live],
        commander: Option<&str>,
        parent: Option<&str>,
    ) -> Relation {
        let label = |key: &str| info.label(key).filter(|v| !v.trim().is_empty());
        Relation {
            doing: label(DOING_LABEL).map(str::to_owned),
            reports_to: resolve(
                label(REPORTS_TO_LABEL),
                live,
                commander,
                parent,
                &info.address,
            ),
            liaisons: liaisons(label(LIAISON_LABEL)),
        }
    }

    /// 写进一个终端对象：`doing`、`reports_to`（`{name, address, source}` 或 `null`）、`liaisons`。
    pub fn insert_into(&self, map: &mut Map<String, Value>) {
        map.insert("doing".to_owned(), json!(self.doing));
        map.insert(
            "reports_to".to_owned(),
            self.reports_to
                .as_ref()
                .map_or(Value::Null, Resolved::to_json),
        );
        map.insert("liaisons".to_owned(), json!(self.liaisons));
    }
}

/// 给 `info` 找本项目当前的 Commander 终端（[`COMMANDER_TARGET`] 的解析、标签指向的实例不在时的回退）：
/// `infos` 里员工是 Commander（`is_commander` 按员工名判）、前台认领没有失效、`crew.project` 与 `info`
/// 相同、不是它自己的终端。同项目有好几个时：hc `parent`（派它的那个 Commander）在其中就取它，否则取
/// 最近启动的（`created_ms` 最大，同时启动的取地址小的），结果与 `infos` 的顺序无关。
pub fn commander_for<'a>(
    info: &TerminalInfo,
    infos: impl IntoIterator<Item = &'a TerminalInfo>,
    is_commander: impl Fn(&str) -> bool,
    parent: Option<&str>,
) -> Option<String> {
    let project = info.label("crew.project")?;
    let candidates: Vec<&TerminalInfo> = infos
        .into_iter()
        .filter(|c| c.address != info.address && c.claim() != Claim::Stale)
        .filter(|c| c.label("crew.project") == Some(project))
        .filter(|c| c.staff().is_some_and(&is_commander))
        .collect();
    if let Some(parent) = candidates
        .iter()
        .find(|c| Some(c.address.as_str()) == parent)
    {
        return Some(parent.address.clone());
    }
    candidates
        .into_iter()
        .max_by(|a, b| {
            a.created_ms
                .unwrap_or(0)
                .cmp(&b.created_ms.unwrap_or(0))
                .then_with(|| b.address.cmp(&a.address))
        })
        .map(|c| c.address.clone())
}

/// 任务标题不能当 `crew.doing` 的原因；`doing_from_task` 返回 `None` 表示标题根本不适合当 doing
/// （没有标题、「任务」这种占位词），返回 `Some` 时再由调用方决定写不写。
///
/// 标题不是员工手写的 doing，派活也不该因任务文件里的一句链接而失败，所以这几种情况只是不打标签、
/// 由调用方在 stderr 上说一声（`Error` 只带 message / hint，`describe` 里没有命中原文）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DoingFromTask {
    /// 可以写：整句照写、不截断。
    Write(String),
    /// 凭据扫描命中：只带模式名（`secrets::PATTERNS` 的标签），没有命中原文。
    Secret { pattern: &'static str },
    /// 标题里有控制字符（ESC 之类）：写进标签后 `crew brief` 会原样打出来。
    ControlChars,
    /// 标题按 UTF-8 字节超过 [`DOING_FROM_TASK_MAX_BYTES`]：标签随派活命令行走 argv，原生 Windows 的
    /// `CreateProcess` 整条命令行上限 32767 个 UTF-16 单元，超了会让派活本身失败。
    TooLong(usize),
}

/// 标题当 doing 时的字节上限（用户 2026-12-09 的决定：不截断，太长就不打这个标签）。1 KiB 足够放下
/// 一句话，离 Windows 的命令行上限也远：`check_cmdline_budget` 只管 agent 那条命令行，
/// `crew.exe` → `hc.exe` 这条带上 `--label crew.doing=<标题>` 没人管。
///
/// 按字节而不是按列：Windows 命令行按 UTF-16 单元算，这里留的余量比列数更好估。
pub const DOING_FROM_TASK_MAX_BYTES: usize = 1024;

/// 任务文件的标题行当默认的 `crew.doing`：第一行以 `# ` 开头的标题，去掉 `任务：` / `Task:` 这类前缀，
/// 整句照写、不截断（用户 2026-12-09：截断会在左栏留下一个「…」，而那一行放不下时由界面渐变淡出；
/// 标题只有一行，长度由写任务文件的人掌握）。没有标题、或标题只有「任务」「Task」这个词时是 `None`
/// （不打这个标签：它说明不了在干什么）；命中凭据、带控制字符、超过 [`DOING_FROM_TASK_MAX_BYTES`]
/// 时返回对应的 [`DoingFromTask`] 变体，调用方不写标签、在 stderr 上说一声。
pub fn doing_from_task(text: &str) -> Option<DoingFromTask> {
    let title = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())?
        .strip_prefix("# ")?
        .trim();
    let title = ["任务：", "任务:", "Task:", "task:", "TASK:"]
        .iter()
        .find_map(|prefix| title.strip_prefix(prefix))
        .unwrap_or(title);
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() || title == "任务" || title.eq_ignore_ascii_case("task") {
        return None;
    }
    if let Some(hit) = secrets::scan(&title).first() {
        return Some(DoingFromTask::Secret {
            pattern: hit.pattern,
        });
    }
    if title.chars().any(char::is_control) {
        return Some(DoingFromTask::ControlChars);
    }
    if title.len() > DOING_FROM_TASK_MAX_BYTES {
        return Some(DoingFromTask::TooLong(title.len()));
    }
    Some(DoingFromTask::Write(title))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn live() -> Vec<Live> {
        vec![
            Live {
                address: "t1".into(),
                name: Some("commander".into()),
            },
            Live {
                address: "t2".into(),
                name: Some("senior-be-x".into()),
            },
            Live {
                address: "t3".into(),
                name: None,
            },
        ]
    }

    #[test]
    fn a_target_is_stored_by_name_and_a_nameless_one_by_address() {
        let live = live();
        assert_eq!(
            target("senior-be-x", &live, "--report-to").unwrap(),
            Target {
                label: "senior-be-x".into(),
                send_to: "senior-be-x".into()
            }
        );
        // 给地址也存名字：revive 换地址不换名字。
        assert_eq!(
            target("t2", &live, "--report-to").unwrap().label,
            "senior-be-x"
        );
        assert_eq!(
            target("t3", &live, "--report-to").unwrap(),
            Target {
                label: "@t3".into(),
                send_to: "t3".into()
            }
        );
        assert_eq!(target("@t3", &live, "--report-to").unwrap().label, "@t3");
        let err = target("ghost", &live, "--report-to").unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Refused);
        assert!(
            err.message().contains("--report-to ghost"),
            "{}",
            err.message()
        );
        assert!(err.hint().contains("crew brief"), "{}", err.hint());
        assert_eq!(Target::unchecked("t9").label, "@t9");
        assert_eq!(Target::unchecked("lead-a").label, "lead-a");
    }

    #[test]
    fn the_commander_symbol_resolves_to_the_projects_current_commander() {
        let live = live();
        let got = |commander: Option<&str>, parent: Option<&str>| {
            resolve(Some(COMMANDER_TARGET), &live, commander, parent, "t9")
                .map(|r| (r.name, r.address, r.source))
        };
        assert_eq!(
            got(Some("t1"), Some("t2")),
            Some((Some("commander".into()), "t1".into(), Source::Label))
        );
        // 现在没有 Commander 在岗：退到启动者。
        assert_eq!(
            got(None, Some("t2")),
            Some((Some("senior-be-x".into()), "t2".into(), Source::Parent))
        );
        assert_eq!(got(Some("t8"), None), None);
    }

    fn info(address: &str, staff: &str, project: &str, created: i64) -> TerminalInfo {
        serde_json::from_value(json!({
            "address": address, "created_ms": created,
            "labels": { "crew": "1", "crew.staff": staff, "crew.project": project },
        }))
        .unwrap()
    }

    #[test]
    fn several_commanders_in_a_project_pick_the_parent_then_the_newest() {
        let me = info("t5", "fe-dev", "k", 1);
        let infos = [
            me.clone(),
            info("t1", "boss", "k", 10),
            info("t2", "boss", "k", 30),
            info("t3", "boss", "other", 99),
            info("t4", "fe-dev", "k", 50),
        ];
        let is_commander = |s: &str| s == "boss";
        // 派它的那个 Commander（hc parent）在场就取它。
        assert_eq!(
            commander_for(&me, &infos, is_commander, Some("t1")).as_deref(),
            Some("t1")
        );
        // 否则取本项目最近启动的；别的项目的、不是 Commander 的不算。
        assert_eq!(
            commander_for(&me, &infos, is_commander, Some("t9")).as_deref(),
            Some("t2")
        );
        assert_eq!(
            commander_for(&me, infos.iter().rev(), is_commander, None).as_deref(),
            Some("t2")
        );
        // 同时启动的取地址小的，与顺序无关。
        let tied = [info("t7", "boss", "k", 5), info("t6", "boss", "k", 5)];
        assert_eq!(
            commander_for(&me, &tied, is_commander, None).as_deref(),
            Some("t6")
        );
        assert_eq!(
            commander_for(&me, tied.iter().rev(), is_commander, None).as_deref(),
            Some("t6")
        );
        // 自己没有 crew.project：找不到。
        let bare: TerminalInfo = serde_json::from_value(json!({"address": "t8"})).unwrap();
        assert_eq!(commander_for(&bare, &infos, is_commander, None), None);
    }

    #[test]
    fn report_target_follows_the_label_then_commander_then_parent() {
        let live = live();
        let got = |label: Option<&str>, commander: Option<&str>, parent: Option<&str>| {
            resolve(label, &live, commander, parent, "t9").map(|r| (r.address, r.source))
        };
        // 标签指向在线的实例。
        assert_eq!(
            got(Some("senior-be-x"), Some("t1"), None),
            Some(("t2".into(), Source::Label))
        );
        assert_eq!(
            got(Some("@t3"), None, None),
            Some(("t3".into(), Source::Label))
        );
        // 指向的实例不在了：Commander，再不行就启动者。
        assert_eq!(
            got(Some("gone"), Some("t1"), Some("t2")),
            Some(("t1".into(), Source::Commander))
        );
        assert_eq!(
            got(Some("gone"), None, Some("t2")),
            Some(("t2".into(), Source::Parent))
        );
        assert_eq!(got(Some("gone"), Some("t8"), Some("t7")), None);
        // 没有标签：不连线（迁移期的旧实例）。
        assert_eq!(got(None, Some("t1"), Some("t2")), None);
        assert_eq!(got(Some("  "), Some("t1"), Some("t2")), None);
        // 不退回到自己。
        assert_eq!(resolve(Some("gone"), &live, Some("t1"), None, "t1"), None);
        let resolved = resolve(Some("commander"), &live, None, None, "t2").unwrap();
        assert_eq!(
            resolved.to_json(),
            json!({ "name": "commander", "address": "t1", "source": "label" })
        );
    }

    #[test]
    fn doing_is_one_short_line_without_secrets() {
        assert_eq!(
            clean_doing("  修 \n 关闭标签\t后的焦点 ").unwrap(),
            "修 关闭标签 后的焦点"
        );
        assert_eq!(clean_doing("").unwrap(), "");
        let long = "x".repeat(DOING_MAX_COLUMNS + 1);
        let err = clean_doing(&long).unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Invalid);
        assert!(
            err.message().contains("33 columns wide"),
            "{}",
            err.message()
        );
        assert_eq!(
            err.hint(),
            "Keep doing to a short phrase of at most 32 columns, e.g. \"fixing tab flash\"; details go in your report"
        );
        let err = clean_doing("token sk-FAKEnotarealsecret0001").unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Refused);
        assert!(!err.message().contains("sk-FAKE"), "{}", err.message());
    }

    /// 上限按显示宽度：32 个英文字符、16 个汉字正好放得下，多一个就拒绝；中英混排按列加。
    #[test]
    fn doing_limit_counts_columns_cjk_as_two() {
        assert!(clean_doing(&"x".repeat(32)).is_ok());
        assert!(clean_doing(&"x".repeat(33)).is_err());
        assert!(clean_doing(&"修".repeat(16)).is_ok());
        let err = clean_doing(&"修".repeat(17)).unwrap_err();
        assert!(
            err.message().contains("34 columns wide"),
            "{}",
            err.message()
        );
        // 「fixing 」7 列 + 12 个汉字 24 列 = 31 列；再加一个汉字 33 列。
        assert!(clean_doing(&format!("fixing {}", "焦".repeat(12))).is_ok());
        assert!(clean_doing(&format!("fixing {}", "焦".repeat(13))).is_err());
    }

    #[test]
    fn a_long_task_title_keeps_the_whole_sentence() {
        // 用户 2026-12-09：标题当 doing 时不再截断、不加「…」（左栏放不下由界面渐变淡出）。
        let long = "长".repeat(40);
        assert_eq!(
            doing_from_task(&format!("# 任务：{long}")),
            Some(DoingFromTask::Write(long.clone()))
        );
        let english = "the sidebar keeps a long title whole instead of cutting it with an ellipsis"
            .to_owned();
        assert_eq!(
            doing_from_task(&format!("# Task: {english}")),
            Some(DoingFromTask::Write(english.clone()))
        );
        assert!(!long.contains('…') && !english.contains('…'));
    }

    #[test]
    fn a_task_title_over_one_kibibyte_is_skipped_not_cut() {
        // 不截断、也不写：标签走 argv，原生 Windows 的整条命令行有上限（PLAN §4.33.2）。
        let fits = "x".repeat(DOING_FROM_TASK_MAX_BYTES);
        assert_eq!(
            doing_from_task(&format!("# {fits}")),
            Some(DoingFromTask::Write(fits))
        );
        let too_long = "x".repeat(DOING_FROM_TASK_MAX_BYTES + 1);
        assert_eq!(
            doing_from_task(&format!("# {too_long}")),
            Some(DoingFromTask::TooLong(too_long.len()))
        );
    }

    #[test]
    fn a_task_title_with_control_characters_is_skipped() {
        // ESC 之类原样写进标签，`crew brief` 会把它打到终端上。
        assert_eq!(
            doing_from_task("# fix\u{1b}[31mred title"),
            Some(DoingFromTask::ControlChars)
        );
        assert_eq!(
            doing_from_task("# 带\u{7}响铃的标题"),
            Some(DoingFromTask::ControlChars)
        );
    }

    #[test]
    fn doing_secret_check_still_applies() {
        let err = clean_doing("token sk-FAKEnotarealsecret0001").unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Refused);
        assert!(!err.message().contains("sk-FAKE"), "{}", err.message());
    }

    #[test]
    fn doing_defaults_to_the_task_title() {
        assert_eq!(
            doing_from_task("# 任务：实现汇报树\n\n正文"),
            Some(DoingFromTask::Write("实现汇报树".into()))
        );
        assert_eq!(
            doing_from_task("\n# Task: fix the tab focus\n"),
            Some(DoingFromTask::Write("fix the tab focus".into()))
        );
        assert_eq!(
            doing_from_task("# 关闭标签后焦点\n"),
            Some(DoingFromTask::Write("关闭标签后焦点".into()))
        );
        assert_eq!(doing_from_task("没有标题\n# 任务：x"), None);
        assert_eq!(doing_from_task("## 二级标题"), None);
        assert_eq!(doing_from_task("# 任务\n\n- 做 A"), None);
        assert_eq!(doing_from_task("# Task\n"), None);
        let long = format!("# {}", "长".repeat(100));
        assert_eq!(
            doing_from_task(&long),
            Some(DoingFromTask::Write("长".repeat(100)))
        );
    }

    #[test]
    fn a_task_title_with_a_secret_never_reaches_the_label() {
        // 标签是一次写入：命中凭据时不打 doing，也不挡派活；错误里只有模式名，没有原文。
        assert_eq!(
            doing_from_task("# Task: rotate token sk-FAKEnotarealsecret0001"),
            Some(DoingFromTask::Secret {
                pattern: "OpenAI key (sk-…)"
            })
        );
    }

    #[test]
    fn liaisons_split_on_commas() {
        assert_eq!(liaisons(Some("a, b,,c ")), ["a", "b", "c"]);
        assert!(liaisons(None).is_empty());
    }
}
