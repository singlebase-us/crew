//! 在岗实例的父子树（PLAN §4.8）。
//!
//! hc 只给出每个终端的 `parent` 地址；这里把 crew 实例按父子关系组装成树，
//! 父不是 crew 实例时按父终端分组。组装是纯函数，hc 调用都在 `crate::hc`。

use crate::error::{Error, Result};
use crate::hc;
use crate::hc::{LabelCache, ShellCache, TerminalInfo};
use serde_json::{Map, Value, json};
use std::collections::HashMap;

/// `/api/instances` 的结果：`hc ls --json --label crew=1` 的输出去掉远端终端
/// （[`hc::is_remote_address`]），其余字段原样保留，另加 `tree`；没有终端名的对象再加
/// `staff`（[`with_staff`]）。
///
/// 第二次调用（`hc ls --json --all`，给非 crew 父终端找名字）失败时不报错，
/// 组头只剩地址、`present` 为 `null`，因为树本身只依赖第一次调用。
pub fn list(labels: &mut LabelCache, shell_cache: &mut ShellCache) -> Result<Value> {
    let crew = hc::list_crew_instances()?;
    let all = hc::list_all_terminals().ok();
    let mut out = with_staff(with_tree(crew, all.as_ref()), labels, hc::get_terminal);
    // 网页新开的 shell（PLAN §4.26 WB1）：label 之外还要 argv 是 crew 的包装命令（按地址缓存）；
    // 读不到只让这一组是 null，其余照常。
    let shells = hc::list_shells()
        .ok()
        .map(|listed| page_shells(&listed, shell_cache, hc::get_terminal))
        .unwrap_or(Value::Null);
    if let Some(object) = out.as_object_mut() {
        object.insert("shells".to_owned(), shells);
    }
    Ok(out)
}

/// 给没有终端名的终端补 `staff`（PLAN §4.8、DESIGN 第 24 条）。
///
/// 前台 `crew run` 给正在跑的终端打 `crew.staff` label，但 hc 不能改终端名，所以那个终端的
/// `name` 是 `null`：`terminals[]` 和 `tree[].parent` 里 `name` 为空的对象用这个字段带上员工名，
/// 界面才显示得出 title 而不是「未命名」。有名字的终端不加字段，也不为它调 `hc get`。
pub fn with_staff(
    mut crew: Value,
    labels: &mut LabelCache,
    mut fetch: impl FnMut(&str) -> Result<TerminalInfo>,
) -> Value {
    let addresses = nameless(&crew);
    labels.fill(addresses.iter().map(String::as_str), &mut fetch);
    let lookup = |address: &str| labels.staff(address).map_or(Value::Null, |s| json!(s));
    let stamp = |value: &mut Value| {
        let Some(address) = str_field(value, "address").map(str::to_owned) else {
            return;
        };
        if str_field(value, "name").is_some() {
            return;
        }
        if let Some(map) = value.as_object_mut() {
            map.insert("staff".to_owned(), lookup(&address));
        }
    };
    if let Some(terms) = crew.get_mut("terminals").and_then(Value::as_array_mut) {
        for terminal in terms.iter_mut() {
            stamp(terminal);
        }
    }
    if let Some(groups) = crew.get_mut("tree").and_then(Value::as_array_mut) {
        for group in groups.iter_mut() {
            if let Some(parent) = group.get_mut("parent").filter(|p| !p.is_null()) {
                stamp(parent);
            }
        }
    }
    crew
}

/// 没有终端名、需要问 `crew.staff` 的地址（去重，保持出现顺序）。
fn nameless(crew: &Value) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |value: &Value| {
        if str_field(value, "name").is_some() {
            return;
        }
        if let Some(address) = str_field(value, "address")
            && !out.iter().any(|seen| seen == address)
        {
            out.push(address.to_owned());
        }
    };
    for terminal in terminals(crew) {
        push(terminal);
    }
    for group in crew
        .get("tree")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if let Some(parent) = group.get("parent").filter(|p| !p.is_null()) {
            push(parent);
        }
    }
    out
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

