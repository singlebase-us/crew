use super::{
    Client, Forward, Sub, initial_display, initial_size, input_bytes, parse_size, poll_client,
    pump, split,
};
use crate::hc::TermSize;
use std::collections::VecDeque;
use std::ffi::OsStr;
use std::io::{Cursor, Read, Write};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// 假 socket：读的是事先排好的客户端帧，写的都记下来。
struct Wire {
    input: Cursor<Vec<u8>>,
    written: Vec<u8>,
}

impl Wire {
    fn new(frames: &[Vec<u8>]) -> Wire {
        Wire {
            input: Cursor::new(frames.concat()),
            written: Vec::new(),
        }
    }
}

impl Read for Wire {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.input.read(buf)
    }
}

impl Write for Wire {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.written.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// 假的 hc 一端：按顺序记下转过去的东西；`fail` 时每次都失败。
#[derive(Default)]
struct Sent {
    events: Vec<Event>,
    fail: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum Event {
    Resize(u16, u16),
    Input(Vec<u8>),
    Facts(serde_json::Value),
}

impl Forward for Sent {
    fn resize(&mut self, size: TermSize) -> crate::error::Result<()> {
        self.events.push(Event::Resize(size.cols(), size.rows()));
        self.result()
    }

    fn input(&mut self, bytes: &[u8]) -> crate::error::Result<()> {
        self.events.push(Event::Input(bytes.to_vec()));
        self.result()
    }

