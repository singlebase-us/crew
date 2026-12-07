//! 测试用的 `crew serve --stdio` 客户端（PLAN §4.31.2）：在 Sandbox 里起子进程，按帧读写
//! stdin / stdout。帧编解码在这里另写一份（不用 crate 里的），测试才是真正的对照。

use super::Sandbox;
use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, ChildStdin, ExitStatus, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

pub const HELLO: u8 = 0x01;
pub const REQUEST: u8 = 0x10;
pub const RESPONSE: u8 = 0x11;
pub const TERM_OPEN: u8 = 0x20;
pub const TERM_TEXT: u8 = 0x21;
pub const TERM_DATA: u8 = 0x22;
pub const TERM_CREDIT: u8 = 0x23;
pub const TERM_CLOSE: u8 = 0x24;
pub const TERM_ERROR: u8 = 0x25;
pub const EVENT: u8 = 0x30;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub channel: u32,
    pub kind: u8,
    pub payload: Vec<u8>,
}

impl Frame {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.payload).unwrap_or_else(|e| {
            panic!(
                "帧 {:#04x} 的 payload 不是 JSON（{e}）：{self:?}",
                self.kind
            )
        })
    }
}

/// stdout 上读到的东西：magic 行之前的杂行、帧，或者读坏了（帧流被污染）。
#[derive(Debug)]
pub enum Event {
    Frame(Frame),
    Broken(String),
    Eof,
}

pub fn encode(channel: u32, kind: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = channel.to_le_bytes().to_vec();
    out.push(kind);
    out.extend_from_slice(&u32::try_from(payload.len()).unwrap().to_le_bytes());
    out.extend_from_slice(payload);
    out
}

/// 运行中的 `crew serve --stdio`；析构时杀掉并回收。
pub struct StdioServe {
    pub child: Child,
    pub stdin: Option<ChildStdin>,
    pub events: Receiver<Event>,
    /// magic 行之前读到的输出（应该没有）。
    pub preamble: String,
    /// [`StdioServe::expect`] 等别的帧时路过的 `EVENT` 帧，留给 [`StdioServe::next_event`]。
    passed_events: std::cell::RefCell<std::collections::VecDeque<Frame>>,
}

impl StdioServe {
    pub fn start(sb: &Sandbox) -> StdioServe {
        let mut child = sb
            .command()
            .args(["serve", "--stdio"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("启动 crew serve --stdio");
        let stdin = child.stdin.take();
        let mut stdout = BufReader::new(child.stdout.take().expect("stdout 已接管道"));
        // stderr 一直读，免得写满卡住 serve；内容不关心。
        let mut stderr = child.stderr.take().expect("stderr 已接管道");
        std::thread::spawn(move || {
            let _ = std::io::copy(&mut stderr, &mut std::io::sink());
        });
        let mut preamble = String::new();
        loop {
            let mut line = Vec::new();
            let n = stdout.read_until(b'\n', &mut line).expect("读 magic 行");
            assert!(
                n > 0,
                "crew serve --stdio 没写 magic 行就退出了；之前的输出：{preamble:?}"
            );
            if line == b"CREW-STDIO/1\n" {
                break;
            }
            preamble.push_str(&String::from_utf8_lossy(&line));
        }
        let (tx, events) = channel();
        std::thread::spawn(move || {
            loop {
                let event = read_frame(&mut stdout);
                let done = !matches!(event, Event::Frame(_));
                if tx.send(event).is_err() || done {
                    return;
                }
            }
        });
        StdioServe {
            child,
            stdin,
            events,
            preamble,
            passed_events: Default::default(),
        }
    }

    pub fn send(&mut self, channel: u32, kind: u8, payload: &[u8]) {
        let stdin = self.stdin.as_mut().expect("stdin 还开着");
        stdin
            .write_all(&encode(channel, kind, payload))
            .expect("写帧");
        stdin.flush().expect("flush");
    }

    pub fn send_json(&mut self, channel: u32, kind: u8, value: &Value) {
        self.send(channel, kind, value.to_string().as_bytes());
    }

    /// 下一帧（10 秒内）；读坏或 EOF 直接 panic。
    pub fn next(&self) -> Frame {
        self.next_within(Duration::from_secs(10))
            .unwrap_or_else(|| panic!("10 秒内没有下一帧"))
    }

    pub fn next_within(&self, wait: Duration) -> Option<Frame> {
        match self.events.recv_timeout(wait) {
            Ok(Event::Frame(frame)) => Some(frame),
            Ok(other) => panic!("帧流断了：{other:?}"),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => panic!("读线程已退出"),
        }
    }

    /// 读到指定 channel、指定 kind 的帧为止，跳过别的帧。
    pub fn expect(&self, channel: u32, kind: u8) -> Frame {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let frame = self
                .next_within(left)
                .unwrap_or_else(|| panic!("10 秒内没等到 channel {channel} 的 {kind:#04x}"));
            if frame.channel == channel && frame.kind == kind {
                return frame;
            }
            if frame.kind == EVENT {
                self.passed_events.borrow_mut().push_back(frame);
            }
        }
    }

    /// `wait` 内的下一条 `EVENT` 帧（跳过别的帧）；没有就是 `None`。
    pub fn next_event(&self, wait: Duration) -> Option<Frame> {
        if let Some(frame) = self.passed_events.borrow_mut().pop_front() {
            return Some(frame);
        }
        let deadline = Instant::now() + wait;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let frame = self.next_within(left)?;
            if frame.kind == EVENT {
                return Some(frame);
            }
        }
    }

