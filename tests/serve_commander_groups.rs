//! 前台 Commander 自当组头、失效的前台认领不算实例（报告 2026-12-01 orphan-commanders §5 A、B；
//! PLAN §4.8）。假 hc 给出 `hc ls` 三次（实例、`--all`、`--label crew.interactive=1`）的结果和
//! 要核对的终端的 `hc get`，记下完整 argv。

mod common;

use common::Sandbox;
use common::serve::Serve;
use serde_json::{Value, json};

/// t1mk：有效的前台 Commander（`crew.pid` 与前台进程组对得上），下面挂 t2；
/// t12q：旧认领（没有 `crew.pid`），前台是 `crew run commander`，下面挂 t3；
/// t30：失效认领（crew 被杀，前台回到 zsh），没人挂在下面；
/// t40：失效认领（core 重启后 herdr 换成的新 shell），下面还挂着 t41；
/// t50：有终端名（`hc run --name work` 起的）的有效认领，下面挂 t51；
/// t60：有终端名的失效认领，没人挂在下面（评审 2026-12-01 judge-review-commander-groups G2）。
fn crew_ls() -> Value {
    json!({ "hidden_finished": 0, "terminals": [
        { "address": "t1mk", "name": null, "parent": null, "state": "live", "status": "working" },
        { "address": "t2", "name": "fe-dev-x", "parent": "t1mk", "state": "live", "status": "idle" },
        { "address": "t12q", "name": null, "parent": null, "state": "live", "status": "done" },
        { "address": "t3", "name": "be-dev-y", "parent": "t12q", "state": "live", "status": "working" },
        { "address": "t30", "name": null, "parent": null, "state": "live", "status": "idle" },
        { "address": "t40", "name": null, "parent": null, "state": "live", "status": "idle" },
        { "address": "t41", "name": "scout-z", "parent": "t40", "state": "live", "status": "idle" },
        { "address": "t50", "name": "work", "parent": null, "state": "live", "status": "working" },
        { "address": "t51", "name": "qa-w", "parent": "t50", "state": "live", "status": "idle" },
        { "address": "t60", "name": "work2", "parent": null, "state": "live", "status": "idle" },
    ] })
}

/// `hc ls --label crew.interactive=1`：带前台认领标记的终端，有没有终端名都在里面。
fn claimed_ls() -> Value {
    let mut claimed = crew_ls();
    claimed["terminals"].as_array_mut().unwrap().retain(|t| {
        matches!(
            t["address"].as_str(),
            Some("t1mk" | "t12q" | "t30" | "t40" | "t50" | "t60")
        )
    });
    claimed
}

fn all_ls() -> Value {
    let mut all = crew_ls();
    for t in all["terminals"].as_array_mut().unwrap() {
        t["agent"] = json!("claude");
        t["where"] = json!("crew-rs / Crew");
    }
    all
}

fn claim(address: &str, pid: Option<&str>, foreground: Value) -> Value {
    let mut labels = json!({ "crew": "1", "crew.staff": "commander", "crew.project": "w-repo", "crew.interactive": "1" });
    if let Some(pid) = pid {
        labels["crew.pid"] = json!(pid);
    }
    json!({ "address": address, "pid": 100, "labels": labels, "foreground": foreground })
}

fn zsh() -> Value {
    json!({ "pid": 100, "argv": ["/usr/bin/zsh"], "name": "zsh", "cwd": "/w" })
}

fn sandbox() -> Sandbox {
    let mut sb = Sandbox::new();
    sb.set_env("FAKE_HC_LS_REPLY", crew_ls().to_string());
    sb.set_env("FAKE_HC_LS_LABEL_REPLY", crew_ls().to_string());
    sb.set_env("FAKE_HC_LS_ALL_REPLY", all_ls().to_string());
    sb.set_env("FAKE_HC_LS_CLAIMED_REPLY", claimed_ls().to_string());
    let dir = sb.root().join("hc-get");
    std::fs::create_dir_all(&dir).unwrap();
    let gets = [
        claim(
            "t1mk",
            Some("7120"),
            json!({ "pid": 7120, "argv": ["crew", "run", "commander"], "name": "crew", "cwd": "/w" }),
        ),
        claim(
            "t12q",
            None,
            json!({ "pid": 9001, "argv": ["crew", "run", "commander"], "name": "crew", "cwd": "/w" }),
        ),
        claim("t30", Some("7300"), zsh()),
        claim("t40", Some("7400"), zsh()),
        claim(
            "t50",
            Some("7500"),
            json!({ "pid": 7500, "argv": ["crew", "run", "commander"], "name": "crew", "cwd": "/w" }),
        ),
        claim("t60", Some("7600"), zsh()),
    ];
    for get in gets {
        let address = get["address"].as_str().unwrap().to_owned();
        std::fs::write(dir.join(format!("{address}.json")), get.to_string()).unwrap();
    }
    sb.set_env("FAKE_HC_GET_DIR", &dir);
    sb
}

