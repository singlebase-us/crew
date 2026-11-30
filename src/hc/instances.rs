//! 在岗实例的父子树（PLAN §4.8）。
//!
//! hc 只给出每个终端的 `parent` 地址；这里把 crew 实例按父子关系组装成树，
//! 父不是 crew 实例时按父终端分组。组装是纯函数，hc 调用都在 `crate::hc`。

use crate::error::{Error, Result};
use crate::hc;
use serde_json::{Map, Value, json};
use std::collections::HashMap;

/// `/api/instances` 的结果：`hc ls --json --label crew=1` 的输出去掉远端终端
/// （[`hc::is_remote_address`]），其余字段原样保留，另加 `tree`。
///
/// 第二次调用（`hc ls --json --all`，给非 crew 父终端找名字）失败时不报错，
/// 组头只剩地址、`present` 为 `null`，因为树本身只依赖第一次调用。
pub fn list() -> Result<Value> {
    let crew = hc::list_crew_instances()?;
    let all = hc::list_all_terminals().ok();
    Ok(with_tree(crew, all.as_ref()))
}

/// 去掉 `crew` 里的远端终端，再加上 `tree` 字段，其余字段原样保留。
pub fn with_tree(mut crew: Value, all: Option<&Value>) -> Value {
    if let Some(terms) = crew.get_mut("terminals").and_then(Value::as_array_mut) {
        terms.retain(|t| !str_field(t, "address").is_some_and(hc::is_remote_address));
    }
    let tree = tree(&crew, all);
    if let Value::Object(map) = &mut crew {
        map.insert("tree".to_owned(), tree);
    }
    crew
}

/// 网页右键「退出」（DESIGN 第 12 条）：只结束网页左栏列得出的本机终端——crew 实例
/// （`hc ls --label crew=1` 里的本机终端），或某个这样的实例的 `parent`（组头，通常是 Commander）。
/// 别的终端（用户自己的 shell、没被员工引用的终端）都拒绝，网页不能用来结束任意终端。
///
/// 判断用的是此刻的 `hc ls`，和左栏同一来源；不在里面时再查 `hc ls --all` 分出「没有这个终端」
/// （404）和「有但不归网页管」（409）。结束组头时 hc 会连带结束以它为 parent 的实例
/// （`hc run` 默认 `die_with_parent`），这是 hc 的语义，这里不拦（PLAN §4.23 第 16 项）。
pub fn stop(address: &str) -> Result<()> {
    if hc::is_remote_address(address) {
        return Err(Error::refused(
            format!("terminal {address} is on another machine"),
            "end it from the crew serve of that machine; this page only ends terminals on this machine",
        ));
    }
    let crew = hc::list_crew_instances()?;
    if !stoppable(&crew, address) {
        let all = hc::list_all_terminals()?;
        let known = terminals(&all)
            .iter()
            .any(|t| str_field(t, "address") == Some(address));
        if !known {
            return Err(Error::not_found(
                format!("hc has no terminal {address}"),
                "reload the page; the instance list shows the addresses that can be ended",
            ));
        }
        return Err(Error::refused(
            format!(
                "terminal {address} is neither a staff instance nor the parent of one, so the page will not end it"
            ),
            "only the instances and group headers listed under On duty can be ended here; end other terminals with hc kill",
        ));
    }
    eprintln!("crew: ending terminal {address} (hc kill, requested from the page)");
    hc::kill(address)
}

/// `address` 是不是左栏里的一行：本机 crew 实例，或本机 crew 实例的 `parent`。
pub fn stoppable(crew: &Value, address: &str) -> bool {
    terminals(crew)
        .iter()
        .filter(|t| !str_field(t, "address").is_some_and(hc::is_remote_address))
        .any(|t| {
            str_field(t, "address") == Some(address) || str_field(t, "parent") == Some(address)
        })
}

fn terminals(value: &Value) -> &[Value] {
    value
        .get("terminals")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn str_field<'a>(terminal: &'a Value, key: &str) -> Option<&'a str> {
    terminal
        .get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
}

