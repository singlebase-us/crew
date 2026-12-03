//! `crew accept`（PLAN §4.21、§4.22）：解析报告首部、给终端打验收 label，不写文件、不 kill。
//! 终端信息由假 hc 的 `get`（`FAKE_HC_GET_DIR`）提供，调用记录在 `FAKE_HC_LOG`。

mod common;

use common::{RunOutput, Sandbox, write_file};
use std::path::{Path, PathBuf};

const PROFILE: &str = "name = \"fe-dev\"\nagent = \"pi\"\nscope = \"global\"\n";

const PASS_REPORT: &str = "# 报告\n\n结论: PASS\n未验证项: 无\n\n## 改动\n- a.rs\n";

fn setup() -> Sandbox {
    let mut sb = Sandbox::new();
    sb.add_staff("fe-dev", PROFILE);
    let key = crew::infra::project::project_key(sb.repo());
    terminal(
        &mut sb,
        serde_json::json!({ "crew": "1", "crew.staff": "fe-dev", "crew.project": key }),
    );
    sb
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

/// `CREW_HOME` 下全部文件（相对路径，排序）：验收前后相同，说明 crew 什么都没写。
fn crew_files(sb: &Sandbox) -> Vec<PathBuf> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, root, out);
            } else {
                out.push(path.strip_prefix(root).unwrap().to_path_buf());
            }
        }
    }
    let mut out = Vec::new();
    walk(sb.crew_home(), sb.crew_home(), &mut out);
    out.sort();
    out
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
            // 对接人与「在干什么」随任务结束删掉（PLAN §4.33）。
            "crew.liaison=".to_owned(),
            "crew.doing=".to_owned(),
        ]
    );
    assert!(chrono::DateTime::parse_from_rfc3339(&at).is_ok(), "{at}");
    at
}

#[test]
fn accept_pass_labels_without_kill() {
    let sb = setup();
    let report = report(&sb, PASS_REPORT);
    let before = crew_files(&sb);
    let out = accept(&sb, &report, false);
    out.assert_code(0);
    assert!(
        out.stdout.starts_with("accepted t7 (staff fe-dev): PASS\n"),
        "{}",
        out.stdout
    );
    assert!(
        out.stdout.contains("instance t7 left running"),
        "{}",
        out.stdout
    );
    assert!(!out.stdout.contains("NOT PASS"), "{}", out.stdout);
    assert_eq!(crew_files(&sb), before, "crew accept 不写 CREW_HOME");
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
    assert_eq!(
        v,
        serde_json::json!({
            "address": "t7",
            "staff": "fe-dev",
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
                "crew.liaison": "",
                "crew.doing": "",
            },
        })
    );
}

#[test]
fn accept_pass_with_unverified_downgraded_to_issues() {
    let sb = setup();
    let report = report(
        &sb,
        "结论: PASS\n未验证项:\n- 真机走查\n- 原生 Windows\n\n## 改动\n等真机。\n",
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
    // label 照样打了，实例不动。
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
}

#[test]
fn accept_bad_header_refused_before_anything() {
    let sb = setup();
    let report = report(&sb, "# 报告\n\n## 结论\nPASS\n\n## 改动\n做完。\n");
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
    assert!(
        out.stderr
            .contains("label it by hand with hc label <address> crew.staff=<name>"),
        "{}",
        out.stderr
    );
    assert_eq!(hc_calls(&sb), [["get", "t7", "--json"]]);

    // hc 根本不认识这个地址：外部命令失败，退出码 3。
    let out = sb.run(&["accept", "t99", "--report", report.to_str().unwrap()]);
    out.assert_code(3);
}

#[test]
fn accept_label_failure_exits_3_and_rerun_succeeds() {
    let mut sb = setup();
    sb.set_env("FAKE_HC_EXIT", "1");
    sb.set_env("FAKE_HC_EXIT_ON", "label");
    let report = report(&sb, PASS_REPORT);
    let before = crew_files(&sb);
    let out = accept(&sb, &report, false);
    out.assert_code(3);
    assert!(
        out.stderr.contains("labeling terminal t7 failed"),
        "{}",
        out.stderr
    );
    assert_eq!(crew_files(&sb), before);

    // crew 自己什么都没写：hc 恢复后直接重跑即可。
    sb.set_env("FAKE_HC_EXIT", "");
    accept(&sb, &report, false).assert_code(0);
}
