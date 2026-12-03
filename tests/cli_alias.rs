//! `crew alias`（PLAN §4.8）：把显示名写进 hc 的 `crew.alias` label，实例名与地址不动。
//! 终端信息由假 hc 的 `get`（`FAKE_HC_GET_DIR`）提供，调用记录在 `FAKE_HC_LOG`。

mod common;

use common::{Sandbox, write_file};

/// 假 hc 的 `get t7`：终端存在，没有 label。
fn terminal(sb: &mut Sandbox) {
    let dir = sb.root().join("hc-get");
    let reply = serde_json::json!({
        "address": "t7",
        "name": "fe-dev-repo",
        "argv": ["/n/pi"],
        "labels": { "crew": "1", "crew.staff": "fe-dev" },
    });
    write_file(&dir.join("t7.json"), &reply.to_string());
    sb.set_env("FAKE_HC_GET_DIR", &dir);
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

fn setup() -> Sandbox {
    let mut sb = Sandbox::new();
    terminal(&mut sb);
    sb
}

#[test]
fn alias_writes_the_label_after_checking_the_terminal() {
    let sb = setup();
    let out = sb.run(&["alias", "t7", "构建日志"]);
    out.assert_code(0);
    assert_eq!(out.stdout, "aliased instance t7 as 构建日志\n");
    assert_eq!(
        hc_calls(&sb),
        [
            vec!["get", "t7", "--json"],
            vec!["label", "t7", "crew.alias=构建日志"]
        ],
        "先确认终端存在，再只写 crew.alias"
    );
}

#[test]
fn alias_trims_the_name_and_prints_json() {
    let sb = setup();
    let out = sb.run(&["alias", "t7", "  构建日志  ", "--json"]);
    out.assert_code(0);
    assert_eq!(
        out.json(),
        serde_json::json!({ "address": "t7", "alias": "构建日志" })
    );
    assert_eq!(
        hc_calls(&sb),
        [
            vec!["get", "t7", "--json"],
            vec!["label", "t7", "crew.alias=构建日志"]
        ]
    );
}

#[test]
fn alias_clear_drops_the_label() {
    let sb = setup();
    let out = sb.run(&["alias", "t7", "--clear", "--json"]);
    out.assert_code(0);
    assert_eq!(
        out.json(),
        serde_json::json!({ "address": "t7", "alias": null })
    );
    assert_eq!(
        hc_calls(&sb),
        [
            vec!["get", "t7", "--json"],
            vec!["label", "t7", "crew.alias="]
        ],
        "空值是摘 label"
    );
    let out = sb.run(&["alias", "t7", "--clear"]);
    out.assert_code(0);
    assert_eq!(out.stdout, "instance t7 shows its instance name again\n");
}

#[test]
fn alias_without_a_name_or_clear_is_a_usage_error() {
    let sb = setup();
    let out = sb.run(&["alias", "t7"]);
    out.assert_code(2);
    assert!(
        out.stderr
            .contains("crew alias needs a display name or --clear"),
        "{}",
        out.stderr
    );
    assert!(out.stderr.contains("\nhint: "), "{}", out.stderr);
    assert_eq!(hc_calls(&sb), Vec::<Vec<String>>::new(), "不碰 hc");
}

#[test]
fn alias_with_both_a_name_and_clear_is_refused() {
    let sb = setup();
    let out = sb.run(&["alias", "t7", "构建日志", "--clear"]);
    out.assert_code(2);
    assert!(
        out.stderr
            .contains("crew alias takes either a name or --clear, not both"),
        "{}",
        out.stderr
    );
    assert_eq!(hc_calls(&sb), Vec::<Vec<String>>::new());
}

#[test]
fn alias_too_long_is_refused_with_the_limit_in_the_hint() {
    let sb = setup();
    let long = "名".repeat(41);
    let out = sb.run(&["alias", "t7", &long]);
    out.assert_refused_with_hint();
    assert!(out.stderr.contains("the limit is 40"), "{}", out.stderr);
    assert!(
        out.stderr.contains("at most 40 characters"),
        "{}",
        out.stderr
    );
    assert_eq!(hc_calls(&sb), Vec::<Vec<String>>::new());
}

#[test]
fn alias_with_a_control_character_is_refused() {
    let sb = setup();
    let out = sb.run(&["alias", "t7", "a\tb"]);
    out.assert_refused_with_hint();
    assert!(out.stderr.contains("control character"), "{}", out.stderr);
    assert_eq!(hc_calls(&sb), Vec::<Vec<String>>::new());
}

#[test]
fn alias_that_looks_like_a_secret_is_refused_without_echoing_it() {
    let sb = setup();
    let out = sb.run(&["alias", "t7", "api_key=abcdefgh1234"]);
    out.assert_refused_with_hint();
    assert!(
        !out.stderr.contains("abcdefgh1234") && !out.stdout.contains("abcdefgh1234"),
        "不回显可能的值：{}",
        out.stderr
    );
    assert_eq!(hc_calls(&sb), Vec::<Vec<String>>::new());
}

#[test]
fn alias_of_an_unknown_terminal_exits_1_with_the_hc_hint() {
    // 真实 hc 的 `get` 打 `{"error":{"kind":"not_found",…}}`（0.1.21 在 stderr）：按 404 那一类处理。
    let mut sb = setup();
    sb.set_env(
        "FAKE_HC_JSON_ERROR",
        r#"{"kind":"not_found","message":"no terminal \"t99\"","hint":"see `hc ls --all`"}"#,
    );
    sb.set_env("FAKE_HC_EXIT_ON", "get");
    let out = sb.run(&["alias", "t99", "构建日志"]);
    out.assert_code(1);
    assert!(out.stderr.contains("no terminal"), "{}", out.stderr);
    assert!(out.stderr.contains("see `hc ls --all`"), "{}", out.stderr);
    assert_eq!(
        hc_calls(&sb),
        [vec!["get", "t99", "--json"]],
        "终端不存在时不写 label"
    );
}

#[test]
fn alias_maps_an_hc_failure_to_exit_3() {
    // 没有 JSON 错误体（core 起不来之类）：外部命令失败，退出码 3，同样不写 label。
    let mut sb = setup();
    sb.set_env("FAKE_HC_EXIT", "4");
    let out = sb.run(&["alias", "t7", "构建日志"]);
    out.assert_code(3);
    assert_eq!(
        hc_calls(&sb),
        [vec!["get", "t7", "--json"]],
        "读不到终端时不写 label"
    );
}
