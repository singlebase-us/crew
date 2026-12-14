//! `crew serve --stdio`（PLAN §4.31.2）：桌面外壳经 stdin / stdout 帧与 serve 通信。
//!
//! 与 HTTP 走同一套路由（`App::dispatch`），这里只验证传输本身：hello、请求往返（含写请求、
//! `ETag` / `If-Match`）、终端流的数据与 CREDIT、关闭、stdin EOF 收尾，以及 magic 行之后只有帧。

mod common;

use common::Sandbox;
use common::stdio::{
    HELLO, StdioServe, TERM_CLOSE, TERM_CREDIT, TERM_DATA, TERM_ERROR, TERM_OPEN, TERM_TEXT,
};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const GLOBAL: &str = r#"
name = "glob"
title = "全局员工"
agent = "pi"
scope = "global"
"#;

fn sandbox() -> Sandbox {
    let sb = Sandbox::new();
    sb.add_staff("glob", GLOBAL);
    sb.write_crew_file("staff/glob/PROFILE.md", "# glob\n");
    sb
}

#[test]
fn hello_carries_the_api_level_and_build() {
    let sb = sandbox();
    let serve = StdioServe::start(&sb);
    assert_eq!(serve.preamble, "", "magic 行之前不该有输出");
    let hello = serve.next();
    assert_eq!((hello.channel, hello.kind), (0, HELLO));
    let body = hello.json();
    assert_eq!(body["api"], crew::serve::API_LEVEL);
    assert_eq!(body["build"]["version"], env!("CARGO_PKG_VERSION"));
    assert!(
        body["build"]["commit"]
            .as_str()
            .is_some_and(|c| !c.is_empty()),
        "{body}"
    );
}

#[test]
fn a_request_round_trips_like_http() {
    let sb = sandbox();
    let mut serve = StdioServe::start(&sb);
    serve.next(); // hello

    // 读请求：与 `crew staff --json` 同一份结构。
    let staff = serve.request(1, &json!({ "method": "GET", "path": "/api/staff" }));
    assert_eq!(staff["status"], 200, "{staff}");
    assert_eq!(staff["content_type"], "application/json; charset=utf-8");
    let listed: Value = serde_json::from_str(staff["body"].as_str().unwrap()).unwrap();
    let cli: Value = serde_json::from_str(&sb.run(&["staff", "--json"]).stdout).unwrap();
    assert_eq!(listed, cli);

    // 拒绝路径：{error, hint}，状态码与 HTTP 相同。
    let missing = serve.request(2, &json!({ "method": "GET", "path": "/api/staff/nobody" }));
    assert_eq!(missing["status"], 404, "{missing}");
    let body: Value = serde_json::from_str(missing["body"].as_str().unwrap()).unwrap();
    assert!(
        body["hint"].as_str().is_some_and(|h| !h.is_empty()),
        "{body}"
    );

    // 写请求：ETag 带回来，If-Match 原样生效（进唯一的写线程）。
    let doc = serve.request(
        3,
        &json!({ "method": "GET", "path": "/api/staff/glob/docs/profile" }),
    );
    let etag = doc["etag"].as_str().expect("GET 带 ETag").to_owned();
    let saved = serve.request(
        4,
        &json!({
            "method": "PUT",
            "path": "/api/staff/glob/docs/profile",
            "body": json!({ "text": "# glob\n\n新档案。\n" }).to_string(),
            "if_match": etag,
        }),
    );
    assert_eq!(saved["status"], 200, "{saved}");
    assert_eq!(
        std::fs::read_to_string(sb.crew_home().join("staff/glob/PROFILE.md")).unwrap(),
        "# glob\n\n新档案。\n"
    );
    let stale = serve.request(
        5,
        &json!({
            "method": "PUT",
            "path": "/api/staff/glob/docs/profile",
            "body": json!({ "text": "又一版" }).to_string(),
            "if_match": etag,
        }),
    );
    assert_eq!(stale["status"], 409, "旧版本号要被拒：{stale}");

    // 查询串原样转给路由。
    let log = serve.request(
        6,
        &json!({ "method": "GET", "path": "/api/staff/glob/memory/log?n=abc" }),
    );
    assert_eq!(log["status"], 400, "{log}");

    // 帧本身不合规：400，连接不断。
    let bad = serve.request(7, &json!({ "verb": "GET" }));
    assert_eq!(bad["status"], 400, "{bad}");
    let again = serve.request(8, &json!({ "method": "GET", "path": "/api/lint" }));
    assert_eq!(again["status"], 200, "{again}");
}

