//! 终端查看（DESIGN 第 12 条）：M0 只读快照 `GET /api/terminals/<addr>/screen`，
//! M1 实时画面 `GET /api/terminals/<addr>/ws?cols=&rows=`（WebSocket：服务端把 hc 的字节搬给
//! 浏览器，浏览器只能回尺寸）。
//!
//! 两条路都先过 [`guard`](super::guard)：`Host` 白名单、`Origin` 同源、token 只认 cookie
//! （WS 的地址里不放 token，避免留在日志和历史的 URL 里）。
//!
//! 接管输入（M2）不实现，挂载点写在 [`poll_client`] 的注释里。

use super::guard::{RequestMeta, Via};
use super::reply::{Reply, rejected};
use super::{Server, query_param, split_url};
use crate::hc;
use std::io::Write;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

/// 每隔这么久问一次客户端有没有话说（见 [`poll_client`]）。尺寸变化最多晚这么久生效，
/// 浏览器关掉标签页也在这么久之内发现。
const POLL_EVERY: Duration = Duration::from_millis(100);

/// `/api/terminals/<address>/<sub>` 的子路径。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Sub {
    /// M0：`hc read` 的快照。
    Screen,
    /// M1：WebSocket 实时画面。
    Stream,
}

/// 切出终端地址与子路径。地址里可能有 `/`（远端终端 `wsl/t67`），所以从最后一段切。
pub(super) fn split(path: &str) -> Option<(&str, Sub)> {
    let rest = path.strip_prefix("/api/terminals/")?;
    let (address, tail) = rest.rsplit_once('/')?;
    let sub = match tail {
        "screen" => Sub::Screen,
        "ws" => Sub::Stream,
        _ => return None,
    };
    if address.is_empty() || address.contains("..") {
        return None;
    }
    Some((address, sub))
}

/// 这条请求是不是要升级成 WebSocket：`GET …/ws` 且带 `Upgrade: websocket`。
/// 别的走普通路由（`…/ws` 的普通 GET 会回 400，非 GET 回 405）。
pub(super) fn wants_websocket(request: &tiny_http::Request) -> bool {
    if request.method() != &tiny_http::Method::Get {
        return false;
    }
    let (path, _) = split_url(request.url());
    if !matches!(split(path), Some((_, Sub::Stream))) {
        return false;
    }
    header(request, "Upgrade").is_some_and(|value| value.eq_ignore_ascii_case("websocket"))
}

impl Server {
    /// M0：`GET /api/terminals/<addr>/screen`，字段名照 `hc read --json`。
    pub(super) fn terminal_screen(&self, address: &str) -> crate::error::Result<Reply> {
        let screen = hc::screen(address)?;
        Reply::json(&serde_json::to_value(screen).map_err(crate::view::json_error)?)
    }

