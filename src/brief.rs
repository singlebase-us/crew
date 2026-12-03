//! `crew brief`（PLAN §4.20）：在岗员工一览，给 Commander 每轮放进摘要。
//!
//! 只读 hc：`hc ls --json --label crew=1` 给出在岗终端，label 只在 `hc get` 里有，所以逐个再查。
//! 默认只列调用者终端派出去的实例（hc 终端的 `parent` 字段）：`parent` 是另一个还在线的终端
//! （别的 Commander）时不列；`parent` 为空（`hc connect` 派的、手开的）或 parent 终端已不在线的
//! 实例是孤儿，照列——Commander 会话轮换、重启之后新会话靠这一条接手这些员工。`--all` 列全部。
//! 两种例外：调用者自己的终端不列（前台 `crew run` 把用户的终端标成员工，那一行就是调用者本身；
//! 它带着前台会话的 label 时 stderr 提示怎么摘）；带 `crew.interactive=1` 的实例（前台 `crew run`）
//! 照常按 parent 过滤，但不是孤儿——它没有派活终端，谁也不用接手，行尾标 `[interactive]` 而不是
//! `[orphan]`（PLAN §3.4、§4.20）。
//! 不读任何任务工具；任务和报告路径取 `crew run` 打的 `crew.task` / `crew.report` label。
//! 只列当前数据目录的员工（[`TerminalInfo::belongs_to`]）：临时 `CREW_HOME` 下看不到真实在岗的实例。
//! 名字分层（DESIGN 第 24 条）：title 从员工的 profile 取，人读输出以它开头，hc 地址放在行尾。
//! 回报可能丢：Commander 开着提问对话框时 `hc send` 被拒（blocked），员工按规程有限次重发后就停。
//! 所以报告文件已写好、还没 `crew accept` 过的实例标 `report_waiting`（[`mark_report_waiting`]），
//! Commander 每轮 `crew brief` 都能看到，不靠那条消息。

use crate::error::{Error, Result};
use crate::hc::report::{self, Live, Relation, Resolved};
use crate::hc::{self, TerminalInfo};
use crate::infra::home::CrewHome;
use crate::launch::accept::ACCEPTED_AT_LABEL;
use crate::launch::commander_prompt;
use crate::staff::profile::{Profile, Role};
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
    /// 显示名（`crew alias` 写的 `crew.alias` label，PLAN §4.8）：有它时人读输出用它，地址不变。
    pub alias: Option<String>,
    pub staff: Option<String>,
    /// 员工 profile 的 `title`，给人看的名字；员工不在本数据目录或 title 为空时是 `None`。
    pub title: Option<String>,
    pub status: Option<String>,
    pub cwd: Option<String>,
    pub task: Option<String>,
    pub report: Option<String>,
    pub branch: Option<String>,
    /// 派活终端未知：`parent` 为空，或 parent 终端已经不在线（旧的 Commander 会话结束了）。
    /// 前台会话（`crew.interactive=1`）不是孤儿，这个字段为 `false`。
    pub orphan: bool,
    /// 前台交互的会话（用户在 hc 终端里手跑 `crew run`）：没有派活终端，也不该被接手。
    pub interactive: bool,
    /// 报告文件在、比 `crew.accepted_at` 新（或没验收过），实例已 done / idle：该读报告验收了，
    /// 哪怕回报消息没到（PLAN §4.20）。
    pub report_waiting: bool,
    /// `crew.doing`：在干什么（PLAN §4.33）。
    pub doing: Option<String>,
    /// 解析后的汇报对象（`{name, address, source}`）；没有 `crew.reports_to` 标签时是 `null`。
    pub reports_to: Option<Resolved>,
    /// `crew.liaison` 的各项。
    pub liaisons: Vec<String>,
}

