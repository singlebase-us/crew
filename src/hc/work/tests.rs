//! `WorkClock` 的单元测试（PLAN §4.38.6）。事件行照抄 hc 0.1.21 `hc events` 的实测输出
//! （`~/crew-rs-work/evidence/work-time/events2.jsonl`）。

use super::*;
use serde_json::json;

const T: i64 = 1_796_805_521_127;

fn snapshot(terminals: Value) -> Value {
    json!({ "channel": null, "seq": 0, "terminals": terminals })
}

fn term(address: &str, state: Option<&str>, turn: u64, status_ms: i64) -> Value {
    json!({ "address": address, "status": state.map(|s| json!({ "app": "x", "state": s })),
            "status_ms": status_ms, "turn": turn })
}

fn event(address: &str, kind: &str, data: Value) -> Value {
    json!({ "jsonrpc": "2.0", "method": "event",
            "params": { "data": data, "seq": 1, "terminal": address, "type": kind } })
}

fn status(address: &str, state: &str) -> Value {
    event(
        address,
        "status",
        json!({ "records": {}, "reported": true, "status": { "app": "x", "state": state } }),
    )
}

fn status_msg(address: &str, state: &str, msg: &str) -> Value {
    event(
        address,
        "status",
        json!({ "records": {}, "reported": true, "status": { "app": "x", "msg": msg, "state": state } }),
    )
}

fn turn(address: &str, state: &str, turn: u64) -> Value {
    event(address, "turn", json!({ "state": state, "turn": turn }))
}

/// 新终端：订阅时还没有它，之后 `created`（turn 0、没报过状态）。
fn created(clock: &mut WorkClock, address: &str) {
    clock.line(&snapshot(json!([])), T - 10_000);
    clock.line(
        &event(
            address,
            "created",
            json!({ "address": address, "status": null, "turn": 0 }),
        ),
        T - 9_000,
    );
}

fn work(worked_ms: u64, since_ms: Option<i64>) -> Option<Work> {
    Some(Work {
        worked_ms,
        since_ms,
    })
}

#[test]
fn working_from_a_fresh_start_counts_from_its_arrival() {
    let mut clock = WorkClock::new();
    created(&mut clock, "t1");
    clock.line(&status("t1", "idle"), T - 5_000);
    clock.line(&status("t1", "working"), T);
    // 进行中的段起点用 hc get 的 status_ms（与事件到达时刻只差毫秒）。
    assert_eq!(
        clock.work("t1", Some("working"), 0, Some(T - 3)),
        work(0, Some(T - 3))
    );
    // hc get 没给 status_ms 时用事件到达的时刻。
    assert_eq!(clock.work("t1", Some("working"), 0, None), work(0, Some(T)));
}

#[test]
fn leaving_working_ends_the_segment_at_the_status_arrival() {
    let mut clock = WorkClock::new();
    created(&mut clock, "t1");
    clock.line(&status("t1", "working"), T);
    // hc 先发离开 working 的 status，再发 turn。
    clock.line(&status("t1", "done"), T + 12_000);
    assert_eq!(clock.work("t1", Some("done"), 1, Some(T + 12_000)), None);
    clock.line(&turn("t1", "done", 1), T + 12_001);
    assert_eq!(
        clock.work("t1", Some("done"), 1, Some(T + 12_000)),
        work(12_000, None)
    );
    // done → idle 不改 turn：总时长还在，显示与否由页面按「完成 / 空闲」判断。
    clock.line(&status("t1", "idle"), T + 60_000);
    assert_eq!(
        clock.work("t1", Some("idle"), 1, Some(T + 60_000)),
        work(12_000, None)
    );
}

#[test]
fn msg_changes_do_not_restart_the_segment() {
    let mut clock = WorkClock::new();
    created(&mut clock, "t1");
    clock.line(&status("t1", "working"), T);
    clock.line(&status_msg("t1", "working", "aaa"), T + 2_000);
    clock.line(&status_msg("t1", "working", "bbb"), T + 4_000);
    clock.line(&status("t1", "working"), T + 6_000);
    clock.line(&status("t1", "done"), T + 8_000);
    clock.line(&turn("t1", "done", 1), T + 8_000);
    assert_eq!(clock.work("t1", Some("done"), 1, None), work(8_000, None));
}

