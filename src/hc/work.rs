//! 工作时长的计时表（PLAN §4.38，DESIGN 第 37 条）：纯状态机，不调 hc、不读钟。
//!
//! 输入是 `hc events` 的快照与事件（[`WorkClock::line`]），时间由调用方传入（事件到达的时刻）；
//! 查询用同一轮 `hc get` 的状态、`turn`、`status_ms`（[`WorkClock::work`]）。
//!
//! 一次工作从进入 `working` 开始，到 done、idle、error 或程序退出为止；中间的 `blocked` 是暂停，
//! 受阻的时间不算，恢复后接着累计（用户 2026-12-09 选定）。hc 不留历史（实测：离开 working 后
//! `status_ms` 就是新状态的时刻），所以 serve 没从头看全的那次工作记成「不知道」，查询给 `None`：
//! 宁可不显示，也不显示错的。
//!
//! hc 的 `turn` 在离开 working 时加 1（实测 hc 0.1.21，PLAN §4.38.1）：同一个 `turn` 里不可能离开过
//! working，快照和查询都靠它判断中间有没有漏掉一段。

use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;

const WORKING: &str = "working";
const BLOCKED: &str = "blocked";

/// 接口里的 `work`（`/api/instances`、`/api/flow/graph`）：总时长 = `worked_ms` + 进行中那一段。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Work {
    /// 这次工作里已结束各段之和（毫秒）。
    pub worked_ms: u64,
    /// 正在进行那一段的起点（hc 的 `status_ms`）；不在 working 时为 `None`。
    pub since_ms: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Task {
    /// serve 从这次工作的起点就看着；否则这次工作一直不显示。
    known: bool,
    worked_ms: u64,
    /// 进行中那一段的起点（事件到达时刻或快照的 `status_ms`）。
    since_ms: Option<i64>,
}

impl Task {
    fn fresh(at_ms: i64) -> Self {
        Task {
            known: true,
            worked_ms: 0,
            since_ms: Some(at_ms),
        }
    }

    fn unknown(since_ms: Option<i64>) -> Self {
        Task {
            known: false,
            worked_ms: 0,
            since_ms,
        }
    }