/// `crew brief` 的一览。`dispatched_by` / `hidden` 说明这次有没有按派活关系过滤。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Brief {
    pub on_duty: Vec<OnDuty>,
    /// 调用者终端；`--all`（或不在任何 hc 终端里）时为 `null`。
    pub dispatched_by: Option<String>,
    /// 因派活关系被滤掉的实例数（含调用者自己的终端）；`--all` 时为 0。人读输出用它提醒「还有 N 个别人的」。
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
        let info = hc::caller_terminal_info(home);
        if let Some(note) = info.as_ref().and_then(own_claim_note) {
            notes.push(note);
        }
        let caller = info.map(|i| i.address);
        if caller.is_none() {
            notes.push(
                "crew: not inside an hc terminal of this crew home, so every on-duty instance is \
                 listed (same as --all)"
                    .to_owned(),
            );
        }
        caller
    };
    // 在线集合一次 `hc ls --json`：判 parent 是否还在，也给汇报对象按名字找人（PLAN §4.33）。
    let live_terminals = hc::live_terminals().map_err(unavailable)?;
    let live: Vec<String> = live_terminals.iter().map(|t| t.address.clone()).collect();
    let (titles, commanders) = titles(home);
    // `assemble` 不认验收 label；验收时间与整份详情顺手从同一次 `hc get` 里记下，不为它们再查 hc。
    let accepted = RefCell::new(HashMap::new());
    let infos = RefCell::new(HashMap::new());
    let get = |address: &str| {
        let info = hc::get_terminal(address).ok()?;
        if let Some(at) = info.label(ACCEPTED_AT_LABEL) {
            accepted
                .borrow_mut()
                .insert(address.to_owned(), at.to_owned());
        }
        infos.borrow_mut().insert(address.to_owned(), info.clone());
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
    stamp_relations(
        &mut brief,
        &listed,
        &infos.into_inner(),
        &live_terminals,
        |staff| commanders.iter().any(|c| c == staff),
    );
    mark_report_waiting(
        &mut brief,
        |address| accepted.get(address).map(String::as_str),
        modified,
    );
    // 只提示、不重渲染：brief 是只读命令，状态栏每回合都在调它（PLAN §4.20 第三步）。
    notes.extend(commander_prompt::stale_note(home));
    Ok(Report { brief, notes })
}

/// 员工名 → title，以及 `role = commander` 的员工名（汇报对象回退用）。读不了的档案只是少了
/// title（人读输出回退到员工名），不让只读的 brief 失败；档案本身的问题由 `crew lint` 报。
fn titles(home: &CrewHome) -> (HashMap<String, String>, Vec<String>) {
    let profiles: Vec<Profile> = Profile::load_all(home)
        .map(|all| all.into_iter().filter_map(|(_, p)| p.ok()).collect())
        .unwrap_or_default();
    let commanders = profiles
        .iter()
        .filter(|p| p.role == Role::Commander)
        .map(|p| p.name.clone())
        .collect();
    let titles = profiles
        .into_iter()
        .filter(|profile| !profile.title.trim().is_empty())
        .map(|profile| (profile.name, profile.title))
        .collect();
    (titles, commanders)
}

