//! `/api/flow/graph`（PLAN §4.16 FL1a）：假 hc 给出 `hc ls` 两次的结果和 `hc get` 的 label。

mod common;

use common::Sandbox;
use common::serve::Serve;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const ARCHITECT: &str = r#"
name = "architect"
title = "架构师"
agent = "pi"
model = "claude-opus-5-5"
scope = "project"
projects = ["/somewhere/else"]
"#;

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
    sb.add_staff("architect", ARCHITECT);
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
         "name": null, "where": "crew-rs / Leader", "agent": "pi", "state": "live", "status": "done",
         "staff": null, "title": null, "model": null},
        {"address": "t14m", "kind": "staff", "parent": "t12j", "present": true, "cycle": false,
         "name": "architect-agent-flow", "where": "crew-rs / 2", "agent": "pi", "state": "live", "status": "working",
         "staff": "architect", "title": "架构师", "model": "claude-opus-5-5"},
        {"address": "t15a", "kind": "staff", "parent": "t14m", "present": true, "cycle": false,
         "name": "fe-dev-flow", "where": "crew-rs / 3", "agent": "claude", "state": "live", "status": "idle",
         "staff": "fe-dev", "title": "前端工程师", "model": null}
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
    // 第二次请求：label 已缓存，不再 hc get。
    serve.get_json("/api/flow/graph");
    let log = String::from_utf8(std::fs::read(sb.hc_log()).unwrap()).unwrap();
    let calls: Vec<&str> = log.split("__CALL__\0").filter(|c| !c.is_empty()).collect();
    assert_eq!(
        calls,
        [
            "ls\0--json\0--label\0crew=1\0",
            "ls\0--json\0--all\0",
            "get\0t14m\0--json\0",
            "get\0t15a\0--json\0",
            "ls\0--json\0--label\0crew=1\0",
            "ls\0--json\0--all\0",
        ]
    );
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
        "name": null, "where": null, "agent": null, "state": null, "status": null,
        "staff": null, "title": null, "model": null});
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

// ---- /api/flow/activity（PLAN §4.17） ----

const PI_ID: &str = "01a20000-0000-4000-8000-0000000000a1";
const CLAUDE_ID: &str = "01a20000-0000-4000-8000-0000000000b2";
/// 夹具会话的 `session_meta.timestamp` 前 0.5 秒：codex 按时间窗定位。
const CREATED_MS: i64 = 1_795_572_000_000;

fn fixture(agent: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/sessions")
        .join(agent)
        .join("session.jsonl")
}

/// 把夹具拷进沙箱 HOME 里各 agent 的会话目录，返回拷过去的路径。
fn install_sessions(sb: &Sandbox) -> [PathBuf; 3] {
    let home = sb.home();
    let pi = home
        .join(".pi/agent/sessions/--w--")
        .join(format!("2026-11-25T02-00-00-000Z_{PI_ID}.jsonl"));
    let claude = home
        .join(".claude/projects/-w")
        .join(format!("{CLAUDE_ID}.jsonl"));
    let codex = home.join(
        ".codex/sessions/2026/11/25/rollout-2026-11-25T02-00-00-01a20000-0000-4000-8000-0000000000c3.jsonl",
    );
    for (agent, dest) in [("pi", &pi), ("claude", &claude), ("codex", &codex)] {
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
        std::fs::copy(fixture(agent), dest).unwrap();
    }
    [pi, claude, codex]
}

fn put_info(sb: &Sandbox, address: &str, labels: Value) {
    let dir = get_dir(sb);
    std::fs::create_dir_all(&dir).unwrap();
    let info = json!({ "address": address, "labels": labels, "cwd": "/w",
        "created_ms": CREATED_MS, "argv": [] });
    std::fs::write(dir.join(format!("{address}.json")), info.to_string()).unwrap();
}

/// 根 t0（pi，没有 `hc get`）下面三个员工：t1 pi、t2 claude、t3 codex。
fn three_agents() -> Sandbox {
    let mut sb = Sandbox::new();
    let crew = json!({ "terminals": [
        { "address": "t1", "name": "architect-flow", "parent": "t0", "agent": "pi", "state": "live", "cwd": "/w" },
        { "address": "t2", "name": "fe-dev-flow", "parent": "t1", "agent": "claude", "state": "live", "cwd": "/w" },
        { "address": "t3", "name": "be-flow", "parent": "t1", "agent": "codex", "state": "live", "cwd": "/w" },
    ] });
    let mut all = crew.clone();
    for t in [
        json!({ "address": "t0", "agent": "pi", "state": "live", "cwd": "/w" }),
        json!({ "address": "t9", "agent": "zsh", "state": "live", "cwd": "/w" }),
    ] {
        all["terminals"].as_array_mut().unwrap().push(t);
    }
    sb.set_env("FAKE_HC_LS_REPLY", crew.to_string());
    sb.set_env("FAKE_HC_LS_ALL_REPLY", all.to_string());
    sb.set_env("FAKE_HC_GET_DIR", get_dir(&sb));
    put_info(
        &sb,
        "t1",
        json!({ "crew": "1", "crew.staff": "architect", "crew.session": PI_ID }),
    );
    put_info(
        &sb,
        "t2",
        json!({ "crew": "1", "crew.staff": "fe-dev", "crew.session": CLAUDE_ID }),
    );
    put_info(&sb, "t3", json!({ "crew": "1", "crew.staff": "be" }));
    sb
}

