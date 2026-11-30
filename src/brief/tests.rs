//! `crew brief` 的单测（`assemble`、`render`）。

use super::*;
use serde_json::json;

fn info(address: &str, labels: Value, argv: &[&str]) -> TerminalInfo {
    serde_json::from_value(json!({
        "address": address,
        "argv": argv,
        "cwd": "/from/get",
        "labels": labels,
    }))
    .unwrap()
}

fn unlabeled(address: &str) -> Option<TerminalInfo> {
    Some(info(address, json!(null), &[]))
}

#[test]
fn labels_come_from_get_and_remote_terminals_are_dropped() {
    let listed = json!({"terminals": [
        {"address": "t1", "name": "fe-dev-crew", "status": "working", "cwd": "/w/fe"},
        {"address": "wsl/t2", "name": "far", "status": "idle"},
        {"address": "t3", "name": "be-dev-crew", "status": "idle", "parent": "t9"},
    ]});
    let brief = assemble(
        &listed,
        |addr| match addr {
            "t1" => Some(info(
                "t1",
                json!({"crew": "1", "crew.staff": "fe-dev", "crew.task": "/r/task.md",
                   "crew.report": "/r/report.md", "crew.branch": "feat-x"}),
                &[],
            )),
            "t3" => Some(info(
                "t3",
                json!(null),
                &["/usr/bin/env", "CREW_STAFF=be-dev"],
            )),
            other => panic!("unexpected hc get {other}"),
        },
        |_| true,
        |staff| (staff == "fe-dev").then(|| "前端工程师".to_owned()),
        None,
        &[],
    );
    assert_eq!(
        brief,
        Brief {
            on_duty: vec![
                OnDuty {
                    address: "t1".into(),
                    instance: Some("fe-dev-crew".into()),
                    staff: Some("fe-dev".into()),
                    title: Some("前端工程师".into()),
                    status: Some("working".into()),
                    cwd: Some("/w/fe".into()),
                    task: Some("/r/task.md".into()),
                    report: Some("/r/report.md".into()),
                    branch: Some("feat-x".into()),
                    orphan: false,
                    interactive: false,
                    report_waiting: false,
                },
                OnDuty {
                    address: "t3".into(),
                    instance: Some("be-dev-crew".into()),
                    staff: Some("be-dev".into()),
                    title: None,
                    status: Some("idle".into()),
                    cwd: Some("/from/get".into()),
                    task: None,
                    report: None,
                    branch: None,
                    orphan: false,
                    interactive: false,
                    report_waiting: false,
                },
            ],
            dispatched_by: None,
            hidden: 0,
        }
    );
}

#[test]
fn failed_get_keeps_the_row_without_labels() {
    let listed = json!({"terminals": [{"address": "t1", "name": "x-crew", "status": "done"}]});
    // 没有员工名就不查 title：查了也对不上人。
    let brief = assemble(
        &listed,
        |_| None,
        |_| false,
        |staff| panic!("unexpected title lookup for {staff}"),
        None,
        &[],
    );
    assert_eq!(brief.on_duty.len(), 1);
    assert_eq!(brief.on_duty[0].staff, None);
    assert_eq!(brief.on_duty[0].title, None);
    assert_eq!(brief.on_duty[0].task, None);
}

#[test]
fn terminals_of_another_crew_home_are_dropped() {
    let listed = json!({"terminals": [
        {"address": "t1", "name": "mine", "status": "idle"},
        {"address": "t2", "name": "theirs", "status": "idle", "parent": "t20"},
        {"address": "t3", "name": "theirs-too", "status": "idle", "parent": "t20"},
    ]});
    let brief = assemble(
        &listed,
        |addr| Some(info(addr, json!({"crew.staff": addr}), &[])),
        |i| i.address == "t1",
        |_| None,
        Some("t20"),
        &["t20".to_owned(), "t2".to_owned()],
    );
    let kept: Vec<&str> = brief.on_duty.iter().map(|d| d.address.as_str()).collect();
    assert_eq!(kept, ["t1"]);
    // 别的数据目录的实例不算「被滤掉的我方实例」。
    assert_eq!(brief.hidden, 0);
}

