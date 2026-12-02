//! 终端实时画面：`hc connect` 的 framed 模式，`terminal.attach` 之后转发画面（DESIGN 第 12 条 M1）。
//!
//! 帧 = `[channel u32 LE][kind u8][len u32 LE][payload]`；`hello` 用行模式并带 `framed: true`，
//! 之后只能发帧（再发一行 JSON，`hc connect` 会静默 exit 0）。channel 0 是 JSON-RPC 控制通道，
//! attach 成功后终端字节走回复里给的新通道。协议实测见
//! `/home/p3g4s/crew-rs-runs/term-deps/report.md`（§Q4）。
//!
//! `observe: false`：网页面板多大，终端就排成多大（[`TermWriter::resize`]）。`observe: true` 改不了
//! 尺寸，只能把 200×120 的画面整体缩小着看。代价是终端真的变了尺寸，别的 viewer（herdr 窗口）
//! 看到的也是这个尺寸；关掉 attach 后 hc 把尺寸还给仍在场的上一个 viewer。实测（hc 0.1.21）另一个
//! viewer 的键入照常生效，这里不抢输入。
//!
//! 输入（M2）：按键就是通道上的 DATA 帧（实测 hc 0.1.21：`echo …\r` 原样出现在终端里，UTF-8 不变）。
//! 输入不设开关：`serve::term` 对过了鉴权（cookie + 同源 Origin）的连接直接转发键入，这里只管编码。

use super::invoke::{ATTACH_DEADLINE, abandon, deadline_error, spawn_failed, within};
use crate::error::{Error, Result};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// JSON-RPC 控制通道；attach 的回复以 DATA 帧出现在这里。
const CHANNEL_CONTROL: u32 = 0;
pub(super) const KIND_DATA: u8 = 0;
pub(super) const KIND_CREDIT: u8 = 1;
pub(super) const KIND_CLOSE: u8 = 2;
pub(super) const KIND_RESIZE: u8 = 3;
/// viewer 的配色与格子尺寸（[`Display`]）有变化：payload 是 JSON，hc 按键合并（PLAN §4.23 第 8a 条）。
pub(super) const KIND_FACTS: u8 = 5;
/// 网页能要的终端尺寸范围。下限：再小 TUI 排不出东西；上限：挡住算错的面板尺寸把终端撑到没法用。
pub const MIN_COLS: u16 = 20;
pub const MAX_COLS: u16 = 500;
pub const MIN_ROWS: u16 = 5;
pub const MAX_ROWS: u16 = 300;
/// 协议上限 16 MiB；越界说明流已经不同步，继续读只会读到错位的内容。
const MAX_FRAME: u32 = 16 * 1024 * 1024;
const FRAME_HEADER: usize = 9;
/// 发出 CLOSE 之后给 `hc connect` 自己退出的时间。
const EXIT_GRACE: Duration = Duration::from_millis(500);
const EXIT_POLL: Duration = Duration::from_millis(5);
const HELLO_ID: u64 = 0;
const ATTACH_ID: u64 = 1;

/// 校验过范围的终端尺寸；只能经 [`TermSize::new`] 得到，所以发给 hc 的尺寸一定在范围内。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TermSize {
    cols: u16,
    rows: u16,
}

impl TermSize {
    /// 越界就拒绝，不悄悄夹到边界：调用方（网页）算错了应该看得见。
    pub fn new(cols: u64, rows: u64) -> Result<TermSize> {
        let within = |value: u64, min: u16, max: u16| {
            u16::try_from(value)
                .ok()
                .filter(|value| (min..=max).contains(value))
        };
        match (
            within(cols, MIN_COLS, MAX_COLS),
            within(rows, MIN_ROWS, MAX_ROWS),
        ) {
            (Some(cols), Some(rows)) => Ok(TermSize { cols, rows }),
            _ => Err(Error::invalid(
                format!("terminal size {cols}x{rows} is out of range"),
                format!(
                    "use {MIN_COLS}-{MAX_COLS} columns and {MIN_ROWS}-{MAX_ROWS} rows; the terminal page computes them from the panel size"
                ),
            )),
        }
    }

