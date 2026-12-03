//! `crew revive`（PLAN §4.15）：机器 / WSL 重启后，把 hc 里 `stopped_by_restart` 的员工用原员工、
//! 原 cwd、原实例名重新上岗，并接回原来的会话。系统提示按当前档案、记忆重新生成，
//! 上岗走 `crew run` 的同一套 [`run::plan`]。只看属于当前数据目录的终端（[`TerminalInfo::belongs_to`]）。
//!
//! 会话 ID 来自 hc label `crew.session`（`crew run` 打的），其次是 argv；codex 不能预设，
//! 在这里按 cwd 和终端创建时间找会话文件，找不到就 `resume --last`。

use crate::agent::{self, Agent, Session};
use crate::error::{Error, ErrorKind, Result};
use crate::hc::report::{self, Live};
use crate::hc::{self, TerminalInfo};
use crate::infra::home::{CrewHome, StaffName};
use crate::infra::project::Project;
use crate::launch::exec;
use crate::launch::run::{self, DryRun, Environment, Request, SESSION_LABEL};
use crate::staff::profile::Profile;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// hc 对机器 / hc core 重启时还在跑的终端记下的结束原因。
pub const STOPPED_BY_RESTART: &str = "stopped_by_restart";
/// 已经 revive 过的旧终端的 label，值是新终端的地址。
pub const REVIVED_LABEL: &str = "crew.revived";
/// `crew run` 自己打的 label：接回时按新上岗重新打，不从旧终端带。
const RUN_LABELS: [&str; 4] = ["crew", "crew.staff", "crew.project", SESSION_LABEL];
/// 旧终端的 Commander 任务文件 label，项目对不上时写进 hint。
const TASK_LABEL: &str = "crew.task";

/// `crew revive` 的参数。
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// 实例名或旧地址；空且不带 `all` 时只列出。
    pub names: Vec<String>,
    pub all: bool,
    pub report_to: Option<String>,
    pub dry_run: bool,
}

impl Options {
    /// 要不要真正上岗（或 dry-run 出 argv）。
    pub fn acts(&self) -> bool {
        self.all || !self.names.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// 可以恢复。
    Ready,
    /// hc 里已有同名在线终端：跳过，不算失败。
    Live,
    /// pi、claude 没有会话 ID 或会话文件不存在。
    NoSession,
    /// 按 cwd 现在算出的 project key 和旧终端的 `crew.project` 不同（如 worktree 删了又被重建成
    /// 空目录）：接回会把记忆、系统提示都对到错的项目，不接回。
    ProjectChanged,
    /// 已重新上岗。
    Started,
    /// 恢复失败（员工不存在、plan 拒绝、hc 失败等），原因在 `error`。
    Failed,
}

/// 一个可恢复的旧终端，`--json` 的一项（PLAN §4.15）。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Entry {
    pub address: String,
    pub instance: String,
    pub staff: String,
    /// 员工当前 profile 的 agent；员工不存在时为 `null`。
    pub agent: Option<&'static str>,
    pub cwd: String,
    pub session: Option<String>,
    /// `id`：按会话 ID 接回；`last`：codex 接回同 cwd 最近的会话；`null`：不能恢复。
    pub resume: Option<&'static str>,
    pub status: Status,
    pub new_address: Option<String>,
    pub error: Option<String>,
    /// 只在 `--dry-run` 时有：同 `crew dispatch --dry-run --json` 的 argv。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub argv: Option<Vec<String>>,
    #[serde(skip)]
    created_ms: i64,
    #[serde(skip)]
    plan: Option<Session>,
    #[serde(skip)]
    error_kind: Option<ErrorKind>,
    /// 要带到新终端的旧 label（[`carried_labels`]）。
    #[serde(skip)]
    labels: Vec<(String, String)>,
}

/// 一次 `crew revive` 的结果。
#[derive(Debug, Clone)]
pub struct Report {
    pub entries: Vec<Entry>,
    /// 要写到 stderr 的说明和警告。
    pub notes: Vec<String>,
}

