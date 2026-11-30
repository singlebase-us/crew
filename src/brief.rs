//! `crew brief`（PLAN §4.20）：在岗员工一览，给 Commander 每轮放进摘要。
//!
//! 只读 hc：`hc ls --json --label crew=1` 给出在岗终端，label 只在 `hc get` 里有，所以逐个再查。
//! 默认只列调用者终端派出去的实例（hc 终端的 `parent` 字段）：`parent` 是另一个还在线的终端
//! （别的 Commander）时不列；`parent` 为空（`hc connect` 派的、手开的）或 parent 终端已不在线的
//! 实例是孤儿，照列——Commander 会话轮换、重启之后新会话靠这一条接手这些员工。`--all` 列全部。
//! 不读任何任务工具；任务和报告路径取 `crew run` 打的 `crew.task` / `crew.report` label。
//! 只列当前数据目录的员工（[`TerminalInfo::belongs_to`]）：临时 `CREW_HOME` 下看不到真实在岗的实例。
//! 名字分层（DESIGN 第 24 条）：title 从员工的 profile 取，人读输出以它开头，hc 地址放在行尾。
//! 回报可能丢：Commander 开着提问对话框时 `hc send` 被拒（blocked），员工按规程有限次重发后就停。
//! 所以报告文件已写好、还没 `crew accept` 过的实例标 `report_waiting`（[`mark_report_waiting`]），
//! Commander 每轮 `crew brief` 都能看到，不靠那条消息。

use crate::error::{Error, Result};
use crate::hc::{self, TerminalInfo};
use crate::infra::home::CrewHome;
use crate::launch::accept::ACCEPTED_AT_LABEL;
use crate::launch::commander_prompt;
use crate::staff::profile::Profile;
use crate::view::table::Table;
use serde::Serialize;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// 一个在岗实例。hc 没给的字段为 `None`（JSON 里是 `null`）。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OnDuty {
    pub address: String,
    pub instance: Option<String>,
    pub staff: Option<String>,
    /// 员工 profile 的 `title`，给人看的名字；员工不在本数据目录或 title 为空时是 `None`。
    pub title: Option<String>,
    pub status: Option<String>,
    pub cwd: Option<String>,
    pub task: Option<String>,
    pub report: Option<String>,
    pub branch: Option<String>,
    /// 派活终端未知：`parent` 为空，或 parent 终端已经不在线（旧的 Commander 会话结束了）。
    pub orphan: bool,
    /// 报告文件在、比 `crew.accepted_at` 新（或没验收过），实例已 done / idle：该读报告验收了，
    /// 哪怕回报消息没到（PLAN §4.20）。
    pub report_waiting: bool,
}

/// `crew brief` 的一览。`dispatched_by` / `hidden` 说明这次有没有按派活关系过滤。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Brief {
    pub on_duty: Vec<OnDuty>,
    /// 调用者终端；`--all`（或不在任何 hc 终端里）时为 `null`。
    pub dispatched_by: Option<String>,
    /// 因派活关系被滤掉的实例数；`--all` 时为 0。人读输出用它提醒「还有 N 个别人的」。
    pub hidden: usize,
}

/// [`collect`] 的结果：`brief` 走 stdout，`notes` 走 stderr 解释过滤情况（不是错误）。
#[derive(Debug)]
pub struct Report {
    pub brief: Brief,
    pub notes: Vec<String>,
}

