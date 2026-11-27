//! `~/.crew/config.toml` 的只读视图：`GET /api/config`（PLAN §4.6）。
//!
//! 网页设置页只展示、不编辑（DESIGN 第 12 条）。`env` / `headers` 的**值**可能是 token，
//! 按 DESIGN 第 13 条「命中凭据不回显原文」只输出键名；这个判断放在库里，`serve` 只序列化。
//!
//! 文件不存在不算错误（`Config::load` 把 NotFound 当默认配置），所以 `exists` 单独给；
//! 解析失败时 `valid: false` 并带上 `Error` 的 `message` 与 `hint`，不再给半截服务器列表。

use crate::config::Config;
use crate::infra::home::CrewHome;
use serde::Serialize;

/// `GET /api/config` 的响应。
#[derive(Debug, Serialize)]
pub struct ConfigView {
    pub path: String,
    pub exists: bool,
    pub valid: bool,
    pub error: Option<Problem>,
    pub servers: Vec<ServerView>,
}

/// 解析失败的原因，字段与 `{error, hint}` 一致（照 `crew::Error`）。
#[derive(Debug, Serialize)]
pub struct Problem {
    pub message: String,
    pub hint: String,
}

/// `[mcp.<name>]` 的一项。`env` / `headers` 只给键名。
#[derive(Debug, Serialize)]
pub struct ServerView {
    pub name: String,
    pub command: Option<String>,
    pub args: Vec<String>,
    pub url: Option<String>,
    pub exposure: Option<String>,
    pub tool_exposure: Vec<ToolExposureView>,
    pub env_keys: Vec<String>,
    pub header_keys: Vec<String>,
}

/// `toolExposure` 的一条（按声明顺序，`*` 模式也在里面）。
#[derive(Debug, Serialize)]
pub struct ToolExposureView {
    pub tool: String,
    pub exposure: String,
}

pub fn view(home: &CrewHome) -> ConfigView {
    let path = home.config_toml();
    let shown = path.display().to_string();
    let exists = path.exists();
    match Config::load(home) {
        Ok(config) => ConfigView {
            path: shown,
            exists,
            valid: true,
            error: None,
            servers: if exists {
                config
                    .mcp
                    .iter()
                    .map(|(name, def)| server(name, def))
                    .collect()
            } else {
                Vec::new()
            },
        },
        Err(err) => ConfigView {
            path: shown,
            exists,
            valid: false,
            error: Some(Problem {
                message: err.message().to_owned(),
                hint: err.hint().to_owned(),
            }),
            servers: Vec::new(),
        },
    }
}

fn server(name: &str, def: &crate::config::mcp::ServerDef) -> ServerView {
    ServerView {
        name: name.to_owned(),
        command: def.command.clone(),
        args: def.args.clone(),
        url: def.url.clone(),
        exposure: def.exposure.clone(),
        tool_exposure: def
            .tool_exposure
            .entries()
            .iter()
            .map(|(tool, exposure)| ToolExposureView {
                tool: tool.clone(),
                exposure: exposure.clone(),
            })
            .collect(),
        env_keys: def.env.keys().cloned().collect(),
        header_keys: def.headers.keys().cloned().collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn home(text: Option<&str>) -> (tempfile::TempDir, CrewHome) {
        let tmp = tempfile::tempdir().unwrap();
        let home = CrewHome::at(tmp.path()).unwrap();
        if let Some(text) = text {
            std::fs::create_dir_all(home.root()).unwrap();
            std::fs::write(home.config_toml(), text).unwrap();
        }
        (tmp, home)
    }

    fn json(view: &ConfigView) -> Value {
        serde_json::to_value(view).unwrap()
    }

    #[test]
    fn missing_file_is_valid_without_servers() {
        let (_tmp, home) = home(None);
        let value = json(&view(&home));
        assert_eq!(value["exists"], Value::Bool(false));
        assert_eq!(value["valid"], Value::Bool(true), "{value}");
        assert_eq!(value["error"], Value::Null);
        assert_eq!(value["servers"], Value::Array(Vec::new()));
        assert!(value["path"].as_str().unwrap().ends_with("config.toml"));
    }

    #[test]
    fn servers_are_listed_without_secret_values() {
        let (_tmp, home) = home(Some(
            "[mcp.kanzo]\n\
             url = \"http://localhost:4242/mcp\"\n\
             exposure = \"direct\"\n\
             [mcp.kanzo.toolExposure]\n\
             \"*\" = \"direct\"\n\
             [mcp.kanzo.headers]\n\
             Authorization = \"Bearer header-secret-value\"\n\
             \n\
             [mcp.local]\n\
             command = \"npx\"\n\
             args = [\"-y\", \"some-mcp\"]\n\
             [mcp.local.env]\n\
             TOKEN = \"env-secret-value\"\n",
        ));
        let value = json(&view(&home));
        assert_eq!(value["exists"], Value::Bool(true));
        assert_eq!(value["valid"], Value::Bool(true), "{value}");
        assert_eq!(value["error"], Value::Null);
        let servers = value["servers"].as_array().unwrap();
        assert_eq!(servers.len(), 2, "{value}");
        // 按名字排序（`BTreeMap`）：kanzo 在 local 前面。
        let kanzo = &servers[0];
        assert_eq!(kanzo["name"], "kanzo");
        assert_eq!(kanzo["command"], Value::Null);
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
        // 硬要求：值永远不出现在响应里（只给键名）。
        let body = value.to_string();
        assert!(!body.contains("env-secret-value"), "{body}");
        assert!(!body.contains("header-secret-value"), "{body}");
    }

    #[test]
    fn invalid_file_reports_message_and_hint() {
        let (_tmp, home) = home(Some("unknown = true\n"));
        let value = json(&view(&home));
        assert_eq!(value["exists"], Value::Bool(true));
        assert_eq!(value["valid"], Value::Bool(false));
        assert_eq!(value["servers"], Value::Array(Vec::new()));
        let message = value["error"]["message"].as_str().unwrap();
        assert!(message.contains("config.toml"), "{message}");
        assert!(
            !value["error"]["hint"].as_str().unwrap().is_empty(),
            "{value}"
        );
    }
}
