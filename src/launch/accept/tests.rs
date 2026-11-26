use super::*;
use crate::error::ErrorKind;

fn info(labels: serde_json::Value, cwd: Option<&str>) -> TerminalInfo {
    serde_json::from_value(serde_json::json!({
        "address": "t3",
        "cwd": cwd,
        "labels": labels,
    }))
    .unwrap()
}

#[test]
fn target_takes_staff_from_label_and_cwd() {
    let t = target(&info(
        serde_json::json!({ "crew.staff": "fe-dev" }),
        Some("/w/repo"),
    ))
    .unwrap();
    assert_eq!(t.address, "t3");
    assert_eq!(t.staff.as_str(), "fe-dev");
    assert_eq!(t.cwd, PathBuf::from("/w/repo"));
}

#[test]
fn target_without_staff_label_is_invalid() {
    for labels in [
        serde_json::json!({ "crew": "1" }),
        serde_json::json!({ "crew.staff": "" }),
        serde_json::Value::Null,
    ] {
        let err = target(&info(labels, Some("/w"))).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Invalid);
        assert!(err.to_string().contains("has no crew.staff label"), "{err}");
    }
}

#[test]
fn target_with_bad_staff_name_or_no_cwd_errors() {
    let err = target(&info(
        serde_json::json!({ "crew.staff": "../x" }),
        Some("/w"),
    ))
    .unwrap_err();
    assert!(err.to_string().contains("label crew.staff"), "{err}");

    let err = target(&info(serde_json::json!({ "crew.staff": "fe-dev" }), None)).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::External);
}

#[test]
fn check_report_requires_handoff_section() {
    let path = Path::new("/r.md");
    let ok = check_report("结论: PASS\n未验证项: 无\n\n## 交接\n- 无\n", path).unwrap();
    assert!(ok.is_pass());
    let err = check_report("结论: PASS\n未验证项: 无\n\n正文。\n", path).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Invalid);
    assert!(err.to_string().starts_with("/r.md: "), "{err}");
}

#[test]
fn accepted_at_is_rfc3339_to_the_second() {
    let now = now_rfc3339();
    let parsed = parse_accepted_at(&now).unwrap();
    assert_eq!(parsed.nanosecond(), 0);
    assert_eq!(parsed.to_rfc3339(), now);
    assert!(parse_accepted_at("yesterday").is_none());
}