    pub fn cols(self) -> u16 {
        self.cols
    }

    pub fn rows(self) -> u16 {
        self.rows
    }
}

/// RESIZE 帧：payload 是 `<HH`（cols, rows，各 u16 LE）。
pub(super) fn resize_frame(channel: u32, size: TermSize) -> Vec<u8> {
    let mut payload = [0_u8; 4];
    payload[..2].copy_from_slice(&size.cols.to_le_bytes());
    payload[2..].copy_from_slice(&size.rows.to_le_bytes());
    encode(channel, KIND_RESIZE, &payload)
}

/// 一个 viewer 的配色与格子尺寸（PLAN §4.23 第 8a 条）：hc 用它回答程序对前景色、背景色、光标色
/// （OSC 10 / 11 / 12）和像素尺寸（`CSI 16 t` / `CSI 14 t`）的查询。不报的项 hc 用自己的默认值
/// （深色背景），浅色主题下程序会按深色挑颜色。每一项都可以没有；颜色是规范化后的小写 `#rrggbb`。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Display {
    pub fg: Option<String>,
    pub bg: Option<String>,
    pub cursor: Option<String>,
    /// 格子的设备像素尺寸（宽、高）。
    pub cell: Option<(u16, u16)>,
}

impl Display {
    /// 格子尺寸每一边的上限（设备像素）。
    pub const MAX_CELL: u64 = 1000;

    /// 一项都没有。
    pub fn is_empty(&self) -> bool {
        self.fg.is_none() && self.bg.is_none() && self.cursor.is_none() && self.cell.is_none()
    }

    /// `#rrggbb`（6 位十六进制，大小写都认）→ 小写；别的写法是 `None`。
    pub fn color(text: &str) -> Option<String> {
        let hex = text.strip_prefix('#')?;
        (hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| format!("#{}", hex.to_ascii_lowercase()))
    }

    /// 1–[`Display::MAX_CELL`] 的两个整数；越界是 `None`。
    pub fn cell_size(width: u64, height: u64) -> Option<(u16, u16)> {
        let ok = |v: u64| (1..=Self::MAX_CELL).contains(&v);
        let width = u16::try_from(width).ok().filter(|_| ok(width))?;
        let height = u16::try_from(height).ok().filter(|_| ok(height))?;
        Some((width, height))
    }

    /// hc 的 `Display` JSON：只含有的那几项（`hc schema` 里每项都可省）。
    pub fn to_json(&self) -> Value {
        let mut map = serde_json::Map::new();
        for (key, value) in [("fg", &self.fg), ("bg", &self.bg), ("cursor", &self.cursor)] {
            if let Some(value) = value {
                map.insert(key.to_owned(), json!(value));
            }
        }
        if let Some((width, height)) = self.cell {
            map.insert("cell".to_owned(), json!([width, height]));
        }
        Value::Object(map)
    }
}

/// `terminal.attach` 的请求。`history` 是重放多少行滚动历史（0 只要当前屏幕，PLAN §4.26 WB2）；
/// `resize_notifications` 不要：实测可改尺寸的 viewer 要了也拿不到（回复里是 false）。
/// `display` 有内容时放进 `display`；没有（或一项都没有）时请求与加这个参数之前逐字相同。
pub(super) fn attach_request(
    address: &str,
    size: TermSize,
    history: u32,
    display: Option<&Display>,
) -> Value {
    let mut request = json!({
        "jsonrpc": "2.0",
        "id": ATTACH_ID,
        "method": "terminal.attach",
        "params": {
            "terminal": address,
            "cols": size.cols,
            "rows": size.rows,
            "observe": false,
            "history": history,
            "resize_notifications": false,
        },
    });
    if let Some(display) = display.filter(|d| !d.is_empty()) {
        request["params"]["display"] = display.to_json();
    }
    request
}

/// 一帧 hc 帧。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub channel: u32,
    pub kind: u8,
    pub payload: Vec<u8>,
}