/// 组装树。`all` 为 `None` 表示全量列表拿不到（父终端是否存在未知）。
pub fn tree(crew: &Value, all: Option<&Value>) -> Value {
    // 没有地址的终端没法被引用，也没法挂到树上；hc 正常输出不会出现。
    let nodes: Vec<&str> = terminals(crew)
        .iter()
        .filter_map(|t| str_field(t, "address"))
        .collect();
    let parents: Vec<Option<&str>> = terminals(crew)
        .iter()
        .filter(|t| str_field(t, "address").is_some())
        .map(|t| str_field(t, "parent"))
        .collect();
    let index: HashMap<&str, usize> = nodes.iter().enumerate().map(|(i, a)| (*a, i)).collect();

    let mut crew_parent: Vec<Option<usize>> = parents
        .iter()
        .map(|p| p.and_then(|p| index.get(p).copied()))
        .collect();
    let mut cycle = vec![false; nodes.len()];
    break_cycles(&nodes, &mut crew_parent, &mut cycle);

    let mut children: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    for (i, parent) in crew_parent.iter().enumerate() {
        if let Some(j) = parent {
            children[*j].push(i);
        }
    }

    // 组键：父地址；环上断开的节点和没有父的节点归入 None 组。
    let mut groups: Vec<(Option<&str>, Vec<usize>)> = Vec::new();
    for i in 0..nodes.len() {
        if crew_parent[i].is_some() {
            continue;
        }
        let key = if cycle[i] { None } else { parents[i] };
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, roots)) => roots.push(i),
            None => groups.push((key, vec![i])),
        }
    }

    let all_index: Option<HashMap<&str, &Value>> = all.map(|all| {
        terminals(all)
            .iter()
            .filter_map(|t| str_field(t, "address").map(|a| (a, t)))
            .collect()
    });

    Value::Array(
        groups
            .into_iter()
            .map(|(key, roots)| {
                let parent = key.map_or(Value::Null, |addr| parent_info(addr, all_index.as_ref()));
                let children: Vec<Value> = roots
                    .into_iter()
                    .map(|i| node(i, &nodes, &children, &cycle))
                    .collect();
                json!({ "parent": parent, "children": children })
            })
            .collect(),
    )
}

fn parent_info(address: &str, all: Option<&HashMap<&str, &Value>>) -> Value {
    let found = all.and_then(|all| all.get(address).copied());
    let pick = |key: &str| {
        found
            .and_then(|t| str_field(t, key))
            .map_or(Value::Null, |s| Value::String(s.to_owned()))
    };
    let present = match all {
        Some(_) => Value::Bool(found.is_some()),
        None => Value::Null,
    };
    json!({
        "address": address,
        "name": pick("name"),
        "agent": pick("agent"),
        "status": pick("status"),
        "state": pick("state"),
        "where": pick("where"),
        "present": present,
    })
}

fn node(i: usize, nodes: &[&str], children: &[Vec<usize>], cycle: &[bool]) -> Value {
    let mut map = Map::new();
    map.insert("address".to_owned(), Value::String(nodes[i].to_owned()));
    if cycle[i] {
        map.insert("cycle".to_owned(), Value::Bool(true));
    }
    let kids = children[i]
        .iter()
        .map(|&k| node(k, nodes, children, cycle))
        .collect();
    map.insert("children".to_owned(), Value::Array(kids));
    Value::Object(map)
}