fn hc_calls(sb: &Sandbox) -> Vec<Vec<String>> {
    let bytes = std::fs::read(sb.hc_log()).unwrap_or_default();
    let mut calls = vec![Vec::new()];
    for token in String::from_utf8_lossy(&bytes).split('\0') {
        match token {
            "" => {}
            "__CALL__" => calls.push(Vec::new()),
            _ => calls.last_mut().unwrap().push(token.to_owned()),
        }
    }
    calls.pop();
    calls
}

fn call(argv: &[&str]) -> Vec<String> {
    argv.iter().map(|s| (*s).to_owned()).collect()
}

fn header(address: &str, staff: Value, status: &str) -> Value {
    json!({ "address": address, "name": null, "alias": null, "agent": "claude", "status": status, "state": "live",
            "where": "crew-rs / Crew", "present": true, "staff": staff,
            "doing": null, "reports_to": null, "liaisons": [] })
}

#[test]
fn live_foreground_commanders_head_their_own_groups() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let api = serve.get_json("/api/instances");
    let mut terminals = crew_ls()["terminals"].as_array().unwrap().clone();
    terminals.retain(|t| !matches!(t["address"].as_str(), Some("t30" | "t40" | "t60")));
    for t in &mut terminals {
        // 显示名（§4.8）：假 hc 没有 `crew.alias`，所以是 `null`。
        t["alias"] = json!(null);
        if t["name"].is_null() {
            t["staff"] = json!("commander");
        }
        // 网页 shell 里前台 `crew run`：有名字、认领有效（t50）也带 `staff`（PLAN §4.8）。
        if t["address"] == "t50" {
            t["staff"] = json!("commander");
        }
        // 汇报关系（PLAN §4.33）：这些终端都没有汇报标签。
        t["doing"] = Value::Null;
        t["reports_to"] = Value::Null;
        t["liaisons"] = json!([]);
    }
    assert_eq!(
        api,
        json!({
            "hidden_finished": 0,
            "terminals": terminals,
            "tree": [
                { "parent": header("t1mk", json!("commander"), "working"),
                  "children": [{ "address": "t2", "children": [] }] },
                { "parent": header("t12q", json!("commander"), "done"),
                  "children": [{ "address": "t3", "children": [] }] },
                // 失效认领的终端只是人自己的 shell：下面有实例时当普通组头，不报员工名。
                { "parent": header("t40", Value::Null, "idle"),
                  "children": [{ "address": "t41", "children": [] }] },
                // 有终端名的有效认领也自当组头；失效的 t60 不见了（G2）。名字照旧，另带 `staff`：
                // 网页 shell 里前台 `crew run` 时按员工显示（PLAN §4.8）。
                { "parent": { "address": "t50", "name": "work", "alias": null, "agent": "claude",
                              "status": "working", "state": "live", "where": "crew-rs / Crew", "present": true,
                              "staff": "commander", "doing": null, "reports_to": null, "liaisons": [] },
                  "children": [{ "address": "t51", "children": [] }] },
            ],
            "shells": [],
        })
    );
    let first = vec![
        call(&["ls", "--json", "--label", "crew=1"]),
        call(&["ls", "--json", "--all"]),
        call(&["ls", "--json", "--label", "crew.interactive=1"]),
        call(&["get", "t1mk", "--json"]),
        call(&["get", "t12q", "--json"]),
        call(&["get", "t30", "--json"]),
        call(&["get", "t40", "--json"]),
        call(&["get", "t50", "--json"]),
        call(&["get", "t60", "--json"]),
        // 有终端名的实例也各问一次显示名（§4.8），与员工名共用同一次 `hc get`。
        call(&["get", "t2", "--json"]),
        call(&["get", "t3", "--json"]),
        call(&["get", "t41", "--json"]),
        call(&["get", "t51", "--json"]),
        // 汇报关系每次现问（PLAN §4.33）：先各实例，再不在实例里的组头 t40。
        call(&["get", "t1mk", "--json"]),
        call(&["get", "t2", "--json"]),
        call(&["get", "t12q", "--json"]),
        call(&["get", "t3", "--json"]),
        call(&["get", "t41", "--json"]),
        call(&["get", "t50", "--json"]),
        call(&["get", "t51", "--json"]),
        call(&["get", "t40", "--json"]),
        call(&["ls", "--json", "--label", "crew.shell=1"]),
    ];
    assert_eq!(hc_calls(&sb), first);
    // 第二次请求：认领是否有效看此刻的前台，认领过的地址重新问；汇报关系照样现问。
    serve.get_json("/api/instances");
    let mut both = first.clone();
    both.extend(first[..3].iter().cloned());
    // 认领过的地址重新问。
    both.extend(first[3..9].iter().cloned());
    // 显示名 TTL 内不再问；汇报关系照样现问。没有 get 记录的终端问不到 label（假 hc 退出 1）：
    // 负缓存 10 秒内不重问。
    both.extend(first[13..].iter().cloned());
    assert_eq!(hc_calls(&sb), both);
}