/// 查 hc 组装一览。`hc ls` 失败报错；单个 `hc get` 失败（终端刚好结束）只少了 label，不报错。
/// `all` 为真（`--all`）时不按派活关系过滤。
pub fn collect(home: &CrewHome, all: bool) -> Result<Report> {
    let listed = hc::list_crew_instances().map_err(unavailable)?;
    let mut notes = Vec::new();
    let caller = if all {
        None
    } else {
        let caller = hc::caller_terminal(home);
        if caller.is_none() {
            notes.push(
                "crew: not inside an hc terminal of this crew home, so every on-duty instance is \
                 listed (same as --all)"
                    .to_owned(),
            );
        }
        caller
    };
    // 只有要按 parent 过滤时才查在线集合：一次 `hc ls --json`，不为每个 parent 单独 `hc get`。
    let live = match &caller {
        Some(_) => hc::live_addresses().map_err(unavailable)?,
        None => Vec::new(),
    };
    let titles = titles(home);
    // `assemble` 不认验收 label；验收时间顺手从同一次 `hc get` 里记下，不为它再查一遍 hc。
    let accepted = RefCell::new(HashMap::new());
    let get = |address: &str| {
        let info = hc::get_terminal(address).ok()?;
        if let Some(at) = info.label(ACCEPTED_AT_LABEL) {
            accepted
                .borrow_mut()
                .insert(address.to_owned(), at.to_owned());
        }
        Some(info)
    };
    let mut brief = assemble(
        &listed,
        get,
        |info| info.belongs_to(home),
        |staff| titles.get(staff).cloned(),
        caller.as_deref(),
        &live,
    );
    let accepted = accepted.into_inner();
    mark_report_waiting(
        &mut brief,
        |address| accepted.get(address).map(String::as_str),
        modified,
    );
    // 只提示、不重渲染：brief 是只读命令，状态栏每回合都在调它（PLAN §4.20 第三步）。
    notes.extend(commander_prompt::stale_note(home));
    Ok(Report { brief, notes })
}

/// 员工名 → title。读不了的档案只是少了 title（人读输出回退到员工名），不让只读的 brief 失败；
/// 档案本身的问题由 `crew lint` 报。
fn titles(home: &CrewHome) -> HashMap<String, String> {
    Profile::load_all(home)
        .map(|all| {
            all.into_iter()
                .filter_map(|(_, profile)| profile.ok())
                .filter(|profile| !profile.title.trim().is_empty())
                .map(|profile| (profile.name, profile.title))
                .collect()
        })
        .unwrap_or_default()
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// 给「报告已写好、还没验收」的实例置 `report_waiting`。条件全满足才置：
/// 状态是 `done` 或 `idle`（还在干活、卡在弹窗的不算）；有 `crew.report` label（相对路径按实例 cwd 解析）；
/// `modified` 取得到文件修改时间；没有 `crew.accepted_at`，或报告修改时间晚于它。
/// `crew.accepted_at` 只精确到秒，所以按整秒比较（同一秒内先写报告后验收不算等待）；
/// 解析不了的验收时间当没验收过——宁可多提示一次，也不漏掉一份报告。
pub fn mark_report_waiting<'a>(
    brief: &mut Brief,
    accepted_at: impl Fn(&str) -> Option<&'a str>,
    modified: impl Fn(&Path) -> Option<SystemTime>,
) {
    for d in &mut brief.on_duty {
        let settled = matches!(d.status.as_deref(), Some("done" | "idle"));
        let Some(report) = d.report.as_deref().filter(|_| settled) else {
            continue;
        };
        let path = match (Path::new(report).is_absolute(), d.cwd.as_deref()) {
            (false, Some(cwd)) => Path::new(cwd).join(report),
            _ => Path::new(report).to_path_buf(),
        };
        let Some(written) = modified(&path).and_then(|t| t.duration_since(UNIX_EPOCH).ok()) else {
            continue;
        };
        let accepted = accepted_at(&d.address)
            .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
            .map(|at| at.timestamp());
        d.report_waiting =
            accepted.is_none_or(|at| i64::try_from(written.as_secs()).is_ok_and(|w| w > at));
    }
}

fn unavailable(e: Error) -> Error {
    Error::external(
        format!("cannot list on-duty staff from hc: {}", e.message()),
        "check that hc is installed (hc --version, or point CREW_HC at it) and hc core is running (hc ls --json); crew brief only reads hc terminals labeled crew=1",
    )
}

