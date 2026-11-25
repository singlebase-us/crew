//! 图接口：graph()/node_json/others

use super::nodes::{NodeKind, NodeRef, node_set};
use super::{list, now_ms, str_field, text};
use crate::agent::AgentKind;
use crate::error::Result;
use crate::hc::{self, TerminalInfo};
use crate::staff::profile::Profile;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};

/// `hc get` 的结果按地址缓存在 `crew serve` 进程内存里：hc 不会改已有终端的 label，
/// 所以终端存在期间只问一次。`hc get` 失败的不缓存，下次请求重试。
#[derive(Debug, Default)]
pub struct LabelCache {
    map: HashMap<String, TerminalInfo>,
}

impl LabelCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, address: &str) -> Option<&TerminalInfo> {
        self.map.get(address)
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// 给 `nodes` 里还没缓存的员工节点调 `fetch`（serve 传 `hc::get_terminal`）。
    /// 失败的这次跳过，不缓存。
    pub fn fill(&mut self, nodes: &[NodeRef], mut fetch: impl FnMut(&str) -> Result<TerminalInfo>) {
        for node in nodes.iter().filter(|n| n.kind == NodeKind::Staff) {
            if self.map.contains_key(&node.address) {
                continue;
            }
            if let Ok(info) = fetch(&node.address) {
                self.map.insert(node.address.clone(), info);
            }
        }
    }

    /// 同 [`LabelCache::fill`]，另外也给在岗的根调：activity 要用根的 cwd 和创建时间猜会话
    /// （PLAN §4.17 定位第 3 步）。
    pub fn fill_present(
        &mut self,
        nodes: &[NodeRef],
        mut fetch: impl FnMut(&str) -> Result<TerminalInfo>,
    ) {
        for node in nodes
            .iter()
            .filter(|n| n.kind == NodeKind::Staff || n.present == Some(true))
        {
            if self.map.contains_key(&node.address) {
                continue;
            }
            if let Ok(info) = fetch(&node.address) {
                self.map.insert(node.address.clone(), info);
            }
        }
    }

    /// 删掉已经不在节点集合里的终端（从 `hc ls` 消失了）。
    pub fn retain(&mut self, nodes: &[NodeRef]) {
        let live: HashSet<&str> = nodes.iter().map(|n| n.address.as_str()).collect();
        self.map
            .retain(|address, _| live.contains(address.as_str()));
    }
}

/// `/api/flow/graph` 的 JSON（PLAN §4.16）。`all` 为 `None` 表示 `hc ls --json --all` 失败，
/// `others` 为 `null`。`labels` 里不在节点集合中的地址会被删掉。
pub fn graph(
    instances: &Value,
    all: Option<&Value>,
    labels: &mut LabelCache,
    profiles: &[Profile],
) -> Value {
    let nodes = node_set(instances);
    labels.retain(&nodes);
    let by_name: HashMap<&str, &Profile> = profiles.iter().map(|p| (p.name.as_str(), p)).collect();
    let node_json: Vec<Value> = nodes
        .iter()
        .map(|n| node_json(n, labels, &by_name))
        .collect();
    let others = all.map_or(Value::Null, |all| others(&nodes, all));
    json!({
        "generated_ms": now_ms(),
        "nodes": node_json,
        "others": others,
    })
}

fn node_json(node: &NodeRef, labels: &LabelCache, profiles: &HashMap<&str, &Profile>) -> Value {
    let staff = match node.kind {
        NodeKind::Staff => labels
            .get(&node.address)
            .and_then(|info| info.label("crew.staff"))
            .filter(|s| !s.is_empty()),
        NodeKind::Root => None,
    };
    let profile = staff.and_then(|s| profiles.get(s).copied());
    let mut map = Map::new();
    map.insert("address".into(), json!(node.address));
    map.insert("kind".into(), json!(node.kind.as_str()));
    map.insert("parent".into(), json!(node.parent));
    map.insert("present".into(), json!(node.present));
    map.insert("cycle".into(), json!(node.cycle));
    for key in ["name", "where", "agent", "state", "status"] {
        map.insert(key.into(), text(&node.terminal, key));
    }
    map.insert("staff".into(), json!(staff));
    map.insert(
        "title".into(),
        json!(profile.map(|p| p.title.as_str()).filter(|t| !t.is_empty())),
    );
    map.insert(
        "model".into(),
        json!(profile.and_then(|p| p.model.as_deref())),
    );
    Value::Object(map)
}

/// 挂在节点下、本身不是节点的 live 终端。
pub(super) fn others(nodes: &[NodeRef], all: &Value) -> Value {
    let addresses: HashSet<&str> = nodes.iter().map(|n| n.address.as_str()).collect();
    let rows = list(all, "terminals")
        .iter()
        .filter(|t| str_field(t, "state") == Some("live"))
        .filter_map(|t| {
            let address = str_field(t, "address")?;
            let parent = str_field(t, "parent")?;
            if addresses.contains(address)
                || !addresses.contains(parent)
                || hc::is_remote_address(address)
            {
                return None;
            }
            let agent_like = str_field(t, "agent").and_then(AgentKind::from_hc_agent);
            let kind = if agent_like.is_some() {
                "agent_not_crew"
            } else {
                "terminal"
            };
            Some(json!({
                "address": address,
                "parent": parent,
                "kind": kind,
                "name": text(t, "name"),
                "agent": text(t, "agent"),
                "state": text(t, "state"),
                "where": text(t, "where"),
            }))
        })
        .collect();
    Value::Array(rows)
}