#[test]
fn a_terminal_stream_forwards_data_and_credit() {
    let mut sb = sandbox();
    sb.set_env("FAKE_HC_SCREEN", "$ hello\r\n");
    sb.set_env("FAKE_HC_SCREEN2", "second\r\n");
    let mut serve = StdioServe::start(&sb);
    serve.next(); // hello
    serve.send_json(
        5,
        TERM_OPEN,
        &json!({ "path": "/api/terminals/t1/ws?cols=132&rows=43" }),
    );
    let size = serve.expect(5, TERM_TEXT);
    assert_eq!(size.json(), json!({ "cols": 132, "rows": 43 }));
    let screen = serve.expect(5, TERM_DATA);
    assert_eq!(screen.payload, b"$ hello\r\n");
    // serve 不替页面给 hc 记 CREDIT：外壳不发，第二段就不来。
    assert!(
        serve.next_within(Duration::from_millis(400)).is_none(),
        "没有 TERM_CREDIT 时 hc 不该收到回执"
    );
    serve.send(5, TERM_CREDIT, &9_u32.to_le_bytes());
    let second = serve.expect(5, TERM_DATA);
    assert_eq!(second.payload, b"second\r\n");

    // 尺寸与键入原样转给 hc（假 hc 把收到的帧回显成一行文本）。
    serve.send_json(5, TERM_TEXT, &json!({ "cols": 100, "rows": 30 }));
    let echoed = serve.expect(5, TERM_DATA);
    assert!(
        String::from_utf8_lossy(&echoed.payload).starts_with("resize "),
        "{echoed:?}"
    );
    serve.send(5, TERM_DATA, b"ls\x1c\r");
    let typed = serve.expect(5, TERM_DATA);
    // Ctrl+\ 被去掉（同 WS），只剩 `ls\r`。
    assert_eq!(String::from_utf8_lossy(&typed.payload), "input 6c730d\r\n");

    // 外壳关流：hc 那头收到 CLOSE，serve 不再为这个流发帧。
    serve.send(5, TERM_CLOSE, b"");
    wait_for_close(&sb);
    let rest = serve.close_and_drain();
    assert!(
        rest.iter().all(|f| f.channel != 5),
        "关掉的流不该再有帧：{rest:?}"
    );
}

