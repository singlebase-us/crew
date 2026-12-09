//! 工作时长（PLAN §4.38）：serve 跟随假 hc 的 `events` 流记下每次工作的累计，`/api/instances` 与
//! `/api/flow/graph` 按同一轮 `hc get` 的状态、`turn` 给出 `work`。
//!
//! 跟随线程在第一次请求时才起、按事件到达时刻计时，所以这里轮询接口直到 `work` 出现（有期限），
//! 时长只断言范围：受阻的时间不在里面、各段的和在里面。

mod common;

use common::Sandbox;
use common::serve::Serve;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::{Duration, Instant};

const STATUS_MS: i64 = 1_796_805_521_127;
const WAIT: Duration = Duration::from_secs(10);

/// 一个 crew 实例 t1（员工 glob），`hc get` 的状态、`turn` 由测试给；`events` 的脚本另给。
fn sandbox(get: Value, events: &[Value]) -> (Sandbox, PathBuf) {
    let mut sb = Sandbox::new();
    sb.add_staff(
        "glob",
        "name = \"glob\"\ntitle = \"G\"\nagent = \"pi\"\nscope = \"global\"\n",
    );
    sb.set_env(
        "FAKE_HC_LS_REPLY",
        r#"{"hidden_finished":0,"terminals":[{"address":"t1","name":"glob-x","agent":"pi","state":"live","status":"working","turn":0}]}"#,
    );
    let dir = sb.root().join("hc-get");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("t1.json"), get.to_string()).unwrap();
    sb.set_env("FAKE_HC_GET_DIR", &dir);
    let script = sb.root().join("events.jsonl");
    let lines: Vec<String> = events.iter().map(Value::to_string).collect();
    std::fs::write(&script, lines.join("\n")).unwrap();
    sb.set_env("FAKE_HC_EVENTS_FILE", &script);
    let log = sb.root().join("events.log");
    sb.set_env("FAKE_HC_EVENTS_LOG", &log);
    (sb, log)
}

fn hc_get(state: &str, turn: u64, status_ms: i64) -> Value {
    json!({ "address": "t1", "name": "glob-x", "state": "live",
            "labels": { "crew": "1", "crew.staff": "glob" },
            "status": { "app": "pi", "state": state }, "status_ms": status_ms, "turn": turn })
}

fn snapshot(terminals: Value) -> Value {
    json!({ "channel": null, "seq": 0, "terminals": terminals })
}

fn event(kind: &str, data: Value) -> Value {
    json!({ "jsonrpc": "2.0", "method": "event",
            "params": { "data": data, "seq": 1, "terminal": "t1", "type": kind } })
}

fn status(state: &str) -> Value {
    event(
        "status",
        json!({ "records": {}, "reported": true, "status": { "app": "pi", "state": state } }),
    )
}

fn turn(state: &str, turn: u64) -> Value {
    event("turn", json!({ "state": state, "turn": turn }))
}

fn pause(ms: u64) -> Value {
    json!({ "sleep_ms": ms })
}

