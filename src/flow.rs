//! 协作图（PLAN §4.16–§4.17）：`/api/flow/graph` 的组装。
//!
//! 纯组装，不调 hc：hc 的结果（`instances::with_tree` 的输出、`hc ls --json --all`、
//! `hc get` 的 label）由 `serve` 传进来。节点集合只由 [`node_set`] 算出，
//! 第二期的 `/api/flow/activity` 用同一个函数，两个接口的地址才能对上。

use crate::agent::AgentKind;
use crate::error::Result;
use crate::hc::{self, TerminalInfo};
use crate::profile::Profile;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};

/// 节点的种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    /// 不是 crew 启动的组头终端（例如 Commander）。
    Root,
    /// crew 实例（带 `crew=1` 的终端）。
    Staff,
}

impl NodeKind {
    pub fn as_str(self) -> &'static str {
        match self {
            NodeKind::Root => "root",
            NodeKind::Staff => "staff",
        }
    }
}

/// 协作图的一个节点。`terminal` 是 hc 对这个终端的原样记录：员工取自 `terminals[]`，
/// 根取自 `tree[].parent`（`present` 不为 `true` 时只有地址，其余字段为 `null`）。
#[derive(Debug, Clone, PartialEq)]
pub struct NodeRef {
    pub address: String,
    pub kind: NodeKind,
    pub parent: Option<String>,
    pub cycle: bool,
    /// 员工恒为 `Some(true)`；根照 §4.8：全量列表拿不到时为 `None`。
    pub present: Option<bool>,
    pub terminal: Value,
}

/// 把 `instances::with_tree` 的结果展平成节点：按树的顺序，每组先放组头（有地址时），
/// 再按先序放员工。父子关系、组头、`present`、断环都沿用 `instances::tree`，这里不重算。
pub fn node_set(instances: &Value) -> Vec<NodeRef> {
    let terminals: HashMap<&str, &Value> = list(instances, "terminals")
        .iter()
        .filter_map(|t| str_field(t, "address").map(|a| (a, t)))
        .collect();
    let mut out = Vec::new();
    for group in list(instances, "tree") {
        let header = group.get("parent").filter(|p| !p.is_null());
        let root = header.and_then(|h| str_field(h, "address"));
        if let (Some(header), Some(address)) = (header, root) {
            out.push(NodeRef {
                address: address.to_owned(),
                kind: NodeKind::Root,
                parent: None,
                cycle: false,
                present: header.get("present").and_then(Value::as_bool),
                terminal: header.clone(),
            });
        }
        for child in list(group, "children") {
            push_staff(child, root, &terminals, &mut out);
        }
    }
    out
}

fn push_staff(
    node: &Value,
    parent: Option<&str>,
    terminals: &HashMap<&str, &Value>,
    out: &mut Vec<NodeRef>,
) {
    let Some(address) = str_field(node, "address") else {
        return;
    };
    let cycle = node.get("cycle").and_then(Value::as_bool).unwrap_or(false);
    out.push(NodeRef {
        address: address.to_owned(),
        kind: NodeKind::Staff,
        // 断环的节点在 tree 里归入 null 组，parent 本来就是 None；这里再保险一次。
        parent: parent.filter(|_| !cycle).map(str::to_owned),
        cycle,
        present: Some(true),
        terminal: terminals.get(address).map_or(Value::Null, |t| (*t).clone()),
    });
    for child in list(node, "children") {
        push_staff(child, Some(address), terminals, out);
    }
}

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
fn others(nodes: &[NodeRef], all: &Value) -> Value {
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

fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn str_field<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}

