//! 给 [`WorkClock`] 喂 `hc events`（PLAN §4.38.4）：一个后台线程长连着 `hc events --json`，逐行交给
//! 计时表；断开就重连。
//!
//! 主 crate 不引异步运行时：子进程的 stdout 由一个读线程按行转进 `mpsc`，跟随线程 `recv_timeout`
//! 当期限（PLAN §4.27：任何对 hc 的等待都要有期限）。hc 每 15 秒发一次 `heartbeat`，45 秒什么都
//! 没收到就当 core 不应答，结束子进程重连。断开期间的变化由重连后的快照对账（`WorkClock` 按 `turn`
//! 判断中间有没有漏掉一段，漏了就不显示）。

use super::WorkClock;
use std::io::{BufRead, BufReader};
use std::process::Child;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// 三个 heartbeat 周期没收到任何一行就重连。
const SILENCE: Duration = Duration::from_secs(45);
const FIRST_RETRY: Duration = Duration::from_secs(1);
const MAX_RETRY: Duration = Duration::from_secs(30);

/// 起跟随线程（`crew-hc-events`），一直跑到进程退出。线程起不来时返回错误，调用方记一行就好：
/// 没有它只是看不到完成后的时长，工作中的时长照样来自 `hc get`。
pub fn follow_work(clock: Arc<Mutex<WorkClock>>) -> std::io::Result<()> {
    thread::Builder::new()
        .name("crew-hc-events".to_owned())
        .spawn(move || follow(&clock))
        .map(drop)
}

/// 跟随循环：连上 → 读到断开 → 退避后重连。hc 每次连之前现找（`install::located_env`）：serve 起来时
/// hc 可能还没装，由 app 装进不在 PATH 上的安装目录（PLAN §4.37）；装好之后下一次重连就能用上，
/// 子进程的 PATH 也和别的 hc 调用一样前置安装目录。
fn follow(clock: &Mutex<WorkClock>) {
    let mut retry = FIRST_RETRY;
    let mut health = Health { down: false };
    loop {
        let hc = super::install::located_env();
        match super::invoke::spawn_events(&hc.program, &hc.envs()) {
            Ok(child) => {
                if read_until_gone(child, clock, &mut health) {
                    retry = FIRST_RETRY;
                }
                health.down(
                    "crew serve: lost hc events (work times of agents that finish meanwhile are not shown); retrying",
                );
            }
            Err(e) => health.down(&format!(
                "crew serve: cannot run hc events ({}): {e}; work times of finished agents are not shown until it runs",
                hc.program.display()
            )),
        }
        thread::sleep(retry);
        retry = (retry * 2).min(MAX_RETRY);
    }
}

/// 只在「连上 / 断开」变化时往 stderr 写一行：core 长时间不在时不刷屏。
struct Health {
    down: bool,
}

impl Health {
    fn up(&mut self) {
        if self.down {
            eprintln!("crew serve: following hc events again");
            self.down = false;
        }
    }

    fn down(&mut self, message: &str) {
        if !self.down {
            eprintln!("{message}");
            self.down = true;
        }
    }
}

/// 读到流结束或沉默超时。连接确实稳定过（收到过 heartbeat，或连了一个沉默期以上）时返回 `true`，
/// 用来复位退避：给完快照就断的 hc（协议错误、core 拒绝）不会每秒被起一次。
fn read_until_gone(mut child: Child, clock: &Mutex<WorkClock>, health: &mut Health) -> bool {
    let Some(stdout) = child.stdout.take() else {
        end(child);
        return false;
    };
    let (tx, rx) = mpsc::channel::<String>();
    let reader = thread::Builder::new()
        .name("crew-hc-events-read".to_owned())
        .spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
    if reader.is_err() {
        end(child);
        return false;
    }
    let started = Instant::now();
    let mut got_lines = false;
    let mut steady = false;
    // 超时（core 不应答）与断开（流结束）都结束这一轮。
    while let Ok(line) = rx.recv_timeout(SILENCE) {
        if !got_lines {
            health.up();
            got_lines = true;
        }
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&line) else {
            continue;
        };
        if value.get("method").and_then(serde_json::Value::as_str) == Some("heartbeat") {
            steady = true;
            continue;
        }
        let at_ms = chrono::Utc::now().timestamp_millis();
        clock
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .line(&value, at_ms);
    }
    end(child);
    steady || started.elapsed() >= SILENCE
}

/// 流结束时子进程多半已经退出，沉默超时时它还活着：两种都结束它、后台收尸。已经退出的结束不了，
/// 不算错（不用 `invoke::abandon`：它会把这种情况当失败记一行）。
fn end(mut child: Child) {
    let _ = child.kill();
    thread::spawn(move || {
        let _ = child.wait();
    });
}