#[test]
fn blocked_then_working_adds_up_without_the_blocked_time() {
    let mut clock = WorkClock::new();
    created(&mut clock, "t1");
    clock.line(&status("t1", "working"), T);
    clock.line(&status("t1", "blocked"), T + 10_000);
    clock.line(&turn("t1", "blocked", 1), T + 10_000);
    assert_eq!(
        clock.work("t1", Some("blocked"), 1, None),
        work(10_000, None)
    );
    // 受阻 50 秒不算；恢复后接着累计，进行中的段从恢复时刻起。
    clock.line(&status("t1", "working"), T + 60_000);
    assert_eq!(
        clock.work("t1", Some("working"), 1, Some(T + 60_000)),
        work(10_000, Some(T + 60_000))
    );
    clock.line(&status("t1", "done"), T + 65_000);
    clock.line(&turn("t1", "done", 2), T + 65_000);
    assert_eq!(clock.work("t1", Some("done"), 2, None), work(15_000, None));
}

#[test]
fn blocked_straight_to_done_ends_with_the_time_before_the_block() {
    let mut clock = WorkClock::new();
    created(&mut clock, "t1");
    clock.line(&status("t1", "working"), T);
    clock.line(&status("t1", "blocked"), T + 7_000);
    clock.line(&turn("t1", "blocked", 1), T + 7_000);
    // blocked → done 不经过 working：hc 不加 turn。
    clock.line(&status("t1", "done"), T + 30_000);
    assert_eq!(clock.work("t1", Some("done"), 1, None), work(7_000, None));
}

#[test]
fn error_then_working_starts_a_new_count() {
    let mut clock = WorkClock::new();
    created(&mut clock, "t1");
    clock.line(&status("t1", "working"), T);
    clock.line(&status("t1", "error"), T + 4_000);
    clock.line(&turn("t1", "error", 1), T + 4_000);
    assert_eq!(clock.work("t1", Some("error"), 1, None), work(4_000, None));
    clock.line(&status("t1", "working"), T + 9_000);
    assert_eq!(
        clock.work("t1", Some("working"), 1, None),
        work(0, Some(T + 9_000))
    );
}

#[test]
fn idle_or_done_then_working_starts_a_new_count() {
    for end in ["idle", "done"] {
        let mut clock = WorkClock::new();
        created(&mut clock, "t1");
        clock.line(&status("t1", "working"), T);
        clock.line(&status("t1", end), T + 4_000);
        clock.line(&turn("t1", end, 1), T + 4_000);
        clock.line(&status("t1", "working"), T + 9_000);
        assert_eq!(
            clock.work("t1", Some("working"), 1, None),
            work(0, Some(T + 9_000)),
            "{end}"
        );
    }
}

#[test]
fn a_snapshot_working_at_turn_zero_is_known() {
    let mut clock = WorkClock::new();
    clock.line(
        &snapshot(json!([term("t1", Some("working"), 0, T - 30_000)])),
        T,
    );
    assert_eq!(
        clock.work("t1", Some("working"), 0, Some(T - 30_000)),
        work(0, Some(T - 30_000))
    );
    clock.line(&status("t1", "done"), T + 5_000);
    clock.line(&turn("t1", "done", 1), T + 5_000);
    assert_eq!(clock.work("t1", Some("done"), 1, None), work(35_000, None));
}

#[test]
fn a_snapshot_working_after_a_turn_is_unknown_until_the_next_start() {
    let mut clock = WorkClock::new();
    clock.line(
        &snapshot(json!([term("t1", Some("working"), 3, T - 30_000)])),
        T,
    );
    // 之前可能还有被受阻打断的段：这次工作从头到尾都不显示。
    assert_eq!(clock.work("t1", Some("working"), 3, Some(T - 30_000)), None);
    clock.line(&status("t1", "blocked"), T + 1_000);
    clock.line(&turn("t1", "blocked", 4), T + 1_000);
    clock.line(&status("t1", "working"), T + 2_000);
    assert_eq!(clock.work("t1", Some("working"), 4, None), None);
    clock.line(&status("t1", "done"), T + 3_000);
    clock.line(&turn("t1", "done", 5), T + 3_000);
    assert_eq!(clock.work("t1", Some("done"), 5, None), None);
    // 下一次工作从头看着：显示。
    clock.line(&status("t1", "working"), T + 10_000);
    assert_eq!(
        clock.work("t1", Some("working"), 5, None),
        work(0, Some(T + 10_000))
    );
}

