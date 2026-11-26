//! `crew accept`（PLAN §4.21）：解析报告首部、从 `## 交接` 存交接、给终端打验收 label，不 kill。
//! 终端信息由假 hc 的 `get`（`FAKE_HC_GET_DIR`）提供，调用记录在 `FAKE_HC_LOG`。

mod common;

use common::{RunOutput, Sandbox, write_file};
use std::path::{Path, PathBuf};

const PROFILE: &str = "name = \"fe-dev\"\nagent = \"pi\"\nscope = \"global\"\n";

const PASS_REPORT: &str =
    "# 报告\n\n结论: PASS\n未验证项: 无\n\n## 改动\n- a.rs\n\n## 交接\n做完 A，剩 B。\n";

fn setup() -> Sandbox {
    let mut sb = Sandbox::new();
    sb.add_staff("fe-dev", PROFILE);
    let key = key_of(&sb);
    terminal(
        &mut sb,
        serde_json::json!({ "crew": "1", "crew.staff": "fe-dev", "crew.project": key }),
    );
    sb
}

fn key_of(sb: &Sandbox) -> String {
    crew::infra::project::project_key(sb.repo())
}

/// 假 hc 的 `get t7`：cwd 是沙箱仓库，label 由调用方给。
fn terminal(sb: &mut Sandbox, labels: serde_json::Value) {
    let dir = sb.root().join("hc-get");
    let reply = serde_json::json!({
        "address": "t7",
        "name": "fe-dev-repo",
        "cwd": sb.repo().display().to_string(),
        "argv": ["/n/pi"],
        "labels": labels,
    });
    write_file(&dir.join("t7.json"), &reply.to_string());
    sb.set_env("FAKE_HC_GET_DIR", &dir);
}

fn report(sb: &Sandbox, text: &str) -> PathBuf {
    let path = sb.root().join("report.md");
    write_file(&path, text);
    path
}

fn handoff_path(sb: &Sandbox) -> PathBuf {
    sb.crew_home()
        .join("staff/fe-dev/handoffs")
        .join(format!("{}.md", key_of(sb)))
}

fn hc_calls(sb: &Sandbox) -> Vec<Vec<String>> {
    let Ok(raw) = std::fs::read(sb.hc_log()) else {
        return Vec::new();
    };
    let mut calls = vec![Vec::new()];
    for part in raw.split(|b| *b == 0).filter(|p| !p.is_empty()) {
        let s = String::from_utf8(part.to_vec()).unwrap();
        if s == "__CALL__" {
            calls.push(Vec::new());
        } else {
            calls.last_mut().unwrap().push(s);
        }
    }
    calls.pop();
    calls
}

fn accept(sb: &Sandbox, report: &Path, json: bool) -> RunOutput {
    let mut args = vec!["accept", "t7", "--report", report.to_str().unwrap()];
    if json {
        args.push("--json");
    }
    sb.run(&args)
}

/// 两次 hc 调用的完整 argv：`get`，再 `label`（`accepted_at` 取自 hc 日志，单独校验格式）。
fn assert_get_then_label(sb: &Sandbox, report: &Path, verdict: &str) -> String {
    let calls = hc_calls(sb);
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert_eq!(calls[0], ["get", "t7", "--json"]);
    let at = calls[1]
        .get(4)
        .and_then(|a| a.strip_prefix("crew.accepted_at="))
        .unwrap_or_else(|| panic!("{calls:?}"))
        .to_owned();
    assert_eq!(
        calls[1],
        [
            "label".to_owned(),
            "t7".to_owned(),
            format!("crew.report={}", report.display()),
            format!("crew.verdict={verdict}"),
            format!("crew.accepted_at={at}"),
        ]
    );
    assert!(
        crew::launch::accept::parse_accepted_at(&at).is_some(),
        "{at}"
    );
    at
}

#[test]
fn accept_pass_saves_handoff_and_labels_without_kill() {
    let sb = setup();
    let report = report(&sb, PASS_REPORT);
    let out = accept(&sb, &report, false);
    out.assert_code(0);
    assert!(
        out.stdout.starts_with(&format!(
            "accepted t7 (staff fe-dev, project {}): PASS\n",
            key_of(&sb)
        )),
        "{}",
        out.stdout
    );
    assert!(
        out.stdout.contains("instance t7 left running"),
        "{}",
        out.stdout
    );
    assert!(!out.stdout.contains("NOT PASS"), "{}", out.stdout);

    let text = std::fs::read_to_string(handoff_path(&sb)).unwrap();
    assert!(text.ends_with("做完 A，剩 B。\n"), "{text}");
    assert!(!text.contains("a.rs"), "只取 ## 交接 节：{text}");
    // 只有 get 和 label，没有 kill / rm。
    assert_get_then_label(&sb, &report, "PASS");
}

#[test]
fn accept_json_structure() {
    let sb = setup();
    let report = report(&sb, PASS_REPORT);
    let out = accept(&sb, &report, true);
    out.assert_code(0);
    let v = out.json();
    let at = assert_get_then_label(&sb, &report, "PASS");
    let handoff = handoff_path(&sb).display().to_string();
    assert_eq!(
        v,
        serde_json::json!({
            "address": "t7",
            "staff": "fe-dev",
            "project": key_of(&sb),
            "cwd": sb.repo().display().to_string(),
            "report": report.display().to_string(),
            "declared": "PASS",
            "verdict": "PASS",
            "pass": true,
            "unverified": [],
            "accepted_at": at,
            "labels": {
                "crew.report": report.display().to_string(),
                "crew.verdict": "PASS",
                "crew.accepted_at": at,
            },
            "handoff": {
                "project": key_of(&sb),
                "path": handoff,
                "prev": null,
                "chars": 9,
                "written": true,
                "cleared": false,
                "rotated": false,
            },
        })
    );
}

