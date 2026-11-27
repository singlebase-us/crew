//! 终端查看（PLAN §4.23）：M0 只读快照与 M1 WebSocket 实时画面。
//!
//! 用假的 `hc`（`tests/fixtures/fake_hc.rs`）跑；WS 这一段自己发原始握手、自己解帧，
//! 因为要正好用 RFC 6455 的官方向量核对 `Sec-WebSocket-Accept`。

mod common;

use common::Sandbox;
use common::serve::Serve;
use std::io::{BufWriter, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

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

#[test]
fn stream_needs_the_cookie_not_the_query_token() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let host = serve.host();
    let origin = format!("http://{host}");
    let path = format!("/api/terminals/t1/ws?token={}", serve.token);
    let res = serve.request(
        "GET",
        &path,
        &[
            ("Host", &host),
            ("Origin", &origin),
            ("Upgrade", "websocket"),
            ("Connection", "Upgrade"),
            ("Sec-WebSocket-Key", RFC_KEY),
            ("Sec-WebSocket-Version", "13"),
        ],
    );
    res.assert_rejected(403);
}

#[test]
fn stream_needs_an_origin() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let host = serve.host();
    let cookie = format!("crew_token_{}={}", serve.port, serve.token);
    let res = serve.request(
        "GET",
        "/api/terminals/t1/ws",
        &[
            ("Host", &host),
            ("Cookie", &cookie),
            ("Upgrade", "websocket"),
            ("Connection", "Upgrade"),
            ("Sec-WebSocket-Key", RFC_KEY),
            ("Sec-WebSocket-Version", "13"),
        ],
    );
    res.assert_rejected(403);
    assert!(
        res.body.contains("Origin"),
        "错误要说清缺什么：{}",
        res.body
    );
}

#[test]
fn stream_rejects_a_cross_origin_handshake() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let host = serve.host();
    let cookie = format!("crew_token_{}={}", serve.port, serve.token);
    let res = serve.request(
        "GET",
        "/api/terminals/t1/ws",
        &[
            ("Host", &host),
            ("Origin", "http://evil.example"),
            ("Cookie", &cookie),
            ("Upgrade", "websocket"),
            ("Connection", "Upgrade"),
            ("Sec-WebSocket-Key", RFC_KEY),
            ("Sec-WebSocket-Version", "13"),
        ],
    );
    res.assert_rejected(403);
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
    let mut ws = handshake(&serve, "/api/terminals/t1/ws");
    // 先是一帧文本：hc 报的终端尺寸（请求的是 120x30，observe 用的是终端自己的 80x24）。
    let (opcode, size) = ws.read_frame();
    assert_eq!(opcode, 0x1, "第一帧应是文本帧");
    let size: serde_json::Value = serde_json::from_slice(&size).expect("尺寸是 JSON");
    assert_eq!(size["cols"], 80, "{size}");
    assert_eq!(size["rows"], 24, "{size}");
    // 然后是屏幕字节。
    let (opcode, screen) = ws.read_frame();
    assert_eq!(opcode, 0x2, "屏幕数据应是二进制帧");
    assert_eq!(screen, b"$ hello\r\n");
    // 收到 CREDIT 之后假 hc 才发第二段：能收到就说明流控回执真的回到了 hc。
    let (opcode, second) = ws.read_frame();
    assert_eq!(opcode, 0x2);
    assert_eq!(second, b"second\r\n");
}

/// 打开一条 WS 连接，校验 101 与 `Sec-WebSocket-Accept`。
fn handshake(serve: &Serve, path: &str) -> Ws {
    let host = serve.host();
    let origin = format!("http://{host}");
    let cookie = format!("crew_token_{}={}", serve.port, serve.token);
    let mut stream = TcpStream::connect(("127.0.0.1", serve.port)).expect("连接 crew serve");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .expect("设置读超时");
    let request = format!(
        "GET {path} HTTP/1.1\r\n\
         Host: {host}\r\n\
         Origin: {origin}\r\n\
         Cookie: {cookie}\r\n\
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

/// 只读的 WS 客户端：服务端帧不加掩码，按 RFC 6455 §5.2 解。
struct Ws {
    stream: BufWriter<TcpStream>,
}

impl Ws {
    fn read_frame(&mut self) -> (u8, Vec<u8>) {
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