    /// 发一个 `REQUEST` 并等它的 `RESPONSE`。
    pub fn request(&mut self, id: u32, request: &Value) -> Value {
        self.send_json(id, REQUEST, request);
        self.expect(id, RESPONSE).json()
    }

    /// 关 stdin，读完剩下的帧直到 EOF；返回其间读到的帧。帧流被污染时 panic。
    pub fn close_and_drain(&mut self) -> Vec<Frame> {
        drop(self.stdin.take());
        let mut frames = Vec::new();
        loop {
            match self.events.recv_timeout(Duration::from_secs(10)) {
                Ok(Event::Frame(frame)) => frames.push(frame),
                Ok(Event::Eof) => return frames,
                Ok(Event::Broken(why)) => panic!("magic 行之后混进了不是帧的字节：{why}"),
                Err(e) => panic!("10 秒内没读到 EOF：{e}"),
            }
        }
    }

    /// 等进程退出（`limit` 内），返回退出状态。
    pub fn wait_exit(&mut self, limit: Duration) -> Option<ExitStatus> {
        let deadline = Instant::now() + limit;
        while Instant::now() < deadline {
            if let Some(status) = self.child.try_wait().expect("try_wait") {
                return Some(status);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        None
    }
}

impl Drop for StdioServe {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn read_frame(input: &mut impl Read) -> Event {
    let mut header = [0_u8; 9];
    let mut filled = 0;
    while filled < header.len() {
        match input.read(&mut header[filled..]) {
            Ok(0) if filled == 0 => return Event::Eof,
            Ok(0) => return Event::Broken(format!("帧头读到一半就 EOF：{:?}", &header[..filled])),
            Ok(n) => filled += n,
            Err(e) => return Event::Broken(e.to_string()),
        }
    }
    let channel = u32::from_le_bytes(header[..4].try_into().unwrap());
    let kind = header[4];
    let len = u32::from_le_bytes(header[5..].try_into().unwrap());
    let known = [
        HELLO, RESPONSE, TERM_TEXT, TERM_DATA, TERM_CLOSE, TERM_ERROR, EVENT,
    ];
    if !known.contains(&kind) || len > 16 * 1024 * 1024 {
        return Event::Broken(format!("不认识的帧头：{header:?}"));
    }
    let mut payload = vec![0_u8; len as usize];
    if let Err(e) = input.read_exact(&mut payload) {
        return Event::Broken(format!("payload 读不全：{e}"));
    }
    Event::Frame(Frame {
        channel,
        kind,
        payload,
    })
}