#[test]
fn own_dispatch_is_listed_others_hidden_and_orphans_marked() {
    let listed = json!({"terminals": [
        {"address": "t1", "parent": "t20"},
        {"address": "t2", "parent": "t21"},
        {"address": "t3", "parent": "t8"},
        {"address": "t4"},
    ]});
    let brief = assemble(
        &listed,
        unlabeled,
        |_| true,
        |_| None,
        Some("t20"),
        &["t20".to_owned(), "t21".to_owned()],
    );
    let rows: Vec<(&str, bool)> = brief
        .on_duty
        .iter()
        .map(|d| (d.address.as_str(), d.orphan))
        .collect();
    // t2 的 parent t21 是另一个还在线的 Commander：不列。t3 的 parent t8 已结束、t4 没有 parent：
    // 都是孤儿，照列，好让轮换后的新会话接手。
    assert_eq!(rows, [("t1", false), ("t3", true), ("t4", true)]);
    assert_eq!(brief.dispatched_by.as_deref(), Some("t20"));
    assert_eq!(brief.hidden, 1);
}

#[test]
fn interactive_session_is_not_an_orphan_and_the_callers_own_terminal_is_skipped() {
    let listed = json!({"terminals": [
        {"address": "t20", "name": "commander"},
        {"address": "t5", "name": "fg", "status": "working"},
    ]});
    let get = |addr: &str| {
        assert_ne!(addr, "t20", "调用者自己的终端不必再查 label");
        Some(info(
            addr,
            json!({"crew": "1", "crew.staff": "fe-dev", "crew.interactive": "1"}),
            &[],
        ))
    };
    let brief = assemble(
        &listed,
        get,
        |_| true,
        |_| None,
        Some("t20"),
        &["t20".to_owned()],
    );
    assert_eq!(brief.on_duty.len(), 1);
    let own = &brief.on_duty[0];
    assert_eq!(
        (own.address.as_str(), own.interactive, own.orphan),
        ("t5", true, false)
    );
    // 调用者自己的终端不列出但算进 hidden，这样 `--all shows N` 的条数才对得上。
    assert_eq!(brief.dispatched_by.as_deref(), Some("t20"));
    assert_eq!(brief.hidden, 1);
    assert_eq!(
        brief.render(),
        "on duty: 1 (dispatched by t20; --all shows 2)\n\
         fe-dev (fg)  working  /from/get  [interactive]  t5\n"
    );
    // `--all` 不跳调用者自己的终端。
    let all = assemble(
        &listed,
        |addr| {
            Some(info(
                addr,
                json!({"crew": "1", "crew.interactive": "1"}),
                &[],
            ))
        },
        |_| true,
        |_| None,
        None,
        &[],
    );
    assert_eq!(all.on_duty.len(), 2);
    assert!(all.on_duty.iter().all(|d| d.interactive));
}

#[test]
fn interactive_label_decides_which_parentless_session_is_an_orphan() {
    let listed = json!({"terminals": [
        {"address": "t5", "name": "fg"},
        {"address": "t6", "name": "hand"},
    ]});
    let brief = assemble(
        &listed,
        |addr| {
            let labels = if addr == "t5" {
                json!({"crew": "1", "crew.staff": "fe-dev", "crew.interactive": "1"})
            } else {
                json!({"crew": "1", "crew.staff": "fe-dev"})
            };
            Some(info(addr, labels, &[]))
        },
        |_| true,
        |_| None,
        Some("t20"),
        &["t20".to_owned()],
    );
    let rows: Vec<(&str, bool, bool)> = brief
        .on_duty
        .iter()
        .map(|d| (d.address.as_str(), d.interactive, d.orphan))
        .collect();
    assert_eq!(rows, [("t5", true, false), ("t6", false, true)]);
    assert!(
        brief
            .render()
            .contains("fe-dev (fg)    ?  /from/get  [interactive]  t5\n")
    );
}

#[test]
fn all_lists_every_instance() {
    let listed = json!({"terminals": [
        {"address": "t1", "parent": "t20"},
        {"address": "t2", "parent": "t21"},
    ]});
    let brief = assemble(
        &listed,
        unlabeled,
        |_| true,
        |_| None,
        None,
        &["t20".to_owned(), "t21".to_owned()],
    );
    assert_eq!(brief.on_duty.len(), 2);
    assert!(brief.on_duty.iter().all(|d| !d.orphan));
    assert_eq!(brief.dispatched_by, None);
    assert_eq!(brief.hidden, 0);
}

