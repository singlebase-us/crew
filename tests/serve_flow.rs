//! `/api/flow/graph`（PLAN §4.16 FL1a）：假 hc 给出 `hc ls` 两次的结果和 `hc get` 的 label。

mod common;

use common::Sandbox;
use common::serve::Serve;
use serde_json::{Value, json};
use std::path::PathBuf;

/// `projects` 必须是当前平台认的绝对路径：没有盘符的 `/somewhere/else` 在原生 Windows 上不是，
/// 档案会被 `Profile::parse` 拒绝，员工节点就没有 title / model（跟 Linux 上的断言不同）。
fn architect() -> String {
    let elsewhere = if cfg!(windows) {
        "C:/somewhere/else"
    } else {
        "/somewhere/else"
    };
    format!(
        r#"
name = "architect"
title = "架构师"
agent = "pi"
model = "claude-opus-5-5"
scope = "project"
projects = ["{elsewhere}"]
"#
    )
}

const FE: &str = r#"
name = "fe-dev"
title = "前端工程师"
agent = "claude"
scope = "global"
"#;

fn get_dir(sb: &Sandbox) -> PathBuf {
    sb.root().join("hc-get")
}

/// `hc get <addr>` 的回复：只带 label。
fn put_labels(sb: &Sandbox, address: &str, staff: &str) {
    let dir = get_dir(sb);
    std::fs::create_dir_all(&dir).unwrap();
    let info = json!({ "address": address, "labels": { "crew": "1", "crew.staff": staff } });
    std::fs::write(dir.join(format!("{address}.json")), info.to_string()).unwrap();
}

/// 一个根（t12j）、两层员工（t14m → t15a）、一个普通终端、一个非 crew 启动的 agent。
fn sandbox() -> (Sandbox, Value, Value) {
    let mut sb = Sandbox::new();
    sb.add_staff("architect", &architect());
    sb.add_staff("fe-dev", FE);
    let crew = json!({ "hidden_finished": 0, "terminals": [
        { "address": "t14m", "name": "architect-agent-flow", "parent": "t12j", "agent": "pi",
          "state": "live", "status": "working", "where": "crew-rs / 2" },
        { "address": "t15a", "name": "fe-dev-flow", "parent": "t14m", "agent": "claude",
          "state": "live", "status": "idle", "where": "crew-rs / 3" },
    ] });
    let mut all = crew.clone();
    for t in [
        json!({ "address": "t12j", "agent": "pi", "state": "live", "status": "done", "where": "crew-rs / Leader" }),
        json!({ "address": "t20a", "parent": "t14m", "name": "dev-server", "agent": "zsh", "state": "live", "where": "crew-rs / 3" }),
        json!({ "address": "t21b", "parent": "t14m", "agent": "claude", "state": "live", "where": "crew-rs / 4" }),
        json!({ "address": "t22c", "parent": "t14m", "agent": "env", "state": "finished", "where": "crew-rs / 4" }),
    ] {
        all["terminals"].as_array_mut().unwrap().push(t);
    }
    sb.set_env("FAKE_HC_LS_REPLY", crew.to_string());
    sb.set_env("FAKE_HC_LS_ALL_REPLY", all.to_string());
    sb.set_env("FAKE_HC_GET_DIR", get_dir(&sb));
    put_labels(&sb, "t14m", "architect");
    put_labels(&sb, "t15a", "fe-dev");
    (sb, crew, all)
}

fn without_time(mut v: Value) -> Value {
    assert!(v["generated_ms"].as_i64().is_some_and(|t| t > 0), "{v}");
    v.as_object_mut().unwrap().remove("generated_ms");
    v
}

