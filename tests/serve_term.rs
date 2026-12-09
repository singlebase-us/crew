//! 终端查看（PLAN §4.23）：M0 只读快照与 M1 WebSocket 实时画面。
//!
//! 用假的 `hc`（`tests/fixtures/fake_hc.rs`）跑；WS 这一段自己发原始握手、自己解帧，
//! 因为要正好用 RFC 6455 的官方向量核对 `Sec-WebSocket-Accept`。

mod common;

use common::Sandbox;
use common::serve::Serve;
use std::io::{BufWriter, Read, Write};
use std::net::TcpStream;
use std::process::Stdio;
use std::time::{Duration, Instant};

/// RFC 6455 §1.3 的示例 key 与它对应的 Accept。
const RFC_KEY: &str = "dGhlIHNhbXBsZSBub25jZQ==";
const RFC_ACCEPT: &str = "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=";

fn sandbox() -> Sandbox {
    Sandbox::new()
}

#[test]
fn screen_returns_the_hc_read_json() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let body = serve.get_json("/api/terminals/t1/screen");
    assert_eq!(body["complete"], true, "{body}");
    assert_eq!(body["how"], "screen", "{body}");
    assert_eq!(body["text"], "$ fake screen\r\n", "{body}");
}

#[test]
fn screen_keeps_remote_addresses_whole() {
    let sb = sandbox();
    let mut sb = sb;
    sb.set_env(
        "FAKE_HC_READ_REPLY",
        r#"{"complete":false,"how":"tail","text":"wsl"}"#,
    );
    let serve = Serve::start(&sb);
    let body = serve.get_json("/api/terminals/wsl/t67/screen");
    assert_eq!(body["how"], "tail", "{body}");
}

#[test]
fn screen_rejects_other_methods() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    // 写请求要先过同源校验（PLAN §4.7），所以用浏览器那种形状的请求才走到路由里的 405。
    let res = serve.write(
        "POST",
        "/api/terminals/t1/screen",
        &serde_json::json!({}),
        None,
    );
    res.assert_rejected(405);
    assert!(res.body.contains("hint"), "拒绝路径要带 hint：{}", res.body);
}

#[test]
fn screen_unknown_terminal_is_404_with_the_hc_hint() {
    let mut sb = sandbox();
    // 真实 hc 把错误当 JSON 打到 stdout 并以 3 退出。
    sb.set_env(
        "FAKE_HC_READ_ERROR",
        r#"{"kind":"not_found","message":"no terminal \"t404\"","hint":"see `hc ls --all`"}"#,
    );
    let serve = Serve::start(&sb);
    let res = serve.get("/api/terminals/t404/screen");
    assert_eq!(res.status, 404, "{}", res.body);
    let body = res.json();
    assert!(
        body["hint"]
            .as_str()
            .is_some_and(|h| h.contains("hc ls --all")),
        "要用 hc 给的 hint：{body}"
    );
}

#[test]
fn screen_path_is_not_405_for_other_paths() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    // 未登记的子路径仍是 404（带 hint），不是「方法不对」。
    let res = serve.get("/api/terminals/t1/guess");
    assert_eq!(res.status, 404, "{}", res.body);
}

/// 握手只认 `X-Crew-Token` 头：地址里的 `?token=`、cookie 都不算（PLAN §4.31）。
#[test]
fn stream_needs_the_token_header_not_the_query_or_a_cookie() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let host = serve.host();
    let path = format!(
        "/api/terminals/t1/ws?cols=132&rows=43&token={}",
        serve.token
    );
    let cookie = format!("crew_token_{}={}", serve.port, serve.token);
    let res = serve.request(
        "GET",
        &path,
        &[
            ("Host", &host),
            ("Cookie", &cookie),
            ("Upgrade", "websocket"),
            ("Connection", "Upgrade"),
            ("Sec-WebSocket-Key", RFC_KEY),
            ("Sec-WebSocket-Version", "13"),
        ],
    );
    res.assert_rejected(401);
    assert!(!sb.hc_log().exists(), "握手被拒就不该去 attach");
}

/// 浏览器的握手一定带 Origin：同源、跨站一律 403，挡住跨站 WebSocket。
#[test]
fn stream_refuses_any_origin_and_accepts_the_token_header() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let host = serve.host();
    let token = serve.token.clone();
    let same = format!("http://{host}");
    for origin in [same.as_str(), "http://evil.example", "tauri://localhost"] {
        let res = serve.request(
            "GET",
            "/api/terminals/t1/ws?cols=132&rows=43",
            &[
                ("Host", &host),
                ("Origin", origin),
                ("X-Crew-Token", &token),
                ("Upgrade", "websocket"),
                ("Connection", "Upgrade"),
                ("Sec-WebSocket-Key", RFC_KEY),
                ("Sec-WebSocket-Version", "13"),
            ],
        );
        res.assert_rejected(403);
        assert!(res.body.contains("Origin"), "错误要说清原因：{}", res.body);
    }
    assert!(!sb.hc_log().exists(), "握手被拒就不该去 attach");
    // 不带 Origin、带头里的 token：照常握手。
    let mut ws = handshake(&serve, "/api/terminals/t1/ws?cols=132&rows=43");
    let (opcode, _) = ws.read_frame();
    assert_eq!(opcode, 0x1);
}

#[test]
fn stream_path_without_upgrade_is_a_400() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let res = serve.get("/api/terminals/t1/ws");
    res.assert_rejected(400);
}

#[test]
fn stream_handshakes_and_forwards_the_screen() {
    let mut sb = sandbox();
    sb.set_env("FAKE_HC_SCREEN", "$ hello\r\n");
    sb.set_env("FAKE_HC_SCREEN2", "second\r\n");
    let serve = Serve::start(&sb);
    let mut ws = handshake(&serve, "/api/terminals/t1/ws?cols=132&rows=43");
    // 先是一帧文本：hc 报的终端尺寸，就是握手时面板要的那个。
    let (opcode, size) = ws.read_frame();
    assert_eq!(opcode, 0x1, "第一帧应是文本帧");
    assert_eq!(String::from_utf8_lossy(&size), r#"{"cols":132,"rows":43}"#);
    // 然后是屏幕字节。
    let (opcode, screen) = ws.read_frame();
    assert_eq!(opcode, 0x2, "屏幕数据应是二进制帧");
    assert_eq!(screen, b"$ hello\r\n");
    // 收到 CREDIT 之后假 hc 才发第二段：能收到就说明流控回执真的回到了 hc。
    let (opcode, second) = ws.read_frame();
    assert_eq!(opcode, 0x2);
    assert_eq!(second, b"second\r\n");
}

#[test]
fn stream_attaches_at_the_panel_size_without_observe_and_closes_the_channel() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let mut ws = handshake(&serve, "/api/terminals/t1/ws?cols=132&rows=43");
    let (opcode, _) = ws.read_frame();
    assert_eq!(opcode, 0x1);
    ws.send(0x8, &1000_u16.to_be_bytes());
    // 假 hc 在 `connect` 结束时才落日志：等到它出现，就说明关页面之后 hc 那头也收了尾。
    let call = wait_for_connect_call(&sb);
    let attach: serde_json::Value = serde_json::from_str(&call[2]).expect("attach 请求是 JSON");
    assert_eq!(
        attach,
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "terminal.attach",
            "params": {
                "terminal": "t1",
                "cols": 132,
                "rows": 43,
                "observe": false,
                "history": 0,
                "resize_notifications": false,
            },
        })
    );
    assert_eq!(
        call.last().map(String::as_str),
        Some("close"),
        "关页面要在通道上发 CLOSE，终端才回到其它 viewer 的尺寸：{call:?}"
    );
}