fn ms(sec: i64) -> i64 {
    CREATED_MS + sec * 1000
}

fn len(path: &Path) -> u64 {
    std::fs::metadata(path).unwrap().len()
}

#[test]
fn flow_three_agents_edges_and_activity() {
    let sb = three_agents();
    let files = install_sessions(&sb);
    let serve = Serve::start(&sb);
    let api = without_time(serve.get_json("/api/flow/activity"));
    let file = |i: usize| files[i].display().to_string();
    let ok = |format: &str, i: usize| json!({ "status": "ok", "format": format, "read_bytes": len(&files[i]), "skipped_bytes": 0 });
    let exact = |by: &str, i: usize| json!({ "match": "exact", "by": by, "file": file(i) });
    let none = json!({ "match": "none", "by": null, "file": null });
    let expected = json!({
        "sessions": [
            {"address": "t0", "agent": "pi", "model": null, "session": none,
             "parse": {"status": "not_located", "hint": "hc get t0 失败，拿不到这个终端的 label 和 cwd；60 秒后重试"}},
            {"address": "t1", "agent": "pi", "model": "claude-opus-5-5",
             "session": exact("label", 0), "parse": ok("pi session v3", 0)},
            {"address": "t2", "agent": "claude", "model": "claude-sonnet-5-5",
             "session": exact("label", 1), "parse": ok("claude 2.1.300", 1)},
            {"address": "t3", "agent": "codex", "model": "gpt-5.5-codex",
             "session": exact("codex_window", 2), "parse": ok("codex 0.170.0", 2)},
        ],
        // t0 读不出：t0 → t1 来自 t1 的 recv；t2 收到 t1、t3 的消息不重复计数。
        "edges": [
            {"from": "t0", "to": "t1", "count": 1, "last_ms": ms(2), "seen_by": "receiver"},
            {"from": "t1", "to": "t2", "count": 1, "last_ms": ms(7), "seen_by": "sender"},
            {"from": "t1", "to": "t3", "count": 1, "last_ms": ms(7), "seen_by": "sender"},
            {"from": "t2", "to": "t1", "count": 1, "last_ms": ms(12), "seen_by": "sender"},
            {"from": "t3", "to": "t2", "count": 1, "last_ms": ms(16), "seen_by": "sender"},
        ],
        // apply_patch 里的 hc send、event_msg、function_call_output、toolResult、tool_result、
        // queue-operation、api-request-blob 都不算。
        "activity": [
            {"address": "t3", "ts_ms": ms(16), "kind": "tool", "tool": "exec_command", "hint": "→ fe-dev-flow", "repeat": 1},
            {"address": "t3", "ts_ms": ms(16), "kind": "send", "to": "fe-dev-flow", "to_address": "t2", "repeat": 1},
            {"address": "t3", "ts_ms": ms(15), "kind": "tool", "tool": "apply_patch", "hint": "flow.rs", "repeat": 1},
            {"address": "t3", "ts_ms": ms(14), "kind": "recv", "from": "t1", "repeat": 1},
            {"address": "t2", "ts_ms": ms(13), "kind": "recv", "from": "t3", "repeat": 1},
            {"address": "t2", "ts_ms": ms(12), "kind": "tool", "tool": "Bash", "hint": "→ t1", "repeat": 1},
            {"address": "t2", "ts_ms": ms(12), "kind": "send", "to": "t1", "to_address": "t1", "repeat": 1},
            {"address": "t2", "ts_ms": ms(9), "kind": "tool", "tool": "Read", "hint": "App.tsx", "repeat": 1},
            {"address": "t2", "ts_ms": ms(8), "kind": "recv", "from": "t1", "repeat": 1},
            {"address": "t1", "ts_ms": ms(7), "kind": "tool", "tool": "bash", "hint": "→ fe-dev-flow", "repeat": 1},
            {"address": "t1", "ts_ms": ms(7), "kind": "send", "to": "t3", "to_address": "t3", "repeat": 1},
            {"address": "t1", "ts_ms": ms(7), "kind": "send", "to": "fe-dev-flow", "to_address": "t2", "repeat": 1},
            {"address": "t1", "ts_ms": ms(6), "kind": "tool", "tool": "bash", "hint": "cargo test", "repeat": 2},
            {"address": "t1", "ts_ms": ms(3), "kind": "tool", "tool": "edit", "hint": "PLAN.md", "repeat": 1},
            {"address": "t1", "ts_ms": ms(2), "kind": "recv", "from": "t0", "repeat": 1},
        ],
    });
    assert_eq!(api, expected);
    // 第二次请求：没有新内容，结果不变（不重复计数）；label 已缓存。
    assert_eq!(without_time(serve.get_json("/api/flow/activity")), expected);
}

