//! 员工会话里 CLI 只读、`role` 字段（DESIGN 第 22 条）：身份看上岗终端的 hc label `crew.staff`，
//! `CREW_STAFF` 只作提示；`commander` 的会话不受限。

mod common;

use common::{RunOutput, Sandbox, toml_str, write_file};
use std::path::Path;

const FE_DEV: &str = "name = \"fe-dev\"\nagent = \"pi\"\nscope = \"global\"\n";
const BE_DEV: &str = "name = \"be-dev\"\nagent = \"codex\"\nscope = \"global\"\n";
const BOSS: &str =
    "name = \"boss\"\nrole = \"commander\"\nagent = \"claude\"\nscope = \"global\"\n";

fn sandbox() -> Sandbox {
    let sb = Sandbox::new();
    sb.add_staff("fe-dev", FE_DEV);
    sb.add_staff("be-dev", BE_DEV);
    sb.add_staff("boss", BOSS);
    sb
}

fn memory_toml(sb: &Sandbox, staff: &str) -> String {
    std::fs::read_to_string(sb.crew_home().join(format!("staff/{staff}/memory.toml")))
        .unwrap_or_default()
}

/// 让 crew 认为自己在终端 t5 里：`HC_TERMINAL_ID=t5`，假 hc 的 `get t5` 返回 crew 打的 label，
/// argv 是 `crew run` 的 env 包装（`CREW_HOME=<crew_home>`）。
fn in_terminal(sb: &mut Sandbox, staff: &str, crew_home: &Path) {
    let dir = sb.root().join("hc-get");
    let reply = serde_json::json!({
        "address": "t5",
        "argv": [
            "/usr/bin/env",
            "PATH=/usr/bin",
            format!("CREW_HOME={}", crew_home.display()),
            format!("CREW_STAFF={staff}"),
            "/n/pi",
        ],
        "labels": { "crew": "1", "crew.staff": staff },
    });
    write_file(&dir.join("t5.json"), &reply.to_string());
    sb.set_env("FAKE_HC_GET_DIR", &dir);
    sb.set_env("HC_TERMINAL_ID", "t5");
}

fn assert_read_only_refusal(out: &RunOutput, command: &str) {
    out.assert_refused_with_hint();
    assert!(
        out.stderr
            .contains(&format!("crew {command} is not allowed")),
        "{command}: {}",
        out.stderr
    );
    assert!(out.stderr.contains("crew_mem_add"), "{}", out.stderr);
    assert_eq!(out.stdout, "");
}

#[test]
fn staff_session_mem_write_on_other_refused() {
    let mut sb = sandbox();
    sb.set_env("CREW_STAFF", "fe-dev");
    for (args, command) in [
        (
            vec!["mem", "be-dev", "add", "--title", "替别人记", "替别人记"],
            "mem add",
        ),
        (
            vec![
                "mem",
                "fe-dev",
                "add",
                "--title",
                "自己的也走 MCP",
                "自己的也走 MCP",
            ],
            "mem add",
        ),
        (vec!["mem", "be-dev", "update", "0001", "x"], "mem update"),
        (vec!["mem", "be-dev", "retire", "0001"], "mem retire"),
        (vec!["mem", "be-dev", "undo"], "mem undo"),
    ] {
        assert_read_only_refusal(&sb.run(&args), command);
    }
    assert_eq!(memory_toml(&sb, "be-dev"), "");
    assert_eq!(memory_toml(&sb, "fe-dev"), "");
    // 读命令照常。
    sb.run(&["mem", "be-dev", "list", "--json"]).assert_code(0);
    sb.run(&["mem", "be-dev", "log"]).assert_code(0);
    sb.run(&["staff", "--json"]).assert_code(0);
    sb.run(&["lint"]).assert_code(0);
}