/// 拼一帧的字节：9 字节头 + payload。
pub(super) fn encode(channel: u32, kind: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(FRAME_HEADER + payload.len());
    out.extend_from_slice(&channel.to_le_bytes());
    out.push(kind);
    let len = u32::try_from(payload.len()).unwrap_or(MAX_FRAME);
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(payload);
    out
}

/// 读一帧；`Ok(None)` 是流结束（EOF）。
pub(super) fn read_frame<R: Read>(input: &mut R) -> Result<Option<Frame>> {
    let mut header = [0_u8; FRAME_HEADER];
    match input.read_exact(&mut header) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(broken(format!("cannot read an hc frame header: {e}"))),
    }
    let channel = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    let kind = header[4];
    let len = u32::from_le_bytes([header[5], header[6], header[7], header[8]]);
    if len > MAX_FRAME {
        return Err(broken(format!(
            "an hc frame claims {len} bytes, over the 16 MiB limit"
        )));
    }
    let mut payload = vec![0_u8; len as usize];
    input
        .read_exact(&mut payload)
        .map_err(|e| broken(format!("cannot read an hc frame payload: {e}")))?;
    Ok(Some(Frame {
        channel,
        kind,
        payload,
    }))
}

/// 通道上读到的一段东西。CLOSE 帧与 EOF 必须分开：前者是终端那边结束了这个 viewer
/// （`hc get` 还能问出退出码），后者只是 `hc connect` 自己死了（PLAN §4.26 V2-be）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Payload {
    /// 终端字节（原始 VT，不解码）。
    Data(Vec<u8>),
    /// hc 在通道上发了 CLOSE 帧。
    Closed,
    /// `hc connect` 退出，没发 CLOSE 帧。
    Eof,
}

/// 读的一端：终端字节（原始 VT，不解码）。移动给一条线程独占。
pub struct TermReader {
    out: BufReader<ChildStdout>,
    channel: u32,
    /// attach 回复之前可能已经有数据帧到达，先存着按顺序发。
    pending: VecDeque<Vec<u8>>,
}

impl TermReader {
    /// 下一段终端字节，或通道结束的方式（见 [`Payload`]）。
    pub fn next_payload(&mut self) -> Result<Payload> {
        next_payload(&mut self.out, self.channel, &mut self.pending)
    }
}

/// [`TermReader::next_payload`] 的本体：拆出来是为了单测能喂一段内存里的帧
/// （`TermReader` 包着真的 `hc connect` 的 stdout）。
fn next_payload<R: Read>(
    input: &mut R,
    channel: u32,
    pending: &mut VecDeque<Vec<u8>>,
) -> Result<Payload> {
    if let Some(payload) = pending.pop_front() {
        return Ok(Payload::Data(payload));
    }
    loop {
        let Some(frame) = read_frame(input)? else {
            return Ok(Payload::Eof);
        };
        if frame.channel != channel {
            // 控制通道的回复、别的 viewer 的通道：M1 用不到。
            continue;
        }
        match frame.kind {
            KIND_DATA => return Ok(Payload::Data(frame.payload)),
            KIND_CLOSE => return Ok(Payload::Closed),
            _ => {}
        }
    }
}

/// 写的一端：CREDIT（流控回执）、RESIZE 与 CLOSE。`Drop` 时关 attach 并结束 `hc connect`。
pub struct TermWriter {
    inp: ChildStdin,
    child: Child,
    channel: u32,
}

impl TermWriter {
    /// 告诉 hc 已经消费了 `bytes` 字节，可以继续发（初始 256 KiB，落后 4 MiB 时 hc 改发整屏重绘）。
    pub fn credit(&mut self, bytes: u32) -> Result<()> {
        self.send(KIND_CREDIT, &bytes.to_le_bytes())
    }

    /// 这个 viewer 的配色或格子尺寸变了：FACTS 帧，hc 按键合并（PLAN §4.23 第 8a 条）。
    pub fn facts(&mut self, display: &Display) -> Result<()> {
        let payload = serde_json::to_vec(&display.to_json())
            .map_err(|e| broken(format!("cannot encode the display facts: {e}")))?;
        self.send(KIND_FACTS, &payload)
    }

