//! 终端查看（DESIGN 第 12 条）：M0 只读快照 `GET /api/terminals/<addr>/screen`，
//! M1 实时只读画面 `GET /api/terminals/<addr>/ws`（WebSocket，服务端把 hc 的字节搬给浏览器）。
//!
//! 两条路都先过 [`guard`](super::guard)：`Host` 白名单、`Origin` 同源、token 只认 cookie
//! （WS 的地址里不放 token，避免留在日志和历史的 URL 里）。
//!
//! 接管输入（M2）不实现，挂载点写在 [`pump`] 的注释里。

use super::guard::{RequestMeta, Via};
use super::reply::{Reply, rejected};
use super::{Server, query_param, split_url};
use crate::hc;
use std::io::Write;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

/// 客户端安静时最多这么久发一次 ping：浏览器关掉标签页后，写失败是这条单向通道上
/// 唯一能发现断线的信号。
const PING_EVERY: Duration = Duration::from_secs(20);
/// attach 时报给 hc 的窗口大小。`observe: true` 的 viewer 改不了尺寸，hc 会忽略这两个数，
/// 真正用的是终端自己的大小（见 [`hc::Attached`]）。
const REQUEST_COLS: u16 = 120;
const REQUEST_ROWS: u16 = 30;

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
        // 先把 attach 建起来：失败时还能回一份带 hint 的 HTTP 错误，而不是一个空的 101。
        let attached = match hc::attach(address, REQUEST_COLS, REQUEST_ROWS) {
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

/// 把 hc 的字节搬进 WebSocket，直到一端断掉。
///
/// M2 的挂载点：接管输入要同时读客户端帧（`{"input":…}` / `{"credit":…}`）并在 attach 之后
/// 切到 `observe: false`。tiny_http 的 `upgrade` 只给一个 ReadWrite 流、拆不成两半，
/// 那时需要改成「一个线程读客户端帧、一个线程读 hc 帧」，或者把流包进 Mutex 交错读写。
fn pump(mut socket: Box<dyn tiny_http::ReadWrite + Send>, attached: hc::Attached) {
    let hc::Attached {
        mut reader,
        mut writer,
        cols,
        rows,
    } = attached;
    // 第一帧是文本帧：终端实际尺寸。前端按它建网格（M1 不改尺寸，所以不能按面板宽度重排）。
    let size = format!("{{\"cols\":{cols},\"rows\":{rows}}}");
    if write_frame(&mut socket, super::ws::OPCODE_TEXT, size.as_bytes()).is_err() {
        return;
    }
    let (tx, rx) = mpsc::channel::<Option<Vec<u8>>>();
    // hc 那一头单独一条线程读：主循环要能超时发 ping。读线程在 `writer` 被丢弃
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
    loop {
        match rx.recv_timeout(PING_EVERY) {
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
            Ok(None) => break,
            Err(RecvTimeoutError::Timeout) => {
                if write_frame(&mut socket, super::ws::OPCODE_PING, &[]).is_err() {
                    break;
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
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
    use super::{Sub, split};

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
