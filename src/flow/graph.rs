//! 图接口：graph()/node_json/others

use super::nodes::{NodeKind, NodeRef, node_set};
use super::{list, now_ms, str_field, text};
use crate::agent::Agent;
use crate::hc::{self, LabelCache};
use crate::staff::profile::Profile;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};

/// `/api/flow/graph` 的 JSON（PLAN §4.16）。`all` 为 `None` 表示 `hc ls --json --all` 失败，
/// `others` 为 `null`。`labels` 里不在节点集合中的地址会被删掉。
pub fn graph(
    instances: &Value,
    all: Option<&Value>,
    labels: &mut LabelCache,
    profiles: &[Profile],
) -> Value {
    let nodes = node_set(instances);
    let live: HashSet<&str> = nodes.iter().map(|n| n.address.as_str()).collect();
    labels.retain(|address| live.contains(address));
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
        NodeKind::Staff => labels.staff(&node.address),
        NodeKind::Root => staff_of_root(node, labels),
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
    // 显示名（`crew alias` 写的 `crew.alias`，PLAN §4.8）：界面优先显示它，没有时用 `name`。
    // 值来自 `instances::with_relations` 每轮现问的 `hc get`（写在终端对象上），不另缓存。
    map.insert("alias".into(), text(&node.terminal, "alias"));
    // 工作时长（PLAN §4.38）：`instances::with_work` 写在终端对象上，照抄；没有时是 `null`。
    map.insert(
        "work".into(),
        node.terminal.get("work").cloned().unwrap_or(Value::Null),
    );
    // 完成 / 空闲（PLAN §4.8）：hc 的 `turn` 与已读标签 `herdr.seen`，照抄终端对象，和左栏同一份。
    for key in ["turn", "seen_turn"] {
        let number = node.terminal.get(key).filter(|v| v.is_u64()).cloned();
        map.insert(key.into(), number.unwrap_or(Value::Null));
    }
    map.insert(
        "title".into(),
        json!(profile.map(|p| p.title.as_str()).filter(|t| !t.is_empty())),
    );
    map.insert(
        "model".into(),
        json!(profile.and_then(|p| p.model.as_deref())),
    );
    // 汇报关系与「在干什么」（PLAN §4.33）：`instances::with_relations` 写在终端对象上，这里展平。
    // 前端按 `reports_to` 连线，`null`（没有汇报标签）不连。
    let reports_to = node.terminal.get("reports_to").filter(|r| !r.is_null());
    map.insert("doing".into(), text(&node.terminal, "doing"));
    map.insert(
        "reports_to".into(),
        reports_to.map_or(Value::Null, |r| text(r, "address")),
    );
    map.insert(
        "report_source".into(),
        reports_to.map_or(Value::Null, |r| text(r, "source")),
    );
    Value::Object(map)
}

/// 根节点显示的员工名（PLAN §4.8）。员工节点恒取 label；根节点只认两种情况：没有终端名
/// （前台 `crew run` 的终端，hc 不能改名），或网页新开的 shell 里认领仍然有效（`Claim::Live`）
/// ——后者的名字是 `shell-<n>`，按终端名显示会让员工顶掉 shell 的名字。
fn staff_of_root<'a>(node: &NodeRef, labels: &'a LabelCache) -> Option<&'a str> {
    let staff = labels.staff(&node.address)?;
    let named = str_field(&node.terminal, "name").is_some();
    let claimed = labels
        .get(&node.address)
        .is_some_and(|info| info.claim() == hc::Claim::Live);
    if named && !claimed { None } else { Some(staff) }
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
            let agent_like = str_field(t, "agent").and_then(Agent::from_hc_agent);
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