/// 网页要对一个终端做的事。哪些终端放行对两者相同（左栏列得出的本机终端），只有拒绝时的文案不同。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// 右键「退出」：`hc kill`（PLAN §4.23 第 16 项）。
    End,
    /// 读当前目录：`hc get` 的 `foreground.cwd`（PLAN §4.26 WK4-cwd）。
    ReadCwd,
}

impl Access {
    fn remote_hint(self) -> &'static str {
        match self {
            Access::End => {
                "end it from the crew serve of that machine; this page only ends terminals on this machine"
            }
            Access::ReadCwd => {
                "ask the crew serve of that machine; this page only reads terminals on this machine"
            }
        }
    }

    fn unknown_hint(self) -> &'static str {
        match self {
            Access::End => {
                "reload the page; the instance list shows the addresses that can be ended"
            }
            Access::ReadCwd => {
                "reload the page; the instance list shows the addresses whose directory can be read"
            }
        }
    }

    fn refused(self, address: &str) -> Error {
        match self {
            Access::End => Error::refused(
                format!(
                    "terminal {address} is neither a staff instance, the parent of one, nor a shell opened from the page, so the page will not end it"
                ),
                "only the instances, group headers and shells listed in the sidebar can be ended here; end other terminals with hc kill",
            ),
            Access::ReadCwd => Error::refused(
                format!(
                    "terminal {address} is neither a staff instance, the parent of one, nor a shell opened from the page, so the page will not read its directory"
                ),
                "only the instances, group headers and shells listed in the sidebar are available here; read other terminals with hc get",
            ),
        }
    }
}

/// 网页只碰左栏列得出的本机终端——crew 实例（`hc ls --label crew=1` 里的本机终端）、某个这样的
/// 实例的 `parent`（组头，通常是 Commander）、或网页新开的 shell（label 加 argv，[`hc::is_page_shell`]）。
/// 别的终端（用户自己的 shell、没被员工引用的终端）都拒绝，网页不能用来结束或查看任意终端。
///
/// 判断用的是此刻的 `hc ls`，和左栏同一来源；不在里面时再查 `hc ls --all` 分出「没有这个终端」
/// （404）和「有但不归网页管」（409）。远端地址一律 409，不调 hc。放行网页 shell 时已经 `hc get`
/// 过这个地址，结果一并返回，调用方不必再查一次。
pub fn sidebar_terminal(address: &str, access: Access) -> Result<Option<TerminalInfo>> {
    if hc::is_remote_address(address) {
        return Err(Error::refused(
            format!("terminal {address} is on another machine"),
            access.remote_hint(),
        ));
    }
    let crew = hc::list_crew_instances()?;
    // 先看员工实例与组头；不是再问一次网页新开的 shell（多数请求不必多一次 hc ls）。
    // shell 还要核对这一个地址的 argv：现查、不用缓存，判断不靠可能过期的数据。
    if stoppable(&crew, None, address) {
        return Ok(None);
    }
    let shells = hc::list_shells()?;
    if stoppable(&crew, Some(&shells), address)
        && let Ok(info) = hc::get_terminal(address)
        && hc::is_page_shell(&info)
    {
        return Ok(Some(info));
    }
    let all = hc::list_all_terminals()?;
    let known = terminals(&all)
        .iter()
        .any(|t| str_field(t, "address") == Some(address));
    if !known {
        return Err(Error::not_found(
            format!("hc has no terminal {address}"),
            access.unknown_hint(),
        ));
    }
    Err(access.refused(address))
}

/// 网页右键「退出」（DESIGN 第 12 条）：只结束左栏列得出的本机终端（[`sidebar_terminal`]）。
/// 结束组头时 hc 会连带结束以它为 parent 的实例（`hc run` 默认 `die_with_parent`），这是 hc 的
/// 语义，这里不拦（PLAN §4.23 第 16 项）。
pub fn stop(address: &str) -> Result<()> {
    sidebar_terminal(address, Access::End)?;
    eprintln!("crew: ending terminal {address} (hc kill, requested from the page)");
    hc::kill(address)
}