#[test]
fn render_lists_paths_under_each_instance() {
    let brief = Brief {
        on_duty: vec![
            OnDuty {
                address: "t1".into(),
                instance: Some("fe-dev-crew".into()),
                staff: Some("fe-dev".into()),
                title: Some("前端工程师".into()),
                status: Some("working".into()),
                cwd: Some("/w/fe".into()),
                task: Some("/r/task.md".into()),
                report: Some("/r/report.md".into()),
                branch: None,
                orphan: false,
                interactive: false,
                report_waiting: false,
            },
            OnDuty {
                address: "t2".into(),
                instance: Some("be-dev-crew".into()),
                staff: Some("be-dev".into()),
                title: None,
                status: Some("idle".into()),
                cwd: Some("/w/be".into()),
                task: None,
                report: None,
                branch: None,
                orphan: true,
                interactive: false,
                report_waiting: false,
            },
            OnDuty {
                address: "t3".into(),
                instance: None,
                staff: None,
                title: None,
                status: None,
                cwd: None,
                task: None,
                report: None,
                branch: None,
                orphan: true,
                interactive: false,
                report_waiting: false,
            },
        ],
        dispatched_by: Some("t20".into()),
        hidden: 1,
    };
    assert_eq!(
        brief.render(),
        "on duty: 3 (dispatched by t20; --all shows 4)\n\
         前端工程师 · fe-dev (fe-dev-crew)  working  /w/fe            t1\n    \
         task   /r/task.md\n    \
         report /r/report.md\n\
         be-dev (be-dev-crew)               idle     /w/be  [orphan]  t2\n\
         ? (?)                              ?               [orphan]  t3\n"
    );
}

#[test]
fn render_says_when_nothing_is_filtered() {
    let brief = Brief {
        on_duty: Vec::new(),
        dispatched_by: None,
        hidden: 0,
    };
    assert_eq!(brief.render(), "on duty: 0 (all instances)\n");
}

/// 前台会话照常按 parent 过滤（PLAN §4.20）：parent 是另一个在线的 Commander 时归它看、计入
/// `hidden`；parent 是调用者自己或已不在线时列出，但不算孤儿。
#[test]
fn interactive_sessions_follow_the_parent_filter_but_are_never_orphans() {
    let listed = json!({"terminals": [
        {"address": "t1", "name": "mine", "parent": "t20"},
        {"address": "t2", "name": "other-commanders", "parent": "t21"},
        {"address": "t3", "name": "ended-parent", "parent": "t8"},
        {"address": "t4", "name": "no-parent"},
    ]});
    let brief = assemble(
        &listed,
        |addr| {
            Some(info(
                addr,
                json!({"crew": "1", "crew.staff": "fe-dev", "crew.interactive": "1"}),
                &[],
            ))
        },
        |_| true,
        |_| None,
        Some("t20"),
        &["t20".to_owned(), "t21".to_owned()],
    );
    let rows: Vec<(&str, bool, bool)> = brief
        .on_duty
        .iter()
        .map(|d| (d.address.as_str(), d.interactive, d.orphan))
        .collect();
    assert_eq!(
        rows,
        [
            ("t1", true, false),
            ("t3", true, false),
            ("t4", true, false)
        ]
    );
    assert_eq!(brief.hidden, 1);
}

/// 调用者自己的终端带着前台会话的 label（认领它的 `crew run` 被杀或挂起）：不列出，
/// 但 stderr 给出摘 label 的整条命令；没有 `crew.interactive=1` 的不提示。
#[test]
fn own_claimed_terminal_gets_a_clear_command_note() {
    let claimed = info(
        "t20",
        json!({"crew": "1", "crew.staff": "fe-dev", "crew.project": "w-repo",
               "crew.interactive": "1", "other": "x"}),
        &[],
    );
    assert_eq!(
        own_claim_note(&claimed).as_deref(),
        Some(
            "crew: this terminal (t20) still counts as staff fe-dev from a foreground crew run, so it is not listed\n\
             hint: if that session is suspended, resume it with fg and exit it; if no staff agent runs here any more, run `hc label t20 crew= crew.interactive= crew.project= crew.staff=`"
        )
    );
    let dispatched = info("t20", json!({"crew": "1", "crew.staff": "fe-dev"}), &[]);
    assert_eq!(own_claim_note(&dispatched), None);
}