    /// 把终端排成 `size`。同一个终端有几个 viewer 时，最后发尺寸的那个说了算。
    pub fn resize(&mut self, size: TermSize) -> Result<()> {
        self.write(&resize_frame(self.channel, size))
    }

    /// 把用户在网页里敲的字节交给终端，和在终端窗口里键入一样（另一个 viewer 的键入照常并存）。
    pub fn input(&mut self, bytes: &[u8]) -> Result<()> {
        self.send(KIND_DATA, bytes)
    }

    /// 结束 attach：只退掉这个 viewer，终端本身不动；尺寸回到仍在场的上一个 viewer 的。
    pub fn close(&mut self) -> Result<()> {
        self.send(KIND_CLOSE, &[])
    }

    fn send(&mut self, kind: u8, payload: &[u8]) -> Result<()> {
        self.write(&encode(self.channel, kind, payload))
    }

    fn write(&mut self, frame: &[u8]) -> Result<()> {
        self.inp
            .write_all(frame)
            .and_then(|()| self.inp.flush())
            .map_err(|e| broken(format!("cannot write to hc connect: {e}")))
    }

    /// 等 `hc connect` 自己退出，最多 [`EXIT_GRACE`]。
    fn exited_on_its_own(&mut self) -> bool {
        let deadline = Instant::now() + EXIT_GRACE;
        loop {
            match self.child.try_wait() {
                Ok(Some(_)) => return true,
                Ok(None) if Instant::now() < deadline => thread::sleep(EXIT_POLL),
                _ => return false,
            }
        }
    }
}

