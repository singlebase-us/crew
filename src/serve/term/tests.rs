use super::{
    Client, Control, Forward, Sub, initial_size, input_bytes, parse_control, poll_client, pump,
    split,
};
use crate::hc::TermSize;
use std::collections::VecDeque;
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

/// 服务端的文本帧（不加掩码）。
fn server_text(payload: &str) -> Vec<u8> {
    let mut out = vec![0x81, payload.len() as u8];
    out.extend_from_slice(payload.as_bytes());
    out
}

fn poll(wire: &mut Wire, sequence: u32, claimed: &mut bool) -> (Client, Vec<Event>) {
    let mut sent = Sent::default();
    let state = poll_client(wire, sequence, claimed, &mut sent);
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
    let (state, seen) = poll(&mut wire, 7, &mut false);
    assert_eq!(state, Client::Alive);
    assert_eq!(
        seen,
        [Event::Resize(100, 30), Event::Resize(132, 43)],
        "pong 之后的帧留给下一轮"
    );
    assert_eq!(wire.written, [0x89, 0x04, 0, 0, 0, 7], "ping 带序号");
}

#[test]
fn poll_drops_input_without_a_claim_and_every_frame_that_is_not_a_message() {
    let mut wire = Wire::new(&[
        // 越界尺寸。
        text(r#"{"cols":19,"rows":30}"#),
        text(r#"{"cols":100,"rows":301}"#),
        // 不是控制消息的文本帧：输入形状、多余的键、小数、字符串、claim 不是布尔、不是 JSON。
        text(r#"{"input":"rm -rf /"}"#),
        text(r#"{"cols":100,"rows":30,"input":"x"}"#),
        text(r#"{"cols":100.5,"rows":30}"#),
        text(r#"{"cols":"100","rows":"30"}"#),
        text(r#"{"claim":"yes"}"#),
        text(r#"{"claim":true,"input":"x"}"#),
        text("ls\r"),
        // 没接管时的二进制帧（按键）、分片的文本帧与它的后续帧、客户端 ping、序号不对的 pong。
        binary(b"ls\r"),
        client(0x01, br#"{"cols":100,"#),
        client(0x80, br#""rows":30}"#),
        client(0x89, b""),
        pong(2),
        pong(3),
    ]);
    let mut claimed = false;
    let (state, seen) = poll(&mut wire, 3, &mut claimed);
    assert_eq!(state, Client::Alive);
    assert_eq!(seen, [], "没有一帧该转给 hc");
    assert!(!claimed);
    assert_eq!(
        wire.written,
        [0x89, 0x04, 0, 0, 0, 3],
        "只发了 ping，没有确认"
    );
}

#[test]
fn poll_forwards_input_only_between_claim_and_release_in_order() {
    let mut wire = Wire::new(&[
        binary(b"before"),
        text(r#"{"claim":true}"#),
        binary("ls 中文\r".as_bytes()),
        text(r#"{"cols":90,"rows":25}"#),
        // Ctrl+\ 夹在中间：去掉它，其余照转；只有它的帧整帧不转。
        binary(b"a\x1cb"),
        binary(b"\x1c"),
        text(r#"{"claim":false}"#),
        binary(b"after"),
        pong(9),
    ]);
    let mut claimed = false;
    let (state, seen) = poll(&mut wire, 9, &mut claimed);
    assert_eq!(state, Client::Alive);
    assert_eq!(
        seen,
        [
            Event::Input("ls 中文\r".as_bytes().to_vec()),
            Event::Resize(90, 25),
            Event::Input(b"ab".to_vec()),
        ]
    );
    assert!(!claimed, "释放之后回到只看");
    let mut expected = vec![0x89, 0x04, 0, 0, 0, 9];
    expected.extend(server_text(r#"{"claimed":true}"#));
    expected.extend(server_text(r#"{"claimed":false}"#));
    assert_eq!(wire.written, expected, "ping 之后是两句确认");
}

#[test]
fn a_claim_lasts_across_polls_until_released() {
    let mut claimed = false;
    let mut wire = Wire::new(&[text(r#"{"claim":true}"#), pong(0)]);
    let (_, seen) = poll(&mut wire, 0, &mut claimed);
    assert_eq!(seen, []);
    assert!(claimed);
    let mut wire = Wire::new(&[binary(b"x"), pong(1)]);
    let (_, seen) = poll(&mut wire, 1, &mut claimed);
    assert_eq!(seen, [Event::Input(b"x".to_vec())], "下一轮仍在接管中");
}

#[test]
fn poll_reports_gone_on_close_eof_unmasked_or_forward_failure() {
    let (state, _) = poll(
        &mut Wire::new(&[client(0x88, &1001_u16.to_be_bytes())]),
        0,
        &mut false,
    );
    assert_eq!(state, Client::Gone, "close 帧");
    let (state, _) = poll(&mut Wire::new(&[]), 0, &mut false);
    assert_eq!(state, Client::Gone, "流断了");
    let (state, _) = poll(
        &mut Wire::new(&[vec![0x81, 0x02, b'h', b'i']]),
        0,
        &mut false,
    );
    assert_eq!(state, Client::Gone, "没加掩码");
    for frames in [
        vec![text(r#"{"cols":100,"rows":30}"#), pong(0)],
        vec![binary(b"x"), pong(0)],
    ] {
        let mut sent = Sent {
            fail: true,
            ..Sent::default()
        };
        let state = poll_client(&mut Wire::new(&frames), 0, &mut true, &mut sent);
        assert_eq!(state, Client::Gone, "hc 那头写不进去");
    }
}

#[test]
fn parse_control_accepts_only_the_documented_shapes() {
    assert_eq!(
        parse_control(br#"{"rows":24,"cols":80}"#),
        Some(Control::Size(TermSize::new(80, 24).expect("in range")))
    );
    assert_eq!(
        parse_control(br#"{"cols":500,"rows":300}"#),
        Some(Control::Size(TermSize::new(500, 300).expect("in range")))
    );
    assert_eq!(
        parse_control(br#"{"claim":true}"#),
        Some(Control::Claim(true))
    );
    assert_eq!(
        parse_control(br#"{"claim":false}"#),
        Some(Control::Claim(false))
    );
    for bad in [
        &br#"{"cols":501,"rows":300}"#[..],
        br#"{"cols":80}"#,
        br#"{"cols":80,"rows":-1}"#,
        br#"{"claim":1}"#,
        br#"{"claim":true,"cols":80}"#,
        br#"{"release":true}"#,
        br#"[80,24]"#,
        b"",
    ] {
        assert_eq!(parse_control(bad), None, "{}", String::from_utf8_lossy(bad));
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
fn split_accepts_both_sub_paths() {
    assert_eq!(split("/api/terminals/t1/screen"), Some(("t1", Sub::Screen)));
    assert_eq!(split("/api/terminals/t1/ws"), Some(("t1", Sub::Stream)));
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
        &[("FAKE_HC_LOG", log)],
    )
    .unwrap();
    let socket = Box::new(peer.clone());
    thread::spawn(move || pump(socket, attached, timeout))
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
