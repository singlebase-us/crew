//! `crew lint` 关于交接的两条提示（note 级别，不改退出码和 stdout）：交接里提到的分支已不存在；
//! 在岗实例最近一次验收（label `crew.accepted_at`）之后没有存交接。

mod common;

use common::{RunOutput, Sandbox, write_file};
use std::path::{Path, PathBuf};

const PROFILE: &str = "name = \"fe-dev\"\nagent = \"pi\"\nscope = \"global\"\n";

fn setup() -> Sandbox {
    let sb = Sandbox::new();
    sb.add_staff("fe-dev", PROFILE);
    sb.commit_all("init");
    sb
}

fn key_of(sb: &Sandbox) -> String {
    crew::infra::project::project_key(sb.repo())
}

fn handoff_path(sb: &Sandbox) -> PathBuf {
    sb.crew_home()
        .join("staff/fe-dev/handoffs")
        .join(format!("{}.md", key_of(sb)))
}

fn save_handoff(sb: &Sandbox, text: &str) {
    let src = sb.root().join("note.md");
    write_file(&src, text);
    sb.run(&["handoff", "fe-dev", "--from", src.to_str().unwrap()])
        .assert_code(0);
}

/// 假 hc：`ls` 列出 t7，`get t7` 给出这些 label。
fn live_instance(sb: &mut Sandbox, accepted_at: &str, report: &Path) {
    live_instance_argv(sb, accepted_at, report, serde_json::json!([]));
}

/// 同 [`live_instance`]，`argv` 是 `hc get` 里终端的启动命令。
fn live_instance_argv(sb: &mut Sandbox, accepted_at: &str, report: &Path, argv: serde_json::Value) {
    sb.set_env(
        "FAKE_HC_LS_REPLY",
        serde_json::json!({ "terminals": [{ "address": "t7", "name": "fe-dev-repo" }] })
            .to_string(),
    );
    let dir = sb.root().join("hc-get");
    let reply = serde_json::json!({
        "address": "t7",
        "argv": argv,
        "cwd": sb.repo().display().to_string(),
        "labels": {
            "crew": "1",
            "crew.staff": "fe-dev",
            "crew.project": key_of(sb),
            "crew.report": report.display().to_string(),
            "crew.accepted_at": accepted_at,
        },
    });
    write_file(&dir.join("t7.json"), &reply.to_string());
    sb.set_env("FAKE_HC_GET_DIR", &dir);
}

fn lint_notes(sb: &Sandbox) -> RunOutput {
    let out = sb.run(&["lint"]);
    out.assert_code(0);
    assert_eq!(out.stdout, "lint ok\n", "提示不该改 stdout\n{}", out.stderr);
    out
}

#[test]
fn hints_handoff_branch_that_no_longer_exists() {
    let sb = setup();
    save_handoff(
        &sb,
        "## 交接\n分支 `main` 上做完 A；分支 `gone-branch` 已合并删除；branch: feat/kept。\n",
    );
    sb.git(sb.repo(), &["branch", "feat/kept"]);
    let out = lint_notes(&sb);
    let path = format!("staff/fe-dev/handoffs/{}.md", key_of(&sb));
    assert!(
        out.stderr.contains(&format!(
            "note: {path}: the handoff mentions branch gone-branch, which no longer exists in {}",
            sb.repo().display()
        )),
        "{}",
        out.stderr
    );
    assert!(out.stderr.contains("; hint: "), "{}", out.stderr);
    assert_eq!(out.stderr.matches("note: ").count(), 1, "{}", out.stderr);

    // 分支都在：没有提示。
    save_handoff(&sb, "## 交接\n分支 `main`，branch: feat/kept。\n");
    assert_eq!(lint_notes(&sb).stderr, "");
}

#[test]
fn hints_accepted_instance_without_handoff() {
    let mut sb = setup();
    let report = sb.root().join("report.md");
    write_file(&report, "结论: PASS\n未验证项: 无\n\n## 交接\n做完 A。\n");
    live_instance(&mut sb, "2026-11-26T10:00:00+08:00", &report);

    // 验收过、但交接文件不存在。
    let out = lint_notes(&sb);
    assert!(
        out.stderr.contains(&format!(
            "instance t7 of staff fe-dev was accepted at 2026-11-26T10:00:00+08:00, but no handoff was saved for project {}",
            key_of(&sb)
        )),
        "{}",
        out.stderr
    );
    assert!(
        out.stderr
            .contains(&format!("crew accept t7 --report {}", report.display())),
        "{}",
        out.stderr
    );

    // 交接晚于验收时间：没有提示。
    save_handoff(&sb, "## 交接\n做完 A。\n");
    assert!(handoff_path(&sb).is_file());
    assert_eq!(lint_notes(&sb).stderr, "");

    // 交接早于验收时间（验收之后没再存）：提示。
    live_instance(&mut sb, "2999-01-01T00:00:00+00:00", &report);
    assert!(
        lint_notes(&sb).stderr.contains("but no handoff was saved"),
        "交接早于验收时间"
    );
}

#[test]
fn accepted_with_cleared_handoff_is_not_hinted() {
    let mut sb = setup();
    let report = sb.root().join("report.md");
    write_file(&report, "结论: PASS\n未验证项: 无\n\n## 交接\n- 无\n");
    live_instance(&mut sb, "2026-11-26T10:00:00+08:00", &report);
    assert_eq!(lint_notes(&sb).stderr, "");
}

#[test]
fn hc_failure_does_not_break_lint() {
    let mut sb = setup();
    sb.set_env("FAKE_HC_EXIT", "1");
    assert_eq!(lint_notes(&sb).stderr, "");
}

#[test]
fn instances_of_another_crew_home_are_not_hinted() {
    let mut sb = setup();
    let report = sb.root().join("report.md");
    write_file(&report, "结论: PASS\n未验证项: 无\n\n## 交接\n做完 A。\n");
    let at = "2026-11-26T10:00:00+08:00";
    let other = sb.root().join("other-crew-home");
    std::fs::create_dir_all(&other).unwrap();

    // env 包装里的 CREW_HOME 是别的数据目录：不提示。
    let wrapped = |home: &Path| {
        serde_json::json!([
            "/usr/bin/env",
            format!("CREW_HOME={}", home.display()),
            "CREW_STAFF=fe-dev",
            "/n/pi"
        ])
    };
    live_instance_argv(&mut sb, at, &report, wrapped(&other));
    assert_eq!(lint_notes(&sb).stderr, "", "别的 CREW_HOME");

    // 同一个数据目录：照常提示。
    let mine = wrapped(sb.crew_home());
    live_instance_argv(&mut sb, at, &report, mine);
    assert!(
        lint_notes(&sb).stderr.contains("but no handoff was saved"),
        "本 CREW_HOME 的实例要提示"
    );

    // 没有 env 包装、员工不在本数据目录：不提示。
    std::fs::rename(
        sb.crew_home().join("staff/fe-dev"),
        sb.root().join("fe-dev-elsewhere"),
    )
    .unwrap();
    live_instance(&mut sb, at, &report);
    assert_eq!(lint_notes(&sb).stderr, "", "员工不在本数据目录");
}