    /// 结束进行中的那一段，时长并进 `worked_ms`。钟回拨时这一段按 0 算。
    fn pause(&mut self, at_ms: i64) {
        if let Some(since) = self.since_ms.take() {
            self.worked_ms += u64::try_from(at_ms.saturating_sub(since)).unwrap_or(0);
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    /// hc 的 `turn`；终端在订阅之后才出现、又没有 `created` 事件时不知道。
    turn: Option<u64>,
    /// hc 的状态词（`None`：没报过，或程序已退出）。
    state: Option<String>,
    task: Option<Task>,
}

/// 每个终端这次工作的累计与当前段（按地址）。
#[derive(Debug, Default)]
pub struct WorkClock {
    entries: HashMap<String, Entry>,
    /// 最近一次快照的 `seq`：hc 的 `SubscribeResult.seq` 说，`missed` 之后的新快照到了，`seq` 不大于它的
    /// 事件要丢掉（快照已经包含了它们）。
    floor_seq: Option<u64>,
}

impl WorkClock {
    pub fn new() -> Self {
        Self::default()
    }

    /// `hc events` 的一行（已解析的 JSON）。快照、`missed`、`status`、`turn`、终端消失；其余
    /// （`heartbeat`、`labels`、`title`…）不管。认不出的行原样忽略：宁可漏一次，不让坏行毁掉整张表。
    pub fn line(&mut self, line: &Value, at_ms: i64) {
        if let Some(terminals) = snapshot_terminals(line) {
            self.floor_seq = snapshot_seq(line);
            self.snapshot(terminals, at_ms);
            return;
        }
        let method = line.get("method").and_then(Value::as_str);
        let params = line.get("params");
        let kind = params.and_then(|p| p.get("type")).and_then(Value::as_str);
        if method == Some("missed") || kind == Some("missed") {
            self.missed();
            return;
        }
        if method != Some("event") {
            return;
        }
        let Some(params) = params else {
            return;
        };
        if let (Some(seq), Some(floor)) =
            (params.get("seq").and_then(Value::as_u64), self.floor_seq)
            && seq <= floor
        {
            return;
        }
        let (Some(kind), Some(address)) = (
            params.get("type").and_then(Value::as_str),
            params.get("terminal").and_then(Value::as_str),
        ) else {
            return;
        };
        let data = params.get("data").unwrap_or(&Value::Null);
        match kind {
            "created" => {
                self.entries.insert(
                    address.to_owned(),
                    Entry {
                        turn: Some(data.get("turn").and_then(Value::as_u64).unwrap_or(0)),
                        state: state_word(data.get("status")),
                        task: None,
                    },
                );
            }
            "status" => self.status(address, state_word(data.get("status")).as_deref(), at_ms),
            "turn" => {
                if let Some(turn) = data.get("turn").and_then(Value::as_u64) {
                    self.turn(
                        address,
                        state_word(data.get("state")).as_deref(),
                        turn,
                        at_ms,
                    );
                }
            }
            "finished" | "removed" | "lost" | "restarted" => {
                self.entries.remove(address);
            }
            _ => {}
        }
    }

    /// 订阅开始、重连、`missed` 之后的快照：与记录同一个 `turn` 的，中间没有离开过 working，按一次
    /// 状态变化补上（时刻用快照的 `status_ms`）；`turn` 变了（或没有记录）就重建，前面的段不知道。
    fn snapshot(&mut self, terminals: &[Value], at_ms: i64) {
        let mut seen: HashMap<String, Entry> = HashMap::new();
        for terminal in terminals {
            let Some(address) = terminal.get("address").and_then(Value::as_str) else {
                continue;
            };
            let state = state_word(terminal.get("status"));
            let turn = terminal.get("turn").and_then(Value::as_u64).unwrap_or(0);
            let status_ms = terminal.get("status_ms").and_then(Value::as_i64);
            let entry = match self.entries.remove(address) {
                Some(mut entry) if entry.turn == Some(turn) => {
                    entry.change(state.as_deref(), status_ms.unwrap_or(at_ms));
                    entry
                }
                _ => Entry::rebuilt(state, turn, status_ms.unwrap_or(at_ms)),
            };
            seen.insert(address.to_owned(), entry);
        }
        self.entries = seen;
    }

    fn status(&mut self, address: &str, state: Option<&str>, at_ms: i64) {
        // 订阅之后才出现、又没收到 `created` 的终端：不知道它之前在干什么。
        let entry = self
            .entries
            .entry(address.to_owned())
            .or_insert_with(|| Entry {
                turn: None,
                state: None,
                task: Some(Task::unknown(None)),
            });
        entry.change(state, at_ms);
    }

    /// 跟不上的订阅者会先收到 `missed`、再收到一份新快照：中间丢了多少不知道，所有记录先记成不知道，
    /// 新快照按 `turn` 对账（同一个 `turn` 里没离开过 working，但累计不一定对，宁可不显示）。
    fn missed(&mut self) {
        for task in self.entries.values_mut().filter_map(|e| e.task.as_mut()) {
            task.known = false;
        }
    }

    /// 离开 working 时 hc 发的 `turn {state, turn}`（在对应的 `status` 之后到）。段在 `status` 到达时
    /// 已经结束；这里只防漏：`status` 丢了时按 `turn` 带的状态补一次变化（状态相同时什么都不做）。
    /// 跳号说明中间漏了事件，这次工作记成不知道。
    fn turn(&mut self, address: &str, state: Option<&str>, turn: u64, at_ms: i64) {
        let Some(entry) = self.entries.get_mut(address) else {
            return;
        };
        if state.is_some() {
            entry.change(state, at_ms);
        }
        if entry.turn.is_none_or(|old| old + 1 != turn)
            && let Some(task) = entry.task.as_mut()
        {
            task.known = false;
        }
        entry.turn = Some(turn);
    }

    /// 这个终端此刻的 `work`；`state`、`turn`、`status_ms` 来自同一轮的 `hc get`。记录与 hc 对不上
    /// （hc get 比事件流快一步、或这次工作没看全）时为 `None`。
    pub fn work(
        &self,
        address: &str,
        state: Option<&str>,
        turn: u64,
        status_ms: Option<i64>,
    ) -> Option<Work> {
        let entry = self.entries.get(address)?;
        let task = entry.task.as_ref().filter(|task| task.known)?;
        if entry.turn != Some(turn) || entry.state.as_deref() != state || state.is_none() {
            return None;
        }
        let since_ms = match (state == Some(WORKING), task.since_ms) {
            (true, Some(since)) => Some(status_ms.unwrap_or(since)),
            (false, None) => None,
            _ => return None,
        };
        Some(Work {
            worked_ms: task.worked_ms,
            since_ms,
        })
    }
}

impl Entry {
    /// 快照里第一次见到、或 `turn` 对不上的终端。正在 working 而 `turn = 0` 的从没离开过 working，
    /// 前面不可能有被受阻打断的段，算看全了；其余在干活的都不知道前面还有没有段。
    fn rebuilt(state: Option<String>, turn: u64, status_ms: i64) -> Self {
        let task = match state.as_deref() {
            Some(WORKING) if turn == 0 => Some(Task::fresh(status_ms)),
            Some(WORKING) => Some(Task::unknown(Some(status_ms))),
            Some(BLOCKED) => Some(Task::unknown(None)),
            _ => None,
        };
        Entry {
            turn: Some(turn),
            state,
            task,
        }
    }

    /// 状态词变了（`at_ms` 是变化的时刻）。同一个词重复上报、只改 `msg` 都不算变化。
    fn change(&mut self, state: Option<&str>, at_ms: i64) {
        if self.state.as_deref() == state {
            return;
        }
        let was = self.state.take();
        self.state = state.map(str::to_owned);
        match state {
            Some(WORKING) => match (was.as_deref(), self.task.as_mut()) {
                // 受阻后恢复：接着累计。
                (Some(BLOCKED), Some(task)) => task.since_ms = Some(at_ms),
                // 从非 working 经受阻进入 working（serve 都看着）：新的一次，起点就是这次 working。
                (Some(BLOCKED), None) => self.task = Some(Task::fresh(at_ms)),
                // 没报过状态、刚出现的终端（`status` 先于 `created`）：前面怎样不知道。
                (None, Some(task)) if !task.known => task.since_ms = Some(at_ms),
                _ => self.task = Some(Task::fresh(at_ms)),
            },
            // 程序退出：这次工作不再显示。
            None => self.task = None,
            // 不是从 working 进入受阻（done / idle / error 之后、刚启动时先弹确认框）：不是哪次工作的暂停。
            // 上一次工作已经结束，不能把它接着算下去；之后的 working 是新的一次。
            Some(BLOCKED) if was.as_deref() != Some(WORKING) => self.task = None,
            // 离开 working（或受阻后直接结束）：结束进行中的段，记录留着给「完成」显示总时长。
            Some(_) => {
                if let Some(task) = self.task.as_mut() {
                    task.pause(at_ms);
                }
            }
        }
    }
}

/// 快照行的终端数组：订阅的第一行是 `{"seq":0,"terminals":[…]}`；`missed` 之后的新快照可能包在
/// `params` / `result` 里，都认。
fn snapshot_terminals(line: &Value) -> Option<&[Value]> {
    [Some(line), line.get("params"), line.get("result")]
        .into_iter()
        .flatten()
        .find_map(|v| v.get("terminals").and_then(Value::as_array))
        .map(Vec::as_slice)
}

/// 快照的 `seq`（与 [`snapshot_terminals`] 同一层）。
fn snapshot_seq(line: &Value) -> Option<u64> {
    [Some(line), line.get("params"), line.get("result")]
        .into_iter()
        .flatten()
        .find(|v| v.get("terminals").is_some())
        .and_then(|v| v.get("seq"))
        .and_then(Value::as_u64)
}

/// hc 的 `status`：`hc get` / 事件里是对象（`{"state": …}`），`hc ls` 里是字符串；`null` 是没报过或已退出。
fn state_word(status: Option<&Value>) -> Option<String> {
    let status = status?;
    status
        .as_str()
        .or_else(|| status.get("state").and_then(Value::as_str))
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests;
