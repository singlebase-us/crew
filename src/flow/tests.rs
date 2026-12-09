use super::graph::*;
use super::nodes::*;
use super::*;
use crate::error::Error;
use crate::hc::TerminalInfo;
use crate::hc::instances;
use crate::staff::profile::Profile;
use serde_json::json;
use std::collections::HashMap;

fn profile(text: &str) -> Profile {
    Profile::parse_with_home(text, None).unwrap()
}

fn info(address: &str, staff: Option<&str>) -> TerminalInfo {
    let labels = staff.map(|s| json!({ "crew": "1", "crew.staff": s }));
    serde_json::from_value(json!({ "address": address, "labels": labels })).unwrap()
}

/// 需要问 `crew.staff` 的节点地址（和 serve 传进缓存的那批一致）。
fn wanted(instances: &Value) -> Vec<String> {
    node_set(instances)
        .iter()
        .filter(|n| n.wants_staff())
        .map(|n| n.address.clone())
        .collect()
}

fn fill(cache: &mut LabelCache, instances: &Value, staff: &[(&str, &str)]) {
    let map: HashMap<&str, &str> = staff.iter().copied().collect();
    let addresses = wanted(instances);
    cache.fill(addresses.iter().map(String::as_str), |addr| {
        match map.get(addr) {
            Some(s) => Ok(info(addr, Some(s))),
            None => Err(Error::external("no such terminal", "test")),
        }
    });
}

fn without_time(mut graph: Value) -> Value {
    assert!(graph["generated_ms"].as_i64().is_some_and(|t| t > 0));
    graph.as_object_mut().unwrap().remove("generated_ms");
    graph
}

fn aliased(address: &str, alias: Option<&str>) -> TerminalInfo {
    let labels = alias.map(|a| json!({ "crew": "1", "crew.alias": a }));
    serde_json::from_value(json!({ "address": address, "labels": labels })).unwrap()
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
        profile("name = \"senior-be\"\ntitle = \"高级后端\"\nagent = \"pi\"\nscope = \"global\"\n"),
        profile("name = \"architect\"\ntitle = \"架构师\"\nagent = \"pi\"\nscope = \"global\"\n"),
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
    // 项目列表用当前平台能认的绝对路径：没有盘符的 `/somewhere/else` 在原生 Windows 上不是绝对路径。
    let profiles = [profile(&format!(
        "name = \"fe\"\ntitle = \"前端\"\nagent = \"claude\"\nmodel = \"claude-opus-5-5\"\nscope = \"project\"\nprojects = [{}]\n",
        crate::testutil::toml_str(&crate::testutil::native_str("/somewhere/else"))
    ))];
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
    // t1 的员工已删除（没有 profile）；t2 的 hc get 失败。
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
                    "staff": null, "alias": null, "work": null, "title": null, "model": null,
                    "doing": null, "reports_to": null, "report_source": null,
                    "turn": null, "seen_turn": null })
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
    let addresses = wanted(&inst);
    // 第一次：t1 成功，t2 失败（进负缓存，短 TTL 内不重问）。
    cache.fill(addresses.iter().map(String::as_str), |a| {
        calls.push(a.to_owned());
        if a == "t1" {
            Ok(info(a, Some("x")))
        } else {
            Err(Error::external("down", "retry"))
        }
    });
    // 第二次：只重试 t2。
    cache.fill(addresses.iter().map(String::as_str), |a| {
        calls.push(a.to_owned());
        Ok(info(a, Some("y")))
    });
    assert_eq!(calls, ["t1", "t2"], "失败的地址进负缓存，下一轮不重问");
    assert_eq!(
        cache.get("t1").and_then(|i| i.label("crew.staff")),
        Some("x")
    );
    assert!(
        cache.get("t2").is_none(),
        "负缓存里的地址这次还是不给员工名，等 TTL 过了再问"
    );
    // t2 从 hc ls 里消失：graph 删掉它的缓存。
    let one = instances::with_tree(
        json!({ "terminals": [crew_term("t1", "a", None, "idle")] }),
        None,
    );
    graph(&one, None, &mut cache, &[]);
    assert_eq!(cache.len(), 1);
    assert!(cache.get("t2").is_none());
}

#[test]
fn only_a_nameless_terminal_asks_hc_get_for_its_label() {
    let crew = json!({ "terminals": [crew_term("t1", "a", Some("t0"), "idle")] });
    // 组头没有终端名（前台 `crew run` 的终端）：要问它，才认得出员工。
    let nameless = instances::with_tree(crew, None);
    assert_eq!(wanted(&nameless), ["t0", "t1"]);
    // 组头在 `hc ls --all` 里有名字：不问。
    let all = json!({ "terminals": [{ "address": "t0", "name": "kanzo", "state": "live" }] });
    let named = instances::with_tree(
        json!({ "terminals": [crew_term("t1", "a", Some("t0"), "idle")] }),
        Some(&all),
    );
    assert_eq!(wanted(&named), ["t1"]);
}

