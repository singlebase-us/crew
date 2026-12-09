//! 终端查看（DESIGN 第 12 条）：M0 只读快照 `GET /api/terminals/<addr>/screen`，
//! M1 实时画面 `GET /api/terminals/<addr>/ws?cols=&rows=`（WebSocket：服务端把 hc 的字节搬给
//! 浏览器，浏览器回尺寸与键入），右键「退出」`POST /api/terminals/<addr>/kill`，
//! 起显示名 `POST /api/terminals/<addr>/alias`（`crew.alias` label）、已读
//! `POST /api/terminals/<addr>/seen`（`herdr.seen` label），以及当前目录
//! `GET /api/terminals/<addr>/cwd`（PLAN §4.26 WK4-cwd）。
//!
//! HTTP 模式下两条路都先过 [`guard`](super::guard)：`Host` 白名单、不带 `Origin`、token 只认
//! `X-Crew-Token` 头（不放进 URL）。app 走 stdio（[`super::stdio`]，PLAN §4.31），共用这里的
//! attach 与帧解析。
//!
//! 客户端→服务端只有两种帧，别的一律丢弃：
//! - 文本 `{"cols":<n>,"rows":<n>}`：面板尺寸，转成 hc 的 RESIZE 帧；
//! - 二进制：用户敲的字节，转成通道上的 DATA 帧（去掉 Ctrl+\，见 [`DETACH_KEY`]）。
//!
//! 输入不另设开关或票据：能走到这条连接已经过了 token，和一个写请求同等；终端就是用来输入的
//! （用户 2026-11-28）。

use super::body::{AliasBody, Req, SeenBody, parse_body};
use super::guard::RequestMeta;
use super::reply::{Reply, rejected};
use super::{App, Server, query_param, split_url};
use crate::hc;
use std::io::Write;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// 每隔这么久问一次客户端有没有话说（见 [`poll_client`]）。按键、尺寸变化最多晚这么久到 hc：
/// 低于一帧画面，打字时感觉不到；本机一次 ping/pong 不到 1 ms。
const POLL_EVERY: Duration = Duration::from_millis(15);
/// 这么久没收到 pong 就当客户端没了，丢掉 hc 那一端（见 [`Watchdog`]）。正常每次问询都有
/// pong，后台标签页也由浏览器网络栈照回；只有连接半开、客户端卡死才会到这条线。
const PONG_TIMEOUT: Duration = Duration::from_secs(30);
/// Ctrl+\：`hc attach` 在客户端自己拦下当「离开」键，从不送进终端，所以终端里的程序平时收不到它；
/// 网页若转发，它会在终端里变成 SIGQUIT，误按一下就能让 agent 退出并留 core。网页里不转发。
const DETACH_KEY: u8 = 0x1c;
/// WebSocket 正常关闭：客户端走了、`hc connect` 自己死了、终端还在跑。
pub(super) const CLOSE_NORMAL: u16 = 1000;
/// hc 关了通道、而且终端确实结束了（`state = finished`）：reason 带退出码（PLAN §4.26 V2-be）。
pub(super) const CLOSE_FINISHED: u16 = 4000;
/// CLOSE 帧之后查终端状态的期限：core 正在停止或重启时 `hc get` 会等它起来，不能无限期地
/// 把关闭帧压着（浏览器这时还停在「已连接」）。到期按读不到处理，关闭码回到 1000。
const LOOKUP_DEADLINE: Duration = Duration::from_secs(2);

/// `/api/terminals/<address>/<sub>` 的子路径。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Sub {
    /// M0：`hc read` 的快照。
    Screen,
    /// M1：WebSocket 实时画面。
    Stream,
    /// 结束终端（右键「退出」，`POST`）。
    Kill,
    /// 当前目录（`GET`，只读）。
    Cwd,
    /// 起显示名（`POST`，写 `crew.alias` label，PLAN §4.8）。
    Alias,
    /// 已读（`POST`，写 `herdr.seen` label，PLAN §4.23 第 18 项）。
    Seen,
}