impl Report {
    /// 有失败时的汇总错误：hc 失败 exit 3，其余 exit 1（PLAN §4.15 第 6 步）。
    pub fn failure(&self) -> Option<Error> {
        let failed: Vec<&Entry> = self
            .entries
            .iter()
            .filter(|e| {
                matches!(
                    e.status,
                    Status::Failed | Status::NoSession | Status::ProjectChanged
                )
            })
            .collect();
        if failed.is_empty() {
            return None;
        }
        let names: Vec<&str> = failed.iter().map(|e| e.instance.as_str()).collect();
        let message = format!(
            "{} staff were not revived: {}",
            failed.len(),
            names.join(", ")
        );
        let hint = "work through the hint on each line above; for the ones with no session or a changed project, start a new one with crew dispatch";
        Some(
            if failed
                .iter()
                .any(|e| e.error_kind == Some(ErrorKind::External))
            {
                Error::external(message, hint)
            } else {
                Error::refused(message, hint)
            },
        )
    }
}

/// 发现、判定，按 `opts` 列出或逐个上岗。
pub fn revive(home: &CrewHome, env: &Environment, opts: &Options) -> Result<Report> {
    let user_home = env.user_home.as_deref().ok_or_else(|| {
        Error::invalid(
            "cannot find the user home, so agent session files cannot be located",
            "set HOME and retry",
        )
    })?;
    // 没有回报地址时一个都起不来，在调用 hc 之前就拒绝（同 crew run）。
    if opts.acts()
        && opts.report_to.as_deref().is_none_or(str::is_empty)
        && env.hc_terminal_id.is_none()
    {
        return Err(Error::refused(
            "no report address: --report-to was not given and HC_TERMINAL_ID is not set",
            "add --report-to <hc address>, or run crew revive inside an hc terminal (it reads $HC_TERMINAL_ID)",
        ));
    }
    let stopped = stopped_addresses(&hc::list_all_terminals()?);
    let mut infos = Vec::with_capacity(stopped.len());
    for address in stopped {
        infos.push(hc::get_terminal(&address)?);
    }
    // 别的数据目录（如真实 home 与临时 CREW_HOME）的员工不列、不接回：同名员工会把会话接到错的档案上。
    let (mine, others): (Vec<TerminalInfo>, Vec<TerminalInfo>) =
        infos.into_iter().partition(|i| i.belongs_to(home));
    let live = hc::live_terminals()?;
    // 运行 revive 的是本项目的 Commander 时，沿用的 `^commander` 照旧有效（PLAN §4.33）。
    let commander = if opts.acts() {
        crate::launch::relation::caller_commander(home)
    } else {
        None
    };
    let mut entries: Vec<Entry> = newest_per_name(mine.iter().filter_map(candidate).collect())
        .into_iter()
        .map(|c| judge(home, user_home, c, &live))
        .collect();

    let mut notes = Vec::new();
    if !opts.acts() {
        return Ok(Report { entries, notes });
    }
    for name in &opts.names {
        if !entries
            .iter()
            .any(|e| &e.instance == name || &e.address == name)
        {
            if let Some(other) = others
                .iter()
                .filter(|i| candidate(i).is_some())
                .find(|i| i.name.as_deref() == Some(name.as_str()) || &i.address == name)
            {
                return Err(other_home(home, name, other));
            }
            return Err(Error::not_found(
                format!(
                    "{name} is not a revivable staff terminal (not a crew terminal with stopped_by_restart)"
                ),
                "run crew revive without arguments to list what can be revived; old terminals already revived carry the crew.revived label and are not listed again",
            ));
        }
    }
    let selected = |e: &Entry| {
        opts.all
            || opts
                .names
                .iter()
                .any(|n| n == &e.instance || n == &e.address)
    };
    entries.retain(|e| selected(e));
    for entry in &mut entries {
        match entry.status {
            Status::Live => notes.push(format!(
                "crew: {} is already running (hc has a live terminal with this name), skipping\nhint: look at it with hc read {}",
                entry.instance, entry.instance
            )),
            Status::Ready => start(home, env, opts, entry, &live, commander.as_ref(), &mut notes),
            _ => {}
        }
    }
    Ok(Report { entries, notes })
}