/// 反复请求 `path`，直到 `pick` 取到的 `work` 不是 `null`；到期 panic。
fn wait_for_work(serve: &Serve, path: &str, pick: impl Fn(&Value) -> Value) -> Value {
    let started = Instant::now();
    loop {
        let work = pick(&serve.get_json(path));
        if !work.is_null() {
            return work;
        }
        assert!(started.elapsed() < WAIT, "{path} 等了 {WAIT:?} 仍没有 work");
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn instances_carry_work_for_a_working_terminal_seen_from_its_start() {
    // 快照里 t1 正在 working 且 turn = 0：从没离开过 working，前面没有被打断的段。
    let (sb, _) = sandbox(
        hc_get("working", 0, STATUS_MS),
        &[snapshot(
            json!([{ "address": "t1", "status": { "state": "working" },
                            "status_ms": STATUS_MS, "turn": 0 }]),
        )],
    );
    let serve = Serve::start(&sb);
    let work = wait_for_work(&serve, "/api/instances", |api| {
        api["terminals"][0]["work"].clone()
    });
    assert_eq!(work, json!({ "worked_ms": 0, "since_ms": STATUS_MS }));
    // 协作图的节点照抄同一个值。
    let graph = serve.get_json("/api/flow/graph");
    assert_eq!(graph["nodes"][0]["work"], work, "{graph}");
}

#[test]
fn flow_nodes_carry_the_total_after_a_block_and_resume() {
    // working 400 ms → 受阻 600 ms → working 400 ms → done：总时长约 800 ms，不含受阻的 600 ms。
    let (sb, _) = sandbox(
        hc_get("done", 2, STATUS_MS),
        &[
            snapshot(json!([])),
            event(
                "created",
                json!({ "address": "t1", "status": null, "turn": 0 }),
            ),
            status("working"),
            pause(400),
            status("blocked"),
            turn("blocked", 1),
            pause(600),
            status("working"),
            pause(400),
            status("done"),
            turn("done", 2),
        ],
    );
    let serve = Serve::start(&sb);
    let work = wait_for_work(&serve, "/api/flow/graph", |graph| {
        graph["nodes"][0]["work"].clone()
    });
    assert_eq!(work["since_ms"], Value::Null, "{work}");
    let worked = work["worked_ms"].as_u64().unwrap();
    assert!(
        (800..1400).contains(&worked),
        "两段 working 约 800 ms，受阻的 600 ms 不算：{work}"
    );
}

#[test]
fn a_block_after_done_does_not_carry_the_old_work() {
    // 评审 P1-1：working 600 ms → done → 受阻 400 ms → working 400 ms → done。受阻不是从 working 进入的，
    // 不属于上一次工作：最后这次只算 400 ms，不是 1000 ms。
    let (sb, _) = sandbox(
        hc_get("done", 2, STATUS_MS),
        &[
            snapshot(json!([])),
            event(
                "created",
                json!({ "address": "t1", "status": null, "turn": 0 }),
            ),
            status("working"),
            pause(600),
            status("done"),
            turn("done", 1),
            status("blocked"),
            pause(400),
            status("working"),
            pause(400),
            status("done"),
            turn("done", 2),
        ],
    );
    let serve = Serve::start(&sb);
    let work = wait_for_work(&serve, "/api/flow/graph", |graph| {
        graph["nodes"][0]["work"].clone()
    });
    let worked = work["worked_ms"].as_u64().unwrap();
    assert!(
        (400..900).contains(&worked),
        "只算最后一段约 400 ms：{work}"
    );
}

#[test]
fn work_is_null_when_serve_joined_in_the_middle() {
    // 快照时 t1 已在 working 且离开过 working（turn = 3）：之前可能有被受阻打断的段，不显示。
    // 同一个快照里的 t2（turn = 0）有 work，说明快照已经读到了。
    let (mut sb, _) = sandbox(
        hc_get("working", 3, STATUS_MS),
        &[snapshot(json!([
            { "address": "t1", "status": { "state": "working" }, "status_ms": STATUS_MS, "turn": 3 },
            { "address": "t2", "status": { "state": "working" }, "status_ms": STATUS_MS, "turn": 0 },
        ]))],
    );
    sb.set_env(
        "FAKE_HC_LS_REPLY",
        r#"{"hidden_finished":0,"terminals":[{"address":"t1","name":"glob-x","agent":"pi","state":"live","status":"working","turn":3},{"address":"t2","name":"glob-y","agent":"pi","state":"live","status":"working","turn":0}]}"#,
    );
    let dir = sb.root().join("hc-get");
    let t2 = json!({ "address": "t2", "name": "glob-y", "state": "live",
                     "labels": { "crew": "1", "crew.staff": "glob" },
                     "status": { "state": "working" }, "status_ms": STATUS_MS, "turn": 0 });
    std::fs::write(dir.join("t2.json"), t2.to_string()).unwrap();
    let serve = Serve::start(&sb);
    let by_address = |api: &Value, address: &str| {
        api["terminals"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["address"] == address)
            .map(|t| t["work"].clone())
            .unwrap()
    };
    wait_for_work(&serve, "/api/instances", |api| by_address(api, "t2"));
    let api = serve.get_json("/api/instances");
    assert_eq!(by_address(&api, "t1"), Value::Null, "{api}");
}

#[test]
fn the_event_stream_is_reopened_after_it_ends() {
    let (mut sb, log) = sandbox(hc_get("idle", 0, STATUS_MS), &[snapshot(json!([]))]);
    sb.set_env("FAKE_HC_EVENTS_EXIT", "1");
    let serve = Serve::start(&sb);
    serve.get_json("/api/instances");
    // 第一次重连在 1 秒后。
    let started = Instant::now();
    loop {
        let log = std::fs::read_to_string(&log).unwrap_or_default();
        let starts: Vec<&str> = log.lines().collect();
        if starts.len() >= 2 {
            // 完整 argv：每次都是同一条命令。
            assert!(starts.iter().all(|l| *l == "events --json"), "{starts:?}");
            break;
        }
        assert!(
            started.elapsed() < WAIT,
            "hc events 只起了这些次：{starts:?}"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}
