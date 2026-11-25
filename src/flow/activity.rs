//! activity 接口：State/Limits/activity()/read_node/session_json

use super::graph::LabelCache;
use super::locate::{Location, locate};
use super::nodes::{NodeRef, node_set};
use super::reader::FileState;
use super::resolve::{Resolver, activity_items, edges};
use super::str_field;
use crate::agent::AgentKind;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::Path;

// ---------------------------------------------------------------------------
// 第二期：`/api/flow/activity`（PLAN §4.17，DESIGN 第 20 条）
//
// 只读会话文件，不取正文，不写任何文件：读到哪、计数和最近活动只存在 `State` 里，
// `crew serve` 重启就从尾部重来。各 agent 的格式在 `agent::transcript`，这里只管
// 定位、偏移、计数、折叠和组装 JSON。

pub(super) const MIB: u64 = 1 << 20;

/// 读文件的上限（PLAN §4.17「性能上限」）。测试用小值构造。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// 第一次只读尾部这么多。
    pub first_tail: u64,
    /// 每个文件每次最多读这么多。
    pub per_file: u64,
    /// 每次请求所有文件合计最多读这么多。
    pub per_request: u64,
    /// 一次追加超过这么多就跳到尾部这么多。
    pub jump: u64,
    /// 找 cwd、版本时每个文件最多读的头部。
    pub head: u64,
    /// 定位不到的节点隔多久重试。
    pub retry_ms: i64,
    pub per_node: usize,
    pub global: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            first_tail: 2 * MIB,
            per_file: MIB,
            per_request: 8 * MIB,
            jump: 2 * MIB,
            head: 64 * 1024,
            retry_ms: 60_000,
            per_node: 50,
            global: 200,
        }
    }
}

/// `crew serve` 进程里的全部 activity 状态，按节点地址。
#[derive(Debug, Default)]
pub struct State {
    limits: Limits,
    pub(super) nodes: HashMap<String, NodeState>,
}

impl State {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_limits(limits: Limits) -> Self {
        State {
            limits,
            nodes: HashMap::new(),
        }
    }
}

#[derive(Debug)]
pub(super) struct NodeState {
    pub(super) agent: AgentKind,
    pub(super) location: Option<Location>,
    pub(super) file: Option<FileState>,
    /// 最近一次读文件的错误（`error`、`hint`）；读成功就清掉。
    pub(super) error: Option<(String, String)>,
}

/// 组装 activity 时用到的 hc 结果。
pub struct ActivityInput<'a> {
    /// `instances::with_tree` 的结果（同 graph）。
    pub instances: &'a Value,
    /// `hc ls --json --all`；失败为 `None`。
    pub all: Option<&'a Value>,
    pub labels: &'a mut LabelCache,
    /// agent 会话目录所在的用户 home；拿不到为 `None`。
    pub user_home: Option<&'a Path>,
    pub now_ms: i64,
}

/// `/api/flow/activity` 的 JSON（PLAN §4.17）。只读文件，不调 hc。
pub fn activity(state: &mut State, input: ActivityInput<'_>) -> Value {
    let nodes = node_set(input.instances);
    input.labels.retain(&nodes);
    let live: HashSet<&str> = nodes.iter().map(|n| n.address.as_str()).collect();
    state
        .nodes
        .retain(|address, _| live.contains(address.as_str()));
    let limits = state.limits;
    let mut budget = limits.per_request;
    let mut sessions = Vec::new();
    for node in &nodes {
        let agent_name = str_field(&node.terminal, "agent");
        let Some(agent) = agent_name.and_then(AgentKind::from_hc_agent) else {
            state.nodes.remove(&node.address);
            sessions.push(session_json(
                node,
                agent_name,
                None,
                json!({ "status": "unsupported" }),
            ));
            continue;
        };
        let entry = state
            .nodes
            .entry(node.address.clone())
            .or_insert_with(|| NodeState {
                agent,
                location: None,
                file: None,
                error: None,
            });
        if entry.agent != agent {
            *entry = NodeState {
                agent,
                location: None,
                file: None,
                error: None,
            };
        }
        let relocate = match &entry.location {
            None => true,
            Some(Location::None { at_ms, .. }) => input.now_ms - at_ms >= limits.retry_ms,
            Some(Location::Found { .. }) => false,
        };
        if relocate {
            let info = input.labels.get(&node.address);
            entry.location = Some(locate(agent, node, info, &input, &limits));
        }
        read_node(entry, &limits, &mut budget);
        let parse = parse_json(entry);
        sessions.push(session_json(node, agent_name, Some(&*entry), parse));
    }
    let resolver = Resolver::new(&nodes, input.all);
    json!({
        "generated_ms": input.now_ms,
        "sessions": sessions,
        "edges": edges(&nodes, state, &resolver),
        "activity": activity_items(&nodes, state, &resolver, limits.global),
    })
}