#[test]
fn stream_of_a_finished_terminal_closes_with_4000_and_the_exit_code() {
    let mut sb = sandbox();
    sb.set_env("FAKE_HC_SCREEN", "$ exit 3\r\n");
    sb.set_env("FAKE_HC_CLOSE", "1");
    sb.set_env(
        "FAKE_HC_GET_REPLY",
        r#"{"address":"t1","state":"finished","exit_code":3}"#,
    );
    let serve = Serve::start(&sb);
    let mut ws = handshake(&serve, "/api/terminals/t1/ws?cols=132&rows=43");
    let (opcode, _) = ws.read_frame();
    assert_eq!(opcode, 0x1, "第一帧是尺寸");
    let (opcode, screen) = ws.read_frame();
    assert_eq!(opcode, 0x2);
    assert_eq!(screen, b"$ exit 3\r\n");
    let (code, reason) = ws.read_close_frame();
    assert_eq!(
        (code, reason.as_str()),
        (4000, r#"{"exit_code":3}"#),
        "终端结束要把退出码带给前端（PLAN §4.26 V2-be）"
    );
    // 被信号杀掉时 hc 记的退出码是 null：关闭码一样是 4000，reason 里的值是 null。
    let mut sb = sandbox();
    sb.set_env("FAKE_HC_SCREEN", "$ killed\r\n");
    sb.set_env("FAKE_HC_CLOSE", "1");
    sb.set_env(
        "FAKE_HC_GET_REPLY",
        r#"{"address":"t1","state":"finished","exit_code":null}"#,
    );
    let serve = Serve::start(&sb);
    let mut ws = handshake(&serve, "/api/terminals/t1/ws?cols=132&rows=43");
    let (opcode, _) = ws.read_frame();
    assert_eq!(opcode, 0x1);
    let (opcode, _) = ws.read_frame();
    assert_eq!(opcode, 0x2);
    let (code, reason) = ws.read_close_frame();
    assert_eq!((code, reason.as_str()), (4000, r#"{"exit_code":null}"#));
}

/// hc 拒绝 attach 时的回复（终端已经结束：hc 0.1.21 的 `data.kind` 是 `finished`）。
const ATTACH_FINISHED: &str = r#"{"code":-32000,"message":"finished","data":{"kind":"finished"}}"#;

/// 除 `connect` 以外的 hc 调用（假 hc 在 connect 结束时才写它那一条，握手失败时 crew 直接杀掉
/// `hc connect`，那一条不一定写得出来）。
fn calls_besides_connect(sb: &Sandbox) -> Vec<Vec<String>> {
    hc_calls(sb)
        .into_iter()
        .filter(|call| call.first().map(String::as_str) != Some("connect"))
        .collect()
}

/// attach 被拒、而终端已经结束（例如从 `#term/<地址>` 打开、早就退出了的终端）：照样升级，
/// 马上用 4000 带退出码关掉，前端和流里看到 CLOSE 帧时走同一条路（PLAN §4.26 V2-be）。
#[test]
fn stream_of_a_terminal_that_ended_before_attaching_closes_with_4000() {
    for (exit_code, reason) in [
        ("5", r#"{"exit_code":5}"#),
        ("null", r#"{"exit_code":null}"#),
    ] {
        let mut sb = sandbox();
        sb.set_env("FAKE_HC_ATTACH_ERROR", ATTACH_FINISHED);
        sb.set_env(
            "FAKE_HC_GET_REPLY",
            format!(r#"{{"address":"t1","state":"finished","exit_code":{exit_code}}}"#),
        );
        let serve = Serve::start(&sb);
        let mut ws = handshake(&serve, "/api/terminals/t1/ws?cols=132&rows=43");
        let (opcode, payload) = ws.read_frame();
        assert_eq!(
            opcode, 0x8,
            "升级后的第一帧就是关闭帧（没有尺寸帧、没有画面）"
        );
        assert_eq!(u16::from_be_bytes([payload[0], payload[1]]), 4000);
        assert_eq!(std::str::from_utf8(&payload[2..]).unwrap(), reason);
        assert_eq!(calls_besides_connect(&sb), [["get", "t1", "--json"]]);
    }
}

/// attach 被拒、终端还在跑，或 `hc get` 也失败：照旧回 attach 的 HTTP 错误，不升级。
#[test]
fn stream_attach_failure_keeps_the_http_error_unless_the_terminal_finished() {
    let expected = serde_json::json!({
        "error": "hc refused to attach the terminal view of t1: finished (code -32000)",
        "hint": "run hc ls --all to list the terminals, then check the address",
    });
    // 终端还在跑（attach 因别的原因失败）。
    let mut sb = sandbox();
    sb.set_env("FAKE_HC_ATTACH_ERROR", ATTACH_FINISHED);
    sb.set_env("FAKE_HC_GET_REPLY", r#"{"address":"t1","state":"live"}"#);
    let serve = Serve::start(&sb);
    let res = upgrade_request(&serve, "/api/terminals/t1/ws?cols=80&rows=24");
    res.assert_rejected(502);
    assert_eq!(res.json(), expected);
    assert_eq!(calls_besides_connect(&sb), [["get", "t1", "--json"]]);
    // hc get 也失败。
    let mut sb = sandbox();
    sb.set_env("FAKE_HC_ATTACH_ERROR", ATTACH_FINISHED);
    sb.set_env("FAKE_HC_EXIT", "1");
    sb.set_env("FAKE_HC_EXIT_ON", "get");
    let serve = Serve::start_with(&sb, &[], Stdio::null(), Stdio::piped());
    let res = upgrade_request(&serve, "/api/terminals/t1/ws?cols=80&rows=24");
    res.assert_rejected(502);
    assert_eq!(res.json(), expected);
    let stderr = serve_stderr(serve);
    assert!(
        stderr
            .contains("crew: cannot read the state of terminal t1 after hc refused to attach it: "),
        "{stderr}"
    );
    // 地址不存在：仍是 404。
    let mut sb = sandbox();
    sb.set_env(
        "FAKE_HC_ATTACH_ERROR",
        r#"{"code":-32000,"message":"no terminal t9","data":{"kind":"not_found"}}"#,
    );
    let serve = Serve::start(&sb);
    let res = upgrade_request(&serve, "/api/terminals/t9/ws?cols=80&rows=24");
    res.assert_rejected(404);
    assert_eq!(
        calls_besides_connect(&sb),
        Vec::<Vec<String>>::new(),
        "hc 说没有这个终端：不再 get"
    );
    assert_eq!(
        res.json(),
        serde_json::json!({
            "error": "hc refused to attach the terminal view of t9: no terminal t9 (code -32000)",
            "hint": "run hc ls --all to list the terminals, then check the address",
        })
    );
}

#[test]
fn stream_closed_by_the_client_still_closes_with_1000() {
    let mut sb = sandbox();
    sb.set_env("FAKE_HC_SCREEN", "$ hello\r\n");
    // 终端其实是结束状态，但关页面的是客户端自己：不该冒充「终端结束」的 4000。
    sb.set_env(
        "FAKE_HC_GET_REPLY",
        r#"{"address":"t1","state":"finished","exit_code":3}"#,
    );
    let serve = Serve::start(&sb);
    let mut ws = handshake(&serve, "/api/terminals/t1/ws?cols=132&rows=43");
    let (opcode, _) = ws.read_frame();
    assert_eq!(opcode, 0x1);
    let (opcode, screen) = ws.read_frame();
    assert_eq!(opcode, 0x2);
    assert_eq!(screen, b"$ hello\r\n");
    ws.send(0x8, &1000_u16.to_be_bytes());
    let (code, reason) = ws.read_close_frame();
    assert_eq!((code, reason.as_str()), (1000, ""));
}

/// 起一个把 stderr 收进缓冲区的 serve：读取前先结束它，管道才到 EOF。
fn serve_stderr(mut serve: Serve) -> String {
    let _ = serve.child.kill();
    let _ = serve.child.wait();
    let mut text = String::new();
    serve
        .child
        .stderr
        .take()
        .expect("stderr 接了管道")
        .read_to_string(&mut text)
        .unwrap();
    text
}

#[test]
fn stream_closed_by_hc_while_the_terminal_still_runs_closes_with_1000() {
    let mut sb = sandbox();
    sb.set_env("FAKE_HC_SCREEN", "$ hello\r\n");
    // CLOSE 帧到了，但 hc get 说终端还在跑：不能冒充「终端结束」的 4000。
    sb.set_env("FAKE_HC_CLOSE", "1");
    sb.set_env("FAKE_HC_GET_REPLY", r#"{"address":"t1","state":"live"}"#);
    let serve = Serve::start(&sb);
    let mut ws = handshake(&serve, "/api/terminals/t1/ws?cols=132&rows=43");
    let (opcode, _) = ws.read_frame();
    assert_eq!(opcode, 0x1);
    let (opcode, screen) = ws.read_frame();
    assert_eq!(opcode, 0x2);
    assert_eq!(screen, b"$ hello\r\n");
    let (code, reason) = ws.read_close_frame();
    assert_eq!(
        (code, reason.as_str()),
        (1000, ""),
        "还在跑的终端不能发 4000"
    );
    assert_eq!(
        hc_calls(&sb).iter().filter(|call| call[0] == "get").count(),
        1,
        "CLOSE 帧之后恰好问一次 hc get：{:?}",
        hc_calls(&sb)
    );
}

#[test]
fn stream_closed_by_hc_when_hc_get_fails_closes_with_1000() {
    let mut sb = sandbox();
    sb.set_env("FAKE_HC_SCREEN", "$ hello\r\n");
    sb.set_env("FAKE_HC_CLOSE", "1");
    sb.set_env("FAKE_HC_EXIT", "1");
    sb.set_env("FAKE_HC_EXIT_ON", "get");
    let serve = Serve::start_with(&sb, &[], Stdio::null(), Stdio::piped());
    let mut ws = handshake(&serve, "/api/terminals/t1/ws?cols=132&rows=43");
    let (opcode, _) = ws.read_frame();
    assert_eq!(opcode, 0x1);
    let (opcode, screen) = ws.read_frame();
    assert_eq!(opcode, 0x2);
    assert_eq!(screen, b"$ hello\r\n");
    let (code, reason) = ws.read_close_frame();
    assert_eq!((code, reason.as_str()), (1000, ""), "读不到状态就回到 1000");
    let stderr = serve_stderr(serve);
    assert!(
        stderr.contains("cannot read the state of terminal t1 after hc closed the stream"),
        "{stderr}"
    );
}

#[test]
fn stream_closed_by_hc_waits_no_longer_than_the_lookup_deadline() {
    let mut sb = sandbox();
    sb.set_env("FAKE_HC_SCREEN", "$ hello\r\n");
    sb.set_env("FAKE_HC_CLOSE", "1");
    // hc get 卡住（这里睡 5 秒，超过 2 秒期限）：关闭帧不能一直等着它。
    sb.set_env("FAKE_HC_GET_SLEEP_MS", "5000");
    sb.set_env(
        "FAKE_HC_GET_REPLY",
        r#"{"address":"t1","state":"finished","exit_code":4}"#,
    );
    let serve = Serve::start_with(&sb, &[], Stdio::null(), Stdio::piped());
    let mut ws = handshake(&serve, "/api/terminals/t1/ws?cols=132&rows=43");
    let (opcode, _) = ws.read_frame();
    assert_eq!(opcode, 0x1);
    let (opcode, screen) = ws.read_frame();
    assert_eq!(opcode, 0x2);
    assert_eq!(screen, b"$ hello\r\n");
    let started = std::time::Instant::now();
    let (code, reason) = ws.read_close_frame();
    let elapsed = started.elapsed();
    assert_eq!((code, reason.as_str()), (1000, ""), "查不到就不报退出码");
    assert!(
        elapsed < std::time::Duration::from_secs(4),
        "关闭帧要按期限发出，实际等了 {elapsed:?}"
    );
    let stderr = serve_stderr(serve);
    assert!(stderr.contains("did not answer within 2 s"), "{stderr}");
}

#[test]
fn stream_of_a_terminal_whose_hc_connect_died_closes_with_1000() {
    let mut sb = sandbox();
    sb.set_env("FAKE_HC_SCREEN", "$ hello\r\n");
    // `hc connect` 自己死了（EOF），没有 CLOSE 帧：终端可能还开着，不能报 4000。
    sb.set_env("FAKE_HC_EOF_AFTER_SCREEN", "1");
    sb.set_env("FAKE_HC_GET_REPLY", r#"{"address":"t1","state":"live"}"#);
    let serve = Serve::start(&sb);
    let mut ws = handshake(&serve, "/api/terminals/t1/ws?cols=132&rows=43");
    let (opcode, _) = ws.read_frame();
    assert_eq!(opcode, 0x1);
    let (opcode, screen) = ws.read_frame();
    assert_eq!(opcode, 0x2);
    assert_eq!(screen, b"$ hello\r\n");
    let (code, reason) = ws.read_close_frame();
    assert_eq!((code, reason.as_str()), (1000, ""));
    // 没有 CLOSE 帧就不该问 hc 要退出码：`live` 的终端根本没有退出码。
    assert!(
        !hc_calls(&sb).iter().any(|call| call[0] == "get"),
        "EOF 不该触发 hc get：{:?}",
        hc_calls(&sb)
    );
}

/// 握手、读第一帧、关页面，返回 hc 收到的 `terminal.attach` 请求的 `params`。
fn attach_params(sb: &Sandbox, path: &str) -> serde_json::Value {
    let serve = Serve::start(sb);
    let mut ws = handshake(&serve, path);
    let (opcode, _) = ws.read_frame();
    assert_eq!(opcode, 0x1, "{path}");
    ws.send(0x8, &1000_u16.to_be_bytes());
    let call = wait_for_connect_call(sb);
    let attach: serde_json::Value = serde_json::from_str(&call[2]).expect("attach 请求是 JSON");
    attach["params"].clone()
}

#[test]
fn stream_without_history_attaches_with_zero() {
    let sb = sandbox();
    let params = attach_params(&sb, "/api/terminals/t1/ws?cols=132&rows=43");
    assert_eq!(
        params["history"], 0,
        "不带 history 时与以前的输出一致：{params}"
    );
}

#[test]
fn stream_passes_history_to_attach() {
    let sb = sandbox();
    let params = attach_params(&sb, "/api/terminals/t1/ws?cols=132&rows=43&history=5000");
    assert_eq!(
        params,
        serde_json::json!({
            "terminal": "t1",
            "cols": 132,
            "rows": 43,
            "observe": false,
            "history": 5000,
            "resize_notifications": false,
        })
    );
}

#[test]
fn stream_rejects_a_bad_history_without_attaching() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    for path in [
        "/api/terminals/t1/ws?cols=132&rows=43&history=5001",
        "/api/terminals/t1/ws?cols=132&rows=43&history=-1",
        "/api/terminals/t1/ws?cols=132&rows=43&history=lots",
    ] {
        let res = upgrade_request(&serve, path);
        res.assert_rejected(400);
        assert_eq!(
            res.json()["error"],
            "the history in the query string is not a number between 0 and 5000",
            "{path}"
        );
    }
    assert!(
        !sb.hc_log().exists(),
        "history 不对时不该 attach：{:?}",
        std::fs::read_to_string(sb.hc_log())
    );
}

#[test]
fn stream_turns_a_size_message_into_a_resize_frame() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let mut ws = handshake(&serve, "/api/terminals/t1/ws?cols=132&rows=43");
    let (opcode, _) = ws.read_frame();
    assert_eq!(opcode, 0x1);
    ws.send(0x1, br#"{"cols":100,"rows":30}"#);
    // 假 hc 把收到的 RESIZE 整帧按十六进制回在通道上：通道 1、kind 3、长度 4、cols 100、rows 30（小端）。
    let (opcode, echoed) = ws.read_frame();
    assert_eq!(opcode, 0x2);
    assert_eq!(
        String::from_utf8_lossy(&echoed),
        "resize 01000000030400000064001e00\r\n"
    );
}

#[test]
fn stream_drops_out_of_range_sizes_and_frames_that_are_not_sizes() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let mut ws = handshake(&serve, "/api/terminals/t1/ws?cols=132&rows=43");
    let (opcode, _) = ws.read_frame();
    assert_eq!(opcode, 0x1);
    // 越界尺寸、按键形状的文本、以前的接管消息：都不该到 hc（按键只认二进制帧）。
    ws.send(0x1, br#"{"cols":19,"rows":30}"#);
    ws.send(0x1, br#"{"cols":100,"rows":301}"#);
    ws.send(0x1, br#"{"input":"ls\r"}"#);
    ws.send(0x1, b"ls\r");
    ws.send(0x1, br#"{"claim":true}"#);
    // 帧是按序处理的：后面这条合法尺寸的回声先到，就说明前面几帧都被丢了。
    ws.send(0x1, br#"{"cols":90,"rows":25}"#);
    let (_, echoed) = ws.read_frame();
    assert_eq!(
        String::from_utf8_lossy(&echoed),
        "resize 0100000003040000005a001900\r\n"
    );
    ws.send(0x8, &1000_u16.to_be_bytes());
    let call = wait_for_connect_call(&sb);
    // hello、attach 之后，hc 只收到那一条合法尺寸、它的回声的流控回执、和收尾的 CLOSE。
    assert_eq!(
        call[3..],
        ["resize 0100000003040000005a001900", "credit len=4", "close"],
        "{call:?}"
    );
}

#[test]
fn stream_forwards_keys_to_hc_right_after_the_handshake() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let mut ws = handshake(&serve, "/api/terminals/t1/ws?cols=132&rows=43");
    let (opcode, _) = ws.read_frame();
    assert_eq!(opcode, 0x1);
    // 不用先发任何消息：握手之后的按键帧直接到 hc。UTF-8 原样，Ctrl+\ 被去掉。
    ws.send(0x2, "ls 中\x1c\r".as_bytes());
    let (opcode, echoed) = ws.read_frame();
    assert_eq!(opcode, 0x2);
    assert_eq!(String::from_utf8_lossy(&echoed), "input 6c7320e4b8ad0d\r\n");
    // 方向键、Ctrl+C 这类控制序列也原样到。
    ws.send(0x2, b"\x1b[A\x03");
    let (opcode, echoed) = ws.read_frame();
    assert_eq!(opcode, 0x2);
    assert_eq!(String::from_utf8_lossy(&echoed), "input 1b5b4103\r\n");
    ws.send(0x8, &1000_u16.to_be_bytes());
    let call = wait_for_connect_call(&sb);
    assert_eq!(
        call[3..],
        [
            "input 6c7320e4b8ad0d",
            "credit len=4",
            "input 1b5b4103",
            "credit len=4",
            "close"
        ],
        "hello、attach 之后是两次输入、各自回声的流控回执和收尾：{call:?}"
    );
}

#[test]
fn serve_survives_hc_connect_dying_and_keeps_answering() {
    let sb = sandbox();
    let mut serve = Serve::start(&sb);
    let mut ws = handshake(&serve, "/api/terminals/t1/ws?cols=132&rows=43");
    let (opcode, _) = ws.read_frame();
    assert_eq!(opcode, 0x1);
    // 假 hc 的 connect 收到这串输入就立即退出；serve 之后往它的 stdin 写 CLOSE 会遇到断管道。
    ws.send(0x2, b"fake-hc:exit");
    // serve 先放掉 hc（往已经退出的 connect 写 CLOSE）再发 WS 关闭帧：收到关闭帧说明那一步已经走完。
    assert!(
        ws.read_until_close_frame(),
        "serve 没发关闭帧就断开了：多半是被 SIGPIPE 杀掉"
    );
    assert!(
        serve.child.try_wait().expect("查询 serve 状态").is_none(),
        "hc connect 退出后 serve 不应跟着退出（SIGPIPE）"
    );
    let body = serve.get_json("/api/terminals/t1/screen");
    assert_eq!(body["text"], "$ fake screen\r\n", "{body}");
}

#[test]
fn stream_without_a_valid_token_is_a_401_and_never_attaches() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let host = serve.host();
    for token in [None, Some("wrong")] {
        let mut headers = vec![
            ("Host", host.as_str()),
            ("Upgrade", "websocket"),
            ("Connection", "Upgrade"),
            ("Sec-WebSocket-Key", RFC_KEY),
            ("Sec-WebSocket-Version", "13"),
        ];
        if let Some(token) = token {
            headers.push(("X-Crew-Token", token));
        }
        let res = serve.request("GET", "/api/terminals/t1/ws?cols=132&rows=43", &headers);
        // 没有 token 是 401（和其它接口一样），不是 403。
        res.assert_rejected(401);
    }
    assert!(!sb.hc_log().exists(), "握手被拒就不该去 attach");
}

#[test]
fn stream_without_a_size_or_with_one_out_of_range_is_a_400() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    for (path, error) in [
        (
            "/api/terminals/t1/ws",
            "the terminal stream needs cols and rows in the query string",
        ),
        (
            "/api/terminals/t1/ws?cols=132",
            "the terminal stream needs cols and rows in the query string",
        ),
        (
            "/api/terminals/t1/ws?cols=19&rows=43",
            "terminal size 19x43 is out of range",
        ),
        (
            "/api/terminals/t1/ws?cols=132&rows=301",
            "terminal size 132x301 is out of range",
        ),
    ] {
        let res = upgrade_request(&serve, path);
        res.assert_rejected(400);
        assert_eq!(res.json()["error"], error, "{path}");
    }
    assert!(
        !sb.hc_log().exists(),
        "尺寸不对时不该去 attach：{:?}",
        std::fs::read_to_string(sb.hc_log())
    );
}

/// 一次完整握手形状的请求（头里带 token），用来看握手被拒时的 HTTP 回复。
fn upgrade_request(serve: &Serve, path: &str) -> common::serve::Response {
    let host = serve.host();
    let token = serve.token.clone();
    serve.request(
        "GET",
        path,
        &[
            ("Host", &host),
            ("X-Crew-Token", &token),
            ("Upgrade", "websocket"),
            ("Connection", "Upgrade"),
            ("Sec-WebSocket-Key", RFC_KEY),
            ("Sec-WebSocket-Version", "13"),
        ],
    )
}

/// 假 hc 的 `connect` 调用记录（argv 之后是每条请求与通道上的记号）；最多等 10 秒。
fn wait_for_connect_call(sb: &Sandbox) -> Vec<String> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let raw = std::fs::read(sb.hc_log()).unwrap_or_default();
        let parts: Vec<String> = raw
            .split(|b| *b == 0)
            .filter(|p| !p.is_empty())
            .map(|p| String::from_utf8_lossy(p).into_owned())
            .collect();
        let call = parts
            .split(|part| part == "__CALL__")
            .find(|call| call.first().map(String::as_str) == Some("connect"));
        if let Some(call) = call {
            return call.to_vec();
        }
        assert!(
            Instant::now() < deadline,
            "假 hc 的 connect 没有结束：{parts:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// 打开一条 WS 连接，校验 101 与 `Sec-WebSocket-Accept`。
fn handshake(serve: &Serve, path: &str) -> Ws {
    let host = serve.host();
    let token = serve.token.clone();
    let mut stream = TcpStream::connect(("127.0.0.1", serve.port)).expect("连接 crew serve");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("设置读超时");
    let request = format!(
        "GET {path} HTTP/1.1\r\n\
         Host: {host}\r\n\
         X-Crew-Token: {token}\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Key: {RFC_KEY}\r\n\
         Sec-WebSocket-Version: 13\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).expect("发握手请求");
    let mut raw = Vec::new();
    let mut byte = [0_u8; 1];
    while !raw.ends_with(b"\r\n\r\n") {
        let n = stream.read(&mut byte).expect("读握手响应");
        assert_eq!(n, 1, "握手响应不完整：{:?}", String::from_utf8_lossy(&raw));
        raw.push(byte[0]);
    }
    let head = String::from_utf8(raw).expect("响应头是 UTF-8");
    assert!(head.starts_with("HTTP/1.1 101 "), "握手应返回 101：{head}");
    let accept = head
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("sec-websocket-accept")
                .then(|| value.trim().to_owned())
        })
        .unwrap_or_else(|| panic!("没有 Sec-WebSocket-Accept：{head}"));
    assert_eq!(accept, RFC_ACCEPT, "RFC 6455 §1.3 的向量");
    Ws {
        stream: BufWriter::new(stream),
    }
}

/// 最小的 WS 客户端：服务端帧不加掩码，按 RFC 6455 §5.2 解；自己发的帧加掩码。
struct Ws {
    stream: BufWriter<TcpStream>,
}

impl Ws {
    /// 下一帧数据或关闭帧。服务端的 ping 像浏览器那样原样回 pong，不交给调用方。
    fn read_frame(&mut self) -> (u8, Vec<u8>) {
        loop {
            let (opcode, payload) = self.read_any_frame();
            if opcode != 0x9 {
                return (opcode, payload);
            }
            self.send(0xA, &payload);
        }
    }

    /// 读到服务端的关闭帧：返回关闭码与 reason 文本（RFC 6455 §5.5.1）。
    fn read_close_frame(&mut self) -> (u16, String) {
        loop {
            let (opcode, payload) = self.read_frame();
            if opcode != 0x8 {
                continue;
            }
            assert!(payload.len() >= 2, "关闭帧至少带两字节关闭码");
            let code = u16::from_be_bytes([payload[0], payload[1]]);
            let reason = String::from_utf8(payload[2..].to_vec()).expect("reason 是 UTF-8");
            return (code, reason);
        }
    }

    /// 读到服务端的关闭帧为止，中间的数据帧不看、ping 照回；连接先断（进程没了）返回 `false`。
    fn read_until_close_frame(&mut self) -> bool {
        loop {
            let mut header = [0_u8; 2];
            if self.stream.get_mut().read_exact(&mut header).is_err() {
                return false;
            }
            let opcode = header[0] & 0x0f;
            let len = match header[1] & 0x7f {
                126 => {
                    let mut ext = [0_u8; 2];
                    self.read_exact(&mut ext);
                    usize::from(u16::from_be_bytes(ext))
                }
                127 => {
                    let mut ext = [0_u8; 8];
                    self.read_exact(&mut ext);
                    usize::try_from(u64::from_be_bytes(ext)).expect("帧长")
                }
                n => usize::from(n),
            };
            let mut payload = vec![0_u8; len];
            self.read_exact(&mut payload);
            match opcode {
                0x8 => return true,
                0x9 => self.send(0xA, &payload),
                _ => {}
            }
        }
    }

    /// 发一帧不分片的客户端帧（payload 不超过 125 字节）。
    fn send(&mut self, opcode: u8, payload: &[u8]) {
        let mask = [0x37, 0xfa, 0x21, 0x3d];
        let len = u8::try_from(payload.len()).expect("测试帧都是短帧");
        assert!(len <= 125, "测试帧都是短帧");
        let mut frame = vec![0x80 | opcode, 0x80 | len];
        frame.extend_from_slice(&mask);
        frame.extend(payload.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
        self.stream.write_all(&frame).expect("写 WS 帧");
        self.stream.flush().expect("写 WS 帧");
    }

    fn read_any_frame(&mut self) -> (u8, Vec<u8>) {
        let mut header = [0_u8; 2];
        self.read_exact(&mut header);
        let opcode = header[0] & 0x0f;
        assert_eq!(header[1] & 0x80, 0, "服务端帧不应加掩码");
        let len = match header[1] & 0x7f {
            126 => {
                let mut ext = [0_u8; 2];
                self.read_exact(&mut ext);
                usize::from(u16::from_be_bytes(ext))
            }
            127 => {
                let mut ext = [0_u8; 8];
                self.read_exact(&mut ext);
                usize::try_from(u64::from_be_bytes(ext)).expect("长度能放进 usize")
            }
            short => usize::from(short),
        };
        let mut payload = vec![0_u8; len];
        self.read_exact(&mut payload);
        (opcode, payload)
    }

    fn read_exact(&mut self, buf: &mut [u8]) {
        self.stream.get_mut().read_exact(buf).expect("读 WS 帧");
    }
}

// —— 右键「退出」：POST /api/terminals/<addr>/kill（PLAN §4.23 第 16 项）——

/// 左栏里的一组：Commander 终端 t1（不是 crew 实例）下挂员工实例 t2；远端实例 wsl/t5 的父 t9 不在左栏。
const CREW_LS: &str = r#"{"terminals":[{"address":"t2","name":"fe-dev-repo","parent":"t1","labels":{"crew":"1"}},{"address":"wsl/t5","name":"far","parent":"t9"}]}"#;
/// `hc ls --all`：多了用户自己的 zsh t3（不是实例，也不是谁的父）。
const ALL_LS: &str = r#"{"terminals":[{"address":"t1","name":"commander"},{"address":"t2","name":"fe-dev-repo","parent":"t1"},{"address":"t3","name":"zsh"},{"address":"t9","name":"far-parent"}]}"#;

fn kill_sandbox() -> Sandbox {
    let mut sb = sandbox();
    sb.set_env("FAKE_HC_LS_LABEL_REPLY", CREW_LS);
    sb.set_env("FAKE_HC_LS_ALL_REPLY", ALL_LS);
    sb
}

/// 没有请求体的 POST。
fn kill(serve: &Serve, address: &str) -> common::serve::Response {
    let (host, token) = (serve.host(), serve.token.clone());
    serve.request(
        "POST",
        &format!("/api/terminals/{address}/kill"),
        &[
            ("Host", &host),
            ("X-Crew-Token", &token),
            ("Content-Length", "0"),
        ],
    )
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

const CREW_CALL: [&str; 4] = ["ls", "--json", "--label", "crew=1"];
const ALL_CALL: [&str; 3] = ["ls", "--json", "--all"];
/// 不是员工实例或组头时，再问一次网页新开的 shell（PLAN §4.26 WB1）。
const SHELL_CALL: [&str; 4] = ["ls", "--json", "--label", "crew.shell=1"];

#[test]
fn kill_ends_a_staff_instance_with_hc_kill() {
    let sb = kill_sandbox();
    let serve = Serve::start(&sb);
    let res = kill(&serve, "t2");
    assert_eq!(res.status, 200, "{}", res.body);
    assert_eq!(res.json(), serde_json::json!({"address": "t2"}));
    assert_eq!(
        hc_calls(&sb),
        [
            CREW_CALL.to_vec(),
            vec!["get", "t2", "--json"],
            vec!["kill", "t2", "--json"]
        ]
    );
}

#[test]
fn kill_ends_the_parent_terminal_of_a_group() {
    let sb = kill_sandbox();
    let serve = Serve::start(&sb);
    let res = kill(&serve, "t1");
    assert_eq!(res.status, 200, "{}", res.body);
    assert_eq!(res.json(), serde_json::json!({"address": "t1"}));
    assert_eq!(
        hc_calls(&sb),
        [CREW_CALL.to_vec(), vec!["kill", "t1", "--json"]]
    );
}

#[test]
fn kill_refuses_a_terminal_the_page_does_not_list() {
    let sb = kill_sandbox();
    let serve = Serve::start(&sb);
    // t3：用户自己的 zsh；t9：只是远端实例的父，左栏不列它。
    for address in ["t3", "t9"] {
        let res = kill(&serve, address);
        res.assert_rejected(409);
        let body = res.json();
        assert!(body["error"].as_str().unwrap().contains(address), "{body}");
        assert!(body["hint"].as_str().unwrap().contains("hc kill"), "{body}");
    }
    assert_eq!(
        hc_calls(&sb),
        [
            CREW_CALL.to_vec(),
            SHELL_CALL.to_vec(),
            ALL_CALL.to_vec(),
            CREW_CALL.to_vec(),
            SHELL_CALL.to_vec(),
            ALL_CALL.to_vec()
        ],
        "拒绝时不调 hc kill"
    );
}

#[test]
fn kill_refuses_a_remote_address_without_calling_hc() {
    let sb = kill_sandbox();
    let serve = Serve::start(&sb);
    let res = kill(&serve, "wsl/t5");
    res.assert_rejected(409);
    assert!(!sb.hc_log().exists(), "远端地址不查 hc、更不 kill");
}

#[test]
fn kill_unknown_address_is_404_with_hint() {
    let sb = kill_sandbox();
    let serve = Serve::start(&sb);
    let res = kill(&serve, "t404");
    res.assert_rejected(404);
    assert!(res.body.contains("t404"), "{}", res.body);
    assert_eq!(
        hc_calls(&sb),
        [CREW_CALL.to_vec(), SHELL_CALL.to_vec(), ALL_CALL.to_vec()]
    );
}

#[test]
fn kill_refuses_web_pages() {
    let sb = kill_sandbox();
    let serve = Serve::start(&sb);
    let (host, token) = (serve.host(), serve.token.clone());
    let same = format!("http://{host}");
    for origin in [same.as_str(), "http://evil.example"] {
        let from_page = serve.request(
            "POST",
            "/api/terminals/t2/kill",
            &[
                ("Host", &host),
                ("X-Crew-Token", &token),
                ("Origin", origin),
                ("Content-Length", "0"),
            ],
        );
        from_page.assert_rejected(403);
    }
    let get = serve.get("/api/terminals/t2/kill");
    get.assert_rejected(405);
    assert!(!sb.hc_log().exists(), "被拒的请求不调 hc");
}

#[test]
fn kill_maps_an_hc_failure_to_502() {
    let mut sb = kill_sandbox();
    sb.set_env("FAKE_HC_EXIT", "3");
    sb.set_env("FAKE_HC_EXIT_ON", "kill");
    let serve = Serve::start(&sb);
    let res = kill(&serve, "t2");
    res.assert_rejected(502);
    assert!(res.body.contains("hc kill t2 failed"), "{}", res.body);
    assert_eq!(
        hc_calls(&sb),
        [
            CREW_CALL.to_vec(),
            vec!["get", "t2", "--json"],
            vec!["kill", "t2", "--json"]
        ]
    );
}

/// 握手的完整 attach 请求（假 hc 记下的那一行原文解析成 JSON）。
fn attach_request_of(sb: &Sandbox, path: &str) -> serde_json::Value {
    let serve = Serve::start(sb);
    let mut ws = handshake(&serve, path);
    let (opcode, _) = ws.read_frame();
    assert_eq!(opcode, 0x1, "{path}");
    ws.send(0x8, &1000_u16.to_be_bytes());
    let call = wait_for_connect_call(sb);
    serde_json::from_str(&call[2]).expect("attach 请求是 JSON")
}

/// 不带配色参数：attach 请求与加这个功能之前逐字相同（没有 `display` 键，PLAN §4.23 第 8a 条）。
#[test]
fn stream_without_display_attaches_exactly_as_before() {
    let sb = sandbox();
    assert_eq!(
        attach_request_of(&sb, "/api/terminals/t1/ws?cols=132&rows=43&history=200"),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "terminal.attach",
            "params": {
                "terminal": "t1",
                "cols": 132,
                "rows": 43,
                "observe": false,
                "history": 200,
                "resize_notifications": false,
            },
        })
    );
}

/// 握手带了配色与格子尺寸：原样（颜色转小写）放进 attach 的 `display`，只放给了的项。
#[test]
fn stream_attaches_with_the_display_from_the_query() {
    let base = |display: serde_json::Value| {
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "terminal.attach",
            "params": {
                "terminal": "t1",
                "cols": 132,
                "rows": 43,
                "observe": false,
                "history": 0,
                "resize_notifications": false,
                "display": display,
            },
        })
    };
    let sb = sandbox();
    assert_eq!(
        attach_request_of(
            &sb,
            "/api/terminals/t1/ws?cols=132&rows=43&fg=%231E1E1E&bg=%23ffffff&cursor=%23ff0000&cell=9x18"
        ),
        base(
            serde_json::json!({"fg": "#1e1e1e", "bg": "#ffffff", "cursor": "#ff0000", "cell": [9, 18]})
        )
    );
    let sb = sandbox();
    assert_eq!(
        attach_request_of(&sb, "/api/terminals/t1/ws?cols=132&rows=43&bg=%23ffffff"),
        base(serde_json::json!({"bg": "#ffffff"}))
    );
}

/// 配色参数格式不对：400 带 hint，不起 `hc connect`。
#[test]
fn stream_rejects_a_bad_display_without_attaching() {
    for (query, key) in [
        ("bg=ffffff", "bg"),
        ("fg=%23fff", "fg"),
        ("cursor=%23ff000080", "cursor"),
        ("cell=0x18", "cell"),
        ("cell=9", "cell"),
    ] {
        let sb = sandbox();
        let serve = Serve::start(&sb);
        let res = upgrade_request(
            &serve,
            &format!("/api/terminals/t1/ws?cols=80&rows=24&{query}"),
        );
        res.assert_rejected(400);
        assert_eq!(
            res.json(),
            serde_json::json!({
                "error": format!("the {key} in the query string is not in the expected form"),
                "hint": "send fg, bg and cursor as %23rrggbb (#rrggbb, URL-encoded) and cell as <width>x<height> in device pixels (1-1000 each), or leave them out",
            }),
            "{query}"
        );
        assert!(!sb.hc_log().exists(), "{query}: 格式不对不该调 hc");
    }
}

/// 之后的 `{"display":{…}}` 文本帧：校验、规范化后转成通道上的 FACTS 帧（kind 5）；格式不对的丢弃，
/// 连接照常（后面的尺寸帧照样转）。
#[test]
fn stream_turns_a_display_message_into_a_facts_frame() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let mut ws = handshake(&serve, "/api/terminals/t1/ws?cols=132&rows=43");
    let (opcode, _) = ws.read_frame();
    assert_eq!(opcode, 0x1);
    ws.send(0x1, br##"{"display":{"bg":"#FFFFFF","cell":[9,18]}}"##);
    // 假 hc 把收到的 FACTS 帧的 payload 原文回在通道上。
    let (opcode, echoed) = ws.read_frame();
    assert_eq!(opcode, 0x2);
    assert_eq!(
        String::from_utf8_lossy(&echoed),
        "facts {\"bg\":\"#ffffff\",\"cell\":[9,18]}\r\n"
    );
    // 丢弃的：短色、多余的键；之后的尺寸帧照常转。
    ws.send(0x1, br##"{"display":{"bg":"#fff"}}"##);
    ws.send(0x1, br##"{"display":{"bg":"#ffffff","font":"x"}}"##);
    ws.send(0x1, br#"{"cols":100,"rows":30}"#);
    let (opcode, echoed) = ws.read_frame();
    assert_eq!(opcode, 0x2);
    assert_eq!(
        String::from_utf8_lossy(&echoed),
        "resize 01000000030400000064001e00\r\n",
        "格式不对的 display 帧被丢弃，下一条是尺寸帧"
    );
}

/// CLOSE 帧的 payload 已经说明程序结束了（`exited` / `killed`）：直接用它的退出码发 4000，不再
/// `hc get`（herdr 对照 S3）。
#[test]
fn stream_close_payload_gives_4000_without_asking_hc_get() {
    for (payload, reason) in [
        (
            r#"{"exit_code":7,"finished_ms":1,"reason":"exited","signal":null}"#,
            r#"{"exit_code":7}"#,
        ),
        (
            r#"{"exit_code":null,"finished_ms":1,"reason":"killed","signal":1}"#,
            r#"{"exit_code":null}"#,
        ),
    ] {
        let mut sb = sandbox();
        sb.set_env("FAKE_HC_SCREEN", "$ bye\r\n");
        sb.set_env("FAKE_HC_CLOSE", "1");
        sb.set_env("FAKE_HC_CLOSE_PAYLOAD", payload);
        // 万一还去问，get 会说「还在跑」：发出来的就会是 1000，测试能看出来。
        sb.set_env("FAKE_HC_GET_REPLY", r#"{"address":"t1","state":"live"}"#);
        let serve = Serve::start(&sb);
        let mut ws = handshake(&serve, "/api/terminals/t1/ws?cols=132&rows=43");
        let (opcode, _) = ws.read_frame();
        assert_eq!(opcode, 0x1);
        let (opcode, _) = ws.read_frame();
        assert_eq!(opcode, 0x2);
        let (code, got) = ws.read_close_frame();
        assert_eq!((code, got.as_str()), (4000, reason), "{payload}");
        assert_eq!(
            calls_besides_connect(&sb),
            Vec::<Vec<String>>::new(),
            "{payload}: 不该再 hc get"
        );
    }
}

/// payload 的原因不能说明程序结束了（kept 终端会换上新 shell 继续在）：照旧 `hc get` 一次再定。
#[test]
fn stream_close_payload_with_another_reason_still_asks_hc_get() {
    for (state, code) in [("live", 1000_u16), ("finished", 4000)] {
        let mut sb = sandbox();
        sb.set_env("FAKE_HC_SCREEN", "$ lost\r\n");
        sb.set_env("FAKE_HC_CLOSE", "1");
        sb.set_env(
            "FAKE_HC_CLOSE_PAYLOAD",
            r#"{"exit_code":null,"finished_ms":1,"reason":"holder_lost","signal":null}"#,
        );
        sb.set_env(
            "FAKE_HC_GET_REPLY",
            format!(r#"{{"address":"t1","state":"{state}","exit_code":null}}"#),
        );
        let serve = Serve::start(&sb);
        let mut ws = handshake(&serve, "/api/terminals/t1/ws?cols=132&rows=43");
        let (opcode, _) = ws.read_frame();
        assert_eq!(opcode, 0x1);
        let (opcode, _) = ws.read_frame();
        assert_eq!(opcode, 0x2);
        let (got, _) = ws.read_close_frame();
        assert_eq!(got, code, "{state}");
        assert_eq!(
            calls_besides_connect(&sb),
            [["get", "t1", "--json"]],
            "{state}"
        );
    }
}

/// hello 的回复说明这个 hc 太旧（没有 attach 要用的方法和特性）：握手就回 502，说清是哪个版本缺了
/// 什么、该怎么办，而不是到读帧那一步才出错（herdr 对照 S4）。
#[test]
fn stream_refuses_an_hc_whose_hello_lacks_attach() {
    let mut sb = sandbox();
    sb.set_env(
        "FAKE_HC_HELLO_REPLY",
        r#"{"generation":1,"version":"0.1.5","methods":["hello","terminal.run"],"features":["framed"]}"#,
    );
    let serve = Serve::start(&sb);
    let res = upgrade_request(&serve, "/api/terminals/t1/ws?cols=80&rows=24");
    res.assert_rejected(502);
    assert_eq!(
        res.json(),
        serde_json::json!({
            "error": "hc 0.1.5 is too old for crew: its hc connect lacks method terminal.attach, feature attach",
            "hint": "update hc so that it matches herdr-core (hc update), then retry",
        })
    );
}

/// `hc connect` 一起来就失败、把 JSON 错误打在 stderr（真实 hc 的写法，例如 Windows 上 core 的管道没
/// 权限）：握手 502 带的是 hc 的 message 和 hint，不是「hc connect closed before the hello reply」
/// （herdr 对照 S5）。
#[test]
fn stream_shows_the_error_hc_connect_printed_on_stderr() {
    let mut sb = sandbox();
    sb.set_env(
        "FAKE_HC_JSON_ERROR",
        r#"{"hint":"stop it with hc server stop in an elevated terminal","kind":"unavailable","message":"the core pipe cannot be accessed"}"#,
    );
    sb.set_env("FAKE_HC_EXIT_ON", "connect");
    let serve = Serve::start(&sb);
    let res = upgrade_request(&serve, "/api/terminals/t1/ws?cols=80&rows=24");
    res.assert_rejected(502);
    assert_eq!(
        res.json(),
        serde_json::json!({
            "error": "hc connect failed: the core pipe cannot be accessed",
            "hint": "stop it with hc server stop in an elevated terminal",
        })
    );
}

/// 网页改实例显示名（PLAN §4.8）：只写 `crew.alias`，实例名与地址不动。
fn set_alias(serve: &Serve, address: &str, body: serde_json::Value) -> common::serve::Response {
    serve.write(
        "POST",
        &format!("/api/terminals/{address}/alias"),
        &body,
        None,
    )
}

#[test]
fn alias_writes_the_label_and_returns_it() {
    let sb = kill_sandbox();
    let serve = Serve::start(&sb);
    let res = set_alias(&serve, "t2", serde_json::json!({ "alias": "构建日志" }));
    assert_eq!(res.status, 200, "{}", res.body);
    assert_eq!(
        res.json(),
        serde_json::json!({ "address": "t2", "alias": "构建日志" })
    );
    assert_eq!(
        hc_calls(&sb),
        [
            CREW_CALL.to_vec(),
            vec!["get", "t2", "--json"],
            vec!["label", "t2", "crew.alias=构建日志"]
        ],
        "只写 crew.alias，不碰实例名"
    );
}

#[test]
fn alias_clears_the_label_when_the_name_is_empty() {
    let sb = kill_sandbox();
    let serve = Serve::start(&sb);
    for body in [
        serde_json::json!({}),
        serde_json::json!({ "alias": null }),
        serde_json::json!({ "alias": "   " }),
    ] {
        let res = set_alias(&serve, "t1", body.clone());
        assert_eq!(res.status, 200, "{body}：{}", res.body);
        assert_eq!(
            res.json(),
            serde_json::json!({ "address": "t1", "alias": null })
        );
    }
    let labels: Vec<Vec<String>> = hc_calls(&sb)
        .into_iter()
        .filter(|call| call[0] == "label")
        .collect();
    assert_eq!(
        labels,
        [
            vec!["label", "t1", "crew.alias="],
            vec!["label", "t1", "crew.alias="],
            vec!["label", "t1", "crew.alias="]
        ],
        "空值就是摘 label（hc 的 key=）"
    );
}

#[test]
fn alias_refuses_a_terminal_the_page_does_not_list() {
    let sb = kill_sandbox();
    let serve = Serve::start(&sb);
    for address in ["t3", "t9"] {
        let res = set_alias(&serve, address, serde_json::json!({ "alias": "x" }));
        res.assert_rejected(409);
        let body = res.json();
        assert!(body["error"].as_str().unwrap().contains(address), "{body}");
        assert!(
            body["hint"].as_str().unwrap().contains("crew alias"),
            "{body}"
        );
    }
    assert!(
        !hc_calls(&sb).iter().any(|call| call[0] == "label"),
        "拒绝时不写 label"
    );
}

#[test]
fn alias_refuses_a_remote_address_without_calling_hc() {
    let sb = kill_sandbox();
    let serve = Serve::start(&sb);
    let res = set_alias(&serve, "wsl/t5", serde_json::json!({ "alias": "x" }));
    res.assert_rejected(409);
    assert!(!sb.hc_log().exists(), "远端地址不查 hc、更不写 label");
}

#[test]
fn alias_unknown_address_is_404_with_hint() {
    let sb = kill_sandbox();
    let serve = Serve::start(&sb);
    let res = set_alias(&serve, "t404", serde_json::json!({ "alias": "x" }));
    res.assert_rejected(404);
    assert!(res.body.contains("t404"), "{}", res.body);
    assert!(!hc_calls(&sb).iter().any(|call| call[0] == "label"));
}

#[test]
fn alias_refuses_a_name_that_is_too_long_or_has_control_characters() {
    let sb = kill_sandbox();
    let serve = Serve::start(&sb);
    for alias in ["名".repeat(41), "a\tb".to_owned()] {
        let res = set_alias(&serve, "t2", serde_json::json!({ "alias": alias }));
        res.assert_rejected(400);
    }
    assert!(!hc_calls(&sb).iter().any(|call| call[0] == "label"));
}

#[test]
fn alias_refuses_a_name_that_looks_like_a_secret() {
    let sb = kill_sandbox();
    let serve = Serve::start(&sb);
    let res = set_alias(
        &serve,
        "t2",
        serde_json::json!({ "alias": "api_key=abcdefgh1234" }),
    );
    res.assert_rejected(409);
    assert!(
        !res.body.contains("abcdefgh1234"),
        "不回显可能的值：{}",
        res.body
    );
    assert!(!hc_calls(&sb).iter().any(|call| call[0] == "label"));
}

#[test]
fn alias_rejects_unknown_fields_and_other_methods() {
    let sb = kill_sandbox();
    let serve = Serve::start(&sb);
    let res = set_alias(&serve, "t2", serde_json::json!({ "name": "x" }));
    res.assert_rejected(400);
    let get = serve.get("/api/terminals/t2/alias");
    get.assert_rejected(405);
    assert!(!hc_calls(&sb).iter().any(|call| call[0] == "label"));
}

#[test]
fn alias_maps_an_hc_failure_to_502() {
    let mut sb = kill_sandbox();
    sb.set_env("FAKE_HC_EXIT_ON", "label");
    sb.set_env(
        "FAKE_HC_JSON_ERROR",
        r#"{"kind":"unavailable","message":"the core pipe cannot be accessed","hint":"restart hc"}"#,
    );
    let serve = Serve::start(&sb);
    let res = set_alias(&serve, "t2", serde_json::json!({ "alias": "构建日志" }));
    res.assert_rejected(502);
    assert!(res.body.contains("hc label failed"), "{}", res.body);
    assert!(res.body.contains("restart hc"), "{}", res.body);
}

// ---- 已读 `herdr.seen`（PLAN §4.23 第 18 项）----

fn mark_seen(serve: &Serve, address: &str, body: serde_json::Value) -> common::serve::Response {
    serve.write(
        "POST",
        &format!("/api/terminals/{address}/seen"),
        &body,
        None,
    )
}

/// `kill_sandbox` 再加 `hc get t2`：轮次 `turn`，已读标签 `seen`（`None` 是没有这个标签）。
fn seen_sandbox(turn: u64, seen: Option<&str>) -> Sandbox {
    let mut sb = kill_sandbox();
    let mut labels = serde_json::json!({ "crew": "1" });
    if let Some(seen) = seen {
        labels["herdr.seen"] = serde_json::json!(seen);
    }
    let get = serde_json::json!({ "address": "t2", "name": "fe-dev-repo", "turn": turn, "labels": labels });
    sb.set_env("FAKE_HC_GET_REPLY", get.to_string());
    sb
}

fn label_calls(sb: &Sandbox) -> Vec<Vec<String>> {
    hc_calls(sb)
        .into_iter()
        .filter(|call| call[0] == "label")
        .collect()
}

#[test]
fn seen_writes_the_label_with_the_full_argv() {
    let sb = seen_sandbox(3, Some("1"));
    let serve = Serve::start(&sb);
    let res = mark_seen(&serve, "t2", serde_json::json!({ "turn": 3 }));
    assert_eq!(res.status, 200, "{}", res.body);
    assert_eq!(
        res.json(),
        serde_json::json!({ "address": "t2", "seen_turn": 3, "written": true })
    );
    assert_eq!(
        hc_calls(&sb),
        [
            CREW_CALL.to_vec(),
            vec!["get", "t2", "--json"],
            vec!["label", "t2", "herdr.seen=3"]
        ],
        "只写 herdr.seen 这一个键"
    );
}

#[test]
fn seen_never_lowers_the_label() {
    for (label, turn) in [("3", 3), ("5", 2)] {
        let sb = seen_sandbox(5, Some(label));
        let serve = Serve::start(&sb);
        let res = mark_seen(&serve, "t2", serde_json::json!({ "turn": turn }));
        assert_eq!(res.status, 200, "{}", res.body);
        let now: u64 = label.parse().unwrap();
        assert_eq!(
            res.json(),
            serde_json::json!({ "address": "t2", "seen_turn": now, "written": false })
        );
        assert!(
            label_calls(&sb).is_empty(),
            "label {label} >= turn {turn}：不写"
        );
    }
}

#[test]
fn seen_writes_when_the_label_is_missing_or_not_a_number() {
    for label in [None, Some(""), Some("x"), Some("-1"), Some("2.0")] {
        let sb = seen_sandbox(2, label);
        let serve = Serve::start(&sb);
        let res = mark_seen(&serve, "t2", serde_json::json!({ "turn": 0 }));
        assert_eq!(res.status, 200, "{label:?}：{}", res.body);
        assert_eq!(res.json()["written"], true, "{label:?}");
        assert_eq!(
            label_calls(&sb),
            [vec!["label", "t2", "herdr.seen=0"]],
            "{label:?}"
        );
    }
}

#[test]
fn seen_refuses_a_turn_hc_has_not_reached() {
    let sb = seen_sandbox(2, Some("1"));
    let serve = Serve::start(&sb);
    let res = mark_seen(&serve, "t2", serde_json::json!({ "turn": 3 }));
    res.assert_rejected(400);
    let body = res.json();
    assert!(body["error"].as_str().unwrap().contains("turn 2"), "{body}");
    assert!(
        body["hint"].as_str().unwrap().contains("instance list"),
        "{body}"
    );
    assert!(label_calls(&sb).is_empty(), "拒绝时不写 label");
    // 请求体不对（缺 turn、负数、多字段）：400，不调 hc 写。
    for bad in [
        serde_json::json!({}),
        serde_json::json!({ "turn": -1 }),
        serde_json::json!({ "turn": 1, "seen": 1 }),
    ] {
        mark_seen(&serve, "t2", bad).assert_rejected(400);
    }
    assert!(label_calls(&sb).is_empty());
}

#[test]
fn seen_refuses_a_terminal_the_page_does_not_list() {
    let sb = seen_sandbox(2, None);
    let serve = Serve::start(&sb);
    for address in ["t3", "t9"] {
        let res = mark_seen(&serve, address, serde_json::json!({ "turn": 1 }));
        res.assert_rejected(409);
        let body = res.json();
        assert!(body["error"].as_str().unwrap().contains(address), "{body}");
        assert!(
            body["hint"].as_str().unwrap().contains("marked seen"),
            "{body}"
        );
    }
    let res = mark_seen(&serve, "wsl/t5", serde_json::json!({ "turn": 1 }));
    res.assert_rejected(409);
    let res = mark_seen(&serve, "t404", serde_json::json!({ "turn": 1 }));
    res.assert_rejected(404);
    assert!(label_calls(&sb).is_empty(), "拒绝时不写 label");
}

#[test]
fn seen_maps_an_hc_failure_to_502() {
    let mut sb = seen_sandbox(3, Some("1"));
    sb.set_env("FAKE_HC_EXIT_ON", "label");
    sb.set_env(
        "FAKE_HC_JSON_ERROR",
        r#"{"kind":"unavailable","message":"the core pipe cannot be accessed","hint":"restart hc"}"#,
    );
    let serve = Serve::start(&sb);
    let res = mark_seen(&serve, "t2", serde_json::json!({ "turn": 3 }));
    res.assert_rejected(502);
    assert!(res.body.contains("hc label failed"), "{}", res.body);
    assert!(res.body.contains("restart hc"), "{}", res.body);
}
