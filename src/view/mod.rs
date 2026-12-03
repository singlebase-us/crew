//! 壳共用的输出（L3，PLAN §1）：`crew staff` / `crew mem list` 等的 JSON 结构、Markdown → HTML，
//! 以及人读输出的表格（`table`）。
//!
//! CLI 与 `crew serve` 共用这里的函数，保证网页接口和 `--json` 输出是同一份结构。

pub mod markdown;
pub mod table;

use crate::error::{Error, Result};
use crate::infra::home::StaffName;
use crate::infra::project::Project;
use crate::memory::log::{Applied, Log};
use crate::memory::search::Hit;
use crate::memory::{self, Entry, Memory};
use crate::staff::Available;
use crate::staff::hire::Hired;
use crate::staff::profile::Scope;
use serde_json::{Value, json};
use std::path::Path;

/// `crew staff --json` 的一行。
pub fn summary_json(entry: &Available) -> Value {
    json!({
        "name": entry.profile.name,
        "title": entry.profile.title,
        "role": entry.profile.role.as_str(),
        "agent": entry.profile.agent.name(),
        "scope": scope_name(entry.profile.scope),
        "memory_entries": entry.memory.entries.len(),
    })
}

/// `crew staff --json`。
pub fn list_json(staff: &[Available]) -> Value {
    Value::Array(staff.iter().map(summary_json).collect())
}

/// `crew alias --json`（`POST /api/terminals/<addr>/alias` 的回复也用它）：写好的显示名，
/// 清掉时 `alias` 是 `null`；`address` 与实例名不变。
pub fn alias_json(address: &str, alias: Option<&str>) -> Value {
    json!({ "address": address, "alias": alias })
}

/// `crew staff <name> --json`。
pub fn detail_json(entry: &Available) -> Value {
    let profile = &entry.profile;
    json!({
        "name": profile.name,
        "title": profile.title,
        "role": profile.role.as_str(),
        "agent": profile.agent.name(),
        "model": profile.model,
        "effort": profile.effort.map(|e| e.as_str()),
        "scope": scope_name(profile.scope),
        "projects": profile.projects,
        "skills": profile.skills,
        "mcp": profile.mcp,
        "args": profile.args,
        "memory_entries": entry.memory.entries.len(),
        "memory_chars": entry.memory.quota().chars,
    })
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

/// 删除员工的结果（`crew delete --json` 与 `DELETE /api/staff/<n>`，PLAN §4.24）：`{name, dir}`，
/// `dir` 是已删掉的员工目录。
pub fn deleted_json(name: &StaffName, dir: &Path) -> Value {
    json!({ "name": name.as_str(), "dir": dir.display().to_string() })
}

/// 改名员工的结果（`crew rename --json` 与 `POST /api/staff/<old>/rename`，PLAN §4.28）。
/// 取字段而不取 `manage::Renamed`：`view` 不依赖 `manage`（`manage` 经 `launch` 依赖 `view`）。
pub fn renamed_json(
    from: &StaffName,
    name: &StaffName,
    dir: &Path,
    relabeled: &[String],
    warnings: &[String],
) -> Value {
    json!({
        "from": from.as_str(),
        "name": name.as_str(),
        "dir": dir.display().to_string(),
        "relabeled": relabeled,
        "warnings": warnings,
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
        "agent": hired.profile.agent.name(),
        "scope": scope_name(hired.profile.scope),
        "role": hired.profile.role.as_str(),
        "template": hired.template.map(|t| t.name()),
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

pub fn scope_name(scope: Scope) -> &'static str {
    match scope {
        Scope::Global => "global",
        Scope::Project => "project",
    }
}