/// 切出终端地址与子路径。地址里可能有 `/`（远端终端 `wsl/t67`），所以从最后一段切。
pub(super) fn split(path: &str) -> Option<(&str, Sub)> {
    let rest = path.strip_prefix("/api/terminals/")?;
    let (address, tail) = rest.rsplit_once('/')?;
    let sub = match tail {
        "screen" => Sub::Screen,
        "ws" => Sub::Stream,
        "kill" => Sub::Kill,
        "cwd" => Sub::Cwd,
        "alias" => Sub::Alias,
        "seen" => Sub::Seen,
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

impl App {
    /// M0：`GET /api/terminals/<addr>/screen`，字段名照 `hc read --json`。
    pub(super) fn terminal_screen(&self, address: &str) -> crate::error::Result<Reply> {
        let screen = hc::screen(address)?;
        Reply::json(&serde_json::to_value(screen).map_err(crate::view::json_error)?)
    }

    /// `POST /api/terminals/<addr>/kill`：允不允许由库判断（[`crate::hc::instances::stop`]）。
    /// 开着这个终端的 WS 不用这里管：hc 结束终端后通道关闭，[`pump`] 照常收尾。
    pub(super) fn terminal_kill(&self, address: &str) -> crate::error::Result<Reply> {
        hc::instances::stop(address)?;
        Reply::json(&serde_json::json!({ "address": address }))
    }

    /// `GET /api/terminals/<addr>/cwd`：放不放行、目录从哪来都由库判断
    /// （[`crate::hc::instances::current_dir`]），这里只序列化。
    pub(super) fn terminal_cwd(&self, address: &str) -> crate::error::Result<Reply> {
        let cwd = hc::instances::current_dir(address)?;
        Reply::json(&serde_json::to_value(cwd).map_err(crate::view::json_error)?)
    }

    /// `POST /api/terminals/<addr>/alias`：只写 `crew.alias` label，实例名与地址不变（PLAN §4.8）。
    /// 放行规则、长度上限与凭据扫描都由库判断（[`crate::hc::instances::alias_from_page`]）。
    /// 不碰任何缓存：下一次轮询的 `instances::with_relations` 会现问 label，新名字随之出现。
    pub(super) fn terminal_alias(
        &self,
        address: &str,
        req: &Req<'_>,
    ) -> crate::error::Result<Reply> {
        let body: AliasBody = parse_body(req.body)?;
        let alias = hc::instances::alias_from_page(address, body.alias.as_deref())?;
        Reply::json(&crate::view::alias_json(address, alias.as_deref()))
    }

    /// `POST /api/terminals/<addr>/seen`：只写 `herdr.seen` label（PLAN §4.23 第 18 项）。
    /// 放行、轮次上限与只升不降都由库判断（[`crate::hc::instances::seen_from_page`]）。
    pub(super) fn terminal_seen(
        &self,
        address: &str,
        req: &Req<'_>,
    ) -> crate::error::Result<Reply> {
        let body: SeenBody = parse_body(req.body)?;
        let seen = hc::instances::seen_from_page(address, body.turn)?;
        Reply::json(&serde_json::to_value(seen).map_err(crate::view::json_error)?)
    }
}

impl Server {
    /// M1：先校验、再 attach、最后才写 101；中间任何一步失败都还是一份正常的 HTTP 错误。
    pub(super) fn terminal_stream(&self, address: &str, request: tiny_http::Request) {
        let (_, query) = split_url(request.url());
        let query = query.to_owned();
        let Some((request, key)) = self.websocket_handshake(request) else {
            return;
        };
        let query = query.as_str();
        // 先把 attach 建起来：失败时还能回一份带 hint 的 HTTP 错误，而不是一个空的 101。
        let attached = match open_terminal(address, query) {
            Ok(Opened::Live(attached)) => attached,
            Ok(Opened::Finished(exit_code)) => {
                close_right_away(request, &key, &exit_reason(exit_code));
                return;
            }
            Err(reply) => {
                respond(request, reply);
                return;
            }
        };
        let socket = upgrade(request, &key);
        let owned = address.to_owned();
        let spawned = thread::Builder::new()
            .name("crew-term".to_owned())
            .spawn(move || pump(socket, attached, &owned, PONG_TIMEOUT, finished_exit_code));
        if let Err(e) = spawned {
            eprintln!("crew: cannot start the terminal stream thread: {e}");
        }
    }
}

impl Server {
    /// WebSocket 握手的校验（终端流与 `/api/events/ws` 共用）：先过 [`guard`](super::guard)
    /// （不带 Origin——浏览器的握手一定带，挡住跨站 WebSocket；token 只认头），再要
    /// `Sec-WebSocket-Key` 与版本 13。不过就回一份正常的 HTTP 错误并返回 `None`。
    pub(super) fn websocket_handshake(
        &self,
        request: tiny_http::Request,
    ) -> Option<(tiny_http::Request, String)> {
        let host = header(&request, "Host");
        let origin = header(&request, "Origin");
        let token_header = header(&request, "X-Crew-Token");
        let meta = RequestMeta {
            host: host.as_deref(),
            origin: origin.as_deref(),
            token_header: token_header.as_deref(),
        };
        let method = request.method().clone();
        let path = split_url(request.url()).0.to_owned();
        if let Err(reject) = self.guard.check(&meta) {
            respond(request, rejected(&method, &path, reject));
            return None;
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
            return None;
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
            return None;
        }
        Some((request, key))
    }
}

/// [`open_terminal`] 的结果。
pub(super) enum Opened {
    /// attach 成功。
    Live(hc::Attached),
    /// 终端早已结束（例如从 `#term/<地址>` 打开、早就退出了的终端）：调用方马上用 4000 带上退出码
    /// 关掉，和流里看到 CLOSE 帧时一样，前端不用再猜（PLAN §4.26 V2-be）。
    Finished(Option<i64>),
}

/// 按流地址的查询串（`cols`、`rows`、`history`、配色与格子）attach 一个终端。WS 与 stdio
/// （PLAN §4.31）共用；失败给一份与 HTTP 相同的错误回复。
pub(super) fn open_terminal(address: &str, query: &str) -> Result<Opened, Reply> {
    // 面板尺寸跟着握手来：attach 必须在流开始之前（失败时还能回错误），那时还读不到帧。
    let size = initial_size(query).map_err(|e| Reply::from_error(&e))?;
    let history = initial_history(query).map_err(|e| Reply::from_error(&e))?;
    let display = initial_display(query).map_err(|e| Reply::from_error(&e))?;
    match hc::attach(address, size, history, display.as_ref()) {
        Ok(attached) => Ok(Opened::Live(attached)),
        Err(e) => {
            eprintln!("crew: {e}");
            // 查不到或还在跑：回原来的错误。hc 说没有这个终端时不用再问。
            let finished = (e.kind() != crate::error::ErrorKind::NotFound)
                .then(|| finished_exit_code_when(address, "after hc refused to attach it"))
                .flatten();
            match finished {
                Some(exit_code) => Ok(Opened::Finished(exit_code)),
                None => Err(Reply::from_error(&e)),
            }
        }
    }
}

/// 接受 WebSocket 升级（101）。
pub(super) fn upgrade(
    request: tiny_http::Request,
    key: &str,
) -> Box<dyn tiny_http::ReadWrite + Send> {
    let accept = super::ws::accept_key(key);
    let response = tiny_http::Response::empty(tiny_http::StatusCode(101))
        .with_header(upgrade_header("Upgrade", "websocket"))
        .with_header(upgrade_header("Connection", "Upgrade"))
        .with_header(upgrade_header("Sec-WebSocket-Accept", &accept))
        .with_header(upgrade_header("Cache-Control", "no-store"));
    request.upgrade("websocket", response)
}

/// 升级后立刻发关闭码 [`CLOSE_FINISHED`]（attach 之前终端就已经结束了）。
fn close_right_away(request: tiny_http::Request, key: &str, reason: &str) {
    let mut socket = upgrade(request, key);
    let mut payload = CLOSE_FINISHED.to_be_bytes().to_vec();
    payload.extend_from_slice(reason.as_bytes());
    let _ = write_frame(&mut socket, super::ws::OPCODE_CLOSE, &payload);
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

/// 前端 xterm 的 `scrollback`：一次连接最多往回要这么多行历史（PLAN §4.26 WB2）。
const MAX_HISTORY: u32 = 5000;

/// 握手里的 `history`：省了就是 0（只给当前屏幕，与以前的输出一致）；
/// 有值就必须是 0–[`MAX_HISTORY`] 的整数，否则 400，不 attach。
fn initial_history(query: &str) -> crate::error::Result<u32> {
    let Some(value) = query_param(query, "history") else {
        return Ok(0);
    };
    value
        .parse::<u32>()
        .ok()
        .filter(|value| *value <= MAX_HISTORY)
        .ok_or_else(|| {
            crate::error::Error::invalid(
                format!("the history in the query string is not a number between 0 and {MAX_HISTORY}"),
                format!("connect to /api/terminals/<address>/ws?cols=<n>&rows=<n>&history=<0-{MAX_HISTORY}>, or leave history out to show only the screen"),
            )
        })
}

/// 握手里的配色与格子尺寸（PLAN §4.23 第 8a 条）：`fg` / `bg` / `cursor` 是 `%23rrggbb`（浏览器把 `#`
/// 编成 `%23`），`cell` 是 `<宽>x<高>`（设备像素，各 1–1000）。都可省，一个都没有时是 `None`
/// （attach 请求与以前逐字相同）；给了但格式不对就 400，不 attach。
fn initial_display(query: &str) -> crate::error::Result<Option<hc::Display>> {
    let bad = |key: &str| {
        crate::error::Error::invalid(
            format!("the {key} in the query string is not in the expected form"),
            "send fg, bg and cursor as %23rrggbb (#rrggbb, URL-encoded) and cell as <width>x<height> in device pixels (1-1000 each), or leave them out",
        )
    };
    let mut display = hc::Display::default();
    for (key, slot) in [
        ("fg", &mut display.fg),
        ("bg", &mut display.bg),
        ("cursor", &mut display.cursor),
    ] {
        if let Some(value) = query_param(query, key) {
            let hex = value.strip_prefix("%23").ok_or_else(|| bad(key))?;
            *slot = Some(hc::Display::color(&format!("#{hex}")).ok_or_else(|| bad(key))?);
        }
    }
    if let Some(value) = query_param(query, "cell") {
        let (width, height) = value.split_once('x').ok_or_else(|| bad("cell"))?;
        let number = |v: &str| v.parse::<u64>().ok();
        display.cell = number(width)
            .zip(number(height))
            .and_then(|(w, h)| hc::Display::cell_size(w, h))
            .map(Some)
            .ok_or_else(|| bad("cell"))?;
    }
    Ok((!display.is_empty()).then_some(display))
}

/// 客户端的文本消息 `{"display":{"fg","bg","cursor","cell"}}`（PLAN §4.23 第 8a 条）：四个键都可省、
/// 至少一个、不许有别的键；颜色是 `#rrggbb`，`cell` 是两个 1–1000 的整数。别的一律不是（`None`），
/// 调用方丢弃。
pub(super) fn parse_display(payload: &[u8]) -> Option<hc::Display> {
    let value: serde_json::Value = serde_json::from_slice(payload).ok()?;
    let outer = value.as_object()?;
    if outer.len() != 1 {
        return None;
    }
    let fields = outer.get("display")?.as_object()?;
    let mut display = hc::Display::default();
    for (key, value) in fields {
        match key.as_str() {
            "fg" => display.fg = Some(hc::Display::color(value.as_str()?)?),
            "bg" => display.bg = Some(hc::Display::color(value.as_str()?)?),
            "cursor" => display.cursor = Some(hc::Display::color(value.as_str()?)?),
            "cell" => {
                let pair = value.as_array()?;
                let [width, height] = pair.as_slice() else {
                    return None;
                };
                display.cell = Some(hc::Display::cell_size(width.as_u64()?, height.as_u64()?)?);
            }
            _ => return None,
        }
    }
    (!display.is_empty()).then_some(display)
}

/// 客户端的尺寸消息 `{"cols":<n>,"rows":<n>}`：只有这两个键、都是范围内的整数。
/// 别的一律不是（`None`），调用方丢弃。
pub(super) fn parse_size(payload: &[u8]) -> Option<hc::TermSize> {
    let value: serde_json::Value = serde_json::from_slice(payload).ok()?;
    let object = value.as_object()?;
    if object.len() != 2 {
        return None;
    }
    let cols = object.get("cols")?.as_u64()?;
    let rows = object.get("rows")?.as_u64()?;
    hc::TermSize::new(cols, rows).ok()
}

/// 网页敲的字节里去掉 [`DETACH_KEY`]；前端也不发它，这里再挡一道，不靠页面自觉。
pub(super) fn input_bytes(payload: &[u8]) -> Vec<u8> {
    payload
        .iter()
        .copied()
        .filter(|byte| *byte != DETACH_KEY)
        .collect()
}

/// 问询时要转给 hc 的两件事；单测用假的实现记下来。
trait Forward {
    fn resize(&mut self, size: hc::TermSize) -> crate::error::Result<()>;
    fn input(&mut self, bytes: &[u8]) -> crate::error::Result<()>;
    fn facts(&mut self, display: &hc::Display) -> crate::error::Result<()>;
}

impl Forward for hc::TermWriter {
    fn resize(&mut self, size: hc::TermSize) -> crate::error::Result<()> {
        hc::TermWriter::resize(self, size)
    }

    fn input(&mut self, bytes: &[u8]) -> crate::error::Result<()> {
        hc::TermWriter::input(self, bytes)
    }

    fn facts(&mut self, display: &hc::Display) -> crate::error::Result<()> {
        hc::TermWriter::facts(self, display)
    }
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
/// 认的帧见模块注释；其它帧（分片、客户端 ping、序号不对的 pong）一律丢弃。
/// 按键也走这一条读路，所以和尺寸消息严格按客户端发出的顺序处理。
fn poll_client<S: std::io::Read + Write + ?Sized>(
    socket: &mut S,
    sequence: u32,
    target: &mut impl Forward,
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
                let sent = if let Some(size) = parse_size(&frame.payload) {
                    target.resize(size)
                } else if let Some(display) = parse_display(&frame.payload) {
                    target.facts(&display)
                } else {
                    Ok(())
                };
                if sent.is_err() {
                    return Client::Gone;
                }
            }
            super::ws::OPCODE_BINARY if frame.fin => {
                let bytes = input_bytes(&frame.payload);
                if !bytes.is_empty() && target.input(&bytes).is_err() {
                    return Client::Gone;
                }
            }
            _ => {}
        }
    }
}

/// hc 写端由问询线程和看门狗共管：问询线程卡在 socket 的读或写上时，看门狗照样能把它丢掉。
///
/// `Request::upgrade` 给的流拿不到底层 `TcpStream`，没法设读超时或 shutdown；卡住的那条线程
/// 要等客户端那头真正断开（或内核的重传超时）才回来。在那之前它不再持有 hc 的任何东西：
/// 写端一丢，hc 收到 CLOSE，终端尺寸就还给别的 viewer。
struct Watchdog {
    state: Mutex<Watched>,
    wake: Condvar,
}

struct Watched {
    /// `None`：已经丢掉（超时或 pump 结束），之后转给 hc 的一律当作 hc 断了。
    writer: Option<hc::TermWriter>,
    last_pong: Instant,
    finished: bool,
}

impl Watchdog {
    fn new(writer: hc::TermWriter) -> Arc<Watchdog> {
        Arc::new(Watchdog {
            state: Mutex::new(Watched {
                writer: Some(writer),
                last_pong: Instant::now(),
                finished: false,
            }),
            wake: Condvar::new(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Watched> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 看门狗线程：等到 pump 结束，或距上一个 pong 超过 `timeout`。
    fn watch(&self, timeout: Duration) {
        let mut state = self.lock();
        loop {
            if state.finished {
                return;
            }
            let left = timeout.saturating_sub(state.last_pong.elapsed());
            if left.is_zero() {
                break;
            }
            state = self
                .wake
                .wait_timeout(state, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        let writer = state.writer.take();
        drop(state);
        if writer.is_some() {
            eprintln!(
                "crew: a terminal page stopped answering for {} s; detached it from hc so the terminal goes back to its other viewers' size",
                timeout.as_secs()
            );
        }
        // drop 在锁外：它要等 `hc connect` 退出，最多半秒。
        drop(writer);
    }

    fn ponged(&self) {
        self.lock().last_pong = Instant::now();
    }

    fn with_writer(
        &self,
        f: impl FnOnce(&mut hc::TermWriter) -> crate::error::Result<()>,
    ) -> crate::error::Result<()> {
        match self.lock().writer.as_mut() {
            Some(writer) => f(writer),
            None => Err(crate::error::Error::external(
                "the terminal stream was detached from hc",
                "reopen the terminal page",
            )),
        }
    }

    fn credit(&self, bytes: u32) -> crate::error::Result<()> {
        self.with_writer(|writer| writer.credit(bytes))
    }

    /// pump 结束：叫醒看门狗让它退出，然后丢写端（drop 里发 CLOSE 并结束 `hc connect`）。
    fn finish(&self) {
        let writer = {
            let mut state = self.lock();
            state.finished = true;
            state.writer.take()
        };
        self.wake.notify_all();
        drop(writer);
    }
}

impl Forward for &Watchdog {
    fn resize(&mut self, size: hc::TermSize) -> crate::error::Result<()> {
        self.with_writer(|writer| writer.resize(size))
    }

    fn input(&mut self, bytes: &[u8]) -> crate::error::Result<()> {
        self.with_writer(|writer| writer.input(bytes))
    }

    fn facts(&mut self, display: &hc::Display) -> crate::error::Result<()> {
        self.with_writer(|writer| writer.facts(display))
    }
}

/// 把 hc 的字节搬进 WebSocket，并把浏览器报来的面板尺寸转给 hc，直到一端断掉，
/// 或客户端 `pong_timeout` 内没回 pong。
///
/// `lookup` 在 hc 发来 CLOSE 帧之后问一次终端状态：只有终端真的结束了
/// （`state = finished`）才用 4000 告诉前端退出码，其余一律 1000（PLAN §4.26 V2-be）。
fn pump(
    mut socket: Box<dyn tiny_http::ReadWrite + Send>,
    attached: hc::Attached,
    address: &str,
    pong_timeout: Duration,
    lookup: fn(&str) -> Option<Option<i64>>,
) {
    let hc::Attached {
        reader,
        writer,
        cols,
        rows,
    } = attached;
    let watchdog = Watchdog::new(writer);
    // 第一帧之前就开始计时：连第一帧都写不进去的客户端也要放掉 hc。
    let watcher = {
        let watchdog = Arc::clone(&watchdog);
        thread::Builder::new()
            .name("crew-term-watchdog".to_owned())
            .spawn(move || watchdog.watch(pong_timeout))
    };
    if let Err(e) = &watcher {
        eprintln!("crew: cannot start the terminal watchdog thread: {e}");
    }
    let end = pump_frames(&mut socket, reader, &watchdog, cols, rows);
    watchdog.finish();
    // 先放掉 hc 再告诉浏览器：浏览器收到关闭帧就会重连，这时旧连接已经不占终端尺寸了。
    let (code, reason) = match end {
        // CLOSE 的 payload 已经说明程序结束了：直接用它的退出码，不再 `hc get`（herdr 对照 S3）；
        // 读不出 payload、或原因可能还会接着跑（kept 终端被换上新 shell）时照旧去问。
        End::Closed(ended) => match ended
            .as_ref()
            .and_then(hc::Ended::finished_exit_code)
            .or_else(|| lookup(address))
        {
            Some(exit_code) => (CLOSE_FINISHED, exit_reason(exit_code)),
            None => (CLOSE_NORMAL, String::new()),
        },
        End::Other => (CLOSE_NORMAL, String::new()),
    };
    let mut payload = code.to_be_bytes().to_vec();
    payload.extend_from_slice(reason.as_bytes());
    let _ = write_frame(&mut socket, super::ws::OPCODE_CLOSE, &payload);
    if let Ok(watcher) = watcher {
        let _ = watcher.join();
    }
}

/// hc 读线程交给主循环的东西。
enum FromHc {
    Data(Vec<u8>),
    /// hc 在通道上发了 CLOSE 帧：终端那边结束了对这个 viewer 的 attach（带 payload）。
    Closed(Option<hc::Ended>),
    /// `hc connect` 自己退出（EOF），或读坏了。
    Eof,
}

/// 通道为什么结束。只有 hc 主动关通道才需要问终端状态（PLAN §4.26 V2-be）。
#[derive(Debug, Clone, PartialEq, Eq)]
enum End {
    /// hc 发了 CLOSE 帧（带 payload）。
    Closed(Option<hc::Ended>),
    /// 客户端走了、写不进去、`hc connect` 自己死了。
    Other,
}

fn pump_frames(
    socket: &mut Box<dyn tiny_http::ReadWrite + Send>,
    mut reader: hc::TermReader,
    watchdog: &Watchdog,
    cols: u16,
    rows: u16,
) -> End {
    // 第一帧是文本帧：hc 回复的终端尺寸（正常就是握手时要的那个），前端以它为准建网格。
    let size = format!("{{\"cols\":{cols},\"rows\":{rows}}}");
    if write_frame(socket, super::ws::OPCODE_TEXT, size.as_bytes()).is_err() {
        return End::Other;
    }
    let (tx, rx) = mpsc::channel::<FromHc>();
    // hc 那一头单独一条线程读：主循环要能按时问询客户端。读线程在写端被丢弃
    // （`Drop` 杀 `hc connect`）之后读到 EOF，自己退出。
    thread::spawn(move || {
        loop {
            let next = match reader.next_payload() {
                Ok(hc::Payload::Data(payload)) => FromHc::Data(payload),
                Ok(hc::Payload::Closed(ended)) => FromHc::Closed(ended),
                Ok(hc::Payload::Eof) => FromHc::Eof,
                Err(e) => {
                    eprintln!("crew: {e}");
                    FromHc::Eof
                }
            };
            let closed = matches!(next, FromHc::Closed(_) | FromHc::Eof);
            if tx.send(next).is_err() || closed {
                return;
            }
        }
    });
    let mut polled = Instant::now();
    let mut sequence = 0_u32;
    loop {
        match rx.recv_timeout(POLL_EVERY.saturating_sub(polled.elapsed())) {
            Ok(FromHc::Data(payload)) => {
                if write_frame(socket, super::ws::OPCODE_BINARY, &payload).is_err() {
                    break End::Other;
                }
                // 回执按已经写进 socket 的字节数给：socket 写是阻塞的，慢客户端自然把 hc 压住，
                // 落后最多一个 socket 缓冲区，不会无限堆积在进程里。
                let bytes = u32::try_from(payload.len()).unwrap_or(u32::MAX);
                if watchdog.credit(bytes).is_err() {
                    break End::Other;
                }
            }
            Ok(FromHc::Closed(ended)) => break End::Closed(ended),
            Ok(FromHc::Eof) | Err(RecvTimeoutError::Disconnected) => break End::Other,
            Err(RecvTimeoutError::Timeout) => {}
        }
        // 输出不停时也要按时问：不能等到 hc 安静下来才发现面板变了、标签页关了。
        if polled.elapsed() >= POLL_EVERY {
            if poll_client(&mut **socket, sequence, &mut &*watchdog) == Client::Gone {
                break End::Other;
            }
            watchdog.ponged();
            sequence = sequence.wrapping_add(1);
            polled = Instant::now();
        }
    }
}

/// hc 发了 CLOSE 帧之后问一次终端状态：真的结束了就把退出码带回去，否则 `None`。
pub(super) fn finished_exit_code(address: &str) -> Option<Option<i64>> {
    finished_exit_code_when(address, "after hc closed the stream")
}

/// 同 [`finished_exit_code`]；`when` 写进读不到状态时的那行 stderr（哪一步之后查的）。
fn finished_exit_code_when(address: &str, when: &str) -> Option<Option<i64>> {
    match hc::get_terminal_within(address, LOOKUP_DEADLINE) {
        Ok(info) if info.state.as_deref() == Some("finished") => Some(info.exit_code),
        Ok(_) => None,
        Err(e) => {
            eprintln!("crew: cannot read the state of terminal {address} {when}: {e}");
            None
        }
    }
}

/// 关闭帧的 reason：前端按 `exit_code` 决定提示（判不出来时是 `null`）。
pub(super) fn exit_reason(exit_code: Option<i64>) -> String {
    serde_json::json!({ "exit_code": exit_code }).to_string()
}

fn write_frame(
    socket: &mut Box<dyn tiny_http::ReadWrite + Send>,
    opcode: u8,
    payload: &[u8],
) -> std::io::Result<()> {
    socket.write_all(&super::ws::frame(opcode, payload))?;
    socket.flush()
}

pub(super) fn respond(request: tiny_http::Request, reply: Reply) {
    if let Err(e) = request.respond(reply.into_response()) {
        eprintln!("crew: failed to write the response: {e}");
    }
}

pub(super) fn header(request: &tiny_http::Request, name: &'static str) -> Option<String> {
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
mod tests;