fn read_node(entry: &mut NodeState, limits: &Limits, budget: &mut u64) {
    let Some(Location::Found { file, .. }) = &entry.location else {
        entry.file = None;
        entry.error = None;
        return;
    };
    if entry.file.as_ref().is_none_or(|f| &f.path != file) {
        entry.file = Some(FileState::new(file.clone()));
    }
    let Some(state) = entry.file.as_mut() else {
        return;
    };
    match state.read(entry.agent, limits, budget) {
        Ok(()) => entry.error = None,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            // 会话文件被删：下次请求重新定位（不等 60 秒）。
            entry.location = Some(Location::None {
                hint: format!(
                    "session file {} disappeared; it will be located again on the next request",
                    state.path.display()
                ),
                at_ms: i64::MIN / 2,
            });
            entry.file = None;
            entry.error = None;
        }
        Err(e) => {
            entry.error = Some((
                format!("failed to read session file {}: {e}", state.path.display()),
                "check that crew serve can read this file; other nodes are not affected".to_owned(),
            ));
        }
    }
}

/// 节点的解析状态：`ok` 时发送方的 `send` 可信（边的去重规则）。
pub(super) fn parse_ok(entry: &NodeState) -> bool {
    entry.error.is_none() && entry.file.as_ref().is_some_and(|f| !f.format_changed())
}

fn parse_json(entry: &NodeState) -> Value {
    if let Some((error, hint)) = &entry.error {
        return json!({ "status": "error", "error": error, "hint": hint });
    }
    match (&entry.location, &entry.file) {
        (Some(Location::Found { .. }), Some(file)) => match &file.check {
            Some(check) if check.changed => json!({
                "status": "format_changed",
                "format": file.format,
                "missing": check.missing,
                "bad_rows": check.bad_rows,
                "rows": check.rows,
            }),
            _ => json!({
                "status": "ok",
                "format": file.format,
                "read_bytes": file.read_bytes,
                "skipped_bytes": file.skipped_bytes,
            }),
        },
        (Some(Location::None { hint, .. }), _) => json!({ "status": "not_located", "hint": hint }),
        _ => {
            json!({ "status": "not_located", "hint": "not located yet; it will be retried on the next request" })
        }
    }
}

fn session_json(
    node: &NodeRef,
    agent: Option<&str>,
    entry: Option<&NodeState>,
    parse: Value,
) -> Value {
    let found = entry.and_then(|e| match &e.location {
        Some(Location::Found { file, matched, by }) => Some((file, *matched, *by)),
        _ => None,
    });
    let session = match found {
        Some((file, matched, by)) => {
            json!({ "match": matched, "by": by, "file": file.display().to_string() })
        }
        None => json!({ "match": "none", "by": null, "file": null }),
    };
    json!({
        "address": node.address,
        "agent": agent,
        "model": entry.and_then(|e| e.file.as_ref()).and_then(|f| f.model.as_deref()),
        "session": session,
        "parse": parse,
    })
}