#[test]
fn stale_claimed_terminal_cannot_be_ended_or_read_from_the_page() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let res = serve.get("/api/terminals/t30/cwd");
    res.assert_rejected(409);
    assert_eq!(
        res.json(),
        json!({
            "error": "terminal t30 is neither a staff instance, the parent of one, nor a shell opened from the page, so the page will not read its directory",
            "hint": "only the instances, group headers and shells listed in the sidebar are available here; read other terminals with hc get",
        })
    );
    let kill = serve.write("POST", "/api/terminals/t30/kill", &json!({}), None);
    assert_eq!(kill.status, 409, "{}", kill.body);
    assert_eq!(
        serde_json::from_str::<Value>(&kill.body).unwrap(),
        json!({
            "error": "terminal t30 is neither a staff instance, the parent of one, nor a shell opened from the page, so the page will not end it",
            "hint": "only the instances, group headers and shells listed in the sidebar can be ended here; end other terminals with hc kill",
        })
    );
    let refused = vec![
        call(&["ls", "--json", "--label", "crew=1"]),
        call(&["get", "t30", "--json"]),
        call(&["ls", "--json", "--all"]),
    ];
    // 有终端名的失效认领同样拒绝（G2）。
    let named = serve.write("POST", "/api/terminals/t60/kill", &json!({}), None);
    assert_eq!(named.status, 409, "{}", named.body);
    let mut expected = refused.clone();
    expected.extend(refused);
    expected.extend([
        call(&["ls", "--json", "--label", "crew=1"]),
        call(&["get", "t60", "--json"]),
        call(&["ls", "--json", "--all"]),
    ]);
    assert_eq!(hc_calls(&sb), expected, "失效认领：不读目录、不 kill");
}

#[test]
fn live_commander_and_stale_header_with_children_stay_endable() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    for address in ["t1mk", "t40"] {
        let res = serve.write(
            "POST",
            &format!("/api/terminals/{address}/kill"),
            &json!({}),
            None,
        );
        assert!(res.status < 300, "{address}: {} {}", res.status, res.body);
    }
    assert_eq!(
        hc_calls(&sb),
        vec![
            call(&["ls", "--json", "--label", "crew=1"]),
            // 没有名字、没人挂在下面才现查认领；t1mk 有实例挂着，是组头，直接放行。
            call(&["kill", "t1mk", "--json"]),
            call(&["ls", "--json", "--label", "crew=1"]),
            call(&["kill", "t40", "--json"]),
        ]
    );
}

#[test]
fn flow_graph_uses_the_same_groups() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let api = serve.get_json("/api/flow/graph");
    let nodes: Vec<(String, String, Value)> = api["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| {
            (
                n["address"].as_str().unwrap().to_owned(),
                n["kind"].as_str().unwrap().to_owned(),
                n["staff"].clone(),
            )
        })
        .collect();
    let s = |a: &str, k: &str, staff: Value| (a.to_owned(), k.to_owned(), staff);
    assert_eq!(
        nodes,
        [
            s("t1mk", "root", json!("commander")),
            s("t2", "staff", Value::Null),
            s("t12q", "root", json!("commander")),
            s("t3", "staff", Value::Null),
            s("t40", "root", Value::Null),
            s("t41", "staff", Value::Null),
            // 网页 shell 里前台 `crew run`：有名字、认领有效（t50）也带 `staff`（PLAN §4.8）。
            s("t50", "root", json!("commander")),
            s("t51", "staff", Value::Null),
        ]
    );
}