#[test]
fn a_finished_terminal_closes_with_4000_and_a_bad_open_is_an_error() {
    let mut sb = sandbox();
    sb.set_env("FAKE_HC_SCREEN", "$ exit 3\r\n");
    sb.set_env("FAKE_HC_CLOSE", "1");
    sb.set_env(
        "FAKE_HC_GET_REPLY",
        r#"{"address":"t1","state":"finished","exit_code":3}"#,
    );
    let mut serve = StdioServe::start(&sb);
    serve.next(); // hello
    serve.send_json(
        1,
        TERM_OPEN,
        &json!({ "path": "/api/terminals/t1/ws?cols=80&rows=24" }),
    );
    serve.expect(1, TERM_TEXT);
    let closed = serve.expect(1, TERM_CLOSE);
    assert_eq!(
        closed.json(),
        json!({ "code": 4000, "reason": r#"{"exit_code":3}"# })
    );

    serve.send_json(2, TERM_OPEN, &json!({ "path": "/api/terminals/t1/ws" }));
    let error = serve.expect(2, TERM_ERROR).json();
    assert_eq!(error["status"], 400, "缺 cols/rows：{error}");
    assert!(
        error["hint"].as_str().is_some_and(|h| !h.is_empty()),
        "{error}"
    );

    serve.send_json(3, TERM_OPEN, &json!({ "path": "/api/staff" }));
    assert_eq!(serve.expect(3, TERM_ERROR).json()["status"], 400);
}

#[test]
fn stdin_eof_stops_the_server() {
    let sb = sandbox();
    let mut serve = StdioServe::start(&sb);
    serve.next(); // hello
    let rest = serve.close_and_drain();
    assert!(rest.is_empty(), "{rest:?}");
    let status = serve
        .wait_exit(Duration::from_secs(8))
        .expect("stdin 关闭后 serve 要退出");
    assert!(status.success(), "{status:?}");
}

/// magic 行之后只有帧：一整轮请求、终端、关闭之后读到 EOF，中间没有一个多余的字节
/// （`--stdio` 一启动就把 fd 1 指到 stderr，PLAN §4.31.2）。
#[test]
fn nothing_but_frames_follow_the_magic_line() {
    let mut sb = sandbox();
    sb.set_env("FAKE_HC_SCREEN", "$ hi\r\n");
    let mut serve = StdioServe::start(&sb);
    serve.next(); // hello
    serve.request(1, &json!({ "method": "GET", "path": "/api/instances" }));
    serve.request(2, &json!({ "method": "GET", "path": "/api/flow/graph" }));
    serve.send_json(
        3,
        TERM_OPEN,
        &json!({ "path": "/api/terminals/t1/ws?cols=80&rows=24" }),
    );
    serve.expect(3, TERM_DATA);
    serve.close_and_drain();
    assert!(serve.wait_exit(Duration::from_secs(8)).is_some());
}

/// 假 hc 在 `connect` 收到 CLOSE 帧后记一条 `close`。
fn wait_for_close(sb: &Sandbox) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        let log = std::fs::read(sb.hc_log()).unwrap_or_default();
        if log.split(|b| *b == 0).any(|part| part == b"close") {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("10 秒内假 hc 没收到 CLOSE");
}

// —— 员工变更事件（PLAN §4.35）：真实的系统文件事件，临时 CREW_HOME ——

/// 等事件最多这么久（去抖最长 1 s，再留足 CI 的余量）。
const EVENT_WAIT: Duration = Duration::from_secs(5);
/// 断言「没有事件」时等这么久：比最长去抖 1 s 长。
const QUIET_WAIT: Duration = Duration::from_secs(2);

fn events_serve(sb: &Sandbox) -> StdioServe {
    let serve = StdioServe::start(sb);
    assert_eq!(serve.next().kind, HELLO);
    serve
}

/// 等到一条 staff 事件（payload 逐字），然后 2 s 内不再有第二条。
fn expect_one_event(serve: &StdioServe, after: &str) {
    let event = serve
        .next_event(EVENT_WAIT)
        .unwrap_or_else(|| panic!("{after} 之后 5 s 内没有 EVENT 帧"));
    assert_eq!(event.channel, 0);
    assert_eq!(event.payload, br#"{"topic":"staff"}"#);
    expect_no_event(serve, after);
}

fn expect_no_event(serve: &StdioServe, after: &str) {
    if let Some(extra) = serve.next_event(QUIET_WAIT) {
        panic!(
            "{after} 之后不该再有 EVENT 帧：{:?}",
            String::from_utf8_lossy(&extra.payload)
        );
    }
}

#[test]
fn hiring_from_the_cli_pushes_one_staff_event() {
    let sb = sandbox();
    let serve = events_serve(&sb);
    sb.run(&[
        "hire", "fe-dev", "--agent", "pi", "--title", "front", "--scope", "global",
    ])
    .assert_code(0);
    expect_one_event(&serve, "crew hire");
}

#[test]
fn rename_delete_and_memory_add_each_push_an_event() {
    let sb = sandbox();
    let serve = events_serve(&sb);
    sb.run(&[
        "mem",
        "glob",
        "add",
        "--title",
        "a note",
        "a note from the CLI",
    ])
    .assert_code(0);
    expect_one_event(&serve, "crew mem add");
    sb.run(&["rename", "glob", "renamed"]).assert_code(0);
    expect_one_event(&serve, "crew rename");
    sb.run(&["delete", "renamed", "--confirm", "renamed"])
        .assert_code(0);
    expect_one_event(&serve, "crew delete");
}

#[test]
fn config_toml_change_pushes_an_event() {
    let sb = sandbox();
    let serve = events_serve(&sb);
    sb.write_crew_file("config.toml", "[skills]\n");
    expect_one_event(&serve, "writing config.toml");
    // 根目录上别的文件不算。
    sb.write_crew_file("recent.json", "{}");
    sb.write_crew_file("notes.md", "x");
    expect_no_event(&serve, "writing other files at the root");
}

#[test]
fn reads_and_refused_writes_push_no_event() {
    let sb = sandbox();
    let mut serve = events_serve(&sb);
    for (id, path) in [
        (1, "/api/staff"),
        (2, "/api/lint"),
        (3, "/api/staff/glob"),
        (4, "/api/staff/glob/memory"),
        (5, "/api/staff"),
    ] {
        let reply = serve.request(id, &json!({ "method": "GET", "path": path }));
        assert_eq!(reply["status"], 200, "{path}: {reply}");
    }
    sb.run(&["mem", "glob", "list"]).assert_code(0);
    // 凭据命中：持过 StaffLock，什么都没写。
    sb.run(&[
        "mem",
        "glob",
        "add",
        "--title",
        "a key",
        "key=sk-FAKE0000000000000000",
    ])
    .assert_refused_with_hint();
    expect_no_event(&serve, "reads and a refused write");
}

#[test]
fn staff_dir_created_after_start_is_watched() {
    let sb = Sandbox::new();
    std::fs::create_dir_all(sb.crew_home()).unwrap();
    assert!(!sb.crew_home().join("staff").exists());
    let serve = events_serve(&sb);
    sb.add_staff("late", GLOBAL);
    expect_one_event(&serve, "creating staff/ after serve started");
    // 新建的 staff/ 也递归监听上了。
    sb.write_crew_file("staff/late/PROFILE.md", "# late\n");
    expect_one_event(&serve, "writing inside the new staff/");
}

#[test]
fn staff_dir_replaced_while_running_is_watched_again() {
    let sb = sandbox();
    let serve = events_serve(&sb);
    // 删掉再马上建回来（同一个去抖窗口里）：旧的递归监听随旧目录没了，要重新加上。
    let staff = sb.crew_home().join("staff");
    std::fs::remove_dir_all(&staff).unwrap();
    std::fs::create_dir(&staff).unwrap();
    expect_one_event(&serve, "replacing staff/");
    sb.add_staff("again", GLOBAL);
    expect_one_event(&serve, "hiring into the new staff/");
}

/// 没有 hc 的 `PATH`，但 crew 找项目根要用的 git 还在：Linux 上是系统目录，原生 Windows 上 git 没有
/// 固定目录，取宿主 `PATH` 里不含 `hc.exe` 的那些项。
fn path_without_hc() -> std::ffi::OsString {
    if cfg!(windows) {
        let host = std::env::var_os("PATH").unwrap_or_default();
        let kept = std::env::split_paths(&host).filter(|dir| !dir.join("hc.exe").exists());
        std::env::join_paths(kept).expect("PATH 项里没有分号")
    } else {
        "/usr/bin:/bin".into()
    }
}

/// PLAN §4.37：没有 hc 时 serve 照常起来，hello 之后 `GET /api/hc` 报 `missing`。
#[test]
fn serve_starts_without_hc() {
    let mut sb = sandbox();
    sb.without_hc().path(path_without_hc());
    let mut serve = StdioServe::start(&sb);
    let hello = serve.next();
    assert_eq!((hello.channel, hello.kind), (0, HELLO));
    assert_eq!(hello.json()["api"], crew::serve::API_LEVEL);
    let reply = serve.request(1, &json!({ "method": "GET", "path": "/api/hc" }));
    assert_eq!(reply["status"], 200, "{reply}");
    let view: Value = serde_json::from_str(reply["body"].as_str().unwrap()).unwrap();
    assert_eq!(view["state"], "missing");
    assert_eq!(view["installable"], true);
}

/// PLAN §4.37.3：安装的开始、日志、结束都以 `{"topic":"hc"}` 的 `EVENT` 帧送到：至少三条（开始、补发的日志、
/// 结束）。两条之间的最小间隔由 `hc::install::tests::throttle_sends_a_trailing_event` 验，这里不按接收时刻断言。
#[cfg(unix)]
#[test]
fn install_progress_arrives_as_hc_events() {
    let mut sb = sandbox();
    common::curl::install(&mut sb);
    sb.set_env("FAKE_CURL_MODE", "slow");
    let mut serve = StdioServe::start(&sb);
    serve.next(); // hello
    let started = serve.request(
        1,
        &json!({ "method": "POST", "path": "/api/hc/install", "body": "{}" }),
    );
    assert_eq!(started["status"], 202, "{started}");

    let mut hc_events = Vec::new();
    let until = Instant::now() + Duration::from_secs(20);
    let mut id = 2;
    loop {
        if let Some(event) = serve.next_event(Duration::from_millis(500))
            && event.payload == br#"{"topic":"hc"}"#
        {
            hc_events.push(Instant::now());
        }
        let reply = serve.request(id, &json!({ "method": "GET", "path": "/api/hc" }));
        id += 1;
        let view: Value = serde_json::from_str(reply["body"].as_str().unwrap()).unwrap();
        if view["job"]["phase"] != "running" {
            assert_eq!(view["job"]["phase"], "done", "{view}");
            break;
        }
        assert!(Instant::now() < until, "安装 20 秒还没结束：{view}");
    }
    // 结束那一条可能在最后一次 GET 之后才到。
    while let Some(event) = serve.next_event(Duration::from_secs(1)) {
        if event.payload == br#"{"topic":"hc"}"# {
            hc_events.push(Instant::now());
        }
    }
    assert!(
        hc_events.len() >= 3,
        "开始、日志、结束至少三条：{}",
        hc_events.len()
    );
}