    /// M1：先校验、再 attach、最后才写 101；中间任何一步失败都还是一份正常的 HTTP 错误。
    pub(super) fn terminal_stream(&self, address: &str, request: tiny_http::Request) {
        let (_, query) = split_url(request.url());
        let host = header(&request, "Host");
        let origin = header(&request, "Origin");
        let cookie = header(&request, "Cookie");
        let token_header = header(&request, "X-Crew-Token");
        let meta = RequestMeta {
            host: host.as_deref(),
            origin: origin.as_deref(),
            cookie: cookie.as_deref(),
            token_header: token_header.as_deref(),
            query_token: query_param(query, "token"),
        };
        let method = request.method().clone();
        let path = split_url(request.url()).0.to_owned();
        match self.guard.check(&meta) {
            Ok(Via::Cookie) => {}
            Ok(_) => {
                // token 不进 URL：`?token=` 能过 guard，但 WS 上不接受，也不下发给前端。
                let reject = super::guard::Reject {
                    status: 403,
                    error: "the terminal stream needs the crew cookie",
                    hint: "open the terminal page from the url crew printed; the stream does not accept a token in the query string",
                };
                respond(request, rejected(&method, &path, reject));
                return;
            }
            Err(reject) => {
                respond(request, rejected(&method, &path, reject));
                return;
            }
        }
        if meta.origin.is_none() {
            // guard 允许浏览器以外的请求不带 Origin；WebSocket 握手必须带，缺了就是跨站脚本。
            let reject = super::guard::Reject {
                status: 403,
                error: "the terminal stream needs an Origin header",
                hint: "open the terminal page in a browser; a WebSocket handshake always carries Origin",
            };
            respond(request, rejected(&method, &path, reject));
            return;
        }
        let Some(key) = header(&request, "Sec-WebSocket-Key").filter(|key| !key.trim().is_empty())
        else {
            respond(
                request,
                Reply::error(
                    400,
                    "the WebSocket handshake is missing Sec-WebSocket-Key",
                    "connect with a WebSocket client; the terminal page does the handshake for you",
                ),
            );
            return;
        };
        if header(&request, "Sec-WebSocket-Version")
            .as_deref()
            .map(str::trim)
            != Some("13")
        {
            respond(
                request,
                Reply::error(
                    400,
                    "the WebSocket handshake needs Sec-WebSocket-Version: 13",
                    "connect with a WebSocket client that speaks RFC 6455",
                ),
            );
            return;
        }
        // 面板尺寸跟着握手来：attach 必须在 101 之前（失败时还能回 HTTP 错误），那时还读不到帧。
        let size = match initial_size(query) {
            Ok(size) => size,
            Err(e) => {
                respond(request, Reply::from_error(&e));
                return;
            }
        };
        // 先把 attach 建起来：失败时还能回一份带 hint 的 HTTP 错误，而不是一个空的 101。
        let attached = match hc::attach(address, size) {
            Ok(attached) => attached,
            Err(e) => {
                eprintln!("crew: {e}");
                respond(request, Reply::from_error(&e));
                return;
            }
        };
        let accept = super::ws::accept_key(key.as_str());
        let response = tiny_http::Response::empty(tiny_http::StatusCode(101))
            .with_header(upgrade_header("Upgrade", "websocket"))
            .with_header(upgrade_header("Connection", "Upgrade"))
            .with_header(upgrade_header("Sec-WebSocket-Accept", &accept))
            .with_header(upgrade_header("Cache-Control", "no-store"));
        let socket = request.upgrade("websocket", response);
        let spawned = thread::Builder::new()
            .name("crew-term".to_owned())
            .spawn(move || pump(socket, attached));
        if let Err(e) = spawned {
            eprintln!("crew: cannot start the terminal stream thread: {e}");
        }
    }
}

/// 握手地址里的 `cols` / `rows`：缺了、不是数字、越界都是 400。
fn initial_size(query: &str) -> crate::error::Result<hc::TermSize> {
    let number = |key: &str| query_param(query, key).and_then(|value| value.parse::<u64>().ok());
    match (number("cols"), number("rows")) {
        (Some(cols), Some(rows)) => hc::TermSize::new(cols, rows),
        _ => Err(crate::error::Error::invalid(
            "the terminal stream needs cols and rows in the query string",
            "connect to /api/terminals/<address>/ws?cols=<n>&rows=<n>; the terminal page computes them from the panel size",
        )),
    }
}

/// 尺寸消息：文本帧 `{"cols":<n>,"rows":<n>}`，只有这两个键、都是范围内的整数。
/// 别的一律不是尺寸消息（`None`），调用方丢弃。
fn parse_size(payload: &[u8]) -> Option<hc::TermSize> {
    let value: serde_json::Value = serde_json::from_slice(payload).ok()?;
    let object = value.as_object()?;
    if object.len() != 2 {
        return None;
    }
    let cols = object.get("cols")?.as_u64()?;
    let rows = object.get("rows")?.as_u64()?;
    hc::TermSize::new(cols, rows).ok()
}

/// 这一轮问询之后连接还在不在。
#[derive(Debug, PartialEq, Eq)]
enum Client {
    Alive,
    Gone,
}

/// 问一次客户端：发一个带序号的 ping，然后读客户端帧，读到对应的 pong 为止。
///
/// `Request::upgrade` 只给一个 ReadWrite 流，拆不成读写两半，读又是阻塞的：两个线程抢一把锁时，
/// 读的那个会在客户端沉默期间一直占着，画面就写不出去。所以读写都留在这一个线程里，用 ping 给
/// 每次读定一个终点——浏览器收到 ping 一定回 pong（由网络栈回，页面在后台也回），而且按序排在
/// 它此前发的帧后面，所以读到 pong 时客户端已发的尺寸消息都处理完了。
///
/// 只认尺寸消息，其它帧（二进制、分片、客户端 ping、序号不对的 pong）一律丢弃。
///
/// M2 的挂载点：接管输入时在这里多认一种帧，转成通道上的 DATA 帧；那时问询间隔要缩短，
/// 或者换成能拆流的服务器。本期不认任何输入帧。
fn poll_client<S: std::io::Read + Write + ?Sized>(
    socket: &mut S,
    sequence: u32,
    mut resize: impl FnMut(hc::TermSize) -> crate::error::Result<()>,
) -> Client {
    let token = sequence.to_be_bytes();
    let ping = super::ws::frame(super::ws::OPCODE_PING, &token);
    if socket
        .write_all(&ping)
        .and_then(|()| socket.flush())
        .is_err()
    {
        return Client::Gone;
    }
    loop {
        let Ok(frame) = super::ws::read_client_frame(&mut *socket) else {
            return Client::Gone;
        };
        match frame.opcode {
            super::ws::OPCODE_PONG if frame.payload == token => return Client::Alive,
            super::ws::OPCODE_CLOSE => return Client::Gone,
            super::ws::OPCODE_TEXT if frame.fin => {
                if let Some(size) = parse_size(&frame.payload)
                    && resize(size).is_err()
                {
                    return Client::Gone;
                }
            }
            _ => {}
        }
    }
}