#[test]
fn a_snapshot_blocked_is_unknown_through_the_resumed_work() {
    let mut clock = WorkClock::new();
    clock.line(&snapshot(json!([term("t1", Some("blocked"), 1, T)])), T);
    assert_eq!(clock.work("t1", Some("blocked"), 1, None), None);
    clock.line(&status("t1", "working"), T + 1_000);
    assert_eq!(clock.work("t1", Some("working"), 1, None), None);
    clock.line(&status("t1", "done"), T + 2_000);
    clock.line(&turn("t1", "done", 2), T + 2_000);
    assert_eq!(clock.work("t1", Some("done"), 2, None), None);
}

#[test]
fn a_snapshot_that_matches_keeps_the_running_count() {
    let mut clock = WorkClock::new();
    created(&mut clock, "t1");
    clock.line(&status("t1", "working"), T);
    clock.line(&status("t1", "blocked"), T + 10_000);
    clock.line(&turn("t1", "blocked", 1), T + 10_000);
    // 断开重连：同一个 turn 里不可能离开过 working，受阻 → working 按快照的 status_ms 补上。
    clock.line(
        &snapshot(json!([term("t1", Some("working"), 1, T + 20_000)])),
        T + 25_000,
    );
    assert_eq!(
        clock.work("t1", Some("working"), 1, Some(T + 20_000)),
        work(10_000, Some(T + 20_000))
    );
    // turn 变了：中间漏掉了离开 working 的时刻，不知道。
    clock.line(
        &snapshot(json!([term("t1", Some("working"), 2, T + 40_000)])),
        T + 45_000,
    );
    assert_eq!(clock.work("t1", Some("working"), 2, Some(T + 40_000)), None);
}

#[test]
fn finished_removed_lost_or_restarted_terminals_are_forgotten() {
    for kind in ["finished", "removed", "lost", "restarted"] {
        let mut clock = WorkClock::new();
        created(&mut clock, "t1");
        clock.line(&status("t1", "working"), T);
        clock.line(&event("t1", kind, json!({})), T + 1_000);
        assert_eq!(clock.work("t1", Some("working"), 0, None), None, "{kind}");
    }
    // 程序退出（status 变成 null）：这次工作不再显示。
    let mut clock = WorkClock::new();
    created(&mut clock, "t1");
    clock.line(&status("t1", "working"), T);
    clock.line(
        &event(
            "t1",
            "status",
            json!({ "records": {}, "reported": true, "status": null }),
        ),
        T + 1_000,
    );
    assert_eq!(clock.work("t1", None, 0, None), None);
    // 快照里没有的地址也删掉。
    let mut clock = WorkClock::new();
    created(&mut clock, "t1");
    clock.line(&status("t1", "working"), T);
    clock.line(&snapshot(json!([])), T + 1_000);
    assert_eq!(clock.work("t1", Some("working"), 0, None), None);
}

#[test]
fn a_query_out_of_step_with_hc_get_gives_null() {
    let mut clock = WorkClock::new();
    created(&mut clock, "t1");
    clock.line(&status("t1", "working"), T);
    // hc get 已经看到离开 working，事件流还没读到。
    assert_eq!(clock.work("t1", Some("done"), 1, None), None);
    // 状态对得上、turn 对不上。
    assert_eq!(clock.work("t1", Some("working"), 1, None), None);
    // 不认识的地址。
    assert_eq!(clock.work("t9", Some("working"), 0, None), None);
    // 跳号的 turn：中间漏了事件。
    clock.line(&status("t1", "done"), T + 1_000);
    clock.line(&turn("t1", "done", 3), T + 1_000);
    assert_eq!(clock.work("t1", Some("done"), 3, None), None);
}