/// 网页读终端的当前目录（PLAN §4.26 WK4-cwd）：放行规则同「退出」（[`sidebar_terminal`]），
/// 目录取 `hc get` 的 `foreground.cwd`，没有时回退启动目录（[`hc::TerminalCwd::from_info`]）。
pub fn current_dir(address: &str) -> Result<hc::TerminalCwd> {
    let info = match sidebar_terminal(address, Access::ReadCwd)? {
        Some(info) => info,
        None => hc::get_terminal(address)?,
    };
    hc::TerminalCwd::from_info(&info)
}

/// `address` 是不是左栏里的一行：本机 crew 实例，或本机 crew 实例的 `parent`。
/// `hc ls --label crew.shell=1` 的本机终端里，argv 也对得上的那些（[`hc::is_page_shell`]）；
/// 结果按地址缓存，不在这次列表里的地址从缓存里清掉。
pub fn page_shells(
    listed: &Value,
    cache: &mut ShellCache,
    mut fetch: impl FnMut(&str) -> Result<TerminalInfo>,
) -> Value {
    let rows: Vec<&Value> = terminals(listed)
        .iter()
        .filter(|t| !str_field(t, "address").is_some_and(hc::is_remote_address))
        .collect();
    let live: Vec<&str> = rows
        .iter()
        .filter_map(|t| str_field(t, "address"))
        .collect();
    cache.retain(|address| live.contains(&address));
    Value::Array(
        rows.into_iter()
            .filter(|t| {
                str_field(t, "address").is_some_and(|address| cache.verified(address, &mut fetch))
            })
            .cloned()
            .collect(),
    )
}

