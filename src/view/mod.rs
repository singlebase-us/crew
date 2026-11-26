//! 壳共用的输出（L3，PLAN §1）：`crew staff` / `crew mem list` 等的 JSON 结构，以及 Markdown → HTML。
//!
//! CLI 与 `crew serve` 共用这里的函数，保证网页接口和 `--json` 输出是同一份结构。

pub mod markdown;

use crate::error::{Error, Result};
use crate::handoff::{self, Written};
use crate::infra::home::CrewHome;
use crate::infra::project::Project;
use crate::memory::log::{Applied, Log};
use crate::memory::search::Hit;
use crate::memory::{self, Entry, Memory};
use crate::staff::Available;
use crate::staff::hire::Hired;
use crate::staff::profile::{Agent, Scope};
use serde_json::{Value, json};

/// `crew staff --json` 的一行。
pub fn summary_json(entry: &Available) -> Value {
    json!({
        "name": entry.profile.name,
        "title": entry.profile.title,
        "role": entry.profile.role.as_str(),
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
    let handoff_file = home.relative(&handoff);
    let profile = &entry.profile;
    Ok(json!({
        "name": profile.name,
        "title": profile.title,
        "role": profile.role.as_str(),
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

/// `crew mem <name> search --json`：每条命中是 [`entry_json`] 加 `status`
/// （`active` / `retired` / `undone`），保持命中顺序。
pub fn memory_search_json(hits: &[Hit]) -> Value {
    let rows = hits
        .iter()
        .map(|hit| {
            let mut row = entry_json(&hit.entry);
            if let Value::Object(map) = &mut row {
                map.insert(
                    "status".to_owned(),
                    Value::String(hit.status.as_str().to_owned()),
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
        "title": e.title,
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

/// 序列化失败这类「只可能是 crew 自身缺陷」的错误只有一句 hint 可给用户；
/// 各壳（CLI / MCP / HTTP / 启动流程）共用它，避免同一句话出现几种写法。
pub const INTERNAL_HINT: &str =
    "this is an internal crew error; report it with the request or command that triggered it";

pub fn json_error(e: serde_json::Error) -> Error {
    Error::invalid(format!("failed to serialize JSON: {e}"), INTERNAL_HINT)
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
