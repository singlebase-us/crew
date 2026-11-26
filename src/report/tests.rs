use super::*;
use crate::error::ErrorKind;

fn err(text: &str) -> String {
    let e = parse(text).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::Invalid);
    e.to_string()
}

#[test]
fn pass_with_nothing_unverified_is_pass() {
    let r = parse("# 报告\n\n结论: PASS\n未验证项: 无\n\n## 改动\n").unwrap();
    assert_eq!(r.declared, Conclusion::Pass);
    assert!(r.unverified.is_empty());
    assert_eq!(r.verdict(), Conclusion::Pass);
    assert!(r.is_pass());
}

#[test]
fn full_width_colon_and_bom_accepted() {
    let r = parse("\u{feff}结论：BLOCKED\n未验证项：无\n").unwrap();
    assert_eq!(r.declared, Conclusion::Blocked);
    assert_eq!(r.verdict(), Conclusion::Blocked);
}

#[test]
fn pass_with_unverified_items_counts_as_issues() {
    let r = parse("结论: PASS\n未验证项: 真机未验证\n").unwrap();
    assert_eq!(r.unverified, vec!["真机未验证"]);
    assert_eq!(r.declared, Conclusion::Pass);
    assert_eq!(r.verdict(), Conclusion::Issues);
    assert!(!r.is_pass());

    let r = parse("结论: PASS\n未验证项:\n- 原生 Windows\n  - 测试服走查\n\n## 改动\n- a.rs\n")
        .unwrap();
    assert_eq!(r.unverified, vec!["原生 Windows", "测试服走查"]);
    assert_eq!(r.verdict(), Conclusion::Issues);
}

#[test]
fn issues_and_blocked_stay_as_declared() {
    let r = parse("结论: ISSUES\n未验证项:\n- x\n").unwrap();
    assert_eq!(r.verdict(), Conclusion::Issues);
    let r = parse("结论: BLOCKED\n\n未验证项: y\n").unwrap();
    assert_eq!(r.verdict(), Conclusion::Blocked);
    assert_eq!(Conclusion::Blocked.as_str(), "BLOCKED");
}

#[test]
fn missing_or_misplaced_conclusion_refused() {
    assert!(err("").contains("the report is empty"));
    assert!(err("# 只有标题\n").contains("the report is empty"));
    let e = err("# 报告\n\n## 结论\nPASS\n");
    assert!(e.contains("line 3"), "{e}");
    assert!(e.contains("must start with"), "{e}");
    // 首部只认开头，正文里的同名字段不算。
    assert!(err("改了 a.rs\n结论: PASS\n未验证项: 无\n").contains("line 1"));
}

#[test]
fn unknown_conclusion_refused() {
    for bad in ["结论: pass", "结论: PASS（真机未测）", "结论: OK", "结论:"] {
        let e = err(&format!("{bad}\n未验证项: 无\n"));
        assert!(e.contains("expected PASS, ISSUES or BLOCKED"), "{bad}: {e}");
    }
}

#[test]
fn missing_or_empty_unverified_refused() {
    let e = err("结论: PASS\n## 改动\n");
    assert!(e.contains("line 2"), "{e}");
    assert!(e.contains("must follow the conclusion line"), "{e}");
    assert!(err("结论: PASS\n").contains("must follow"));
    assert!(err("结论: PASS\n未验证项:\n\n- 迟到的列表\n").contains("is empty"));
    assert!(err("结论: PASS\n未验证项: a\n- b\n").contains("not both"));
    let e = err("结论: PASS\n未验证项:\n- a\n- 无\n");
    assert!(e.contains("line 4"), "{e}");
    assert!(err("结论: PASS\n未验证项:\n-\n").contains("must say what"));
}

#[test]
fn error_carries_format_hint() {
    let e = parse("hello\n").unwrap_err();
    assert!(
        e.hint().contains("结论: PASS|ISSUES|BLOCKED"),
        "{}",
        e.hint()
    );
    assert!(e.hint().contains("未验证项: 无"), "{}", e.hint());
}