/// 把 hc 的字节搬进 WebSocket，并把浏览器报来的面板尺寸转给 hc，直到一端断掉。
fn pump(mut socket: Box<dyn tiny_http::ReadWrite + Send>, attached: hc::Attached) {
    let hc::Attached {
        mut reader,
        mut writer,
        cols,
        rows,
    } = attached;
    // 第一帧是文本帧：hc 回复的终端尺寸（正常就是握手时要的那个），前端以它为准建网格。
    let size = format!("{{\"cols\":{cols},\"rows\":{rows}}}");
    if write_frame(&mut socket, super::ws::OPCODE_TEXT, size.as_bytes()).is_err() {
        return;
    }
    let (tx, rx) = mpsc::channel::<Option<Vec<u8>>>();
    // hc 那一头单独一条线程读：主循环要能按时问询客户端。读线程在 `writer` 被丢弃
    // （`Drop` 杀 `hc connect`）之后读到 EOF，自己退出。
    thread::spawn(move || {
        loop {
            match reader.next_payload() {
                Ok(Some(payload)) => {
                    if tx.send(Some(payload)).is_err() {
                        return;
                    }
                }
                Ok(None) => {
                    let _ = tx.send(None);
                    return;
                }
                Err(e) => {
                    eprintln!("crew: {e}");
                    let _ = tx.send(None);
                    return;
                }
            }
        }
    });
    let mut polled = Instant::now();
    let mut sequence = 0_u32;
    loop {
        match rx.recv_timeout(POLL_EVERY.saturating_sub(polled.elapsed())) {
            Ok(Some(payload)) => {
                if write_frame(&mut socket, super::ws::OPCODE_BINARY, &payload).is_err() {
                    break;
                }
                // 回执按已经写进 socket 的字节数给：socket 写是阻塞的，慢客户端自然把 hc 压住，
                // 落后最多一个 socket 缓冲区，不会无限堆积在进程里。
                let bytes = u32::try_from(payload.len()).unwrap_or(u32::MAX);
                if writer.credit(bytes).is_err() {
                    break;
                }
            }
            Ok(None) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
        // 输出不停时也要按时问：不能等到 hc 安静下来才发现面板变了、标签页关了。
        if polled.elapsed() >= POLL_EVERY {
            if poll_client(&mut socket, sequence, |size| writer.resize(size)) == Client::Gone {
                break;
            }
            sequence = sequence.wrapping_add(1);
            polled = Instant::now();
        }
    }
    let _ = write_frame(
        &mut socket,
        super::ws::OPCODE_CLOSE,
        &1000_u16.to_be_bytes(),
    );
    // 丢 `writer`：drop 里发 CLOSE 帧并杀掉 `hc connect`，读线程随之读到 EOF。
    drop(writer);
}

fn write_frame(
    socket: &mut Box<dyn tiny_http::ReadWrite + Send>,
    opcode: u8,
    payload: &[u8],
) -> std::io::Result<()> {
    socket.write_all(&super::ws::frame(opcode, payload))?;
    socket.flush()
}

fn respond(request: tiny_http::Request, reply: Reply) {
    if let Err(e) = request.respond(reply.into_response()) {
        eprintln!("crew: failed to write the response: {e}");
    }
}

fn header(request: &tiny_http::Request, name: &'static str) -> Option<String> {
    request
        .headers()
        .iter()
        .find(|h| h.field.equiv(name))
        .map(|h| h.value.as_str().to_owned())
}

/// `tiny_http::Header` 只接受静态名字与 `&str` 值，构造失败时 panic 不了也没用：
/// 名字全是常量、值都来自已经校验过的数据，失败只可能是名字里有非法字符（写错常量），
/// 所以这里用 `expect` 换成在测试里能立刻暴露的断言。
fn upgrade_header(name: &'static str, value: &str) -> tiny_http::Header {
    tiny_http::Header::from_bytes(name.as_bytes(), value.as_bytes())
        .expect("handshake header names are static ASCII")
}

#[cfg(test)]
mod tests {
    use super::{Client, Sub, initial_size, parse_size, poll_client, split};
    use crate::hc::TermSize;
    use std::io::{Cursor, Read, Write};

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

    fn pong(sequence: u32) -> Vec<u8> {
        client(0x8a, &sequence.to_be_bytes())
    }

    fn sizes(wire: &mut Wire, sequence: u32) -> (Client, Vec<(u16, u16)>) {
        let mut seen = Vec::new();
        let state = poll_client(wire, sequence, |size| {
            seen.push((size.cols(), size.rows()));
            Ok(())
        });
        (state, seen)
    }

    #[test]
    fn poll_sends_a_numbered_ping_and_forwards_sizes_until_its_pong() {
        let mut wire = Wire::new(&[
            text(r#"{"cols":100,"rows":30}"#),
            text(r#"{"cols":132,"rows":43}"#),
            pong(7),
            text(r#"{"cols":90,"rows":20}"#),
        ]);
        let (state, seen) = sizes(&mut wire, 7);
        assert_eq!(state, Client::Alive);
        assert_eq!(seen, [(100, 30), (132, 43)], "pong 之后的帧留给下一轮");
        assert_eq!(wire.written, [0x89, 0x04, 0, 0, 0, 7], "ping 带序号");
    }

    #[test]
    fn poll_drops_every_frame_that_is_not_a_size_message() {
        let mut wire = Wire::new(&[
            // 越界尺寸。
            text(r#"{"cols":19,"rows":30}"#),
            text(r#"{"cols":100,"rows":301}"#),
            // 不是尺寸消息的文本帧：输入、多余的键、小数、字符串、不是 JSON。
            text(r#"{"input":"rm -rf /"}"#),
            text(r#"{"cols":100,"rows":30,"input":"x"}"#),
            text(r#"{"cols":100.5,"rows":30}"#),
            text(r#"{"cols":"100","rows":"30"}"#),
            text("ls\r"),
            // 二进制帧、分片的文本帧与它的后续帧、客户端 ping、序号不对的 pong。
            client(0x82, b"ls\r"),
            client(0x01, br#"{"cols":100,"#),
            client(0x80, br#""rows":30}"#),
            client(0x89, b""),
            pong(2),
            pong(3),
        ]);
        let (state, seen) = sizes(&mut wire, 3);
        assert_eq!(state, Client::Alive);
        assert_eq!(seen, [], "没有一帧该转给 hc");
    }

    #[test]
    fn poll_reports_gone_on_close_eof_unmasked_or_resize_failure() {
        let (state, _) = sizes(&mut Wire::new(&[client(0x88, &1001_u16.to_be_bytes())]), 0);
        assert_eq!(state, Client::Gone, "close 帧");
        let (state, _) = sizes(&mut Wire::new(&[]), 0);
        assert_eq!(state, Client::Gone, "流断了");
        let (state, _) = sizes(&mut Wire::new(&[vec![0x81, 0x02, b'h', b'i']]), 0);
        assert_eq!(state, Client::Gone, "没加掩码");
        let mut wire = Wire::new(&[text(r#"{"cols":100,"rows":30}"#), pong(0)]);
        let state = poll_client(&mut wire, 0, |_| {
            Err(crate::error::Error::external("hc is gone", "retry"))
        });
        assert_eq!(state, Client::Gone, "hc 那头写不进去");
    }

    #[test]
    fn parse_size_accepts_only_the_two_integer_keys_in_range() {
        assert_eq!(
            parse_size(br#"{"rows":24,"cols":80}"#),
            Some(TermSize::new(80, 24).expect("in range"))
        );
        assert_eq!(
            parse_size(br#"{"cols":500,"rows":300}"#).map(TermSize::cols),
            Some(500)
        );
        for bad in [
            &br#"{"cols":501,"rows":300}"#[..],
            br#"{"cols":80}"#,
            br#"{"cols":80,"rows":-1}"#,
            br#"[80,24]"#,
            b"",
        ] {
            assert_eq!(parse_size(bad), None, "{}", String::from_utf8_lossy(bad));
        }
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
}