/// 纯函数部分：`listed` 是 `hc ls --json --label crew=1` 的输出，`get` 取单个终端的详情，
/// `title_of` 按员工名取 title，`caller` 是调用者终端地址（`None` 表示不按派活关系过滤），`live` 是在线终端地址（判 parent 是否还在）。
/// 远端机器的终端、`belongs` 判为别的数据目录的终端不算（也不计入 `hidden`）；`get` 失败的终端看不出归属，照列。
/// 顺序沿用 hc。
pub fn assemble(
    listed: &Value,
    get: impl Fn(&str) -> Option<TerminalInfo>,
    belongs: impl Fn(&TerminalInfo) -> bool,
    title_of: impl Fn(&str) -> Option<String>,
    caller: Option<&str>,
    live: &[String],
) -> Brief {
    let terminals = listed
        .get("terminals")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let mut hidden = 0;
    let on_duty = terminals
        .iter()
        .filter_map(|t| {
            let address = str_field(t, "address")?;
            if hc::is_remote_address(address) {
                return None;
            }
            let info = get(address);
            if info.as_ref().is_some_and(|i| !belongs(i)) {
                return None;
            }
            let parent = str_field(t, "parent");
            let orphan = match (caller, parent) {
                (None, _) => false,
                (Some(caller), Some(parent)) if parent == caller => false,
                (Some(_), Some(parent)) if live.iter().any(|a| a == parent) => {
                    hidden += 1;
                    return None;
                }
                (Some(_), _) => true,
            };
            let label = |key: &str| {
                info.as_ref()
                    .and_then(|i| i.label(key))
                    .filter(|v| !v.is_empty())
                    .map(str::to_owned)
            };
            let staff = label("crew.staff").or_else(|| {
                info.as_ref()?
                    .argv
                    .iter()
                    .find_map(|a| a.strip_prefix("CREW_STAFF="))
                    .map(str::to_owned)
            });
            let title = staff.as_deref().and_then(&title_of);
            Some(OnDuty {
                address: address.to_owned(),
                instance: str_field(t, "name").map(str::to_owned),
                staff,
                title,
                status: str_field(t, "status").map(str::to_owned),
                cwd: str_field(t, "cwd")
                    .map(str::to_owned)
                    .or_else(|| info.as_ref().and_then(|i| i.cwd.clone())),
                task: label("crew.task"),
                report: label("crew.report"),
                branch: label("crew.branch"),
                orphan,
                report_waiting: false,
            })
        })
        .collect();
    Brief {
        on_duty,
        dispatched_by: caller.map(str::to_owned),
        hidden,
    }
}

fn str_field<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}

impl Brief {
    /// 人读文本：首行人数与过滤说明，每个实例一行概要，下面缩进列分支、任务、报告（有才列）。
    /// 概要行以给人看的名字开头（`<title> · <员工名> (<实例名>)`，没有 title 时只有员工名），
    /// hc 地址固定是行尾最后一个字段（孤儿的 `[orphan]`、待验收的 `[report waiting]` 在它前面），
    /// `hc send`、`crew accept` 从那里取。
    pub fn render(&self) -> String {
        let shown = self.on_duty.len();
        let mut out = match &self.dispatched_by {
            Some(caller) => format!(
                "on duty: {shown} (dispatched by {caller}; --all shows {})\n",
                shown + self.hidden
            ),
            None => format!("on duty: {shown} (all instances)\n"),
        };
        // 概要行五列对齐：名字、状态、cwd、标记、地址；地址固定在最后，`hc send`、`crew accept` 从那取。
        let mut table = Table::new();
        for d in &self.on_duty {
            let staff = d.staff.as_deref().unwrap_or("?");
            let instance = d.instance.as_deref().unwrap_or("?");
            let status = d.status.as_deref().unwrap_or("?");
            let name = match &d.title {
                Some(title) => format!("{title} · {staff} ({instance})"),
                None => format!("{staff} ({instance})"),
            };
            // 两个标记都放在同一列，`[orphan]` 在前；都没有时留空，地址仍然从同一列开始。
            let mark = [
                d.orphan.then_some("[orphan]"),
                d.report_waiting.then_some("[report waiting]"),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("  ");
            let notes: Vec<String> = [
                ("branch", &d.branch),
                ("task", &d.task),
                ("report", &d.report),
            ]
            .into_iter()
            .filter_map(|(key, value)| value.as_ref().map(|value| format!("    {key:<6} {value}")))
            .collect();
            table.push_with_notes(
                [
                    name,
                    status.to_owned(),
                    d.cwd.clone().unwrap_or_default(),
                    mark,
                    d.address.clone(),
                ],
                notes,
            );
        }
        out.push_str(&table.render());
        out
    }
}

#[cfg(test)]
mod report_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn info(address: &str, labels: Value, argv: &[&str]) -> TerminalInfo {
        serde_json::from_value(json!({
            "address": address,
            "argv": argv,
            "cwd": "/from/get",
            "labels": labels,
        }))
        .unwrap()
    }