/// 点名了别的数据目录的旧终端：说出它属于哪个 home（env 包装里有 `CREW_HOME=` 时）。
fn other_home(home: &CrewHome, name: &str, info: &TerminalInfo) -> Error {
    let staff = info.staff().unwrap_or("?");
    match info.env_var("CREW_HOME") {
        Some(theirs) => Error::refused(
            format!(
                "{name} ({}) is a terminal of staff {staff} in crew home {theirs}, not in {}",
                info.address,
                home.root().display()
            ),
            format!("revive it from its own home: CREW_HOME={theirs} crew revive {name}"),
        ),
        None => Error::refused(
            format!(
                "{name} ({}) is a terminal of staff {staff}, who does not exist in crew home {}; it belongs to another crew home",
                info.address,
                home.root().display()
            ),
            format!(
                "revive it from the crew home that has staff {staff}: CREW_HOME=<that home> crew revive {name}"
            ),
        ),
    }
}

/// 本数据目录里 `crew revive` 还会接回的、员工 `staff` 的旧终端地址（`stopped_by_restart`、
/// 没 revive 过）。员工改名时要把它们的 `crew.staff` 改打新名（PLAN §4.28）；要在改名之前查：
/// [`TerminalInfo::belongs_to`] 靠旧名的档案还在来认本 home 的终端。
pub fn revivable_of(home: &CrewHome, staff: &StaffName) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for address in stopped_addresses(&hc::list_all_terminals()?) {
        let info = hc::get_terminal(&address)?;
        if info.label(REVIVED_LABEL).is_none()
            && info.staff() == Some(staff.as_str())
            && info.belongs_to(home)
        {
            out.push(info.address);
        }
    }
    Ok(out)
}

/// `hc ls --all --json` 里本机 `stopped_by_restart` 的终端地址。
fn stopped_addresses(ls: &serde_json::Value) -> Vec<String> {
    ls.get("terminals")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter(|t| t.get("reason").and_then(|r| r.as_str()) == Some(STOPPED_BY_RESTART))
        .filter_map(|t| t.get("address").and_then(|a| a.as_str()))
        .filter(|a| !hc::is_remote_address(a))
        .map(str::to_owned)
        .collect()
}

/// 判定之前的候选：crew 员工的、没 revive 过的旧终端。
#[derive(Debug, Clone, PartialEq)]
struct Candidate {
    address: String,
    instance: String,
    staff: String,
    cwd: String,
    created_ms: i64,
    session: Option<String>,
    /// 旧终端的 `crew.project`。
    project: Option<String>,
    labels: Vec<(String, String)>,
}

/// 员工名取 label `crew.staff`，没有时取 argv 里 env 包装的 `CREW_STAFF=`；都没有的不是 crew 员工。
fn candidate(info: &TerminalInfo) -> Option<Candidate> {
    if info.reason.as_deref() != Some(STOPPED_BY_RESTART) || info.label(REVIVED_LABEL).is_some() {
        return None;
    }
    let staff = info.label("crew.staff").map(str::to_owned).or_else(|| {
        info.argv
            .iter()
            .find_map(|a| a.strip_prefix("CREW_STAFF="))
            .map(str::to_owned)
    })?;
    let session = info
        .label(SESSION_LABEL)
        .filter(|id| agent::is_session_id(id))
        .map(str::to_owned)
        .or_else(|| agent::session_from_argv(&info.argv));
    Some(Candidate {
        address: info.address.clone(),
        instance: info.name.clone().filter(|n| !n.is_empty())?,
        staff,
        cwd: info.cwd.clone()?,
        created_ms: info.created_ms.unwrap_or(0),
        session,
        project: info.label("crew.project").map(str::to_owned),
        labels: carried_labels(info),
    })
}

