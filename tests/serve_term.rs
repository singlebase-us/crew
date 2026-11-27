//! 终端查看（PLAN §4.23）：M0 只读快照 `GET /api/terminals/<addr>/screen`。
//!
//! 用假的 `hc`（`tests/fixtures/fake_hc.rs`）跑，不改真实数据。

mod common;

use common::Sandbox;
use common::serve::Serve;

fn sandbox() -> Sandbox {
    Sandbox::new()
}

#[test]
fn screen_returns_the_hc_read_json() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let body = serve.get_json("/api/terminals/t1/screen");
    assert_eq!(body["complete"], true, "{body}");
    assert_eq!(body["how"], "screen", "{body}");
    assert_eq!(body["text"], "$ fake screen\r\n", "{body}");
}

#[test]
fn screen_keeps_remote_addresses_whole() {
    let sb = sandbox();
    let mut sb = sb;
    sb.set_env(
        "FAKE_HC_READ_REPLY",
        r#"{"complete":false,"how":"tail","text":"wsl"}"#,
    );
    let serve = Serve::start(&sb);
    let body = serve.get_json("/api/terminals/wsl/t67/screen");
    assert_eq!(body["how"], "tail", "{body}");
}

#[test]
fn screen_rejects_other_methods() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    // 写请求要先过同源校验（PLAN §4.7），所以用浏览器那种形状的请求才走到路由里的 405。
    let res = serve.write(
        "POST",
        "/api/terminals/t1/screen",
        &serde_json::json!({}),
        None,
    );
    res.assert_rejected(405);
    assert!(res.body.contains("hint"), "拒绝路径要带 hint：{}", res.body);
}

#[test]
fn screen_unknown_terminal_is_404_with_the_hc_hint() {
    let mut sb = sandbox();
    // 真实 hc 把错误当 JSON 打到 stdout 并以 3 退出。
    sb.set_env(
        "FAKE_HC_READ_ERROR",
        r#"{"kind":"not_found","message":"no terminal \"t404\"","hint":"see `hc ls --all`"}"#,
    );
    let serve = Serve::start(&sb);
    let res = serve.get("/api/terminals/t404/screen");
    assert_eq!(res.status, 404, "{}", res.body);
    let body = res.json();
    assert!(
        body["hint"]
            .as_str()
            .is_some_and(|h| h.contains("hc ls --all")),
        "要用 hc 给的 hint：{body}"
    );
}

#[test]
fn screen_path_is_not_405_for_other_paths() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    // 未登记的子路径仍是 404（带 hint），不是「方法不对」。
    let res = serve.get("/api/terminals/t1/guess");
    assert_eq!(res.status, 404, "{}", res.body);
}