    fn unlabeled(address: &str) -> Option<TerminalInfo> {
        Some(info(address, json!(null), &[]))
    }

    #[test]
    fn labels_come_from_get_and_remote_terminals_are_dropped() {
        let listed = json!({"terminals": [
            {"address": "t1", "name": "fe-dev-crew", "status": "working", "cwd": "/w/fe"},
            {"address": "wsl/t2", "name": "far", "status": "idle"},
            {"address": "t3", "name": "be-dev-crew", "status": "idle", "parent": "t9"},
        ]});
        let brief = assemble(
            &listed,
            |addr| match addr {
                "t1" => Some(info(
                    "t1",
                    json!({"crew": "1", "crew.staff": "fe-dev", "crew.task": "/r/task.md",
                       "crew.report": "/r/report.md", "crew.branch": "feat-x"}),
                    &[],
                )),
                "t3" => Some(info(
                    "t3",
                    json!(null),
                    &["/usr/bin/env", "CREW_STAFF=be-dev"],
                )),
                other => panic!("unexpected hc get {other}"),
            },
            |_| true,
            |staff| (staff == "fe-dev").then(|| "前端工程师".to_owned()),
            None,
            &[],
        );
        assert_eq!(
            brief,
            Brief {
                on_duty: vec![
                    OnDuty {
                        address: "t1".into(),
                        instance: Some("fe-dev-crew".into()),
                        staff: Some("fe-dev".into()),
                        title: Some("前端工程师".into()),
                        status: Some("working".into()),
                        cwd: Some("/w/fe".into()),
                        task: Some("/r/task.md".into()),
                        report: Some("/r/report.md".into()),
                        branch: Some("feat-x".into()),
                        orphan: false,
                        report_waiting: false,
                    },
                    OnDuty {
                        address: "t3".into(),
                        instance: Some("be-dev-crew".into()),
                        staff: Some("be-dev".into()),
                        title: None,
                        status: Some("idle".into()),
                        cwd: Some("/from/get".into()),
                        task: None,
                        report: None,
                        branch: None,
                        orphan: false,
                        report_waiting: false,
                    },
                ],
                dispatched_by: None,
                hidden: 0,
            }
        );
    }

    #[test]
    fn failed_get_keeps_the_row_without_labels() {
        let listed = json!({"terminals": [{"address": "t1", "name": "x-crew", "status": "done"}]});
        // 没有员工名就不查 title：查了也对不上人。
        let brief = assemble(
            &listed,
            |_| None,
            |_| false,
            |staff| panic!("unexpected title lookup for {staff}"),
            None,
            &[],
        );
        assert_eq!(brief.on_duty.len(), 1);
        assert_eq!(brief.on_duty[0].staff, None);
        assert_eq!(brief.on_duty[0].title, None);
        assert_eq!(brief.on_duty[0].task, None);
    }

    #[test]
    fn terminals_of_another_crew_home_are_dropped() {
        let listed = json!({"terminals": [
            {"address": "t1", "name": "mine", "status": "idle"},
            {"address": "t2", "name": "theirs", "status": "idle", "parent": "t20"},
            {"address": "t3", "name": "theirs-too", "status": "idle", "parent": "t20"},
        ]});
        let brief = assemble(
            &listed,
            |addr| Some(info(addr, json!({"crew.staff": addr}), &[])),
            |i| i.address == "t1",
            |_| None,
            Some("t20"),
            &["t20".to_owned(), "t2".to_owned()],
        );
        let kept: Vec<&str> = brief.on_duty.iter().map(|d| d.address.as_str()).collect();
        assert_eq!(kept, ["t1"]);
        // 别的数据目录的实例不算「被滤掉的我方实例」。
        assert_eq!(brief.hidden, 0);
    }