/// 旧终端上要带到新终端的 label：`crew.` 前缀、值是字符串的，去掉 `crew run` 会重新打的
/// （[`RUN_LABELS`]）和 [`REVIVED_LABEL`]，按键排序。Commander 打的 `crew.task` / `crew.report` /
/// `crew.branch`、`crew accept` 打的 `crew.verdict` / `crew.accepted_at` 都在内。
fn carried_labels(info: &TerminalInfo) -> Vec<(String, String)> {
    let mut labels: Vec<(String, String)> = info
        .labels
        .iter()
        .flatten()
        .filter(|(k, _)| k.starts_with("crew.") && !RUN_LABELS.contains(&k.as_str()))
        .filter(|(k, _)| k.as_str() != REVIVED_LABEL)
        .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
        .collect();
    labels.sort();
    labels
}

/// 同一实例名只留 `created_ms` 最大的：更早的那些之后又上过岗。结果按实例名排序。
fn newest_per_name(candidates: Vec<Candidate>) -> Vec<Candidate> {
    let mut by_name: BTreeMap<String, Candidate> = BTreeMap::new();
    for c in candidates {
        match by_name.get(&c.instance) {
            Some(kept) if kept.created_ms >= c.created_ms => {}
            _ => {
                by_name.insert(c.instance.clone(), c);
            }
        }
    }
    by_name.into_values().collect()
}

fn judge(home: &CrewHome, user_home: &Path, c: Candidate, live: &[Live]) -> Entry {
    let mut entry = Entry {
        address: c.address,
        instance: c.instance,
        staff: c.staff,
        agent: None,
        cwd: c.cwd,
        session: c.session,
        resume: None,
        status: Status::Ready,
        new_address: None,
        error: None,
        argv: None,
        created_ms: c.created_ms,
        plan: None,
        error_kind: None,
        labels: c.labels,
    };
    let kind = match load_kind(home, &entry.staff) {
        Ok(kind) => kind,
        Err(e) => {
            fail(&mut entry, &e);
            return entry;
        }
    };
    entry.agent = Some(kind.name());
    if live
        .iter()
        .any(|t| t.name.as_deref() == Some(entry.instance.as_str()))
    {
        entry.status = Status::Live;
        return entry;
    }
    if let Some(error) = project_changed(&entry, c.project.as_deref()) {
        entry.status = Status::ProjectChanged;
        entry.error = Some(error);
        entry.error_kind = Some(ErrorKind::Conflict);
        return entry;
    }
    let found = entry
        .session
        .as_deref()
        .and_then(|id| kind.session_file(user_home, id).map(|_| id.to_owned()));
    let session = match (kind, found) {
        (_, Some(id)) => Session::Resume(id),
        (Agent::Codex, None) => {
            match agent::codex::find_session(user_home, Path::new(&entry.cwd), entry.created_ms) {
                Some(id) => Session::Resume(id),
                None => Session::ResumeLast,
            }
        }
        (_, None) => {
            let what = match &entry.session {
                Some(id) => format!("the session file {id} for {} does not exist", kind.name()),
                None => "the old terminal has no session ID (it most likely started before crew revive existed)".to_owned(),
            };
            entry.status = Status::NoSession;
            entry.error = Some(format!(
                "{what}, so it cannot be resumed\nhint: start a new one with crew dispatch {} --cwd {} --task <task file> --name {}",
                entry.staff, entry.cwd, entry.instance
            ));
            entry.error_kind = Some(ErrorKind::NotFound);
            return entry;
        }
    };
    entry.session = session.id().map(str::to_owned);
    entry.resume = Some(match session {
        Session::ResumeLast => "last",
        _ => "id",
    });
    entry.plan = Some(session);
    entry
}

/// 按 cwd 现在算出的 project key 和旧终端的 `crew.project` 不同时，返回带 hint 的说明。
/// 旧终端没有 `crew.project`、或 cwd 识别失败（不存在等，交给 `run::plan` 报）时不拦。
fn project_changed(entry: &Entry, old: Option<&str>) -> Option<String> {
    let old = old.filter(|k| !k.is_empty())?;
    let now = Project::detect(Path::new(&entry.cwd)).ok()?;
    if now.key() == old {
        return None;
    }
    let task = entry
        .labels
        .iter()
        .find(|(k, _)| k == TASK_LABEL)
        .map_or("<original task file>", |(_, v)| v.as_str());
    Some(format!(
        "its cwd {} now belongs to project {}, but the old terminal ran in project {old} (the directory was probably recreated after its worktree was removed), so it is not resumed there\nhint: start it in a directory of project {old} with crew dispatch {} --cwd <directory> --task {task} --name {}",
        entry.cwd,
        now.key(),
        entry.staff,
        entry.instance
    ))
}

