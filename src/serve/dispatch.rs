//! `crew serve` 的请求分发（ADR 0002、PLAN §4.27）：读请求进有界的线程池，写请求进唯一的写线程，
//! 主循环只做鉴权、静态资源和分发。这里只有线程池本身（纯逻辑，单测不经 HTTP）和「忙」的回复。

use super::reply::Reply;
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;

/// 读线程数。碰 hc 的读请求最多卡 5 秒（`hc::HC_CALL_DEADLINE`），4 个线程全卡住时最多 20 秒后释放。
pub(super) const READ_WORKERS: usize = 4;
/// 读队列长度：满了回 503，不无限堆积（core 卡住时页面的轮询和每格读目录会一直来）。
pub(super) const READ_QUEUE: usize = 64;
/// 写队列长度。写只有一个线程、按到达顺序执行；正常用法下排不满，满了同样回 503。
pub(super) const WRITE_QUEUE: usize = 64;

/// 固定线程数、有界队列的线程池。`submit` 在队列满（或池已关闭）时把任务原样还回来。
pub(super) struct Pool<T> {
    tx: Option<SyncSender<T>>,
    workers: Vec<JoinHandle<()>>,
}

impl<T: Send + 'static> Pool<T> {
    /// 起 `workers` 条线程（名字 `<name>-<i>`），每条按到达顺序取任务交给 `run`。
    pub(super) fn new(
        workers: usize,
        queue: usize,
        name: &str,
        run: impl Fn(T) + Send + Sync + 'static,
    ) -> Pool<T> {
        let (tx, rx) = sync_channel(queue);
        let rx: Arc<Mutex<Receiver<T>>> = Arc::new(Mutex::new(rx));
        let run = Arc::new(run);
        let workers = (0..workers)
            .filter_map(|i| {
                let rx = Arc::clone(&rx);
                let run = Arc::clone(&run);
                std::thread::Builder::new()
                    .name(format!("{name}-{i}"))
                    .spawn(move || {
                        loop {
                            // 只在取任务时持锁：任务本身在锁外跑。
                            let job = rx.lock().unwrap_or_else(PoisonError::into_inner).recv();
                            match job {
                                Ok(job) => run(job),
                                Err(_) => return,
                            }
                        }
                    })
                    .map_err(|e| eprintln!("crew: cannot start the {name} thread: {e}"))
                    .ok()
            })
            .collect();
        Pool {
            tx: Some(tx),
            workers,
        }
    }

    /// 交一个任务；队列满了、或池已关闭时把它还回来，调用方回 503。
    pub(super) fn submit(&self, job: T) -> Result<(), T> {
        match &self.tx {
            Some(tx) => tx.try_send(job).map_err(|e| match e {
                TrySendError::Full(job) | TrySendError::Disconnected(job) => job,
            }),
            None => Err(job),
        }
    }

    /// 不再收新任务，等队列里和正在跑的任务做完。
    pub(super) fn finish(mut self) {
        drop(self.tx.take());
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

/// 队列满时的回复。
pub(super) fn busy() -> Reply {
    Reply::error(
        503,
        "crew serve has too many requests waiting",
        "crew serve is busy; retry in a moment",
    )
}

#[cfg(test)]
mod tests;