#[test]
fn graph_root_shows_the_staff_behind_a_nameless_terminal() {
    // 前台 `crew run fe-dev` 在 Commander 的终端里跑：终端没有名字，label 说它是 fe-dev。
    let crew = json!({ "terminals": [crew_term("t1", "fe-dev-x", Some("t0"), "working")] });
    let inst = instances::with_tree(crew, None);
    let mut cache = LabelCache::new();
    let addresses = wanted(&inst);
    cache.fill(addresses.iter().map(String::as_str), |a| {
        Ok(info(a, Some("fe-dev")))
    });
    let profiles = [profile(
        "name = \"fe-dev\"\ntitle = \"前端工程师\"\nagent = \"pi\"\nscope = \"global\"\n",
    )];
    let g = graph(&inst, None, &mut cache, &profiles);
    assert_eq!(g["nodes"][0]["kind"], "root");
    assert_eq!(g["nodes"][0]["staff"], "fe-dev");
    assert_eq!(g["nodes"][0]["title"], "前端工程师");
}

#[test]
fn graph_root_with_a_terminal_name_keeps_no_staff() {
    // 有名字的组头（Commander 自己的终端）照旧只显示终端名。
    let crew = json!({ "terminals": [crew_term("t1", "a", Some("t0"), "idle")] });
    let all = json!({ "terminals": [{ "address": "t0", "name": "kanzo", "state": "live" }] });
    let inst = instances::with_tree(crew, Some(&all));
    let mut cache = LabelCache::new();
    let addresses = wanted(&inst);
    cache.fill(addresses.iter().map(String::as_str), |a| {
        Ok(info(a, Some("fe-dev")))
    });
    let g = graph(&inst, Some(&all), &mut cache, &[]);
    assert_eq!(g["nodes"][0]["name"], "kanzo");
    assert!(g["nodes"][0]["staff"].is_null());
}

#[test]
fn graph_root_shows_the_staff_while_a_shell_is_claimed() {
    // 网页新开的 shell 里前台 `crew run fe-dev`：根节点有终端名（`shell-1`），认领仍然有效时
    // 照左栏的规则按员工显示（PLAN §4.8）；认领失效后回到终端名。
    let crew = json!({ "terminals": [
        crew_term("t0", "shell-1", None, "working"),
        crew_term("t1", "fe-dev-x", Some("t0"), "working"),
    ] });
    let all = json!({ "terminals": [{ "address": "t0", "name": "shell-1", "state": "live" }] });
    let claimed = json!({ "terminals": [{ "address": "t0", "name": "shell-1", "state": "live" }] });
    let claim = |pid: i64| -> TerminalInfo {
        serde_json::from_value(json!({
            "address": "t0",
            "labels": { "crew": "1", "crew.shell": "1", "crew.staff": "fe-dev",
                        "crew.interactive": "1", "crew.pid": "7120" },
            "foreground": { "pid": pid, "argv": ["crew", "run", "fe-dev"] },
        }))
        .unwrap()
    };
    let profiles = [profile(
        "name = \"fe-dev\"\ntitle = \"前端工程师\"\nagent = \"pi\"\nscope = \"global\"\n",
    )];
    let mut cache = LabelCache::new();
    let tree = instances::checked(crew.clone(), Some(&all), Some(&claimed), &mut cache, |_| {
        Ok(claim(7120))
    });
    let g = graph(&tree, Some(&all), &mut cache, &profiles);
    assert_eq!(g["nodes"][0]["kind"], "root");
    assert_eq!(g["nodes"][0]["name"], "shell-1");
    assert_eq!(g["nodes"][0]["staff"], "fe-dev");
    assert_eq!(g["nodes"][0]["title"], "前端工程师");

    // 前台退出（`crew.pid` 对不上此刻的前台）：认领失效，哪个节点都不报员工名。
    let mut stale = LabelCache::new();
    let tree = instances::checked(crew, Some(&all), Some(&claimed), &mut stale, |_| {
        Ok(claim(100))
    });
    let g = graph(&tree, Some(&all), &mut stale, &profiles);
    let nodes = g["nodes"].as_array().unwrap();
    assert!(
        nodes.iter().all(|n| n["staff"].is_null()),
        "认领失效的 shell 不报员工名：{nodes:?}"
    );
}

#[test]
fn graph_node_carries_the_display_name() {
    // `crew alias` 写的 `crew.alias`：节点带上 `alias`，界面优先显示它；没有时是 null。
    // 值来自 `instances::with_relations` 每轮现问的 `hc get`（写在终端对象上），协作图不另缓存。
    let crew = json!({ "terminals": [
        crew_term("t1", "fe-x", None, "idle"),
        crew_term("t2", "be-x", Some("t1"), "idle"),
    ] });
    let mut inst = instances::with_tree(crew, None);
    instances::with_relations(
        &mut inst,
        None,
        &[],
        |_| false,
        |address| Ok(aliased(address, (address == "t2").then_some("构建日志"))),
    );
    let mut cache = LabelCache::new();
    let g = graph(&inst, None, &mut cache, &[]);
    let node = |address: &str| {
        g["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["address"] == address)
            .unwrap()
            .clone()
    };
    assert_eq!(node("t2")["alias"], "构建日志");
    assert!(node("t1")["alias"].is_null(), "没有显示名时是 null");
}