fn load_kind(home: &CrewHome, staff: &str) -> Result<Agent> {
    let name = StaffName::parse(staff)?;
    let path = home.staff(&name).profile_toml();
    if !path.is_file() {
        return Err(Error::not_found(
            format!("staff {name} does not exist ({})", path.display()),
            "list existing staff with crew staff; deleted staff cannot be revived",
        ));
    }
    Ok(Profile::load(&path)?.agent)
}

fn fail(entry: &mut Entry, e: &Error) {
    entry.status = Status::Failed;
    entry.error = Some(format!("{}\nhint: {}", e.message(), e.hint()));
    entry.error_kind = Some(e.kind());
}

fn start(
    home: &CrewHome,
    env: &Environment,
    opts: &Options,
    entry: &mut Entry,
    live: &[Live],
    commander: Option<&report::Commander>,
    notes: &mut Vec<String>,
) {
    // 汇报对象（PLAN §4.33）：`--report-to` 优先；否则沿用旧终端的 `crew.reports_to`，
    // 它不在岗时退回运行 revive 的终端（不在岗的旧值写进标签只会让树断掉）。在岗名单 dry-run 也查了。
    // 运行 revive 的终端是本项目 Commander 时，落在它身上的汇报对象存 `^commander`。
    let carried = entry
        .labels
        .iter()
        .find(|(k, _)| k == report::REPORTS_TO_LABEL)
        .map(|(_, v)| v.clone())
        .filter(|v| {
            if v == report::COMMANDER_TARGET {
                // 「向 Commander 汇报」：运行 revive 的就是这个项目的 Commander 才沿用，否则退回它自己。
                let project = Project::detect(Path::new(&entry.cwd)).ok();
                commander.is_some_and(|c| project.is_some_and(|p| p.key() == c.project))
            } else {
                report::target(v, live, "crew.reports_to").is_ok()
            }
        });
    let req = Request {
        agent_args: Vec::new(),
        staff: entry.staff.clone(),
        task: None,
        cwd: PathBuf::from(&entry.cwd),
        report_to: opts.report_to.clone().filter(|r| !r.is_empty()).or(carried),
        liaisons: Vec::new(),
        doing: None,
        commander: commander.cloned(),
        name: Some(entry.instance.clone()),
        dry_run: opts.dry_run,
        resume: entry.plan.clone(),
        labels: entry.labels.clone(),
    };
    // dry-run 也给真名单：已经查过了，汇报对象按名字存的结果才和真跑一致。
    let planned = run::plan(home, &req, env, || Ok(live.to_vec()));
    let plan = match planned {
        Ok(plan) => plan,
        Err(e) => return fail(entry, &e),
    };
    notes.extend(plan.warnings.iter().cloned());
    if entry.resume == Some("last") {
        notes.push(format!(
            "crew: {} runs codex and no session file matched its cwd and start time, so crew falls back to codex resume --last (the most recent session in {})",
            entry.instance, entry.cwd
        ));
    }
    if opts.dry_run {
        let hc_path = if run::via_connect(plan.os) {
            hc::program_path()
        } else {
            hc::program()
        };
        match run::dry_run(&plan, &hc_path) {
            Ok(DryRun::Argv(argv)) => entry.argv = Some(argv),
            Ok(DryRun::Connect {
                hc, request_line, ..
            }) => {
                entry.argv = Some(vec![
                    hc.to_string_lossy().into_owned(),
                    "connect".to_owned(),
                    request_line,
                ])
            }
            Ok(DryRun::Foreground { .. }) => {}
            Err(e) => fail(entry, &e),
        }
        return;
    }
    match exec::launch(&plan) {
        Ok(outcome) => {
            entry.status = Status::Started;
            entry.new_address = Some(outcome.address.clone());
            if outcome.sent == Some(false) {
                notes.push(format!(
                    "crew: hc reported that the first message to {} was not delivered; look at the staff member's screen with hc read {} before resending blindly",
                    entry.instance, outcome.address
                ));
            }
            // 打不上只警告：新员工已经在岗，下次 revive 会因同名在线而跳过旧终端。
            if let Err(e) = hc::set_labels(&entry.address, &[(REVIVED_LABEL, &outcome.address)]) {
                notes.push(format!(
                    "crew: failed to label the old terminal {} with {REVIVED_LABEL}: {}\nhint: run hc label {} {REVIVED_LABEL}={} by hand",
                    entry.address,
                    e.message(),
                    entry.address,
                    outcome.address
                ));
            }
        }
        Err(e) => fail(entry, &e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(address: &str, name: &str, created: i64, labels: serde_json::Value) -> TerminalInfo {
        serde_json::from_value(serde_json::json!({
            "address": address, "name": name, "cwd": "/w/repo", "created_ms": created,
            "reason": "stopped_by_restart", "labels": labels,
            "argv": ["/usr/bin/env", "CREW_STAFF=scout", "/n/pi", "--session-id",
                     "0b7c2a4e-3f1d-4c5b-9a8e-1d2c3b4a5f60"],
        }))
        .unwrap()
    }

    #[test]
    fn newest_candidate_per_name() {
        let infos = [
            info(
                "t3",
                "scout-gui",
                300,
                serde_json::json!({"crew.staff": "scout"}),
            ),
            info(
                "t1",
                "scout-gui",
                100,
                serde_json::json!({"crew.staff": "scout"}),
            ),
            info("t2", "fe-dev-gui", 200, serde_json::json!(null)),
            info(
                "t4",
                "be-gui",
                400,
                serde_json::json!({"crew.staff": "be", "crew.revived": "t9"}),
            ),
        ];
        let got = newest_per_name(infos.iter().filter_map(candidate).collect());
        let short: Vec<(&str, &str, &str, i64)> = got
            .iter()
            .map(|c| {
                (
                    c.address.as_str(),
                    c.instance.as_str(),
                    c.staff.as_str(),
                    c.created_ms,
                )
            })
            .collect();
        assert_eq!(
            short,
            [
                ("t2", "fe-dev-gui", "scout", 200),
                ("t3", "scout-gui", "scout", 300)
            ],
            "同名取最新；label 缺失时从 argv 取员工名；revive 过的忽略"
        );
        assert_eq!(
            got[0].session.as_deref(),
            Some("0b7c2a4e-3f1d-4c5b-9a8e-1d2c3b4a5f60"),
            "label 缺失时从 argv 取会话 ID"
        );
        let mut other = info("t5", "x", 1, serde_json::json!({"crew.staff": "x"}));
        other.reason = Some("killed".to_owned());
        assert_eq!(candidate(&other), None, "只认 stopped_by_restart");
        let mut plain = info("t6", "x", 1, serde_json::json!(null));
        plain.argv = vec!["/usr/bin/zsh".to_owned()];
        assert_eq!(candidate(&plain), None, "不是 crew 员工");
    }

    #[test]
    fn carried_labels_skip_run_labels_and_revived() {
        let t = info(
            "t1",
            "x",
            1,
            serde_json::json!({"crew": "1", "crew.staff": "scout", "crew.project": "k",
                "crew.session": "s", "crew.revived": "t9", "crew.task": "/t.md",
                "crew.branch": "b", "crew.n": 3, "other": "o"}),
        );
        assert_eq!(
            carried_labels(&t),
            [
                ("crew.branch".to_owned(), "b".to_owned()),
                ("crew.task".to_owned(), "/t.md".to_owned())
            ]
        );
    }

    #[test]
    fn stopped_addresses_skip_remote_and_other_reasons() {
        let ls = serde_json::json!({"terminals": [
            {"address": "t1", "reason": "stopped_by_restart"},
            {"address": "wsl/t2", "reason": "stopped_by_restart"},
            {"address": "t3", "reason": "killed"},
            {"address": "t4", "state": "live"},
        ]});
        assert_eq!(stopped_addresses(&ls), ["t1"]);
    }
}