fn expected_nodes() -> Value {
    json!([
        {"address": "t12j", "kind": "root", "parent": null, "present": true, "cycle": false,
         "alias": null, "work": null, "name": null, "where": "crew-rs / Leader", "agent": "pi", "state": "live", "status": "done",
         "staff": null, "title": null, "model": null,
         "doing": null, "reports_to": null, "report_source": null, "turn": null, "seen_turn": null},
        {"address": "t14m", "kind": "staff", "parent": "t12j", "present": true, "cycle": false,
         "alias": null, "work": null, "name": "architect-agent-flow", "where": "crew-rs / 2", "agent": "pi", "state": "live", "status": "working",
         "staff": "architect", "title": "架构师", "model": "claude-opus-5-5",
         "doing": null, "reports_to": null, "report_source": null, "turn": null, "seen_turn": null},
        {"address": "t15a", "kind": "staff", "parent": "t14m", "present": true, "cycle": false,
         "alias": null, "work": null, "name": "fe-dev-flow", "where": "crew-rs / 3", "agent": "claude", "state": "live", "status": "idle",
         "staff": "fe-dev", "title": "前端工程师", "model": null,
         "doing": null, "reports_to": null, "report_source": null, "turn": null, "seen_turn": null}
    ])
}

#[test]
fn flow_graph_full_json() {
    let (sb, _, _) = sandbox();
    let serve = Serve::start(&sb);
    let api = without_time(serve.get_json("/api/flow/graph"));
    assert_eq!(
        api,
        json!({
            "nodes": expected_nodes(),
            "others": [
                {"address": "t20a", "parent": "t14m", "kind": "terminal", "name": "dev-server",
                 "agent": "zsh", "state": "live", "where": "crew-rs / 3"},
                {"address": "t21b", "parent": "t14m", "kind": "agent_not_crew", "name": null,
                 "agent": "claude", "state": "live", "where": "crew-rs / 4"}
            ]
        })
    );
    // 第二次请求：员工名已缓存，不再为它 hc get；汇报关系与 doing 每次现问（PLAN §4.33）。
    serve.get_json("/api/flow/graph");
    let log = String::from_utf8(std::fs::read(sb.hc_log()).unwrap()).unwrap();
    let calls: Vec<&str> = log.split("__CALL__\0").filter(|c| !c.is_empty()).collect();
    assert_eq!(
        calls,
        [
            "ls\0--json\0--label\0crew=1\0",
            "ls\0--json\0--all\0",
            "ls\0--json\0--label\0crew.interactive=1\0",
            // 汇报关系：各实例，再组头。
            "get\0t14m\0--json\0",
            "get\0t15a\0--json\0",
            "get\0t12j\0--json\0",
            // 员工名：根节点没有终端名也要问（这里没有回复，失败不缓存，下次再问）。
            "get\0t12j\0--json\0",
            "get\0t14m\0--json\0",
            "get\0t15a\0--json\0",
            "ls\0--json\0--label\0crew=1\0",
            "ls\0--json\0--all\0",
            "ls\0--json\0--label\0crew.interactive=1\0",
            // 显示名 TTL 内不再问；汇报关系每次现问；根节点的员工名没有回复，重试一次。
            "get\0t14m\0--json\0",
            "get\0t15a\0--json\0",
            "get\0t12j\0--json\0",
        ]
    );
}

#[test]
fn flow_graph_root_shows_the_staff_of_a_nameless_terminal() {
    // 前台 `crew run` 跑在 Commander 的终端里：根节点没有终端名，只有 `crew.staff` label。
    let (sb, _, _) = sandbox();
    put_labels(&sb, "t12j", "fe-dev");
    let serve = Serve::start(&sb);
    let api = without_time(serve.get_json("/api/flow/graph"));
    let root = &api["nodes"][0];
    assert_eq!(root["kind"], "root", "{api}");
    assert_eq!(root["name"], Value::Null, "{api}");
    assert_eq!(root["staff"], "fe-dev", "{api}");
    assert_eq!(root["title"], "前端工程师", "{api}");
    // 员工名缓存住了：第二次请求只为汇报关系再问根节点一次（第一次是汇报关系 + 员工名）。
    serve.get_json("/api/flow/graph");
    let log = String::from_utf8(std::fs::read(sb.hc_log()).unwrap()).unwrap();
    let root_gets = log
        .split("__CALL__\0")
        .filter(|call| *call == "get\0t12j\0--json\0")
        .count();
    assert_eq!(root_gets, 3, "{log}");
}