impl Drop for TermWriter {
    fn drop(&mut self) {
        // 先让 CLOSE 走到 hc：马上 kill 的话，这一帧可能还在 `hc connect` 手里没转出去，
        // 终端尺寸就只能等 hc 发现连接断了才还给别的 viewer。CLOSE 之后 hc 关通道，
        // `hc connect` 随之退出；等不到再 kill。
        if self.close().is_ok() && self.exited_on_its_own() {
            return;
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// 一次 attach 的两端，加上 hc 回复里的终端尺寸（正常就是请求的那个；前端以它为准建网格）。
pub struct Attached {
    pub reader: TermReader,
    pub writer: TermWriter,
    pub cols: u16,
    pub rows: u16,
}

pub(super) fn attach_with(
    program: &Path,
    address: &str,
    size: TermSize,
    history: u32,
    display: Option<&Display>,
    envs: &[(&str, &str)],
) -> Result<Attached> {
    attach_within(
        program,
        address,
        size,
        history,
        display,
        envs,
        ATTACH_DEADLINE,
    )
}

/// 同 [`attach_with`]，握手（hello + attach 的回复）最多等 `deadline`。超时就结束 `hc connect`，
/// 返回 External（ADR 0002）；之后的数据流不受期限约束（由 `serve::term` 的看门狗管）。
pub(super) fn attach_within(
    program: &Path,
    address: &str,
    size: TermSize,
    history: u32,
    display: Option<&Display>,
    envs: &[(&str, &str)],
    deadline: Duration,
) -> Result<Attached> {
    let mut child = Command::new(program)
        .arg("connect")
        .envs(envs.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| spawn_failed(program, &e))?;
    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| broken("hc connect has no stdin".to_owned()));
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| broken("hc connect has no stdout".to_owned()));
    // stderr 必须有人读：管道写满后 hc 会卡住，画面就断了。
    if let Some(mut err) = child.stderr.take() {
        std::thread::spawn(move || {
            let mut sink = std::io::sink();
            let _ = std::io::copy(&mut err, &mut sink);
        });
    }
    let display = display.cloned();
    let owned = address.to_owned();
    let work = move || {
        stdin.and_then(|stdin| {
            stdout.and_then(|stdout| {
                handshake(stdin, stdout, &owned, size, history, display.as_ref())
            })
        })
    };
    // 读写在另一条线程里：到期时结束 `hc connect`，那条线程读到 EOF 自己退出。
    let Some(handshake) = within(deadline, work) else {
        abandon(child);
        return Err(deadline_error(
            deadline,
            "connect, terminal.attach",
            super::invoke::DEADLINE_HINT,
        ));
    };
    match handshake {
        Ok((reader, inp, cols, rows)) => {
            let channel = reader.channel;
            Ok(Attached {
                reader,
                writer: TermWriter {
                    inp,
                    child,
                    channel,
                },
                cols,
                rows,
            })
        }
        Err(e) => {
            // 握手失败时 hc connect 还活着，先收掉再报错。
            let _ = child.kill();
            let _ = child.wait();
            Err(e)
        }
    }
}

fn handshake(
    mut inp: ChildStdin,
    out: ChildStdout,
    address: &str,
    size: TermSize,
    history: u32,
    display: Option<&Display>,
) -> Result<(TermReader, ChildStdin, u16, u16)> {
    let mut out = BufReader::new(out);

    // hello 仍用行模式，`framed: true` 之后 hc 只认帧。
    let hello = json!({
        "jsonrpc": "2.0",
        "id": HELLO_ID,
        "method": "hello",
        "params": { "generation": super::hello::GENERATION, "framed": true },
    });
    write_line(&mut inp, &hello)?;
    let mut reply = String::new();
    out.read_line(&mut reply)
        .map_err(|e| broken(format!("cannot read the hc connect hello reply: {e}")))?;
    if reply.trim().is_empty() {
        return Err(broken(
            "hc connect closed before the hello reply".to_owned(),
        ));
    }
    check_hello(&reply)?;

    // attach：控制通道上的一帧 JSON-RPC。
    let payload = serde_json::to_vec(&attach_request(address, size, history, display))
        .map_err(|e| broken(format!("cannot encode the terminal.attach request: {e}")))?;
    inp.write_all(&encode(CHANNEL_CONTROL, KIND_DATA, &payload))
        .and_then(|()| inp.flush())
        .map_err(|e| broken(format!("cannot write to hc connect: {e}")))?;

    let mut pending = VecDeque::new();
    let channel = loop {
        let Some(frame) = read_frame(&mut out)? else {
            return Err(broken(format!(
                "hc connect closed before attaching {address}"
            )));
        };
        match (frame.channel, frame.kind) {
            (CHANNEL_CONTROL, KIND_DATA) => {
                let value: Value = serde_json::from_slice(&frame.payload).map_err(|e| {
                    broken(format!("cannot parse the hc connect attach reply: {e}"))
                })?;
                if value.get("id").and_then(Value::as_u64) != Some(ATTACH_ID) {
                    continue;
                }
                if let Some(error) = value.get("error") {
                    return Err(attach_failed(address, error));
                }
                let result = value.get("result");
                let channel = result
                    .and_then(|result| result.get("channel"))
                    .and_then(Value::as_u64)
                    .and_then(|channel| u32::try_from(channel).ok())
                    .unwrap_or(1);
                let dimension = |name: &str, fallback: u16| {
                    result
                        .and_then(|result| result.get("terminal"))
                        .and_then(|terminal| terminal.get(name))
                        .and_then(Value::as_u64)
                        .and_then(|value| u16::try_from(value).ok())
                        .unwrap_or(fallback)
                };
                break (
                    channel,
                    dimension("cols", size.cols),
                    dimension("rows", size.rows),
                );
            }
            (_, KIND_DATA) => pending.push_back(frame.payload),
            (_, KIND_CLOSE) => {
                return Err(broken(format!(
                    "hc closed the attach to {address} right away"
                )));
            }
            _ => {}
        }
    };
    let (channel, cols, rows) = channel;
    Ok((
        TermReader {
            out,
            channel,
            pending,
        },
        inp,
        cols,
        rows,
    ))
}

fn write_line(inp: &mut ChildStdin, value: &Value) -> Result<()> {
    let mut line = serde_json::to_vec(value)
        .map_err(|e| broken(format!("cannot encode the hc connect hello: {e}")))?;
    line.push(b'\n');
    inp.write_all(&line)
        .and_then(|()| inp.flush())
        .map_err(|e| broken(format!("cannot write to hc connect: {e}")))
}

/// hello 的回复：不是 JSON、是错误，或缺了 attach 要用的方法和特性（[`super::hello::check`]）都不往下走。
fn check_hello(reply: &str) -> Result<()> {
    let value: Value = serde_json::from_str(reply).map_err(|e| {
        broken(format!(
            "the hc connect hello reply is not JSON ({e}); crew needs an hc with framed support"
        ))
    })?;
    match value.get("error") {
        Some(error) => Err(Error::external(
            format!("hc connect refused the hello: {}", describe(error)),
            "check that hc matches herdr-core; crew needs hc connect with framed support",
        )),
        None => super::hello::check(
            value.get("result").unwrap_or(&Value::Null),
            &["terminal.attach"],
            &["framed", "attach"],
        ),
    }
}

/// hc 的错误体是 `{code, message, data?}`；`no terminal` 说明地址不存在，按 404 回。
fn attach_failed(address: &str, error: &Value) -> Error {
    let message = format!(
        "hc refused to attach the terminal view of {address}: {}",
        describe(error)
    );
    let hint = "run hc ls --all to list the terminals, then check the address";
    let kind = error
        .get("data")
        .and_then(|data| data.get("kind"))
        .and_then(Value::as_str);
    if kind == Some("not_found") || is_no_terminal(error) {
        Error::not_found(message, hint)
    } else {
        Error::external(message, hint)
    }
}

fn is_no_terminal(error: &Value) -> bool {
    error
        .get("message")
        .and_then(Value::as_str)
        .is_some_and(|message| message.starts_with("no terminal"))
}

fn describe(error: &Value) -> String {
    let message = error
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("no message");
    match error.get("code").and_then(Value::as_i64) {
        Some(code) => format!("{message} (code {code})"),
        None => message.to_owned(),
    }
}

fn broken(message: String) -> Error {
    Error::external(
        message,
        "reload the page to attach the terminal view again; if it keeps failing, check that hc core is running (hc ls)",
    )
}

#[cfg(test)]
mod tests {
    use super::{
        Frame, KIND_CLOSE, KIND_CREDIT, KIND_DATA, TermSize, attach_request, encode, read_frame,
        resize_frame,
    };

