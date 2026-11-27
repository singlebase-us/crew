//! `GET /api/config`（PLAN §4.6）：设置页读的 config.toml 视图。
//!
//! 硬要求：`env` / `headers` 的值可能是 token，响应里只能有键名（DESIGN 第 13 条）。

mod common;

use common::Sandbox;
use common::serve::{Response, Serve};
use serde_json::Value;

const STAFF: &str = "agent = \"pi\"\ntitle = \"Tester\"\n";

/// 带一个 secret 的环境变量和一个带 Bearer token 的 header。
const CONFIG: &str = "\
[mcp.kanzo]
url = \"http://localhost:4242/mcp\"
exposure = \"direct\"

[mcp.kanzo.toolExposure]
\"*\" = \"direct\"

[mcp.kanzo.headers]
Authorization = \"Bearer secret-value\"

[mcp.local]
command = \"npx\"
args = [\"-y\", \"some-mcp\"]

[mcp.local.env]
TOKEN = \"env-secret-value\"
";

fn sandbox() -> Sandbox {
    let sb = Sandbox::new();
    sb.add_staff("glob", STAFF);
    sb
}

#[test]
fn config_view_lists_servers_without_secret_values() {
    let sb = sandbox();
    sb.write_crew_file("config.toml", CONFIG);
    let serve = Serve::start(&sb);

    let res = serve.get("/api/config");
    assert_eq!(res.status, 200, "{}", res.body);
    let body = &res.body;
    // 值永远不出现：只有键名。
    assert!(
        !body.contains("secret-value"),
        "响应体里出现了 env / headers 的值：{body}"
    );

    let value: Value = res.json();
    assert_eq!(value["exists"], Value::Bool(true));
    assert_eq!(value["valid"], Value::Bool(true));
    assert_eq!(value["error"], Value::Null);
    assert!(
        value["path"].as_str().unwrap().ends_with("config.toml"),
        "{value}"
    );
    let servers = value["servers"].as_array().unwrap();
    assert_eq!(servers.len(), 2, "{value}");
    let kanzo = &servers[0];
    assert_eq!(kanzo["name"], "kanzo");
    assert_eq!(kanzo["command"], Value::Null);
    assert_eq!(kanzo["args"], Value::Array(Vec::new()));
    assert_eq!(kanzo["url"], "http://localhost:4242/mcp");
    assert_eq!(kanzo["exposure"], "direct");
    assert_eq!(
        kanzo["tool_exposure"],
        serde_json::json!([{ "tool": "*", "exposure": "direct" }])
    );
    assert_eq!(kanzo["env_keys"], Value::Array(Vec::new()));
    assert_eq!(kanzo["header_keys"], serde_json::json!(["Authorization"]));
    let local = &servers[1];
    assert_eq!(local["name"], "local");
    assert_eq!(local["command"], "npx");
    assert_eq!(local["args"], serde_json::json!(["-y", "some-mcp"]));
    assert_eq!(local["url"], Value::Null);
    assert_eq!(local["env_keys"], serde_json::json!(["TOKEN"]));
    assert_eq!(local["header_keys"], Value::Array(Vec::new()));
}

#[test]
fn missing_config_is_reported_without_servers() {
    let sb = sandbox();
    let serve = Serve::start(&sb);

    let value = serve.get_json("/api/config");
    assert_eq!(value["exists"], Value::Bool(false));
    assert_eq!(value["valid"], Value::Bool(true));
    assert_eq!(value["error"], Value::Null);
    assert_eq!(value["servers"], Value::Array(Vec::new()));
}

#[test]
fn broken_config_reports_message_and_hint() {
    let sb = sandbox();
    sb.write_crew_file("config.toml", "unknown = true\n");
    let serve = Serve::start(&sb);

    let value = serve.get_json("/api/config");
    assert_eq!(value["exists"], Value::Bool(true));
    assert_eq!(value["valid"], Value::Bool(false));
    assert_eq!(value["servers"], Value::Array(Vec::new()));
    let message = value["error"]["message"].as_str().unwrap();
    assert!(message.contains("config.toml"), "{value}");
    assert!(
        !value["error"]["hint"].as_str().unwrap().is_empty(),
        "{value}"
    );
}

#[test]
fn config_is_read_only() {
    let sb = sandbox();
    sb.write_crew_file("config.toml", CONFIG);
    let serve = Serve::start(&sb);
    let (host, token) = (serve.host(), serve.token.clone());
    let res: Response = serve.request(
        "PATCH",
        "/api/config",
        &[
            ("Host", &host),
            ("X-Crew-Token", &token),
            ("Content-Length", "0"),
        ],
    );
    assert_eq!(res.status, 405, "{}", res.body);
}

#[test]
fn wrong_token_is_401() {
    let sb = sandbox();
    sb.write_crew_file("config.toml", CONFIG);
    let serve = Serve::start(&sb);
    let host = serve.host();
    serve
        .request(
            "GET",
            "/api/config",
            &[("Host", &host), ("X-Crew-Token", "not-the-token")],
        )
        .assert_rejected(401);
}
