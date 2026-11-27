//! 终端实时画面：`hc connect` 的 framed 模式，`terminal.attach` 之后只读转发（DESIGN 第 12 条 M1）。
//!
//! 帧 = `[channel u32 LE][kind u8][len u32 LE][payload]`；`hello` 用行模式并带 `framed: true`，
//! 之后只能发帧（再发一行 JSON，`hc connect` 会静默 exit 0）。channel 0 是 JSON-RPC 控制通道，
//! attach 成功后终端字节走回复里给的新通道。协议实测见
//! `/home/p3g4s/crew-rs-runs/term-deps/report.md`（§Q4）。
//!
//! 这里只读：`observe: true` 既不改尺寸也不抢输入，M2 的输入转发不在这条路上。

use super::invoke::spawn_failed;
use crate::error::{Error, Result};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

/// JSON-RPC 控制通道；attach 的回复以 DATA 帧出现在这里。
const CHANNEL_CONTROL: u32 = 0;
pub(super) const KIND_DATA: u8 = 0;
pub(super) const KIND_CREDIT: u8 = 1;
pub(super) const KIND_CLOSE: u8 = 2;
/// 协议上限 16 MiB；越界说明流已经不同步，继续读只会读到错位的内容。
const MAX_FRAME: u32 = 16 * 1024 * 1024;
const FRAME_HEADER: usize = 9;
const HELLO_ID: u64 = 0;
const ATTACH_ID: u64 = 1;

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

/// 读的一端：终端字节（原始 VT，不解码）。移动给一条线程独占。
pub struct TermReader {
    out: BufReader<ChildStdout>,
    channel: u32,
    /// attach 回复之前可能已经有数据帧到达，先存着按顺序发。
    pending: VecDeque<Vec<u8>>,
}

impl TermReader {
    /// 下一段终端字节；`None` 表示终端结束（CLOSE 帧）或 `hc connect` 退出。
    pub fn next_payload(&mut self) -> Result<Option<Vec<u8>>> {
        if let Some(payload) = self.pending.pop_front() {
            return Ok(Some(payload));
        }
        loop {
            let Some(frame) = read_frame(&mut self.out)? else {
                return Ok(None);
            };
            if frame.channel != self.channel {
                // 控制通道的回复、别的 viewer 的通道：M1 用不到。
                continue;
            }
            match frame.kind {
                KIND_DATA => return Ok(Some(frame.payload)),
                KIND_CLOSE => return Ok(None),
                _ => {}
            }
        }
    }
}

/// 写的一端：CREDIT（流控回执）与 CLOSE。`Drop` 时关 attach 并结束 `hc connect`。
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

    /// 结束 attach：只退掉这个 viewer，终端本身不动。
    pub fn close(&mut self) -> Result<()> {
        self.send(KIND_CLOSE, &[])
    }

    fn send(&mut self, kind: u8, payload: &[u8]) -> Result<()> {
        self.inp
            .write_all(&encode(self.channel, kind, payload))
            .and_then(|()| self.inp.flush())
            .map_err(|e| broken(format!("cannot write to hc connect: {e}")))
    }
}

impl Drop for TermWriter {
    fn drop(&mut self) {
        let _ = self.close();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// 一次只读附身的两端，加上终端实际尺寸（`observe: true` 时 hc 忽略请求的 `cols`/`rows`，
/// 回的是终端自己的尺寸；前端按它建网格）。
pub struct Attached {
    pub reader: TermReader,
    pub writer: TermWriter,
    pub cols: u16,
    pub rows: u16,
}

pub(super) fn attach_with(
    program: &Path,
    address: &str,
    cols: u16,
    rows: u16,
    envs: &[(&str, &str)],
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
    let handshake = stdin
        .and_then(|stdin| stdout.and_then(|stdout| handshake(stdin, stdout, address, cols, rows)));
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
    cols: u16,
    rows: u16,
) -> Result<(TermReader, ChildStdin, u16, u16)> {
    let mut out = BufReader::new(out);

    // hello 仍用行模式，`framed: true` 之后 hc 只认帧。
    let hello = json!({
        "jsonrpc": "2.0",
        "id": HELLO_ID,
        "method": "hello",
        "params": { "generation": 1, "framed": true },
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

    // attach：控制通道上的一帧 JSON-RPC。`history: 0` 只要当前屏幕。
    let attach = json!({
        "jsonrpc": "2.0",
        "id": ATTACH_ID,
        "method": "terminal.attach",
        "params": {
            "terminal": address,
            "cols": cols,
            "rows": rows,
            "observe": true,
            "history": 0,
            "resize_notifications": false,
        },
    });
    let payload = serde_json::to_vec(&attach)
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
                let size = |name: &str, fallback: u16| {
                    result
                        .and_then(|result| result.get("terminal"))
                        .and_then(|terminal| terminal.get(name))
                        .and_then(Value::as_u64)
                        .and_then(|value| u16::try_from(value).ok())
                        .unwrap_or(fallback)
                };
                break (channel, size("cols", cols), size("rows", rows));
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
        None => Ok(()),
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
    use super::{Frame, KIND_CLOSE, KIND_CREDIT, KIND_DATA, encode, read_frame};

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