    fn facts(&mut self, display: &crate::hc::Display) -> crate::error::Result<()> {
        self.events.push(Event::Facts(display.to_json()));
        self.result()
    }
}

impl Sent {
    fn result(&self) -> crate::error::Result<()> {
        if self.fail {
            Err(crate::error::Error::external("hc is gone", "retry"))
        } else {
            Ok(())
        }
    }
}

/// 掩码过的客户端帧（payload 不超过 125 字节）。
fn client(first: u8, payload: &[u8]) -> Vec<u8> {
    let mask = [0x11, 0x22, 0x33, 0x44];
    let mut out = vec![first, 0x80 | payload.len() as u8];
    out.extend_from_slice(&mask);
    out.extend(payload.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
    out
}

fn text(payload: &str) -> Vec<u8> {
    client(0x81, payload.as_bytes())
}

fn binary(payload: &[u8]) -> Vec<u8> {
    client(0x82, payload)
}

fn pong(sequence: u32) -> Vec<u8> {
    client(0x8a, &sequence.to_be_bytes())
}

fn poll(wire: &mut Wire, sequence: u32) -> (Client, Vec<Event>) {
    let mut sent = Sent::default();
    let state = poll_client(wire, sequence, &mut sent);
    (state, sent.events)
}

#[test]
fn poll_sends_a_numbered_ping_and_forwards_sizes_until_its_pong() {
    let mut wire = Wire::new(&[
        text(r#"{"cols":100,"rows":30}"#),
        text(r#"{"cols":132,"rows":43}"#),
        pong(7),
        text(r#"{"cols":90,"rows":20}"#),
    ]);
    let (state, seen) = poll(&mut wire, 7);
    assert_eq!(state, Client::Alive);
    assert_eq!(
        seen,
        [Event::Resize(100, 30), Event::Resize(132, 43)],
        "pong 之后的帧留给下一轮"
    );
    assert_eq!(wire.written, [0x89, 0x04, 0, 0, 0, 7], "ping 带序号");
}

#[test]
fn poll_drops_every_frame_that_is_not_a_size_or_keys() {
    let mut wire = Wire::new(&[
        // 越界尺寸。
        text(r#"{"cols":19,"rows":30}"#),
        text(r#"{"cols":100,"rows":301}"#),
        // 不是尺寸的文本帧：输入形状、多余的键、小数、字符串、旧的接管消息、不是 JSON。
        text(r#"{"input":"rm -rf /"}"#),
        text(r#"{"cols":100,"rows":30,"input":"x"}"#),
        text(r#"{"cols":100.5,"rows":30}"#),
        text(r#"{"cols":"100","rows":"30"}"#),
        text(r#"{"claim":true}"#),
        text("ls\r"),
        // 分片的文本帧与它的后续帧、分片的二进制帧、客户端 ping、序号不对的 pong。
        client(0x01, br#"{"cols":100,"#),
        client(0x80, br#""rows":30}"#),
        client(0x02, b"ls"),
        client(0x89, b""),
        pong(2),
        pong(3),
    ]);
    let (state, seen) = poll(&mut wire, 3);
    assert_eq!(state, Client::Alive);
    assert_eq!(seen, [], "没有一帧该转给 hc");
    assert_eq!(
        wire.written,
        [0x89, 0x04, 0, 0, 0, 3],
        "只发了 ping，不回任何确认"
    );
}

#[test]
fn poll_forwards_keys_and_sizes_in_the_order_they_were_sent() {
    let mut wire = Wire::new(&[
        binary("ls 中文\r".as_bytes()),
        text(r#"{"cols":90,"rows":25}"#),
        // Ctrl+\ 夹在中间：去掉它，其余照转；只有它的帧整帧不转。
        binary(b"a\x1cb"),
        binary(b"\x1c"),
        binary(b"\x1b[A\x03"),
        pong(9),
        binary(b"next"),
    ]);
    let (state, seen) = poll(&mut wire, 9);
    assert_eq!(state, Client::Alive);
    assert_eq!(
        seen,
        [
            Event::Input("ls 中文\r".as_bytes().to_vec()),
            Event::Resize(90, 25),
            Event::Input(b"ab".to_vec()),
            Event::Input(b"\x1b[A\x03".to_vec()),
        ],
        "pong 之后的按键留给下一轮"
    );
    assert_eq!(wire.written, [0x89, 0x04, 0, 0, 0, 9]);
}

#[test]
fn poll_reports_gone_on_close_eof_unmasked_or_forward_failure() {
    let (state, _) = poll(&mut Wire::new(&[client(0x88, &1001_u16.to_be_bytes())]), 0);
    assert_eq!(state, Client::Gone, "close 帧");
    let (state, _) = poll(&mut Wire::new(&[]), 0);
    assert_eq!(state, Client::Gone, "流断了");
    let (state, _) = poll(&mut Wire::new(&[vec![0x81, 0x02, b'h', b'i']]), 0);
    assert_eq!(state, Client::Gone, "没加掩码");
    for frames in [
        vec![text(r#"{"cols":100,"rows":30}"#), pong(0)],
        vec![binary(b"x"), pong(0)],
    ] {
        let mut sent = Sent {
            fail: true,
            ..Sent::default()
        };
        let state = poll_client(&mut Wire::new(&frames), 0, &mut sent);
        assert_eq!(state, Client::Gone, "hc 那头写不进去");
    }
}

#[test]
fn parse_size_accepts_only_the_documented_shape() {
    assert_eq!(
        parse_size(br#"{"rows":24,"cols":80}"#),
        Some(TermSize::new(80, 24).expect("in range"))
    );
    assert_eq!(
        parse_size(br#"{"cols":500,"rows":300}"#),
        Some(TermSize::new(500, 300).expect("in range"))
    );
    for bad in [
        &br#"{"cols":501,"rows":300}"#[..],
        br#"{"cols":80}"#,
        br#"{"cols":80,"rows":-1}"#,
        br#"{"claim":true}"#,
        br#"{"claim":true,"cols":80}"#,
        br#"{"cols":80,"rows":24,"claim":true}"#,
        br#"[80,24]"#,
        b"",
    ] {
        assert_eq!(parse_size(bad), None, "{}", String::from_utf8_lossy(bad));
    }
}

#[test]
fn input_bytes_drops_only_the_detach_key() {
    assert_eq!(input_bytes(b"\x1cls\x1c\r\x1b[A\x03"), b"ls\r\x1b[A\x03");
    assert_eq!(input_bytes(b"\x1c\x1c"), b"");
}

#[test]
fn initial_size_needs_both_numbers_in_range() {
    let size = initial_size("cols=132&rows=43").expect("in range");
    assert_eq!((size.cols(), size.rows()), (132, 43));
    for query in ["", "cols=132", "cols=wide&rows=43", "rows=43"] {
        let error = initial_size(query).expect_err(query);
        assert!(error.message().contains("needs cols and rows"), "{query}");
        assert!(error.hint().contains("?cols=<n>&rows=<n>"), "{query}");
    }
    let error = initial_size("cols=9999&rows=43").expect_err("out of range");
    assert_eq!(error.message(), "terminal size 9999x43 is out of range");
}

#[test]
fn split_accepts_every_sub_path() {
    assert_eq!(split("/api/terminals/t1/screen"), Some(("t1", Sub::Screen)));
    assert_eq!(split("/api/terminals/t1/ws"), Some(("t1", Sub::Stream)));
    assert_eq!(split("/api/terminals/t1/kill"), Some(("t1", Sub::Kill)));
    assert_eq!(split("/api/terminals/t1/cwd"), Some(("t1", Sub::Cwd)));
    assert_eq!(split("/api/terminals/t1/alias"), Some(("t1", Sub::Alias)));
}

#[test]
fn split_keeps_remote_addresses_whole() {
    assert_eq!(
        split("/api/terminals/wsl/t67/screen"),
        Some(("wsl/t67", Sub::Screen))
    );
}

#[test]
fn split_rejects_other_paths() {
    assert_eq!(split("/api/terminals"), None);
    assert_eq!(split("/api/terminals/t1"), None);
    assert_eq!(split("/api/terminals/t1/other"), None);
    assert_eq!(split("/api/terminals//screen"), None);
    assert_eq!(split("/api/terminals/../screen"), None);
}

/// 活的假浏览器：读会阻塞到有帧可读或被挂断；`answer` 时每收到一个 ping 就回对应的 pong，
/// 否则一声不吭（连接半开、客户端卡死）。
#[derive(Clone)]
struct Peer {
    state: Arc<(Mutex<PeerState>, Condvar)>,
    answer: bool,
}

#[derive(Default)]
struct PeerState {
    inbox: VecDeque<u8>,
    written: Vec<u8>,
    hung_up: bool,
}

impl Peer {
    fn new(answer: bool) -> Peer {
        Peer {
            state: Arc::default(),
            answer,
        }
    }

    fn hang_up(&self) {
        self.state.0.lock().unwrap().hung_up = true;
        self.state.1.notify_all();
    }

    fn written(&self) -> Vec<u8> {
        self.state.0.lock().unwrap().written.clone()
    }
}

impl Read for Peer {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let (lock, wake) = &*self.state;
        let mut state = lock.lock().unwrap();
        loop {
            if !state.inbox.is_empty() {
                let n = buf.len().min(state.inbox.len());
                for (slot, byte) in buf.iter_mut().zip(state.inbox.drain(..n)) {
                    *slot = byte;
                }
                return Ok(n);
            }
            if state.hung_up {
                return Ok(0);
            }
            state = wake.wait(state).unwrap();
        }
    }
}

impl Write for Peer {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let (lock, wake) = &*self.state;
        let mut state = lock.lock().unwrap();
        state.written.extend_from_slice(buf);
        // 服务端一帧一次 write_all：ping 是 `89 04` 加 4 字节序号。挂断之后不再回。
        if self.answer && !state.hung_up && buf.len() == 6 && buf[..2] == [0x89, 0x04] {
            let sequence = u32::from_be_bytes([buf[2], buf[3], buf[4], buf[5]]);
            state.inbox.extend(pong(sequence));
            wake.notify_all();
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// 假 hc 的 connect 记录（NUL 分隔，`hc connect` 退出时才落盘）；超时还没有就是空。
fn wait_for_connect_log(log: &Path, within: Duration) -> Vec<String> {
    let deadline = Instant::now() + within;
    loop {
        let text = std::fs::read(log).unwrap_or_default();
        if text.windows(8).any(|w| w == b"__CALL__") || Instant::now() >= deadline {
            return String::from_utf8(text)
                .unwrap()
                .split('\0')
                .map(str::to_owned)
                .collect();
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// 一次 100x30 的 attach 从头到尾的完整记录。
fn connect_record(tail: &[&str]) -> Vec<String> {
    let mut lines = vec![
        "connect".to_owned(),
        r#"{"id":0,"jsonrpc":"2.0","method":"hello","params":{"framed":true,"generation":1}}"#.to_owned(),
        r#"{"id":1,"jsonrpc":"2.0","method":"terminal.attach","params":{"cols":100,"history":0,"observe":false,"resize_notifications":false,"rows":30,"terminal":"t1"}}"#.to_owned(),
    ];
    lines.extend(tail.iter().map(|line| (*line).to_owned()));
    lines.extend(["__CALL__".to_owned(), String::new()]);
    lines
}

fn start_pump(peer: &Peer, log: &Path, timeout: Duration) -> thread::JoinHandle<()> {
    let log = log.to_str().unwrap();
    let attached = crate::hc::attach_fake(
        "t1",
        TermSize::new(100, 30).unwrap(),
        0,
        &[("FAKE_HC_LOG", OsStr::new(log))],
    )
    .unwrap();
    let socket = Box::new(peer.clone());
    // 单测不发 CLOSE 帧，也就问不到退出码：`lookup` 只被 CLOSE 帧路径调用。
    thread::spawn(move || pump(socket, attached, "t1", timeout, |_| None))
}

#[test]
fn pump_detaches_from_hc_when_the_client_stops_answering_pings() {
    let tmp = tempfile::tempdir().unwrap();
    let log = tmp.path().join("hc.log");
    let peer = Peer::new(false);
    let started = Instant::now();
    let pumping = start_pump(&peer, &log, Duration::from_millis(300));

    assert_eq!(
        wait_for_connect_log(&log, Duration::from_secs(10)),
        connect_record(&["close"]),
        "客户端不回 pong：超时后 hc 收到 CLOSE、hc connect 退出"
    );
    assert!(
        started.elapsed() >= Duration::from_millis(300),
        "不早于超时"
    );
    // 问询线程仍卡在读上（拿不到底层 socket，没法打断），但已经不再拿着 hc。
    assert!(!pumping.is_finished());

    peer.hang_up();
    pumping.join().unwrap();
    let written = peer.written();
    assert_eq!(written[..2], [0x81, 0x16], "第一帧是尺寸文本帧");
    assert_eq!(written[2..24], *br#"{"cols":100,"rows":30}"#);
    assert_eq!(
        written[24..30],
        [0x89, 0x04, 0, 0, 0, 0],
        "只问了一次就卡住"
    );
    assert_eq!(written[30..], [0x88, 0x02, 0x03, 0xe8], "最后回 WS 关闭帧");
}

#[test]
fn pump_keeps_hc_while_the_client_answers_pings() {
    let tmp = tempfile::tempdir().unwrap();
    let log = tmp.path().join("hc.log");
    let peer = Peer::new(true);
    let pumping = start_pump(&peer, &log, Duration::from_millis(500));

    thread::sleep(Duration::from_millis(1500));
    assert!(
        !log.exists(),
        "一直回 pong 的客户端过了三倍超时也还连着（hc connect 没退出，记录还没落盘）"
    );

    peer.hang_up();
    pumping.join().unwrap();
    assert_eq!(
        wait_for_connect_log(&log, Duration::from_secs(10)),
        connect_record(&["close"]),
        "客户端挂断后照常 CLOSE"
    );
}

/// 握手里的配色与格子尺寸（PLAN §4.23 第 8a 条）：都可省；给了就必须是 `%23rrggbb` / `<宽>x<高>`。
#[test]
fn display_query_is_parsed_and_validated() {
    assert_eq!(initial_display("cols=80&rows=24&history=0").unwrap(), None);
    assert_eq!(
        initial_display("cols=80&rows=24&fg=%23ABCDEF&bg=%23ffffff&cursor=%23ff0000&cell=9x18")
            .unwrap(),
        Some(crate::hc::Display {
            fg: Some("#abcdef".to_owned()),
            bg: Some("#ffffff".to_owned()),
            cursor: Some("#ff0000".to_owned()),
            cell: Some((9, 18)),
        })
    );
    assert_eq!(
        initial_display("bg=%23ffffff").unwrap(),
        Some(crate::hc::Display {
            bg: Some("#ffffff".to_owned()),
            ..Default::default()
        })
    );
    for (query, key) in [
        ("fg=ffffff", "fg"),
        ("bg=%23fff", "bg"),
        ("cursor=%23gggggg", "cursor"),
        ("bg=%23ffffff00", "bg"),
        ("cell=0x18", "cell"),
        ("cell=9x1001", "cell"),
        ("cell=9", "cell"),
        ("cell=9x", "cell"),
        ("cell=9.5x18", "cell"),
    ] {
        let err = initial_display(query).unwrap_err();
        assert_eq!(err.kind(), crate::error::ErrorKind::Invalid, "{query}");
        assert_eq!(
            err.message(),
            format!("the {key} in the query string is not in the expected form"),
            "{query}"
        );
        assert_eq!(
            err.hint(),
            "send fg, bg and cursor as %23rrggbb (#rrggbb, URL-encoded) and cell as <width>x<height> in device pixels (1-1000 each), or leave them out"
        );
    }
}

/// 客户端的 `{"display":{…}}` 文本帧转成 FACTS（规范化成小写、只含给了的键）；格式不对的整帧丢弃，
/// 不断开，和尺寸帧、键入的先后顺序不变。
#[test]
fn display_frame_becomes_facts_or_is_dropped() {
    let mut wire = Wire::new(&[
        text(r##"{"display":{"bg":"#FFFFFF","cell":[9,18]}}"##),
        // 丢弃：空、短色、带透明度、多余的键、外层多余的键、cell 越界或形状不对、不是对象。
        text(r#"{"display":{}}"#),
        text(r##"{"display":{"bg":"#fff"}}"##),
        text(r##"{"display":{"bg":"#ffffff80"}}"##),
        text(r##"{"display":{"bg":"#ffffff","font":"x"}}"##),
        text(r##"{"display":{"bg":"#ffffff"},"cols":80}"##),
        text(r#"{"display":{"cell":[0,18]}}"#),
        text(r#"{"display":{"cell":[9,18,1]}}"#),
        text(r#"{"display":"dark"}"#),
        text(r#"{"cols":100,"rows":30}"#),
        text(r##"{"display":{"fg":"#1e1e1e","bg":"#ffffff","cursor":"#ff0000","cell":[9,18]}}"##),
        pong(1),
    ]);
    let (state, seen) = poll(&mut wire, 1);
    assert_eq!(state, Client::Alive);
    assert_eq!(
        seen,
        [
            Event::Facts(serde_json::json!({"bg": "#ffffff", "cell": [9, 18]})),
            Event::Resize(100, 30),
            Event::Facts(serde_json::json!({
                "fg": "#1e1e1e", "bg": "#ffffff", "cursor": "#ff0000", "cell": [9, 18]
            })),
        ]
    );
}