fn text(value: &Value, key: &str) -> Value {
    str_field(value, key).map_or(Value::Null, |s| Value::String(s.to_owned()))
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::Error;
    use crate::instances;

    fn profile(text: &str) -> Profile {
        Profile::parse_with_home(text, None).unwrap()
    }

    fn info(address: &str, staff: Option<&str>) -> TerminalInfo {
        let labels = staff.map(|s| json!({ "crew": "1", "crew.staff": s }));
        serde_json::from_value(json!({ "address": address, "labels": labels })).unwrap()
    }

    fn fill(cache: &mut LabelCache, instances: &Value, staff: &[(&str, &str)]) {
        let map: HashMap<&str, &str> = staff.iter().copied().collect();
        cache.fill(&node_set(instances), |addr| match map.get(addr) {
            Some(s) => Ok(info(addr, Some(s))),
            None => Err(Error::external("no such terminal", "test")),
        });
    }

    fn without_time(mut graph: Value) -> Value {
        assert!(graph["generated_ms"].as_i64().is_some_and(|t| t > 0));
        graph.as_object_mut().unwrap().remove("generated_ms");
        graph
    }

    fn crew_term(address: &str, name: &str, parent: Option<&str>, status: &str) -> Value {
        json!({ "address": address, "name": name, "parent": parent, "agent": "pi",
                "state": "live", "status": status, "where": "crew-rs / Leader" })
    }

    #[test]
    fn graph_staff_from_label_not_instance_name() {
        // 实例名像别的员工（architect-…），label 说它是 senior-be：以 label 为准。
        let crew = json!({ "terminals": [crew_term("t14m", "architect-flow", None, "working")] });
        let inst = instances::with_tree(crew, None);
        let mut cache = LabelCache::new();
        fill(&mut cache, &inst, &[("t14m", "senior-be")]);
        let profiles = [
            profile(
                "name = \"senior-be\"\ntitle = \"高级后端\"\nagent = \"pi\"\nscope = \"global\"\n",
            ),
            profile(
                "name = \"architect\"\ntitle = \"架构师\"\nagent = \"pi\"\nscope = \"global\"\n",
            ),
        ];
        let g = graph(&inst, None, &mut cache, &profiles);
        assert_eq!(g["nodes"][0]["staff"], "senior-be");
        assert_eq!(g["nodes"][0]["title"], "高级后端");
    }

    #[test]
    fn graph_model_from_profile_regardless_of_project_scope() {
        let crew = json!({ "terminals": [crew_term("t1", "fe-x", None, "idle")] });
        let inst = instances::with_tree(crew, None);
        let mut cache = LabelCache::new();
        fill(&mut cache, &inst, &[("t1", "fe")]);
        let profiles = [profile(
            "name = \"fe\"\ntitle = \"前端\"\nagent = \"claude\"\nmodel = \"claude-opus-5-5\"\nscope = \"project\"\nprojects = [\"/somewhere/else\"]\n",
        )];
        let g = graph(&inst, None, &mut cache, &profiles);
        assert_eq!(g["nodes"][0]["model"], "claude-opus-5-5");
        assert_eq!(g["nodes"][0]["title"], "前端");
    }

    #[test]
    fn graph_missing_profile_keeps_staff_null_title() {
        let crew = json!({ "terminals": [
            crew_term("t1", "gone-x", None, "idle"),
            crew_term("t2", "nolabel-x", None, "idle"),
        ] });
        let inst = instances::with_tree(crew, None);
        let mut cache = LabelCache::new();
        // t1 的员工已归档（没有 profile）；t2 的 hc get 失败。
        fill(&mut cache, &inst, &[("t1", "gone")]);
        let profiles = [profile(
            "name = \"other\"\ntitle = \"别人\"\nagent = \"pi\"\nmodel = \"m\"\nscope = \"global\"\n",
        )];
        let g = graph(&inst, None, &mut cache, &profiles);
        assert_eq!(g["nodes"][0]["staff"], "gone");
        assert_eq!(g["nodes"][0]["title"], Value::Null);
        assert_eq!(g["nodes"][0]["model"], Value::Null);
        assert_eq!(g["nodes"][1]["staff"], Value::Null);
        assert_eq!(g["nodes"][1]["title"], Value::Null);
    }

    #[test]
    fn graph_flattens_instances_tree_with_cycle_flag() {
        let crew = json!({ "terminals": [
            crew_term("t3", "c", Some("t2"), "idle"),
            crew_term("t2", "b", Some("t0"), "working"),
            crew_term("t5", "x", Some("t6"), "idle"),
            crew_term("t6", "y", Some("t5"), "done"),
            crew_term("t7", "z", Some("t9"), "blocked"),
        ] });
        let mut all = crew.clone();
        all["terminals"].as_array_mut().unwrap().push(json!(
            { "address": "t0", "agent": "zsh", "state": "live", "where": "crew-rs / 1" }
        ));
        let inst = instances::with_tree(crew, Some(&all));
        let mut cache = LabelCache::new();
        let g = without_time(graph(&inst, Some(&all), &mut cache, &[]));
        let brief: Vec<Value> = g["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| {
                json!([
                    n["address"],
                    n["kind"],
                    n["parent"],
                    n["present"],
                    n["cycle"]
                ])
            })
            .collect();
        assert_eq!(
            brief,
            vec![
                json!(["t0", "root", null, true, false]),
                json!(["t2", "staff", "t0", true, false]),
                json!(["t3", "staff", "t2", true, false]),
                json!(["t5", "staff", null, true, true]),
                json!(["t6", "staff", "t5", true, false]),
                json!(["t9", "root", null, false, false]),
                json!(["t7", "staff", "t9", true, false]),
            ]
        );
        // 不在场的根：除地址以外的终端字段都是 null。
        assert_eq!(
            g["nodes"][5],
            json!({ "address": "t9", "kind": "root", "parent": null, "present": false, "cycle": false,
                    "name": null, "where": null, "agent": null, "state": null, "status": null,
                    "staff": null, "title": null, "model": null })
        );
        assert_eq!(g["nodes"][0]["agent"], "zsh");
    }

    #[test]
    fn others_flags_agent_without_crew_label() {
        let crew = json!({ "terminals": [crew_term("t14m", "a", Some("t12j"), "working")] });
        let mut all = crew.clone();
        for t in [
            json!({ "address": "t12j", "agent": "pi", "state": "live", "where": "crew-rs / Leader" }),
            json!({ "address": "t20a", "parent": "t14m", "name": "dev-server", "agent": "zsh", "state": "live", "where": "crew-rs / 3" }),
            json!({ "address": "t21b", "parent": "t14m", "agent": "claude", "state": "live", "where": "crew-rs / 4" }),
            json!({ "address": "t22c", "parent": "t12j", "agent": "codex", "state": "live" }),
            // 已结束的、父不是节点的、远端的都不列。
            json!({ "address": "t23d", "parent": "t14m", "agent": "pi", "state": "finished" }),
            json!({ "address": "t24e", "parent": "t99", "agent": "pi", "state": "live" }),
            json!({ "address": "wsl/t1", "parent": "t14m", "agent": "pi", "state": "live" }),
        ] {
            all["terminals"].as_array_mut().unwrap().push(t);
        }
        let inst = instances::with_tree(crew, Some(&all));
        let g = graph(&inst, Some(&all), &mut LabelCache::new(), &[]);
        assert_eq!(
            g["others"],
            json!([
                { "address": "t20a", "parent": "t14m", "kind": "terminal", "name": "dev-server", "agent": "zsh", "state": "live", "where": "crew-rs / 3" },
                { "address": "t21b", "parent": "t14m", "kind": "agent_not_crew", "name": null, "agent": "claude", "state": "live", "where": "crew-rs / 4" },
                { "address": "t22c", "parent": "t12j", "kind": "agent_not_crew", "name": null, "agent": "codex", "state": "live", "where": null },
            ])
        );
        // 全量列表拿不到：others 未知。
        let g = graph(&inst, None, &mut LabelCache::new(), &[]);
        assert_eq!(g["others"], Value::Null);
    }

    #[test]
    fn labels_cached_per_address() {
        let two = json!({ "terminals": [
            crew_term("t1", "a", None, "idle"),
            crew_term("t2", "b", None, "idle"),
        ] });
        let inst = instances::with_tree(two, None);
        let mut cache = LabelCache::new();
        let mut calls = Vec::new();
        // 第一次：t1 成功，t2 失败（不缓存）。
        cache.fill(&node_set(&inst), |a| {
            calls.push(a.to_owned());
            if a == "t1" {
                Ok(info(a, Some("x")))
            } else {
                Err(Error::external("down", "retry"))
            }
        });
        // 第二次：只重试 t2。
        cache.fill(&node_set(&inst), |a| {
            calls.push(a.to_owned());
            Ok(info(a, Some("y")))
        });
        assert_eq!(calls, ["t1", "t2", "t2"]);
        assert_eq!(
            cache.get("t1").and_then(|i| i.label("crew.staff")),
            Some("x")
        );
        assert_eq!(
            cache.get("t2").and_then(|i| i.label("crew.staff")),
            Some("y")
        );
        // t2 从 hc ls 里消失：graph 删掉它的缓存。
        let one = instances::with_tree(
            json!({ "terminals": [crew_term("t1", "a", None, "idle")] }),
            None,
        );
        graph(&one, None, &mut cache, &[]);
        assert_eq!(cache.len(), 1);
        assert!(cache.get("t2").is_none());
        // 根节点不问 hc get。
        let rooted = instances::with_tree(
            json!({ "terminals": [crew_term("t1", "a", Some("t0"), "idle")] }),
            None,
        );
        let mut asked = Vec::new();
        LabelCache::new().fill(&node_set(&rooted), |a| {
            asked.push(a.to_owned());
            Ok(info(a, None))
        });
        assert_eq!(asked, ["t1"]);
    }
}