    #[test]
    fn resize_frame_is_kind_3_with_cols_then_rows_little_endian() {
        let size = TermSize::new(300, 40).expect("in range");
        assert_eq!(
            resize_frame(7, size),
            vec![
                0x07, 0x00, 0x00, 0x00, // channel
                0x03, // RESIZE
                0x04, 0x00, 0x00, 0x00, // payload length
                0x2c, 0x01, // cols = 300
                0x28, 0x00, // rows = 40
            ]
        );
    }

    #[test]
    fn close_frame_and_eof_are_told_apart() {
        use super::Payload;
        use std::collections::VecDeque;

        let mut frames = Vec::new();
        frames.extend_from_slice(&encode(1, KIND_DATA, b"$ hi\r\n"));
        frames.extend_from_slice(&encode(1, KIND_CLOSE, b""));
        let mut input = frames.as_slice();
        let mut pending = VecDeque::new();
        assert_eq!(
            super::next_payload(&mut input, 1, &mut pending).unwrap(),
            Payload::Data(b"$ hi\r\n".to_vec())
        );
        assert_eq!(
            super::next_payload(&mut input, 1, &mut pending).unwrap(),
            Payload::Closed,
            "CLOSE 帧是终端结束，不是 hc connect 退出"
        );

        // 同一个通道上没有 CLOSE 帧就断了：那是 hc connect 自己的 EOF。
        let mut eof = &b""[..];
        assert_eq!(
            super::next_payload(&mut eof, 1, &mut pending).unwrap(),
            Payload::Eof
        );
    }

