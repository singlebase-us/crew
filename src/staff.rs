//! 当前项目可用的员工，以及 `crew staff` / `crew mem list` 的 JSON 结构。
//!
//! CLI 与 `crew serve` 共用这里的函数，保证网页接口和 `--json` 输出是同一份结构。

use crate::error::{Error, Result};
use crate::handoff::{self, Written};
use crate::hire::Hired;
use crate::home::{CrewHome, StaffName, StaffPaths};
use crate::memlog::{Applied, Log};
use crate::memory::{self, Entry, Memory};
use crate::profile::{Agent, Profile, Scope};
use crate::project::Project;
use serde_json::{Value, json};

/// 一个在当前项目可用、profile 能正常解析的员工。
#[derive(Debug, Clone)]
pub struct Available {
    pub profile: Profile,
    pub paths: StaffPaths,
    pub memory: Memory,
}

/// 按员工目录名排序，列出在 `project` 可用的员工。profile 解析失败或目录名不合法的
/// 员工直接跳过（由 `crew lint` 报告），memory.toml 读不了则整体报错。
pub fn available(home: &CrewHome, project: &Project) -> Result<Vec<Available>> {
    let mut staff = Vec::new();
    for (profile_path, profile) in Profile::load_all(home)? {
        let Ok(profile) = profile else { continue };
        if !profile.available_in(project) {
            continue;
        }
        let dir_name = profile_path
            .parent()
            .and_then(|dir| dir.file_name())
            .and_then(|dir| dir.to_str())
            .unwrap_or(&profile.name);
        let Ok(staff_name) = StaffName::parse(dir_name) else {
            continue;
        };
        let paths = home.staff(&staff_name);
        let memory = Memory::load(&paths.memory_toml())?;
        staff.push(Available {
            profile,
            paths,
            memory,
        });
    }
    Ok(staff)
}

/// 在可用员工里按名字查找；找不到时的错误与 `crew staff <name>` 一致。
pub fn find<'a>(
    staff: &'a [Available],
    name: &StaffName,
    project: &Project,
) -> Result<&'a Available> {
    staff
        .iter()
        .find(|entry| entry.profile.name == name.as_str())
        .ok_or_else(|| {
            Error::not_found(
                format!("员工 {name} 在 {} 不可用", project.cwd().display()),
                "用 crew staff 查看本目录可用的员工，或在 profile.toml 的 projects 里加上这个路径",
            )
        })
}

/// `crew staff --json` 的一行。
pub fn summary_json(entry: &Available) -> Value {
    json!({
        "name": entry.profile.name,
        "title": entry.profile.title,
        "agent": agent_name(entry.profile.agent),
        "scope": scope_name(entry.profile.scope),
        "memory_entries": entry.memory.entries.len(),
    })
}

/// `crew staff --json`。
pub fn list_json(staff: &[Available]) -> Value {
    Value::Array(staff.iter().map(summary_json).collect())
}

/// `crew staff <name> --json`。`handoff_file` 是相对 `CREW_HOME` 的路径，没有交接时为 `null`。
pub fn detail_json(home: &CrewHome, project: &Project, entry: &Available) -> Result<Value> {
    let handoff = entry.paths.handoff(project.key())?;
    let has_handoff = handoff.is_file();
    let handoff_file = handoff
        .strip_prefix(home.root())
        .unwrap_or(&handoff)
        .display()
        .to_string();
    let profile = &entry.profile;
    Ok(json!({
        "name": profile.name,
        "title": profile.title,
        "agent": agent_name(profile.agent),
        "model": profile.model,
        "reviews_to": profile.reviews_to,
        "scope": scope_name(profile.scope),
        "projects": profile.projects,
        "skills": profile.skills,
        "mcp": profile.mcp,
        "args": profile.args,
        "memory_entries": entry.memory.entries.len(),
        "memory_chars": entry.memory.quota().chars,
        "handoff": has_handoff,
        "handoff_file": has_handoff.then_some(handoff_file),
    }))
}

