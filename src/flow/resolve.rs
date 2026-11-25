//! 连边与动态：Resolver/edges/activity_items

use super::activity::{State, parse_ok};
use super::nodes::NodeRef;
use super::reader::ItemKind;
use super::{list, str_field};
use crate::hc::{self};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};

/// 把命令里的目标原文（`t7`、终端名、`machine/t7`）解析成本机地址。
pub(super) struct Resolver {
    addresses: HashSet<String>,
    /// 名字 → 地址；同名多个时为 `None`（不猜）。
    names: HashMap<String, Option<String>>,
}

impl Resolver {
    pub(super) fn new(nodes: &[NodeRef], all: Option<&Value>) -> Self {
        let mut addresses = HashSet::new();
        let mut named: HashMap<String, HashSet<String>> = HashMap::new();
        let terminals = nodes
            .iter()
            .map(|n| &n.terminal)
            .chain(all.map(|a| list(a, "terminals")).unwrap_or(&[]));
        for node in nodes {
            addresses.insert(node.address.clone());
        }
        for t in terminals {
            let Some(address) = str_field(t, "address") else {
                continue;
            };
            addresses.insert(address.to_owned());
            if let Some(name) = str_field(t, "name") {
                named
                    .entry(name.to_owned())
                    .or_default()
                    .insert(address.to_owned());
            }
        }
        let names = named
            .into_iter()
            .map(|(name, set)| {
                let unique = (set.len() == 1).then(|| set.into_iter().next()).flatten();
                (name, unique)
            })
            .collect();
        Resolver { addresses, names }
    }

    fn resolve(&self, target: &str) -> Option<String> {
        if hc::is_remote_address(target) {
            return None;
        }
        if self.addresses.contains(target) {
            return Some(target.to_owned());
        }
        self.names.get(target).cloned().flatten()
    }
}

/// 消息连线（PLAN §4.17「edges」）：发送方解析正常时只用它的 send，否则用接收方的 recv，
/// 同一条消息不重复计数。
pub(super) fn edges(nodes: &[NodeRef], state: &State, resolver: &Resolver) -> Value {
    let in_graph: HashSet<&str> = nodes.iter().map(|n| n.address.as_str()).collect();
    let sender_ok = |address: &str| state.nodes.get(address).is_some_and(parse_ok);
    let mut found: BTreeMap<(String, String), (u64, i64, &'static str)> = BTreeMap::new();
    let mut add = |from: String, to: String, count: u64, last: i64, seen_by: &'static str| {
        let edge = found.entry((from, to)).or_insert((0, last, seen_by));
        edge.0 += count;
        edge.1 = edge.1.max(last);
    };
    for node in nodes {
        let Some(entry) = state.nodes.get(&node.address) else {
            continue;
        };
        let Some(file) = &entry.file else {
            continue;
        };
        if parse_ok(entry) {
            for (target, (count, last)) in &file.sends {
                if let Some(to) = resolver
                    .resolve(target)
                    .filter(|a| in_graph.contains(a.as_str()))
                {
                    add(node.address.clone(), to, *count, *last, "sender");
                }
            }
        }
        if entry.error.is_none() {
            for (source, (count, last)) in &file.recvs {
                if let Some(from) = resolver
                    .resolve(source)
                    .filter(|a| in_graph.contains(a.as_str()) && !sender_ok(a))
                {
                    add(from, node.address.clone(), *count, *last, "receiver");
                }
            }
        }
    }
    Value::Array(
        found
            .into_iter()
            .map(|((from, to), (count, last, seen_by))| {
                json!({ "from": from, "to": to, "count": count, "last_ms": last, "seen_by": seen_by })
            })
            .collect(),
    )
}

/// 活动日志：时间倒序，全局最多 `global` 条（每节点的上限在读的时候就截了）。
pub(super) fn activity_items(
    nodes: &[NodeRef],
    state: &State,
    resolver: &Resolver,
    global: usize,
) -> Value {
    let mut items: Vec<(i64, Value)> = Vec::new();
    for node in nodes {
        let Some(file) = state.nodes.get(&node.address).and_then(|e| e.file.as_ref()) else {
            continue;
        };
        for item in file.activity.iter().rev() {
            let mut row = json!({ "address": node.address, "ts_ms": item.ts_ms });
            let extra = match &item.kind {
                ItemKind::Tool { tool, hint } => {
                    json!({ "kind": "tool", "tool": tool, "hint": hint })
                }
                ItemKind::Send { to } => {
                    json!({ "kind": "send", "to": to, "to_address": resolver.resolve(to) })
                }
                ItemKind::Recv { from } => json!({ "kind": "recv", "from": from }),
            };
            if let (Some(row), Value::Object(extra)) = (row.as_object_mut(), extra) {
                row.extend(extra);
                row.insert("repeat".into(), json!(item.repeat));
            }
            items.push((item.ts_ms, row));
        }
    }
    // 稳定排序：同一时间按节点顺序、节点内新的在前。
    items.sort_by_key(|(ts, _)| std::cmp::Reverse(*ts));
    items.truncate(global);
    Value::Array(items.into_iter().map(|(_, row)| row).collect())
}