    /// 不带 display（或一项都没有）时 attach 请求与以前逐字相同；带了就只放给了的项
    /// （PLAN §4.23 第 8a 条）。
    #[test]
    fn attach_request_carries_display_only_when_given() {
        let size = TermSize::new(80, 24).unwrap();
        let plain = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "terminal.attach",
            "params": {
                "terminal": "t1",
                "cols": 80,
                "rows": 24,
                "observe": false,
                "history": 0,
                "resize_notifications": false,
            },
        });
        assert_eq!(attach_request("t1", size, 0, None), plain);
        assert_eq!(
            attach_request("t1", size, 0, Some(&super::Display::default())),
            plain
        );
        let light = super::Display {
            fg: Some("#1e1e1e".to_owned()),
            bg: Some("#ffffff".to_owned()),
            cursor: None,
            cell: Some((9, 18)),
        };
        let mut with = plain.clone();
        with["params"]["display"] =
            serde_json::json!({"fg": "#1e1e1e", "bg": "#ffffff", "cell": [9, 18]});
        assert_eq!(attach_request("t1", size, 0, Some(&light)), with);
    }

    #[test]
    fn attach_request_carries_history() {
        let size = TermSize::new(132, 43).expect("in range");
        assert_eq!(
            attach_request("wsl/t67", size, 5000, None),
            serde_json::json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "terminal.attach",
                "params": {
                    "terminal": "wsl/t67",
                    "cols": 132,
                    "rows": 43,
                    "observe": false,
                    "history": 5000,
                    "resize_notifications": false,
                },
            })
        );
    }

    #[test]
    fn term_size_accepts_the_bounds_and_rejects_outside_with_hint() {
        for (cols, rows) in [(20, 5), (500, 300), (80, 24)] {
            let size = TermSize::new(cols, rows).expect("in range");
            assert_eq!(
                (u64::from(size.cols()), u64::from(size.rows())),
                (cols, rows)
            );
        }
        for (cols, rows) in [
            (19, 24),
            (501, 24),
            (80, 4),
            (80, 301),
            (0, 0),
            (70_000, 24),
        ] {
            let error = TermSize::new(cols, rows).expect_err("out of range");
            assert_eq!(
                error.message(),
                format!("terminal size {cols}x{rows} is out of range")
            );
            assert!(error.hint().contains("20-500 columns and 5-300 rows"));
        }
    }

    #[test]
    fn encode_writes_the_documented_header() {
        let bytes = encode(2, KIND_DATA, b"hi");
        assert_eq!(
            bytes,
            vec![
                0x02, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, b'h', b'i'
            ]
        );
    }

    #[test]
    fn read_frame_round_trips_every_kind() {
        let mut stream = Vec::new();
        stream.extend_from_slice(&encode(0, KIND_DATA, br#"{"id":1}"#));
        stream.extend_from_slice(&encode(1, KIND_CREDIT, &7_u32.to_le_bytes()));
        stream.extend_from_slice(&encode(1, KIND_CLOSE, &[]));
        let mut input = stream.as_slice();
        let first = read_frame(&mut input).expect("first frame");
        assert_eq!(
            first,
            Some(Frame {
                channel: 0,
                kind: KIND_DATA,
                payload: br#"{"id":1}"#.to_vec(),
            })
        );
        let second = read_frame(&mut input).expect("second frame");
        assert_eq!(
            second,
            Some(Frame {
                channel: 1,
                kind: KIND_CREDIT,
                payload: 7_u32.to_le_bytes().to_vec(),
            })
        );
        let third = read_frame(&mut input).expect("third frame");
        assert_eq!(third.map(|frame| frame.payload), Some(Vec::new()));
        assert_eq!(read_frame(&mut input).expect("eof"), None);
    }

    #[test]
    fn a_frame_over_the_limit_is_rejected_instead_of_allocating() {
        let mut header = encode(1, KIND_DATA, &[]);
        header[5..9].copy_from_slice(&u32::MAX.to_le_bytes());
        let error = read_frame(&mut header.as_slice()).expect_err("over the limit");
        assert!(error.message().contains("16 MiB"));
    }

    #[test]
    fn a_truncated_payload_is_an_error_not_a_short_frame() {
        let mut bytes = encode(1, KIND_DATA, b"abcd");
        bytes.truncate(bytes.len() - 1);
        let error = read_frame(&mut bytes.as_slice()).expect_err("truncated payload");
        assert!(error.message().contains("payload"));
    }
}