    #[test]
    fn own_dispatch_is_listed_others_hidden_and_orphans_marked() {
        let listed = json!({"terminals": [
            {"address": "t1", "parent": "t20"},
            {"address": "t2", "parent": "t21"},
            {"address": "t3", "parent": "t8"},
            {"address": "t4"},
        ]});
        let brief = assemble(
            &listed,
            unlabeled,
            |_| true,
            |_| None,
            Some("t20"),
            &["t20".to_owned(), "t21".to_owned()],
        );
        let rows: Vec<(&str, bool)> = brief
            .on_duty
            .iter()
            .map(|d| (d.address.as_str(), d.orphan))
            .collect();
        // t2 的 parent t21 是另一个还在线的 Commander：不列。t3 的 parent t8 已结束、t4 没有 parent：
        // 都是孤儿，照列，好让轮换后的新会话接手。
        assert_eq!(rows, [("t1", false), ("t3", true), ("t4", true)]);
        assert_eq!(brief.dispatched_by.as_deref(), Some("t20"));
        assert_eq!(brief.hidden, 1);
    }

    #[test]
    fn all_lists_every_instance() {
        let listed = json!({"terminals": [
            {"address": "t1", "parent": "t20"},
            {"address": "t2", "parent": "t21"},
        ]});
        let brief = assemble(
            &listed,
            unlabeled,
            |_| true,
            |_| None,
            None,
            &["t20".to_owned(), "t21".to_owned()],
        );
        assert_eq!(brief.on_duty.len(), 2);
        assert!(brief.on_duty.iter().all(|d| !d.orphan));
        assert_eq!(brief.dispatched_by, None);
        assert_eq!(brief.hidden, 0);
    }

    #[test]
    fn render_lists_paths_under_each_instance() {
        let brief = Brief {
            on_duty: vec![
                OnDuty {
                    address: "t1".into(),
                    instance: Some("fe-dev-crew".into()),
                    staff: Some("fe-dev".into()),
                    title: Some("前端工程师".into()),
                    status: Some("working".into()),
                    cwd: Some("/w/fe".into()),
                    task: Some("/r/task.md".into()),
                    report: Some("/r/report.md".into()),
                    branch: None,
                    orphan: false,
                    report_waiting: false,
                },
                OnDuty {
                    address: "t2".into(),
                    instance: Some("be-dev-crew".into()),
                    staff: Some("be-dev".into()),
                    title: None,
                    status: Some("idle".into()),
                    cwd: Some("/w/be".into()),
                    task: None,
                    report: None,
                    branch: None,
                    orphan: true,
                    report_waiting: false,
                },
                OnDuty {
                    address: "t3".into(),
                    instance: None,
                    staff: None,
                    title: None,
                    status: None,
                    cwd: None,
                    task: None,
                    report: None,
                    branch: None,
                    orphan: true,
                    report_waiting: false,
                },
            ],
            dispatched_by: Some("t20".into()),
            hidden: 1,
        };
        assert_eq!(
            brief.render(),
            "on duty: 3 (dispatched by t20; --all shows 4)\n\
             前端工程师 · fe-dev (fe-dev-crew)  working  /w/fe            t1\n    \
             task   /r/task.md\n    \
             report /r/report.md\n\
             be-dev (be-dev-crew)               idle     /w/be  [orphan]  t2\n\
             ? (?)                              ?               [orphan]  t3\n"
        );
    }

    #[test]
    fn render_says_when_nothing_is_filtered() {
        let brief = Brief {
            on_duty: Vec::new(),
            dispatched_by: None,
            hidden: 0,
        };
        assert_eq!(brief.render(), "on duty: 0 (all instances)\n");
    }
}
