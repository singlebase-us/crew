//! 服务器主动推送（PLAN §4.35.3、§4.35.6）：员工数据变了就告诉所有订阅者「该重取了」。
//!
//! [`Hub`] 不知道传输：stdio 把事件写成 `EVENT` 帧（[`super::stdio`]），HTTP 调试口把它写成
//! `GET /api/events/ws` 上的文本帧（[`Server::events_stream`]）。两边的内容逐字相同。
//! 什么算「员工变了」在 `crate::staff::watch`；第一个订阅者到来时才起监听（HTTP 的其他集成
//! 测试不占 inotify 实例），起了就一直到进程退出。

use super::Server;
use super::term::{header, upgrade};
use crate::infra::home::CrewHome;
use crate::staff;
use std::io::Write;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::thread;
use std::time::Duration;

/// 员工数据变了。不带员工名与改动内容：页面一律重取，丢、重、合并都不会让页面错。
pub const STAFF_EVENT: &str = r#"{"topic":"staff"}"#;

/// hc 安装任务开始、有新日志行、结束（PLAN §4.37.3）。页面收到后重取 `GET /api/hc`。
pub const HC_EVENT: &str = r#"{"topic":"hc"}"#;

/// 自更新任务开始、有新日志行、结束（PLAN §4.41.6）。页面收到后重取 `GET /api/update`。
pub const UPDATE_EVENT: &str = r#"{"topic":"update"}"#;

/// 事件 WS 空闲时每隔这么久 ping 一次，顺带读客户端的 close（只给测试与调试，不求快）。
const PING_EVERY: Duration = Duration::from_secs(1);

pub(super) struct Hub {
    home: CrewHome,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    started: bool,
    subscribers: Vec<Sender<String>>,
}

impl Hub {
    pub(super) fn new(home: CrewHome) -> Arc<Hub> {
        Arc::new(Hub {
            home,
            state: Mutex::new(State::default()),
        })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// 订阅；第一个订阅者到来时起监听。起不来只写 stderr，订阅照样成立（永远收不到事件），
    /// serve 照常服务（§4.35.5，用户 2026-12-07 拍板不兜底）。
    pub(super) fn subscribe(self: &Arc<Self>) -> Receiver<String> {
        let (tx, rx) = mpsc::channel();
        let mut state = self.lock();
        state.subscribers.push(tx);
        if !state.started {
            state.started = true;
            drop(state);
            self.start();
        }
        rx
    }

    fn start(self: &Arc<Self>) {
        if let Some(warning) = staff::watch::blind_filesystem(&self.home) {
            eprintln!("{}", warning.render());
        }
        let hub: Weak<Hub> = Arc::downgrade(self);
        let started = staff::watch::spawn(
            &self.home,
            move || {
                if let Some(hub) = hub.upgrade() {
                    hub.publish(STAFF_EVENT);
                }
            },
            |warning| eprintln!("{}", warning.render()),
        );
        if let Err(e) = started {
            eprintln!("{}", e.render());
        }
    }

    /// 发给每个订阅者（不阻塞）；接收端没了的丢掉。
    pub(super) fn publish(&self, payload: &str) {
        self.lock()
            .subscribers
            .retain(|tx| tx.send(payload.to_owned()).is_ok());
    }

    /// 丢掉所有订阅：各转发线程的接收端随之断开、退出（stdio 收尾时用）。
    pub(super) fn close(&self) {
        self.lock().subscribers.clear();
    }
}

/// 这条请求是不是要连事件流：`GET /api/events/ws` 且带 `Upgrade: websocket`。不带的普通 GET
/// 走普通路由（回 400）。
pub(super) fn wants_events(request: &tiny_http::Request) -> bool {
    request.method() == &tiny_http::Method::Get
        && super::split_url(request.url()).0 == "/api/events/ws"
        && header(request, "Upgrade").is_some_and(|v| v.eq_ignore_ascii_case("websocket"))
}

impl Server {
    /// `GET /api/events/ws`：与终端 WS 相同的校验；连上后每个事件一条文本帧，客户端的数据帧忽略。
    pub(super) fn events_stream(&self, request: tiny_http::Request) {
        let Some((request, key)) = self.websocket_handshake(request) else {
            return;
        };
        let events = self.app.events.subscribe();
        let socket = upgrade(request, &key);
        let spawned = thread::Builder::new()
            .name("crew-events".to_owned())
            .spawn(move || pump(socket, &events));
        if let Err(e) = spawned {
            eprintln!("crew: cannot start the event stream thread: {e}");
        }
    }
}

/// 事件写成文本帧；空闲时 ping 一次并读到 pong 为止（读写只能在这一个线程里，同终端 WS 的
/// `poll_client`），读到 close 就回 close 并结束。写失败也结束；订阅随接收端丢掉而退出。
fn pump(mut socket: Box<dyn tiny_http::ReadWrite + Send>, events: &Receiver<String>) {
    let mut sequence: u32 = 0;
    loop {
        match events.recv_timeout(PING_EVERY) {
            Ok(payload) => {
                if send(&mut socket, super::ws::OPCODE_TEXT, payload.as_bytes()).is_err() {
                    return;
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                sequence = sequence.wrapping_add(1);
                if !answers_ping(&mut socket, sequence) {
                    return;
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn answers_ping(socket: &mut Box<dyn tiny_http::ReadWrite + Send>, sequence: u32) -> bool {
    let token = sequence.to_be_bytes();
    if send(socket, super::ws::OPCODE_PING, &token).is_err() {
        return false;
    }
    loop {
        let Ok(frame) = super::ws::read_client_frame(&mut **socket) else {
            return false;
        };
        match frame.opcode {
            super::ws::OPCODE_PONG if frame.payload == token => return true,
            super::ws::OPCODE_CLOSE => {
                // 回同一个关闭码（RFC 6455 §5.5.1），客户端的关闭握手照常完成。
                let code = frame.payload.get(..2).unwrap_or(&[0x03, 0xe8]);
                let _ = send(socket, super::ws::OPCODE_CLOSE, code);
                return false;
            }
            _ => {}
        }
    }
}

fn send(
    socket: &mut Box<dyn tiny_http::ReadWrite + Send>,
    opcode: u8,
    payload: &[u8],
) -> std::io::Result<()> {
    socket.write_all(&super::ws::frame(opcode, payload))?;
    socket.flush()
}
