//! 服务器主动推送（PLAN §4.35.3、§4.35.6）：员工数据变了就告诉所有订阅者「该重取了」。
//!
//! [`Hub`] 不知道传输：stdio 把事件写成 `EVENT` 帧（[`super::stdio`]），HTTP 调试口把它写成
//! `GET /api/events/ws` 上的文本帧。两边的内容逐字相同。
//! 什么算「员工变了」在 `crate::staff::watch`；第一个订阅者到来时才起监听（HTTP 的其他集成
//! 测试不占 inotify 实例），起了就一直到进程退出。

use crate::infra::home::CrewHome;
use crate::staff;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

/// 员工数据变了。不带员工名与改动内容：页面一律重取，丢、重、合并都不会让页面错。
pub const STAFF_EVENT: &str = r#"{"topic":"staff"}"#;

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
    fn publish(&self, payload: &str) {
        self.lock()
            .subscribers
            .retain(|tx| tx.send(payload.to_owned()).is_ok());
    }

    /// 丢掉所有订阅：各转发线程的接收端随之断开、退出（stdio 收尾时用）。
    pub(super) fn close(&self) {
        self.lock().subscribers.clear();
    }
}