#[test]
fn staff_session_refused_without_crew_staff() {
    let mut sb = sandbox();
    let home = sb.crew_home().to_path_buf();
    // 相当于 `env -u CREW_STAFF crew …`：只剩终端 label。
    in_terminal(&mut sb, "fe-dev", &home);
    assert_read_only_refusal(
        &sb.run(&["mem", "be-dev", "add", "--title", "替别人记", "替别人记"]),
        "mem add",
    );
    // 把 CREW_STAFF 改成 Commander 的名字也没用：label 为准。
    sb.set_env("CREW_STAFF", "boss");
    assert_read_only_refusal(
        &sb.run(&["mem", "be-dev", "add", "--title", "冒充", "冒充"]),
        "mem add",
    );
    assert_eq!(memory_toml(&sb, "be-dev"), "");

    let task = sb.root().join("task.md");
    write_file(&task, "做 A\n");
    let task = task.to_str().unwrap().to_owned();
    for (args, command) in [
        (
            vec!["hire", "qa", "--agent", "pi", "--scope", "global"],
            "hire",
        ),
        (vec!["handoff", "be-dev", "--from", &task], "handoff"),
        (vec!["run", "be-dev", "--task", &task, "--dry-run"], "run"),
        (vec!["revive", "t9"], "revive"),
        (vec!["serve", "--no-open"], "serve"),
    ] {
        assert_read_only_refusal(&sb.run(&args), command);
    }
    assert!(!sb.crew_home().join("staff/qa").exists());
}

#[test]
fn terminal_of_other_crew_home_is_not_a_session() {
    let mut sb = sandbox();
    // 员工用临时数据目录做隔离验证：它的终端属于另一份数据，这里按人处理。
    in_terminal(&mut sb, "fe-dev", Path::new("/home/u/.crew"));
    sb.run(&[
        "mem",
        "be-dev",
        "add",
        "--title",
        "隔离验证里写",
        "隔离验证里写",
    ])
    .assert_code(0);
    assert!(memory_toml(&sb, "be-dev").contains("隔离验证里写"));
}

#[test]
fn commander_session_writes_other_staff() {
    let mut sb = sandbox();
    let home = sb.crew_home().to_path_buf();
    in_terminal(&mut sb, "boss", &home);
    sb.set_env("CREW_STAFF", "boss");
    sb.run(&[
        "mem",
        "be-dev",
        "add",
        "--title",
        "Commander 记的",
        "Commander 记的",
    ])
    .assert_code(0);
    let rows = sb.run(&["mem", "be-dev", "log", "--json"]).json();
    assert_eq!(rows.as_array().unwrap().last().unwrap()["by"], "boss");
    let task = sb.root().join("task.md");
    write_file(&task, "做 A\n");
    sb.run(&["handoff", "be-dev", "--from", task.to_str().unwrap()])
        .assert_code(0);
}

#[test]
fn staff_session_mcp_serves_only_itself() {
    let mut sb = sandbox();
    let home = sb.crew_home().to_path_buf();
    in_terminal(&mut sb, "fe-dev", &home);
    let out = sb.run(&["mcp", "--staff", "be-dev"]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains("crew mcp --staff be-dev"),
        "{}",
        out.stderr
    );
    assert_eq!(out.stdout, "");
}

#[test]
fn role_defaults_to_staff_and_lint_rejects_unknown() {
    let sb = sandbox();
    let fe = sb.run(&["staff", "fe-dev", "--json"]).json();
    assert_eq!(fe["role"], "staff");
    let boss = sb.run(&["staff", "boss", "--json"]).json();
    assert_eq!(boss["role"], "commander");
    let list = sb.run(&["staff", "--json"]).json();
    let roles: Vec<_> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (r["name"].as_str().unwrap(), r["role"].as_str().unwrap()))
        .collect();
    assert_eq!(
        roles,
        [
            ("be-dev", "staff"),
            ("boss", "commander"),
            ("fe-dev", "staff")
        ]
    );

    sb.add_staff(
        "bad",
        &format!(
            "name = \"bad\"\nrole = {}\nagent = \"pi\"\nscope = \"global\"\n",
            toml_str("admin")
        ),
    );
    let out = sb.run(&["lint", "--json"]);
    out.assert_code(1);
    let findings = out.json();
    let text = findings.to_string();
    assert!(
        text.contains("staff/bad/profile.toml")
            && text.contains("line 2")
            && text.contains("expected `commander` or `staff`"),
        "{text}"
    );
}