/// 给每个实例填 `doing`、`reports_to`、`liaisons`（PLAN §4.33）。`infos` 是 [`collect`] 同一轮
/// `hc get` 的结果（拿不到的实例三项留空），`listed` 给出 hc 的 `parent`。
pub fn stamp_relations(
    brief: &mut Brief,
    listed: &Value,
    infos: &HashMap<String, TerminalInfo>,
    live: &[Live],
    is_commander: impl Fn(&str) -> bool,
) {
    let parent_of = |address: &str| {
        listed
            .get("terminals")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .find(|t| str_field(t, "address") == Some(address))
            .and_then(|t| str_field(t, "parent"))
    };
    for d in &mut brief.on_duty {
        let Some(info) = infos.get(&d.address) else {
            continue;
        };
        let parent = parent_of(&d.address);
        let commander = report::commander_for(info, infos.values(), &is_commander, parent);
        let Relation {
            doing,
            reports_to,
            liaisons,
        } = Relation::of(info, live, commander.as_deref(), parent);
        d.doing = doing;
        d.reports_to = reports_to;
        d.liaisons = liaisons;
    }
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

/// 调用者自己的终端带着前台 `crew run` 的认领 label 时的提示。认领有效：这一行不列，说明原因，
/// 不教人摘（摘了正在跑的会话就没了身份）；认领失效（crew run 被杀、重启后换成新 shell、被 Ctrl-Z
/// 挂起）：crew 不再当它是员工，给出摘 label 的命令（[`TerminalInfo::stale_claim_note`]）。
fn own_claim_note(info: &TerminalInfo) -> Option<String> {
    match info.claim() {
        hc::Claim::Stale => info.stale_claim_note(),
        hc::Claim::Live => Some(format!(
            "crew: this terminal ({}) counts as staff {} from a foreground crew run, so it is not listed\n\
             hint: crew brief --all lists it too",
            info.address,
            info.label("crew.staff").unwrap_or("?")
        )),
        hc::Claim::Absent => None,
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
            // 调用者自己的终端：前台 `crew run` 把它标成了员工，列出来等于把调用者自己当在岗实例，
            // 更容易误导接管。`--all` 时不跳（调用者为 `None`），`hidden` 里照样计数。
            if caller == Some(address) {
                hidden += 1;
                return None;
            }
            let info = get(address);
            if info.as_ref().is_some_and(|i| !belongs(i)) {
                return None;
            }
            // 失效的前台认领（认领它的 crew run 已不在前台）：那是人自己的 shell，不是在岗实例。
            let claim = info.as_ref().map_or(hc::Claim::Absent, TerminalInfo::claim);
            if claim == hc::Claim::Stale {
                return None;
            }
            let parent = str_field(t, "parent");
            let interactive = claim == hc::Claim::Live;
            // 前台会话也按 parent 过滤（parent 是另一个在线的 Commander 时归它看），只是永远不算孤儿：
            // 它不是谁派出去的，不需要接手。
            let orphan = match (caller, parent) {
                (None, _) => false,
                (Some(caller), Some(parent)) if parent == caller => false,
                (Some(_), Some(parent)) if live.iter().any(|a| a == parent) => {
                    hidden += 1;
                    return None;
                }
                (Some(_), _) => !interactive,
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
                alias: label(hc::ALIAS_LABEL),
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
                interactive,
                report_waiting: false,
                doing: None,
                reports_to: None,
                liaisons: Vec::new(),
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
    /// 概要行以给人看的名字开头：`<显示名> · [<title> · ]<员工名> (<实例名>)`，显示名与 title 都
    /// 没有时只有员工名（DESIGN 第 24 条：显示名 > title > 员工名；实例名始终保留，`crew revive`
    /// 要用）。hc 地址固定是行尾最后一个字段（孤儿的 `[orphan]`、前台会话的 `[interactive]`、待验收的
    /// `[report waiting]` 依次在它前面），`hc send`、`crew accept` 从那里取。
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
            // 主名按显示名 > title > 员工名（DESIGN 第 24 条）；实例名始终留在括号里：Commander 要
            // 拿它 `crew revive`、按名字认终端，不能被显示名顶掉。
            let instance = d.instance.as_deref().unwrap_or("?");
            let name = match (&d.alias, &d.title) {
                (Some(alias), Some(title)) => format!("{alias} · {title} · {staff} ({instance})"),
                (Some(alias), None) => format!("{alias} · {staff} ({instance})"),
                (None, Some(title)) => format!("{title} · {staff} ({instance})"),
                (None, None) => format!("{staff} ({instance})"),
            };
            let status = d.status.as_deref().unwrap_or("?");
            // 标记都放在同一列，依次是 `[orphan]`、`[interactive]`、`[report waiting]`；都没有时留空，
            // 地址仍然从同一列开始。
            let mark = [
                d.orphan.then_some("[orphan]"),
                d.interactive.then_some("[interactive]"),
                d.report_waiting.then_some("[report waiting]"),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("  ");
            let reports_to = d.reports_to.as_ref().map(|r| {
                let who = r.name.clone().unwrap_or_else(|| r.address.clone());
                match r.source {
                    report::Source::Label => format!("→ {who}"),
                    other => format!("→ {who} (fallback: {})", other.as_str()),
                }
            });
            let liaisons = (!d.liaisons.is_empty()).then(|| d.liaisons.join(", "));
            let notes: Vec<String> = [
                ("doing", &d.doing),
                ("to", &reports_to),
                ("peer", &liaisons),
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
mod tests;
