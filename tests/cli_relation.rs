//! `crew report-to` / `crew doing`（PLAN §4.33.2）：改在岗实例的汇报对象与「在干什么」，
//! 只改 hc 标签，`report-to` 另 `hc send` 通知那个实例。

mod common;

use common::Sandbox;
use serde_json::json;

/// t1 是 Commander，t2（senior-x）、t3（fe-x）是员工实例，t4 是没有 crew 标签的普通终端。
fn sandbox() -> Sandbox {
    let mut sb = Sandbox::new();
    sb.set_env(
        "FAKE_HC_LS_REPLY",
        json!({"terminals": [
            {"address": "t1", "name": "boss", "state": "live"},
            {"address": "t2", "name": "senior-x", "state": "live"},
            {"address": "t3", "name": "fe-x", "state": "live"},
            {"address": "t4", "name": "shell", "state": "live"},
        ]})
        .to_string(),
    );
    let dir = sb.root().join("hc-get");
    std::fs::create_dir_all(&dir).unwrap();
    for (address, staff) in [("t2", "senior"), ("t3", "fe-dev")] {
        let info = json!({"address": address, "labels": {"crew": "1", "crew.staff": staff}});
        std::fs::write(dir.join(format!("{address}.json")), info.to_string()).unwrap();
    }
    std::fs::write(dir.join("t4.json"), r#"{"address":"t4"}"#).unwrap();
    sb.set_env("FAKE_HC_GET_DIR", &dir);
    sb
}

fn hc_calls(sb: &Sandbox) -> Vec<Vec<String>> {
    let bytes = std::fs::read(sb.hc_log()).unwrap_or_default();
    let mut calls = vec![Vec::new()];
    for token in String::from_utf8_lossy(&bytes).split('\0') {
        match token {
            "" => {}
            "__CALL__" => calls.push(Vec::new()),
            _ => calls.last_mut().unwrap().push(token.to_owned()),
        }
    }
    calls.pop();
    calls
}

fn call(argv: &[&str]) -> Vec<String> {
    argv.iter().map(|s| (*s).to_owned()).collect()
}

const NOTICE: &str = "crew: from now on you report to senior-x; send reports, questions and blockers there (crew report-to).";

#[test]
fn report_to_sets_the_label_and_tells_the_instance() {
    let sb = sandbox();
    let out = sb.run(&["report-to", "fe-x", "senior-x"]);
    out.assert_code(0);
    assert_eq!(out.stdout, "fe-x (t3): crew.reports_to=senior-x\n");
    assert_eq!(
        hc_calls(&sb),
        [
            call(&["ls", "--json"]),
            call(&["get", "t3", "--json"]),
            // 目标是不是本项目的 Commander（是就存 `^commander`，PLAN §4.33）。
            call(&["get", "t2", "--json"]),
            call(&["label", "t3", "crew.reports_to=senior-x"]),
            call(&["send", "fe-x", NOTICE]),
        ]
    );
}

#[test]
fn report_to_json_shape() {
    let sb = sandbox();
    // 地址也收：存的是那个终端的名字。
    let out = sb.run(&["report-to", "t3", "t2", "--json"]);
    out.assert_code(0);
    assert_eq!(
        out.json(),
        json!({"instance": "fe-x", "address": "t3", "staff": "fe-dev",
               "label": "crew.reports_to", "value": "senior-x", "notified": true})
    );
}

#[test]
fn report_to_refuses_targets_that_are_not_live_or_itself() {
    for (args, needle) in [
        (
            ["report-to", "fe-x", "nobody"],
            "target nobody is not a live hc terminal",
        ),
        (
            ["report-to", "nobody", "senior-x"],
            "instance nobody is not a live hc terminal",
        ),
        (
            ["report-to", "fe-x", "fe-x"],
            "fe-x cannot report to itself",
        ),
        (
            ["report-to", "shell", "senior-x"],
            "terminal t4 has no crew.staff label, so it is not a crew instance",
        ),
    ] {
        let sb = sandbox();
        let out = sb.run(&args);
        out.assert_refused_with_hint();
        assert!(out.stderr.contains(needle), "{args:?}: {}", out.stderr);
        assert!(
            !hc_calls(&sb)
                .iter()
                .any(|c| c[0] == "label" || c[0] == "send"),
            "{args:?}: 拒绝时不改标签、不发消息"
        );
    }
}

/// `hc send` 失败只警告：标签已经改了，hint 给出手动发送的命令。
#[test]
fn report_to_warns_when_the_notice_fails() {
    let mut sb = sandbox();
    sb.set_env("FAKE_HC_EXIT", "3");
    sb.set_env("FAKE_HC_EXIT_ON", "send");
    let out = sb.run(&["report-to", "fe-x", "senior-x", "--json"]);
    out.assert_code(0);
    assert_eq!(out.json()["notified"], false);
    assert!(
        out.stderr.contains(&format!(
            "\nhint: send it yourself: hc send fe-x \"{NOTICE}\""
        )),
        "{}",
        out.stderr
    );
}

#[test]
fn doing_sets_and_removes_the_label() {
    let sb = sandbox();
    let out = sb.run(&["doing", "fe-x", "review\nthe  API", "--json"]);
    out.assert_code(0);
    assert_eq!(
        out.json(),
        json!({"instance": "fe-x", "address": "t3", "staff": "fe-dev",
               "label": "crew.doing", "value": "review the API"})
    );
    let out = sb.run(&["doing", "fe-x", ""]);
    out.assert_code(0);
    assert_eq!(out.stdout, "fe-x (t3): crew.doing removed\n");
    let labels: Vec<Vec<String>> = hc_calls(&sb)
        .into_iter()
        .filter(|c| c[0] == "label")
        .collect();
    assert_eq!(
        labels,
        [
            call(&["label", "t3", "crew.doing=review the API"]),
            call(&["label", "t3", "crew.doing="]),
        ]
    );
}

#[test]
fn doing_refuses_long_text_and_secrets_before_calling_hc() {
    let long = "x".repeat(33);
    // 凭据样本要短于 32 列，否则先被长度上限拒绝、测不到凭据扫描。
    let secret = "token sk-FAKEnotarealsecret0001".to_owned();
    for text in [long.as_str(), secret.as_str()] {
        let sb = sandbox();
        let out = sb.run(&["doing", "fe-x", text]);
        out.assert_code(1);
        assert!(out.stderr.contains("\nhint: "), "{}", out.stderr);
        assert!(
            !out.stderr.contains("sk-FAKE"),
            "不回显凭据：{}",
            out.stderr
        );
        assert!(!sb.hc_log().exists(), "不调 hc");
    }
}

/// 员工会话里 CLI 只读（DESIGN 第 22 条）：员工改自己的 doing 用 MCP `crew_doing`。
#[test]
fn staff_sessions_cannot_change_relations() {
    for args in [
        vec!["report-to", "fe-x", "senior-x"],
        vec!["doing", "fe-x", "x"],
    ] {
        let mut sb = sandbox();
        sb.set_env("HC_TERMINAL_ID", "t3");
        let out = sb.run(&args);
        out.assert_refused_with_hint();
        assert!(
            out.stderr.contains(&format!(
                "crew {} is not allowed in a session of staff fe-dev",
                args[0]
            )),
            "{}",
            out.stderr
        );
        assert!(out.stderr.contains("crew_doing"), "{}", out.stderr);
    }
}

/// 目标是这个实例所在项目的 Commander 终端（没有实例名也一样）：存 `^commander`（PLAN §4.33）。
#[test]
fn report_to_the_commander_stores_the_commander_symbol() {
    let mut sb = sandbox();
    sb.add_staff(
        "boss",
        "name = \"boss\"\nrole = \"commander\"\nagent = \"pi\"\nscope = \"global\"\n",
    );
    let dir = sb.root().join("hc-get");
    for (address, staff) in [("t1", "boss"), ("t3", "fe-dev")] {
        let info = json!({"address": address, "labels": {"crew": "1", "crew.staff": staff, "crew.project": "k"}});
        std::fs::write(dir.join(format!("{address}.json")), info.to_string()).unwrap();
    }
    sb.set_env(
        "FAKE_HC_LS_REPLY",
        json!({"terminals": [
            {"address": "t1", "state": "live"},
            {"address": "t3", "name": "fe-x", "state": "live"},
        ]})
        .to_string(),
    );
    let out = sb.run(&["report-to", "fe-x", "t1", "--json"]);
    out.assert_code(0);
    assert_eq!(out.json()["value"], "^commander");
    assert!(!out.stderr.contains("stored by address"), "{}", out.stderr);
    let calls = hc_calls(&sb);
    assert!(
        calls.contains(&call(&["label", "t3", "crew.reports_to=^commander"])),
        "{calls:?}"
    );
    // 通知里写它现在的地址，实例照着 `hc send`。
    assert!(
        calls.contains(&call(&[
            "send",
            "fe-x",
            "crew: from now on you report to t1; send reports, questions and blockers there (crew report-to)."
        ])),
        "{calls:?}"
    );
}