pub fn stoppable(crew: &Value, shells: Option<&Value>, address: &str) -> bool {
    let local = |t: &&Value| !str_field(t, "address").is_some_and(hc::is_remote_address);
    let staff_row = terminals(crew).iter().filter(local).any(|t| {
        str_field(t, "address") == Some(address) || str_field(t, "parent") == Some(address)
    });
    // 网页新开的 shell 只认它自己，不认它的父终端（它本来就没有父终端）。
    let shell_row = shells.is_some_and(|shells| {
        terminals(shells)
            .iter()
            .filter(local)
            .any(|t| str_field(t, "address") == Some(address))
    });
    staff_row || shell_row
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
            assert!(stoppable(&crew, None, listed), "{listed} 在左栏里");
        }
        for unlisted in ["t9", "wsl/t5", "t7", "", "t"] {
            assert!(!stoppable(&crew, None, unlisted), "{unlisted} 不在左栏里");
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

    fn shell_row(address: &str) -> Value {
        json!({ "address": address, "name": "shell-1", "state": "live" })
    }

    fn shell_info(address: &str, argv: Vec<String>) -> TerminalInfo {
        serde_json::from_value(json!({
            "address": address, "argv": argv, "labels": { "crew.shell": "1" },
        }))
        .unwrap()
    }

    #[test]
    fn page_shells_keep_only_the_wrapper_argv() {
        // t20 是网页起的（argv 是包装命令）；t22 只打了 label（argv 是 bash）；wsl/t23 是远端的。
        let listed = ls(vec![
            shell_row("t20"),
            shell_row("t22"),
            shell_row("wsl/t23"),
        ]);
        let mut cache = ShellCache::new();
        let mut asked = Vec::new();
        let mut fetch = |address: &str| {
            asked.push(address.to_owned());
            let argv = if address == "t20" {
                hc::native_page_shell_argv()
            } else {
                vec!["bash".to_owned()]
            };
            Ok(shell_info(address, argv))
        };
        let out = page_shells(&listed, &mut cache, &mut fetch);
        assert_eq!(out, json!([shell_row("t20")]));
        page_shells(&listed, &mut cache, &mut fetch);
        assert_eq!(asked, ["t20", "t22"], "远端不问；第二次全走缓存");
    }

    #[test]
    fn is_page_shell_needs_label_local_address_and_exact_argv() {
        assert!(hc::is_page_shell(&shell_info(
            "t20",
            hc::native_page_shell_argv()
        )));
        assert!(!hc::is_page_shell(&shell_info(
            "t20",
            vec!["bash".to_owned()]
        )));
        assert!(!hc::is_page_shell(&shell_info(
            "wsl/t20",
            hc::native_page_shell_argv()
        )));
        let mut extra = hc::native_page_shell_argv();
        extra.push("x".to_owned());
        assert!(!hc::is_page_shell(&shell_info("t20", extra)));
        let unlabeled: TerminalInfo = serde_json::from_value(
            json!({ "address": "t20", "argv": hc::native_page_shell_argv(), "labels": null }),
        )
        .unwrap();
        assert!(!hc::is_page_shell(&unlabeled), "argv 对但没有 label");
    }

    #[test]
    fn stoppable_includes_local_shells() {
        // t20 是网页新开的 shell；wsl/t21 是远端的 shell（另一台机器的 crew 管）；t30 是用户自己的终端。
        let crew = ls(vec![t("t2", Some("t1"))]);
        let shells = ls(vec![t("t20", None), t("wsl/t21", None)]);
        assert!(stoppable(&crew, Some(&shells), "t20"));
        assert!(!stoppable(&crew, None, "t20"), "没查 shell 时不认");
        for not_listed in ["wsl/t21", "t30", ""] {
            assert!(!stoppable(&crew, Some(&shells), not_listed), "{not_listed}");
        }
        assert!(stoppable(&crew, Some(&shells), "t1"), "组头照旧");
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

    fn info(address: &str, staff: Option<&str>) -> TerminalInfo {
        let labels = staff.map(|s| json!({ "crew": "1", "crew.staff": s }));
        serde_json::from_value(json!({ "address": address, "labels": labels })).unwrap()
    }

    #[test]
    fn nameless_terminals_get_their_staff_and_named_ones_are_never_asked() {
        // t2 是前台 `crew run` 的终端（没有名字），父 t1 是 Commander 的终端（也没有名字）；
        // t3 有名字，左栏按名字显示，不需要 label。
        let crew = ls(vec![
            json!({ "address": "t2", "state": "live", "parent": "t1" }),
            t("t3", Some("t2")),
        ]);
        let all = json!({ "terminals": [{ "address": "t1", "state": "live", "agent": "zsh" }] });
        let mut cache = LabelCache::new();
        let mut asked = Vec::new();
        let out = with_staff(with_tree(crew, Some(&all)), &mut cache, |address| {
            asked.push(address.to_owned());
            let staff = if address == "t1" {
                "architect"
            } else {
                "fe-dev"
            };
            Ok(info(address, Some(staff)))
        });
        assert_eq!(asked, ["t2", "t1"], "只问没有终端名的终端");
        assert_eq!(out["terminals"][0]["staff"], "fe-dev");
        assert!(
            out["terminals"][1].get("staff").is_none(),
            "有名字的终端不加 staff 字段"
        );
        assert_eq!(out["tree"][0]["parent"]["staff"], "architect");
    }

    #[test]
    fn a_nameless_terminal_without_a_staff_label_says_null() {
        // label 是后打的（前台 `crew run`），这会儿还没有：字段在，值是 null，界面显示「未命名」。
        let crew = ls(vec![
            json!({ "address": "t2", "state": "live", "parent": "t1" }),
        ]);
        let mut cache = LabelCache::new();
        let out = with_staff(with_tree(crew, None), &mut cache, |address| {
            Ok(info(address, None))
        });
        assert_eq!(out["terminals"][0]["staff"], Value::Null);
        assert_eq!(out["tree"][0]["parent"]["staff"], Value::Null);
    }

    #[test]
    fn staff_field_is_reused_from_the_shared_cache() {
        // 协作图先问过一次（同名缓存），`/api/instances` 不再调 hc get。
        let crew = ls(vec![t("t2", None)]);
        let mut cache = LabelCache::new();
        with_staff(with_tree(crew.clone(), None), &mut cache, |address| {
            Ok(info(address, Some("fe-dev")))
        });
        let mut asked = 0;
        with_staff(with_tree(crew, None), &mut cache, |address| {
            asked += 1;
            Ok(info(address, Some("fe-dev")))
        });
        assert_eq!(asked, 0, "缓存里有这个地址的 label");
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