#[test]
fn accept_pass_with_unverified_downgraded_to_issues() {
    let sb = setup();
    let report = report(
        &sb,
        "结论: PASS\n未验证项:\n- 真机走查\n- 原生 Windows\n\n## 交接\n等真机。\n",
    );
    let out = accept(&sb, &report, false);
    out.assert_refused_with_hint();
    assert!(
        out.stdout
            .contains("): ISSUES (NOT PASS, do not merge as PASS)\n"),
        "{}",
        out.stdout
    );
    assert!(
        out.stdout.contains("unverified: 真机走查\n"),
        "{}",
        out.stdout
    );
    assert!(
        out.stderr.contains(
            "the report says PASS but lists 2 unverified item(s), so the verdict is ISSUES"
        ),
        "{}",
        out.stderr
    );
    // 交接和 label 照样写了，实例不动。
    assert!(
        std::fs::read_to_string(handoff_path(&sb))
            .unwrap()
            .contains("等真机。")
    );
    assert_get_then_label(&sb, &report, "ISSUES");

    let out = accept(&sb, &report, true);
    out.assert_code(1);
    let v = out.json();
    assert_eq!(v["declared"], "PASS");
    assert_eq!(v["verdict"], "ISSUES");
    assert_eq!(v["pass"], false);
    assert_eq!(
        v["unverified"],
        serde_json::json!(["真机走查", "原生 Windows"])
    );
    assert_eq!(v["handoff"]["rotated"], true);
}

#[test]
fn accept_bad_header_refused_before_anything() {
    let sb = setup();
    let report = report(&sb, "# 报告\n\n## 结论\nPASS\n\n## 交接\n做完。\n");
    let out = accept(&sb, &report, false);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains("report header: line 3"),
        "{}",
        out.stderr
    );
    assert!(
        out.stderr.contains("hint: start the report with two lines"),
        "{}",
        out.stderr
    );
    assert_eq!(out.stdout, "");
    assert!(!handoff_path(&sb).exists());
    assert_eq!(hc_calls(&sb), Vec::<Vec<String>>::new());
}

#[test]
fn accept_without_handoff_section_refused() {
    let sb = setup();
    // 没有任何二级标题时 crew handoff 会取全文；crew accept 要求显式的 ## 交接 节。
    for text in [
        "结论: PASS\n未验证项: 无\n\n## 改动\n- a.rs\n",
        "结论: PASS\n未验证项: 无\n\n全文都是正文。\n",
        "结论: PASS\n未验证项: 无\n\n```md\n## 交接\n围栏里的不算\n```\n",
    ] {
        let report = report(&sb, text);
        let out = accept(&sb, &report, false);
        out.assert_refused_with_hint();
        assert!(
            out.stderr.contains("the report has no ## 交接 section"),
            "{text}: {}",
            out.stderr
        );
        assert!(
            out.stderr.contains("write - none under it"),
            "{}",
            out.stderr
        );
    }
    assert!(!handoff_path(&sb).exists());
    assert_eq!(hc_calls(&sb), Vec::<Vec<String>>::new());
}

#[test]
fn accept_missing_staff_label_refused() {
    let mut sb = setup();
    terminal(&mut sb, serde_json::json!({ "crew": "1" }));
    let report = report(&sb, PASS_REPORT);
    let out = accept(&sb, &report, false);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains("terminal t7 has no crew.staff label"),
        "{}",
        out.stderr
    );
    assert!(!handoff_path(&sb).exists());
    assert_eq!(hc_calls(&sb), [["get", "t7", "--json"]]);

    // hc 根本不认识这个地址：外部命令失败，退出码 3。
    let out = sb.run(&["accept", "t99", "--report", report.to_str().unwrap()]);
    out.assert_code(3);
    assert!(!handoff_path(&sb).exists());
}

#[test]
fn accept_project_label_mismatch_refused() {
    let mut sb = setup();
    terminal(
        &mut sb,
        serde_json::json!({ "crew.staff": "fe-dev", "crew.project": "other-key" }),
    );
    let report = report(&sb, PASS_REPORT);
    let out = accept(&sb, &report, false);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains("was started for project other-key"),
        "{}",
        out.stderr
    );
    assert!(!handoff_path(&sb).exists());
}

#[test]
fn accept_label_failure_reports_saved_handoff() {
    let mut sb = setup();
    sb.set_env("FAKE_HC_EXIT", "1");
    sb.set_env("FAKE_HC_EXIT_ON", "label");
    let report = report(&sb, PASS_REPORT);
    let out = accept(&sb, &report, false);
    out.assert_code(3);
    assert!(
        out.stderr
            .contains("the handoff for staff fe-dev was saved, but labeling terminal t7 failed"),
        "{}",
        out.stderr
    );
    assert!(handoff_path(&sb).is_file());
}