/// 沿 crew 父链找环；每个环在地址最小的节点处断开（确定性，与 hc 输出顺序无关）。
fn break_cycles(nodes: &[&str], crew_parent: &mut [Option<usize>], cycle: &mut [bool]) {
    for start in 0..nodes.len() {
        let mut path = Vec::new();
        let mut cur = Some(start);
        while let Some(i) = cur {
            if let Some(pos) = path.iter().position(|&p| p == i) {
                let members = &path[pos..];
                if let Some(&cut) = members.iter().min_by_key(|&&m| nodes[m]) {
                    crew_parent[cut] = None;
                    cycle[cut] = true;
                }
                break;
            }
            path.push(i);
            cur = crew_parent[i];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(address: &str, parent: Option<&str>) -> Value {
        let mut v = json!({ "address": address, "name": format!("n-{address}"), "state": "live" });
        if let Some(p) = parent {
            v["parent"] = json!(p);
        }
        v
    }

    fn ls(terms: Vec<Value>) -> Value {
        json!({ "hidden_finished": 0, "terminals": terms })
    }

    fn leaf(address: &str) -> Value {
        json!({ "address": address, "children": [] })
    }

    #[test]
    fn stoppable_matches_the_rows_the_page_lists() {
        // t1 是组头（本机实例 t2 的父），t9 只是远端实例的父：左栏不列它，也就不能结束。
        let crew = ls(vec![
            t("t2", Some("t1")),
            t("t3", Some("t2")),
            t("t4", None),
            t("wsl/t5", Some("t9")),
        ]);
        for listed in ["t1", "t2", "t3", "t4"] {
            assert!(stoppable(&crew, listed), "{listed} 在左栏里");
        }
        for unlisted in ["t9", "wsl/t5", "t7", "", "t"] {
            assert!(!stoppable(&crew, unlisted), "{unlisted} 不在左栏里");
        }
        let listed = with_tree(crew.clone(), None);
        let groups: Vec<&str> = listed["tree"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|g| g["parent"]["address"].as_str())
            .collect();
        assert_eq!(groups, ["t1"], "组头和左栏一致");
    }

    #[test]
    fn remote_machine_terminals_excluded() {
        let crew = json!({
            "machines": [{ "name": "wsl", "state": "connected" }],
            "terminals": [t("t1", None), t("wsl/t2", Some("t1")), t("wsl/t3", None)],
        });
        let out = with_tree(crew, None);
        assert_eq!(out["terminals"], json!([t("t1", None)]));
        assert_eq!(
            out["machines"],
            json!([{ "name": "wsl", "state": "connected" }])
        );
        assert_eq!(
            out["tree"],
            json!([{ "parent": null, "children": [leaf("t1")] }])
        );
    }

    #[test]
    fn child_nests_under_crew_parent() {
        let crew = ls(vec![
            t("t2", Some("t1")),
            t("t1", None),
            t("t3", Some("t2")),
        ]);
        let tree = tree(&crew, Some(&crew));
        assert_eq!(
            tree,
            json!([{ "parent": null, "children": [
                { "address": "t1", "children": [
                    { "address": "t2", "children": [leaf("t3")] }
                ] }
            ] }])
        );
    }

    #[test]
    fn non_crew_parent_becomes_group_header() {
        let crew = ls(vec![t("t5", Some("t0")), t("t6", Some("t0"))]);
        let all = ls(vec![
            json!({ "address": "t0", "agent": "pi", "status": "working", "state": "live" }),
            t("t5", Some("t0")),
            t("t6", Some("t0")),
        ]);
        assert_eq!(
            tree(&crew, Some(&all)),
            json!([{
                "parent": { "address": "t0", "name": null, "agent": "pi", "status": "working", "state": "live", "where": null, "present": true },
                "children": [leaf("t5"), leaf("t6")]
            }])
        );
    }

    #[test]
    fn missing_parent_marked_not_present() {
        let crew = ls(vec![t("t5", Some("t9"))]);
        assert_eq!(
            tree(&crew, Some(&crew)),
            json!([{
                "parent": { "address": "t9", "name": null, "agent": null, "status": null, "state": null, "where": null, "present": false },
                "children": [leaf("t5")]
            }])
        );
    }

    #[test]
    fn no_parent_goes_to_null_group() {
        let crew = ls(vec![
            t("t5", Some("t0")),
            t("t7", None),
            t("t6", Some("t0")),
        ]);
        let groups = tree(&crew, Some(&crew));
        let keys: Vec<Value> = groups
            .as_array()
            .unwrap()
            .iter()
            .map(|g| g["parent"]["address"].clone())
            .collect();
        assert_eq!(keys, vec![json!("t0"), Value::Null]);
        assert_eq!(groups[0]["children"], json!([leaf("t5"), leaf("t6")]));
        assert_eq!(groups[1]["children"], json!([leaf("t7")]));
    }

    #[test]
    fn cycle_is_broken_at_smallest_address() {
        let crew = ls(vec![
            t("t3", Some("t2")),
            t("t2", Some("t1")),
            t("t1", Some("t3")),
            t("t8", Some("t8")),
        ]);
        assert_eq!(
            tree(&crew, Some(&crew)),
            json!([{ "parent": null, "children": [
                { "address": "t1", "cycle": true, "children": [
                    { "address": "t2", "children": [leaf("t3")] }
                ] },
                { "address": "t8", "cycle": true, "children": [] }
            ] }])
        );
    }

    #[test]
    fn unknown_parents_when_all_list_unavailable() {
        let crew = ls(vec![t("t5", Some("t0"))]);
        let out = with_tree(crew.clone(), None);
        assert_eq!(out["terminals"], crew["terminals"]);
        assert_eq!(out["hidden_finished"], 0);
        assert_eq!(
            out["tree"][0]["parent"],
            json!({ "address": "t0", "name": null, "agent": null, "status": null, "state": null, "where": null, "present": null })
        );
    }
}