/// 节点带 doing 与解析后的汇报对象（PLAN §4.33）：前端按 `reports_to` 连线，没有标签的不连。
#[test]
fn flow_graph_nodes_carry_doing_and_report_target() {
    let (sb, _, _) = sandbox();
    let info = json!({ "address": "t15a", "labels": { "crew": "1", "crew.staff": "fe-dev",
        "crew.reports_to": "architect-agent-flow", "crew.doing": "build the page" } });
    std::fs::write(get_dir(&sb).join("t15a.json"), info.to_string()).unwrap();
    let serve = Serve::start(&sb);
    let api = without_time(serve.get_json("/api/flow/graph"));
    let pick = |i: usize| {
        let n = &api["nodes"][i];
        json!([
            n["address"],
            n["doing"],
            n["reports_to"],
            n["report_source"]
        ])
    };
    assert_eq!(pick(0), json!(["t12j", null, null, null]));
    assert_eq!(pick(1), json!(["t14m", null, null, null]));
    assert_eq!(pick(2), json!(["t15a", "build the page", "t14m", "label"]));
}

#[test]
fn flow_graph_all_list_failure_keeps_nodes() {
    let (mut sb, _, _) = sandbox();
    // `--all` 的回复不是 JSON：全量列表失败，第一次 `hc ls` 照常。
    sb.set_env("FAKE_HC_LS_ALL_REPLY", "not json");
    let serve = Serve::start(&sb);
    let api = without_time(serve.get_json("/api/flow/graph"));
    let mut nodes = expected_nodes();
    // 根是否存在未知：present 为 null，终端字段也拿不到。
    nodes[0] = json!({"address": "t12j", "kind": "root", "parent": null, "present": null, "cycle": false,
        "alias": null, "work": null, "name": null, "where": null, "agent": null, "state": null, "status": null,
        "staff": null, "title": null, "model": null,
        "doing": null, "reports_to": null, "report_source": null, "turn": null, "seen_turn": null});
    assert_eq!(api, json!({ "nodes": nodes, "others": null }));
}

#[test]
fn flow_graph_hc_failure_returns_502_with_hint() {
    let (mut sb, _, _) = sandbox();
    sb.set_env("FAKE_HC_EXIT", "4");
    let serve = Serve::start(&sb);
    serve.get("/api/flow/graph").assert_rejected(502);
}

#[test]
fn flow_graph_requires_token() {
    let (sb, _, _) = sandbox();
    let serve = Serve::start(&sb);
    let host = serve.host();
    serve
        .request("GET", "/api/flow/graph", &[("Host", &host)])
        .assert_rejected(401);
    // 没碰 hc。
    assert!(!sb.hc_log().exists());
}

#[test]
fn flow_nodes_copy_turn_and_seen_turn() {
    // 完成 / 空闲（PLAN §4.8）：节点照抄终端对象上的 `turn`（hc ls）与 `seen_turn`（`herdr.seen` label）。
    let (mut sb, mut crew, _) = sandbox();
    crew["terminals"][1]["turn"] = json!(3);
    sb.set_env("FAKE_HC_LS_REPLY", crew.to_string());
    let info = json!({ "address": "t15a",
                       "labels": { "crew": "1", "crew.staff": "fe-dev", "herdr.seen": "2" } });
    std::fs::write(get_dir(&sb).join("t15a.json"), info.to_string()).unwrap();
    let serve = Serve::start(&sb);
    let api = serve.get_json("/api/flow/graph");
    let node = |address: &str| {
        api["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["address"] == address)
            .cloned()
            .unwrap()
    };
    assert_eq!(node("t15a")["turn"], 3, "{api}");
    assert_eq!(node("t15a")["seen_turn"], 2, "{api}");
    assert_eq!(node("t14m")["turn"], Value::Null, "hc ls 没有 turn");
    assert_eq!(node("t14m")["seen_turn"], Value::Null, "没有已读标签");
}
