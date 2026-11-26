//! MCP 工具：Q12 的最小集 + search/undo/log；全部只作用于当前身份。
//!
//! 工具只做参数解析与格式化，实际读写调用 `memory` / `memlog` / `handoff` 的库函数。

use super::Context;
use crate::config;
use crate::error::{Error, Result};
use crate::handoff;
use crate::launch::commander_prompt;
use crate::memory::log::{self as memlog, Log};
use crate::memory::search as memsearch;
use crate::memory::{self, AddOutcome, Edit, Entry, Memory, NewEntry};
use crate::staff::profile::Profile;
use chrono::NaiveDate;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::path::PathBuf;

/// `tools/list` 的返回项。
pub(crate) fn definitions() -> Value {
    json!([
        tool(
            "crew_profile",
            "Read this staff member's profile.toml and PROFILE.md.",
            no_args_schema(),
        ),
        tool(
            "crew_mem_list",
            "List the memories injected for the current project; all=true lists every entry.",
            json!({
                "type": "object",
                "properties": {
                    "all": { "type": "boolean", "default": false, "description": "Include expired entries and entries for other projects." }
                },
                "additionalProperties": false
            }),
        ),
        tool(
            "crew_mem_search",
            "Search your own memories by keyword; every word must appear for an entry to match (case-insensitive substring).",
            json!({
                "type": "object",
                "properties": {
                    "words": {
                        "type": "array",
                        "items": { "type": "string" },
                        "minItems": 1,
                        "description": "Search words; all of them must appear in the text."
                    },
                    "all": { "type": "boolean", "default": false, "description": "Also search retired and undone entries; results carry status." }
                },
                "required": ["words"],
                "additionalProperties": false
            }),
        ),
        tool(
            "crew_mem_get",
            "Get full memory entries by id; the same structure as crew_mem_list, for reading an entry you only saw in the index.",
            json!({
                "type": "object",
                "properties": {
                    "ids": {
                        "type": "array",
                        "items": { "type": "string" },
                        "minItems": 1,
                        "maxItems": 10,
                        "description": "Memory ids (4-character lowercase hex)."
                    }
                },
                "required": ["ids"],
                "additionalProperties": false
            }),
        ),
        tool(
            "crew_mem_add",
            "Add a memory entry and return the op id.",
            json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string", "description": "One line, at most 60 characters: when this memory applies and what to do." },
                    "text": { "type": "string", "description": "Details and why; up to 800 characters when the entry has a title." },
                    "project": { "type": "string", "description": "Inject only under this project path; omit for all projects." },
                    "until": { "type": "string", "description": "Last valid date, YYYY-MM-DD; omit for no expiry." },
                    "source": { "type": "string", "description": "Who recorded it and in what situation." },
                    "pinned": { "type": "boolean", "default": false, "description": "Staff cannot add or modify pinned entries." },
                    "not_same_as": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": format!(
                            "Ids of similar entries you checked and found to be a different thing; every candidate scoring at or above {} must be listed. At most {} are shown per attempt, so call again for the rest.",
                            memory::similar::CANDIDATE_THRESHOLD, memory::similar::MAX_CANDIDATES
                        )
                    }
                },
                "required": ["title", "text"],
                "additionalProperties": false
            }),
        ),
        tool(
            "crew_mem_update",
            "Change text, title, project, or until of a memory entry and return the op id; give at least one field.",
            json!({
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "4-character lowercase hex memory id." },
                    "text": { "type": "string", "description": "New text; omit to keep it." },
                    "title": { "type": "string", "description": "New one-line title; a title cannot be cleared once set." },
                    "project": { "type": "string", "description": "New project path; an empty string clears it." },
                    "until": { "type": "string", "description": "Last valid date, YYYY-MM-DD; an empty string clears it." }
                },
                "required": ["id"],
                "additionalProperties": false
            }),
        ),
        tool(
            "crew_mem_retire",
            "Retire (delete) a memory entry and return the op id; undo restores it.",
            json!({
                "type": "object",
                "properties": { "id": { "type": "string" } },
                "required": ["id"],
                "additionalProperties": false
            }),
        ),
        tool(
            "crew_mem_undo",
            "Undo a memory operation; without op, undo the most recent one not yet undone.",
            json!({
                "type": "object",
                "properties": {
                    "op": { "type": "string", "description": "Op id from memory.log; omit for the most recent one." }
                },
                "additionalProperties": false
            }),
        ),
        tool(
            "crew_mem_log",
            "Show the memory change log (the last 20 records by default; n=0 shows all).",
            json!({
                "type": "object",
                "properties": {
                    "n": { "type": "integer", "minimum": 0, "default": 20 }
                },
                "additionalProperties": false
            }),
        ),
        tool(
            "crew_handoff_write",
            "Write a handoff for the current project; when text contains a ## 交接 section, only that section is used, otherwise the whole plain text becomes the handoff.",
            json!({
                "type": "object",
                "properties": {
                    "text": { "type": "string", "description": "Handoff source text; `- 无` clears the handoff." }
                },
                "required": ["text"],
                "additionalProperties": false
            }),
        ),
    ])
}

