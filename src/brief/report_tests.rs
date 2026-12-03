//! `report_waiting`（[`super::mark_report_waiting`]）：报告已写好、还没验收的实例。

use super::*;
use std::time::Duration;

/// 2026-11-30T10:00:00+08:00 的 Unix 秒数。
const ACCEPTED: &str = "2026-11-30T10:00:00+08:00";
const ACCEPTED_SECS: u64 = 1_796_004_000;

fn row(address: &str, status: &str, report: Option<&str>) -> OnDuty {
    OnDuty {
        address: address.into(),
        instance: Some(format!("{address}-crew")),
        alias: None,
        staff: Some("be-dev".into()),
        title: None,
        status: Some(status.into()),
        cwd: Some("/w/be".into()),
        task: None,
        report: report.map(str::to_owned),
        branch: None,
        orphan: false,
        interactive: false,
        report_waiting: false,
        doing: None,
        reports_to: None,
        liaisons: Vec::new(),
    }
}

fn brief(rows: Vec<OnDuty>) -> Brief {
    Brief {
        on_duty: rows,
        dispatched_by: None,
        hidden: 0,
    }
}

fn at(secs: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(secs)
}

fn waiting(b: &Brief) -> Vec<(&str, bool)> {
    b.on_duty
        .iter()
        .map(|d| (d.address.as_str(), d.report_waiting))
        .collect()
}

#[test]
fn accepted_constant_matches_its_rfc3339_text() {
    let parsed = chrono::DateTime::parse_from_rfc3339(ACCEPTED).unwrap();
    assert_eq!(parsed.timestamp(), ACCEPTED_SECS as i64);
}

#[test]
fn settled_instance_with_unaccepted_report_is_waiting() {
    let mut b = brief(vec![
        // 没验收过。
        row("t1", "done", Some("/r/t1.md")),
        // 验收后报告又改过（返工后的新报告）。
        row("t2", "idle", Some("/r/t2.md")),
        // 相对路径按实例 cwd 解析。
        row("t3", "done", Some("reports/t3.md")),
        // 验收时间写坏了：当没验收过，宁可多提示。
        row("t4", "done", Some("/r/t4.md")),
    ]);
    mark_report_waiting(
        &mut b,
        |address| match address {
            "t2" => Some(ACCEPTED),
            "t4" => Some("yesterday"),
            _ => None,
        },
        |path| {
            let known = [
                Path::new("/r/t1.md").to_path_buf(),
                Path::new("/r/t2.md").to_path_buf(),
                Path::new("/w/be").join("reports/t3.md"),
                Path::new("/r/t4.md").to_path_buf(),
            ];
            known
                .iter()
                .any(|k| k == path)
                .then(|| at(ACCEPTED_SECS + 1))
        },
    );
    assert_eq!(
        waiting(&b),
        [("t1", true), ("t2", true), ("t3", true), ("t4", true)]
    );
}

#[test]
fn working_blocked_missing_or_accepted_reports_are_not_waiting() {
    let mut b = brief(vec![
        // 还在干活、卡在弹窗：报告可能写了一半，不提示。
        row("t1", "working", Some("/r/x.md")),
        row("t2", "blocked", Some("/r/x.md")),
        // 没有 crew.report label。
        row("t3", "done", None),
        // 报告文件还没写。
        row("t4", "done", Some("/r/missing.md")),
        // 验收之后没再改（同一秒也算已验收：accepted_at 只精确到秒）。
        row("t5", "idle", Some("/r/x.md")),
        // 状态未知。
        OnDuty {
            status: None,
            ..row("t6", "done", Some("/r/x.md"))
        },
    ]);
    mark_report_waiting(
        &mut b,
        |_| Some(ACCEPTED),
        |path| {
            (path == Path::new("/r/x.md")).then(|| at(ACCEPTED_SECS) + Duration::from_millis(900))
        },
    );
    assert!(
        b.on_duty.iter().all(|d| !d.report_waiting),
        "{:?}",
        waiting(&b)
    );
}

#[test]
fn render_marks_waiting_reports_before_the_address() {
    let b = brief(vec![
        OnDuty {
            orphan: true,
            report_waiting: true,
            ..row("t1", "done", Some("/r/t1.md"))
        },
        row("t2", "idle", Some("/r/t2.md")),
    ]);
    assert_eq!(
        b.render(),
        "on duty: 2 (all instances)\n\
         be-dev (t1-crew)  done  /w/be  [orphan]  [report waiting]  t1\n    \
         report /r/t1.md\n\
         be-dev (t2-crew)  idle  /w/be                              t2\n    \
         report /r/t2.md\n"
    );
}