#[test]
fn a_status_before_created_is_unknown() {
    let mut clock = WorkClock::new();
    clock.line(&snapshot(json!([])), T);
    clock.line(&status("t2", "working"), T + 1_000);
    assert_eq!(clock.work("t2", Some("working"), 0, None), None);
    // 认不出的行（heartbeat、坏行）不改任何东西。
    clock.line(
        &json!({ "jsonrpc": "2.0", "method": "heartbeat", "params": { "seq": 7 } }),
        T,
    );
    clock.line(&json!("garbage"), T);
    assert_eq!(clock.work("t2", Some("working"), 0, None), None);
}

#[test]
fn blocked_without_working_first_is_not_a_pause() {
    // 评审 P1-1（真实 hc 复现过 4012 ms）：done 之后直接受阻、再 working，不能把上一次工作接着算。
    let mut clock = WorkClock::new();
    created(&mut clock, "t1");
    clock.line(&status("t1", "working"), T);
    clock.line(&status("t1", "done"), T + 2_000);
    clock.line(&turn("t1", "done", 1), T + 2_000);
    assert_eq!(clock.work("t1", Some("done"), 1, None), work(2_000, None));
    clock.line(&status("t1", "blocked"), T + 3_000);
    assert_eq!(
        clock.work("t1", Some("blocked"), 1, None),
        None,
        "受阻前没有工作，不显示"
    );
    clock.line(&status("t1", "working"), T + 4_000);
    assert_eq!(
        clock.work("t1", Some("working"), 1, None),
        work(0, Some(T + 4_000))
    );
    clock.line(&status("t1", "done"), T + 6_000);
    clock.line(&turn("t1", "done", 2), T + 6_000);
    assert_eq!(clock.work("t1", Some("done"), 2, None), work(2_000, None));
}

#[test]
fn a_blocked_start_then_working_is_a_new_count() {
    // 新终端先弹确认框（受阻）再干活：serve 从头看着，算新的一次。
    let mut clock = WorkClock::new();
    created(&mut clock, "t1");
    clock.line(&status("t1", "blocked"), T);
    clock.line(&status("t1", "working"), T + 5_000);
    assert_eq!(
        clock.work("t1", Some("working"), 0, None),
        work(0, Some(T + 5_000))
    );
}

#[test]
fn a_turn_event_alone_ends_the_segment() {
    // status 那一行丢了，只收到 turn：按 turn 带的状态结束这一段。
    let mut clock = WorkClock::new();
    created(&mut clock, "t1");
    clock.line(&status("t1", "working"), T);
    clock.line(&turn("t1", "done", 1), T + 3_000);
    assert_eq!(clock.work("t1", Some("done"), 1, None), work(3_000, None));
}

#[test]
fn events_at_or_below_the_snapshot_seq_are_ignored() {
    let mut clock = WorkClock::new();
    clock.line(
        &json!({ "channel": null, "seq": 7,
                 "terminals": [term("t1", Some("working"), 0, T)] }),
        T + 1_000,
    );
    // seq 5 的 done 已经包含在快照里（快照说它还在 working），丢掉。
    let mut stale = status("t1", "done");
    stale["params"]["seq"] = json!(5);
    clock.line(&stale, T + 2_000);
    assert_eq!(
        clock.work("t1", Some("working"), 0, Some(T)),
        work(0, Some(T))
    );
    let mut fresh = status("t1", "done");
    fresh["params"]["seq"] = json!(8);
    clock.line(&fresh, T + 3_000);
    let mut left = turn("t1", "done", 1);
    left["params"]["seq"] = json!(9);
    clock.line(&left, T + 3_000);
    assert_eq!(clock.work("t1", Some("done"), 1, None), work(3_000, None));
}

#[test]
fn a_missed_line_forgets_what_was_known() {
    let mut clock = WorkClock::new();
    created(&mut clock, "t1");
    clock.line(&status("t1", "working"), T);
    clock.line(
        &json!({ "jsonrpc": "2.0", "method": "missed", "params": {} }),
        T + 1_000,
    );
    assert_eq!(clock.work("t1", Some("working"), 0, None), None);
    // 新快照同一个 turn：记录保留，但仍不知道，这次工作不显示。
    clock.line(
        &snapshot(json!([term("t1", Some("working"), 0, T)])),
        T + 2_000,
    );
    assert_eq!(clock.work("t1", Some("working"), 0, Some(T)), None);
}