#[test]
fn flow_never_echoes_message_body() {
    let sb = three_agents();
    install_sessions(&sb);
    let serve = Serve::start(&sb);
    for _ in 0..2 {
        let body = serve.get("/api/flow/activity").json().to_string();
        assert!(body.contains("\"edges\""), "{body}");
        assert!(!body.contains("SENTINEL-BODY-"), "{body}");
    }
}

/// HOME、CREW_HOME、TMPDIR 下每个文件的路径、大小和修改时间。
fn snapshot(sb: &Sandbox) -> Vec<(PathBuf, u64, std::time::SystemTime)> {
    fn walk(dir: &Path, out: &mut Vec<(PathBuf, u64, std::time::SystemTime)>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries {
            let entry = entry.unwrap();
            let meta = std::fs::symlink_metadata(entry.path()).unwrap();
            out.push((entry.path(), meta.len(), meta.modified().unwrap()));
            if meta.is_dir() {
                walk(&entry.path(), out);
            }
        }
    }
    let mut out = Vec::new();
    for dir in [
        sb.home().to_owned(),
        sb.crew_home().to_owned(),
        sb.tmp_dir(),
    ] {
        walk(&dir, &mut out);
    }
    out.sort();
    out
}

#[test]
fn flow_writes_no_files() {
    let sb = three_agents();
    install_sessions(&sb);
    let serve = Serve::start(&sb);
    let before = snapshot(&sb);
    assert!(before.len() > 3, "{before:?}");
    for _ in 0..3 {
        serve.get_json("/api/flow/activity");
    }
    assert_eq!(snapshot(&sb), before);
}

#[test]
fn flow_format_changed_reports_missing_fields() {
    let sb = three_agents();
    let files = install_sessions(&sb);
    // pi 改了工具参数名：10 行 bash 调用没有 arguments.command。
    let mut text = std::fs::read_to_string(&files[0]).unwrap();
    for i in 0..10 {
        let call = json!({ "type": "toolCall", "id": format!("x{i}"), "name": "bash",
            "arguments": { "cmd": format!("hc send t2 SENTINEL-BODY-9{i}") } });
        let line = json!({ "type": "message", "timestamp": "2026-11-25T02:00:30.000Z",
            "message": { "role": "assistant", "content": [call] } });
        text += &format!("{line}\n");
    }
    std::fs::write(&files[0], &text).unwrap();
    let rows = text.lines().count();
    let serve = Serve::start(&sb);
    let api = serve.get_json("/api/flow/activity");
    assert_eq!(api["sessions"][1]["address"], "t1");
    assert_eq!(
        api["sessions"][1]["parse"],
        json!({ "status": "format_changed", "format": "pi session v3",
            "missing": ["message.content[].arguments.command"], "bad_rows": 10, "rows": rows })
    );
    // 格式变了的一端不作数：t1 → t2 改看 t2 的 recv。
    let edges = api["edges"].as_array().unwrap();
    assert!(
        edges.contains(
            &json!({"from": "t1", "to": "t2", "count": 1, "last_ms": ms(8), "seen_by": "receiver"})
        ),
        "{edges:?}"
    );
    assert!(!api.to_string().contains("SENTINEL-BODY-"));
}

#[test]
fn flow_unlocated_session_marked_none() {
    let sb = three_agents();
    // 没有任何会话文件；t1 的 label 指向一个不存在的会话。
    let serve = Serve::start(&sb);
    let api = without_time(serve.get_json("/api/flow/activity"));
    for s in api["sessions"].as_array().unwrap() {
        assert_eq!(
            s["session"],
            json!({ "match": "none", "by": null, "file": null }),
            "{s}"
        );
        assert_eq!(s["parse"]["status"], "not_located", "{s}");
        assert!(
            s["parse"]["hint"].as_str().is_some_and(|h| !h.is_empty()),
            "{s}"
        );
    }
    assert_eq!(
        (api["edges"].clone(), api["activity"].clone()),
        (json!([]), json!([]))
    );
}

#[test]
fn flow_activity_hc_failure_returns_502_with_hint() {
    let mut sb = three_agents();
    sb.set_env("FAKE_HC_EXIT", "4");
    let serve = Serve::start(&sb);
    serve.get("/api/flow/activity").assert_rejected(502);
}

#[test]
fn flow_activity_requires_token() {
    let sb = three_agents();
    let serve = Serve::start(&sb);
    let host = serve.host();
    serve
        .request("GET", "/api/flow/activity", &[("Host", &host)])
        .assert_rejected(401);
    assert!(!sb.hc_log().exists());
}