/// `crew mem <name> list [--all] --json`：`all` 为假时只列会注入当前项目的条目。
pub fn memory_json(memory: &Memory, project: &Project, all: bool) -> Value {
    let today = memory::today();
    let injected: Vec<&str> = memory
        .for_injection(today, project)
        .iter()
        .map(|e| e.id.as_str())
        .collect();
    let rows = memory
        .entries
        .iter()
        .filter(|e| all || injected.contains(&e.id.as_str()))
        .map(|e| {
            let mut row = entry_json(e);
            if let Value::Object(map) = &mut row {
                map.insert(
                    "injected".to_owned(),
                    Value::Bool(injected.contains(&e.id.as_str())),
                );
            }
            row
        })
        .collect();
    Value::Array(rows)
}

/// 一条记忆的 JSON（`crew mem list --json` 的一行去掉 `injected`）。
pub fn entry_json(e: &Entry) -> Value {
    json!({
        "id": e.id,
        "text": e.text,
        "project": e.project,
        "source": e.source,
        "created": e.created.to_string(),
        "until": e.until.map(|d| d.to_string()),
        "pinned": e.pinned,
    })
}

/// 一次记忆写操作的结果：`{op, action, id, entry}`，retire 后 `entry` 为 `null`。
pub fn applied_json(applied: &Applied) -> Result<Value> {
    Ok(json!({
        "op": applied.op,
        "action": serde_json::to_value(applied.action).map_err(json_error)?,
        "id": applied.id,
        "entry": applied.entry.as_ref().map(entry_json),
    }))
}

/// `crew mem <name> log --json -n <n>`：最近 `n` 条（`0` 为全部），每条加 `undone`。
pub fn memory_log_json(log: &Log, n: usize) -> Result<Value> {
    let undone = log.undone();
    let skip = if n == 0 {
        0
    } else {
        log.records.len().saturating_sub(n)
    };
    let mut rows = Vec::new();
    for r in &log.records[skip..] {
        let mut value = serde_json::to_value(r).map_err(json_error)?;
        if let Value::Object(map) = &mut value {
            map.insert(
                "undone".to_owned(),
                Value::Bool(undone.contains(r.op.as_str())),
            );
        }
        rows.push(value);
    }
    Ok(Value::Array(rows))
}

/// `crew handoff --json`。
pub fn handoff_written_json(written: &Written, project_key: &str) -> Value {
    json!({
        "project": project_key,
        "path": written.path.as_ref().map(|p| p.display().to_string()),
        "prev": written.prev.as_ref().map(|p| p.display().to_string()),
        "chars": written.chars,
        "written": written.written,
        "cleared": written.cleared,
        "rotated": written.rotated,
    })
}

/// `crew hire --json`。
pub fn hired_json(hired: &Hired) -> Value {
    let files: Vec<String> = hired
        .files
        .iter()
        .map(|path| path.display().to_string())
        .collect();
    json!({
        "name": hired.profile.name,
        "title": hired.profile.title,
        "agent": agent_name(hired.profile.agent),
        "scope": scope_name(hired.profile.scope),
        "files": files,
    })
}

pub fn json_error(e: serde_json::Error) -> Error {
    Error::invalid(
        format!("序列化 JSON 失败：{e}"),
        "这是 crew 的内部错误，请带上触发它的请求或命令报告问题",
    )
}

/// PROFILE.md 原文；文件不存在返回 `None`。
pub fn profile_md(entry: &Available) -> Result<Option<String>> {
    let path = entry.paths.profile_md();
    match std::fs::read_to_string(&path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(Error::io(
            "读取",
            &path,
            e,
            "检查 PROFILE.md 是否可读；需要时用 crew hire 重新生成",
        )),
    }
}

/// 当前项目交接文件的原文（含头部行）；没有交接返回 `None`。头部与项目不符时拒绝，
/// 规则和注入时相同。
pub fn handoff_text(entry: &Available, project: &Project) -> Result<Option<String>> {
    handoff::read_raw(&entry.paths, project)
}

pub fn agent_name(agent: Agent) -> &'static str {
    match agent {
        Agent::Pi => "pi",
        Agent::Claude => "claude",
        Agent::Codex => "codex",
    }
}

pub fn scope_name(scope: Scope) -> &'static str {
    match scope {
        Scope::Global => "global",
        Scope::Project => "project",
    }
}