fn tool(name: &str, description: &str, schema: Value) -> Value {
    json!({ "name": name, "description": description, "inputSchema": schema })
}

fn no_args_schema() -> Value {
    json!({ "type": "object", "properties": {}, "additionalProperties": false })
}

pub(crate) fn call(name: &str, args: Value, ctx: &Context) -> Result<String> {
    match name {
        "crew_profile" => profile(ctx, parse_args(args)?),
        "crew_mem_list" => mem_list(ctx, parse_args(args)?),
        "crew_mem_search" => mem_search(ctx, parse_args(args)?),
        "crew_mem_get" => mem_get(ctx, parse_args(args)?),
        "crew_mem_add" => mem_add(ctx, parse_args(args)?),
        "crew_mem_update" => mem_update(ctx, parse_args(args)?),
        "crew_mem_retire" => mem_retire(ctx, parse_args(args)?),
        "crew_mem_undo" => mem_undo(ctx, parse_args(args)?),
        "crew_mem_log" => mem_log(ctx, parse_args(args)?),
        "crew_handoff_write" => handoff_write(ctx, parse_args(args)?),
        _ => Err(Error::not_found(
            format!("unknown MCP tool {name:?}"),
            "run tools/list to see the supported tools",
        )),
    }
}

fn parse_args<T: DeserializeOwned>(args: Value) -> Result<T> {
    // `_meta` 是 MCP 保留字段，可能随 arguments 一起透传（例如客户端注入的进度
    // 信息）。它不是工具参数，先摘掉再按各工具的 schema 严格校验，避免
    // `deny_unknown_fields` 把合法请求当成参数错误。
    let args = match args {
        Value::Object(mut map) => {
            map.remove("_meta");
            Value::Object(map)
        }
        other => other,
    };
    serde_json::from_value(args).map_err(|e| {
        Error::invalid(
            format!("invalid MCP tool arguments: {e}"),
            "pass arguments as described by the inputSchema from tools/list; tools act on the current staff member only and take no staff argument",
        )
    })
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProfileArgs {}

fn profile(ctx: &Context, _args: ProfileArgs) -> Result<String> {
    let paths = ctx.home.staff(&ctx.staff);
    let profile = Profile::load(&paths.profile_toml())?;
    let profile_md = std::fs::read_to_string(paths.profile_md()).map_err(|e| {
        Error::io(
            "read",
            &paths.profile_md(),
            e,
            "check that PROFILE.md exists and is readable; if needed, regenerate it with crew hire",
        )
    })?;
    Ok(format!(
        "## profile.toml\n{}## PROFILE.md\n{}",
        profile.to_toml()?,
        profile_md.trim_end()
    ))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct MemListArgs {
    #[serde(default)]
    all: bool,
}

fn mem_list(ctx: &Context, args: MemListArgs) -> Result<String> {
    let memory = Memory::load(&ctx.home.staff(&ctx.staff).memory_toml())?;
    let today = memory::today();
    let injected: Vec<&str> = memory
        .for_injection(today, &ctx.project)
        .iter()
        .map(|entry| entry.id.as_str())
        .collect();
    let rows: Vec<Value> = memory
        .entries
        .iter()
        .filter(|entry| args.all || injected.contains(&entry.id.as_str()))
        .map(|entry| entry_json(entry, injected.contains(&entry.id.as_str())))
        .collect();
    to_pretty_json(&Value::Array(rows))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct MemSearchArgs {
    words: Vec<String>,
    #[serde(default)]
    all: bool,
}

fn mem_search(ctx: &Context, args: MemSearchArgs) -> Result<String> {
    let paths = ctx.home.staff(&ctx.staff);
    let memory = Memory::load(&paths.memory_toml())?;
    let log = Log::load(&paths.memory_log())?;
    let hits = memsearch::search(&memory, &log, &args.words, args.all);
    to_pretty_json(&crate::view::memory_search_json(&hits))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct MemGetArgs {
    ids: Vec<String>,
}

fn mem_get(ctx: &Context, args: MemGetArgs) -> Result<String> {
    if args.ids.is_empty() || args.ids.len() > 10 {
        return Err(Error::invalid(
            format!("crew_mem_get takes 1 to 10 ids, got {}", args.ids.len()),
            "pass the ids you saw in crew_mem_list or crew_mem_search",
        ));
    }
    let entries = memory::get(&ctx.home, &ctx.staff, &args.ids)?;
    let memory = Memory::load(&ctx.home.staff(&ctx.staff).memory_toml())?;
    let injected: Vec<&str> = memory
        .for_injection(memory::today(), &ctx.project)
        .iter()
        .map(|entry| entry.id.as_str())
        .collect();
    let rows: Vec<Value> = entries
        .iter()
        .map(|entry| entry_json(entry, injected.contains(&entry.id.as_str())))
        .collect();
    to_pretty_json(&Value::Array(rows))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct MemAddArgs {
    title: String,
    text: String,
    #[serde(default)]
    project: Option<String>,
    #[serde(default)]
    until: Option<String>,
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    pinned: bool,
    #[serde(default)]
    not_same_as: Vec<String>,
}

fn mem_add(ctx: &Context, args: MemAddArgs) -> Result<String> {
    let until = match args.until.as_deref() {
        Some(raw) => until_arg(raw)?,
        None => None,
    };
    let new = NewEntry {
        title: args.title,
        text: args.text,
        project: args.project.as_deref().map(absolute_project).transpose()?,
        source: args.source,
        created: memory::today(),
        until,
        pinned: args.pinned,
    };
    match memory::add(&ctx.home, &ctx.staff, &ctx.actor, new, &args.not_same_as)? {
        AddOutcome::Added(applied) => {
            rerender(ctx);
            to_pretty_json(&applied_json(&applied))
        }
        AddOutcome::Similar(candidates) => {
            let list = candidates
                .iter()
                .map(|c| {
                    format!(
                        "[{}] {} ({:.2})",
                        c.id,
                        c.title.as_deref().unwrap_or("(no title)"),
                        c.score
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            Err(Error::refused(
                format!("memory not added: these entries look like the same thing\n{list}"),
                "update one of them with crew_mem_update first; if this really is a different thing, call again with not_same_as listing their ids",
            ))
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct MemUpdateArgs {
    id: String,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    project: Option<String>,
    #[serde(default)]
    until: Option<String>,
}

fn mem_update(ctx: &Context, args: MemUpdateArgs) -> Result<String> {
    let edit = Edit {
        text: args.text,
        title: args.title,
        project: args.project.as_deref().map(project_arg).transpose()?,
        until: match args.until.as_deref() {
            Some(raw) => Some(until_arg(raw)?),
            None => None,
        },
        base: None,
    };
    let applied = memory::update_if(&ctx.home, &ctx.staff, &ctx.actor, &args.id, edit)?;
    rerender(ctx);
    to_pretty_json(&applied_json(&applied))
}

/// `project` 参数：空串表示清除（Q6），非空换成写入口径的绝对路径。
fn project_arg(raw: &str) -> Result<String> {
    if raw.trim().is_empty() {
        return Ok(String::new());
    }
    absolute_project(raw)
}

/// `until` 参数：空串表示清除（Q6）。
fn until_arg(raw: &str) -> Result<Option<NaiveDate>> {
    if raw.trim().is_empty() {
        return Ok(None);
    }
    parse_date(raw).map(Some)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct MemRetireArgs {
    id: String,
}

fn mem_retire(ctx: &Context, args: MemRetireArgs) -> Result<String> {
    let applied = memory::retire(&ctx.home, &ctx.staff, &ctx.actor, &args.id)?;
    rerender(ctx);
    to_pretty_json(&applied_json(&applied))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct MemUndoArgs {
    #[serde(default)]
    op: Option<String>,
}

fn mem_undo(ctx: &Context, args: MemUndoArgs) -> Result<String> {
    let applied = memlog::undo(&ctx.home, &ctx.staff, &ctx.actor, args.op.as_deref())?;
    rerender(ctx);
    to_pretty_json(&applied_json(&applied))
}

fn applied_json(applied: &memlog::Applied) -> Value {
    let entry = applied.entry.as_ref();
    json!({
        "op": applied.op,
        "action": applied.action,
        "id": applied.id,
        "title": entry.and_then(|entry| entry.title.as_deref()),
        "text": entry.map(|entry| entry.text.as_str()),
        "note": applied.note,
    })
}

fn to_pretty_json(value: &Value) -> Result<String> {
    serde_json::to_string_pretty(value).map_err(crate::view::json_error)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct MemLogArgs {
    #[serde(default = "default_log_n")]
    n: usize,
}

fn default_log_n() -> usize {
    20
}

fn mem_log(ctx: &Context, args: MemLogArgs) -> Result<String> {
    let log = Log::load(&ctx.home.staff(&ctx.staff).memory_log())?;
    for line in &log.bad_lines {
        eprintln!("crew: memory.log line {line} could not be parsed, skipped");
    }
    let undone = log.undone();
    let skip = if args.n == 0 {
        0
    } else {
        log.records.len().saturating_sub(args.n)
    };
    let mut rows = Vec::with_capacity(log.records.len() - skip);
    for record in &log.records[skip..] {
        let mut value = serde_json::to_value(record).map_err(|e| {
            Error::invalid(
                format!("failed to serialize the memory log: {e}"),
                crate::view::INTERNAL_HINT,
            )
        })?;
        if let Value::Object(map) = &mut value {
            map.insert(
                "undone".to_owned(),
                Value::Bool(undone.contains(record.op.as_str())),
            );
        }
        rows.push(value);
    }
    to_pretty_json(&Value::Array(rows))
}

/// `crew_mem_list` / `crew_mem_get` 的条目结构（与网页同一形状，多一个 `injected`）。
fn entry_json(entry: &Entry, injected: bool) -> Value {
    json!({
        "id": entry.id,
        "title": entry.title,
        "text": entry.text,
        "project": entry.project,
        "source": entry.source,
        "created": entry.created.to_string(),
        "until": entry.until.map(|date| date.to_string()),
        "pinned": entry.pinned,
        "injected": injected,
    })
}

fn parse_date(raw: &str) -> Result<NaiveDate> {
    NaiveDate::parse_from_str(raw, "%Y-%m-%d").map_err(|_| {
        Error::invalid(
            format!("until {raw:?} is not a date in YYYY-MM-DD format"),
            "use a date like 2026-12-31, or omit until",
        )
    })
}

/// 与 `crew mem --project` 保持一致：支持 `~/`，相对路径按当前目录转绝对路径，
/// 存在的目录在 git 仓库里时取主仓库根（规则在 `infra::project::root_for_write`）。
fn absolute_project(raw: &str) -> Result<String> {
    let expanded = match std::env::home_dir() {
        Some(home) => config::expand_home(raw, &home),
        None => PathBuf::from(raw),
    };
    Ok(crate::infra::project::root_for_write(&expanded)?
        .to_string_lossy()
        .into_owned())
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct HandoffWriteArgs {
    text: String,
}

fn handoff_write(ctx: &Context, args: HandoffWriteArgs) -> Result<String> {
    let written = handoff::save(&ctx.home, &ctx.staff, &ctx.project, &args.text)?;
    to_pretty_json(&json!({
        "project": ctx.project.key(),
        "path": written.path.as_ref().map(|path| path.display().to_string()),
        "prev": written.prev.as_ref().map(|path| path.display().to_string()),
        "chars": written.chars,
        "written": written.written,
        "cleared": written.cleared,
        "rotated": written.rotated,
    }))
}

/// 写入成功后重渲染 Commander 的预渲染提示（PLAN §4.20 第三步）；只对 commander 做事，
/// 警告写 stderr（stdout 只写协议消息）。
fn rerender(ctx: &Context) {
    for warning in commander_prompt::refresh(&ctx.home, &ctx.staff) {
        eprintln!("{warning}");
    }
}
