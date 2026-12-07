//! `GET /api/events/ws`（PLAN §4.35.6）：HTTP 调试口上的员工变更事件，给 verify-crew 的替身用。
//! 与终端 WS 同样的校验；内容与 stdio 的 `EVENT` 帧 payload 逐字相同。真实的系统文件事件，
//! 临时 CREW_HOME。

mod common;

use common::Sandbox;
use common::serve::Serve;
use common::stdio::{HELLO, StdioServe};
use std::io::{BufWriter, Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

const RFC_KEY: &str = "dGhlIHNhbXBsZSBub25jZQ==";
const RFC_ACCEPT: &str = "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=";
const PATH: &str = "/api/events/ws";

fn sandbox() -> Sandbox {
    let sb = Sandbox::new();
    sb.add_staff(
        "glob",
        "name = \"glob\"\ntitle = \"g\"\nagent = \"pi\"\nscope = \"global\"\n",
    );
    sb
}

#[test]
fn events_ws_carries_the_same_payload_as_stdio() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let mut ws = Ws::open(&serve);
    let stdio = StdioServe::start(&sb);
    assert_eq!(stdio.next().kind, HELLO);

    sb.run(&[
        "hire", "fe-dev", "--agent", "pi", "--title", "front", "--scope", "global",
    ])
    .assert_code(0);
    let (opcode, text) = ws
        .next_frame(Duration::from_secs(5))
        .expect("5 s 内没有事件");
    assert_eq!(opcode, 0x1, "事件是文本帧");
    let frame = stdio
        .next_event(Duration::from_secs(5))
        .expect("stdio 5 s 内没有 EVENT 帧");
    assert_eq!(text, frame.payload);
    assert_eq!(text, br#"{"topic":"staff"}"#);
    // 一次招聘只推一条；客户端的数据帧忽略，连接不断。
    ws.send(0x1, b"hello?");
    assert_eq!(ws.next_frame(Duration::from_secs(2)), None);

    // 再改一次，还有事件。
    sb.write_crew_file("staff/fe-dev/PROFILE.md", "# fe-dev\n\nchanged\n");
    assert_eq!(
        ws.next_frame(Duration::from_secs(5))
            .map(|(_, text)| text)
            .as_deref(),
        Some(&br#"{"topic":"staff"}"#[..])
    );

    // close 照常：服务端回同一个关闭码。
    ws.send(0x8, &1000_u16.to_be_bytes());
    let (opcode, payload) = ws.next_frame(Duration::from_secs(5)).expect("关闭帧");
    assert_eq!(opcode, 0x8);
    assert_eq!(payload, 1000_u16.to_be_bytes());
}

#[test]
fn events_ws_requires_the_token() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let host = serve.host();
    let token = serve.token.clone();
    let handshake = |extra: &[(&str, &str)]| {
        let mut headers = vec![
            ("Host", host.as_str()),
            ("Upgrade", "websocket"),
            ("Connection", "Upgrade"),
            ("Sec-WebSocket-Key", RFC_KEY),
            ("Sec-WebSocket-Version", "13"),
        ];
        headers.extend_from_slice(extra);
        serve.request("GET", PATH, &headers)
    };
    // 没有 token、token 不对、token 放在查询串里：401。
    handshake(&[]).assert_rejected(401);
    handshake(&[("X-Crew-Token", "wrong")]).assert_rejected(401);
    serve
        .request(
            "GET",
            &format!("{PATH}?token={token}"),
            &[
                ("Host", &host),
                ("Upgrade", "websocket"),
                ("Connection", "Upgrade"),
                ("Sec-WebSocket-Key", RFC_KEY),
                ("Sec-WebSocket-Version", "13"),
            ],
        )
        .assert_rejected(401);
    // 带 Origin（浏览器的跨站 WebSocket）：403。
    handshake(&[("X-Crew-Token", &token), ("Origin", "http://127.0.0.1:1")]).assert_rejected(403);
    // 不是 WebSocket 握手：400；别的方法：405。
    serve.get(PATH).assert_rejected(400);
    serve
        .send(
            "POST",
            PATH,
            &[
                ("Host", &host),
                ("X-Crew-Token", &token),
                ("Content-Type", "application/json"),
            ],
            Some(b"{}"),
        )
        .assert_rejected(405);
    // 有 token 才握手成功。
    Ws::open(&serve);
}

/// 最小的 WS 客户端：服务端帧不加掩码；自己发的帧加掩码；服务端的 ping 照回 pong。
struct Ws {
    stream: BufWriter<TcpStream>,
}

impl Ws {
    fn open(serve: &Serve) -> Ws {
        let mut stream = TcpStream::connect(("127.0.0.1", serve.port)).expect("连接 crew serve");
        let request = format!(
            "GET {PATH} HTTP/1.1\r\nHost: {}\r\nX-Crew-Token: {}\r\nUpgrade: websocket\r\n\
             Connection: Upgrade\r\nSec-WebSocket-Key: {RFC_KEY}\r\nSec-WebSocket-Version: 13\r\n\r\n",
            serve.host(),
            serve.token
        );
        stream.write_all(request.as_bytes()).expect("发握手请求");
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let mut raw = Vec::new();
        let mut byte = [0_u8; 1];
        while !raw.ends_with(b"\r\n\r\n") {
            assert_eq!(stream.read(&mut byte).expect("读握手响应"), 1);
            raw.push(byte[0]);
        }
        let head = String::from_utf8(raw).unwrap();
        assert!(head.starts_with("HTTP/1.1 101 "), "握手应返回 101：{head}");
        assert!(head.contains(RFC_ACCEPT), "{head}");
        Ws {
            stream: BufWriter::new(stream),
        }
    }

    /// `wait` 内的下一帧（文本 / 二进制 / 关闭）；ping 照回、不交给调用方。
    fn next_frame(&mut self, wait: Duration) -> Option<(u8, Vec<u8>)> {
        let deadline = Instant::now() + wait;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            self.stream.get_mut().set_read_timeout(Some(left)).unwrap();
            let mut head = [0_u8; 2];
            match self.stream.get_mut().read_exact(&mut head) {
                Ok(()) => {}
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    return None;
                }
                Err(e) => panic!("读 WS 帧：{e}"),
            }
            // 帧头到了，剩下的部分按正常超时读完。
            self.stream
                .get_mut()
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            assert_eq!(head[1] & 0x80, 0, "服务端帧不应加掩码");
            let len = match head[1] & 0x7f {
                126 => {
                    let mut ext = [0_u8; 2];
                    self.stream.get_mut().read_exact(&mut ext).unwrap();
                    usize::from(u16::from_be_bytes(ext))
                }
                127 => panic!("事件帧不会这么长"),
                short => usize::from(short),
            };
            let mut payload = vec![0_u8; len];
            self.stream.get_mut().read_exact(&mut payload).unwrap();
            let opcode = head[0] & 0x0f;
            if opcode == 0x9 {
                self.send(0xA, &payload);
                continue;
            }
            return Some((opcode, payload));
        }
    }

    fn send(&mut self, opcode: u8, payload: &[u8]) {
        let mask = [0x37, 0xfa, 0x21, 0x3d];
        let len = u8::try_from(payload.len()).expect("测试帧都是短帧");
        assert!(len <= 125);
        let mut frame = vec![0x80 | opcode, 0x80 | len];
        frame.extend_from_slice(&mask);
        frame.extend(payload.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
        self.stream.write_all(&frame).unwrap();
        self.stream.flush().unwrap();
    }
}
