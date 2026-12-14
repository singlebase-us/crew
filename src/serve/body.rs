//! 请求一侧：已通过校验的请求、各接口的 JSON 请求体，以及请求体、`If-Match`、日期、查询参数的解析。

use crate::error::{Error, Result};
use crate::staff::profile::{Agent, Effort, Scope};
use crate::staff::template::ProfileTemplate;
use serde::Deserialize;
use serde::de::DeserializeOwned;

/// 一个已通过安全校验的请求。
pub(super) struct Req<'a> {
    pub(super) method: tiny_http::Method,
    pub(super) path: &'a str,
    pub(super) query: &'a str,
    pub(super) if_match: Option<String>,
    pub(super) body: &'a [u8],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TextBody {
    pub(super) text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BaseBody {
    pub(super) base: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ConfirmBody {
    pub(super) confirm: String,
}

/// `POST /api/staff/<old>/rename`：新员工名（PLAN §4.28）。
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RenameBody {
    pub(super) name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct UndoBody {
    #[serde(default)]
    pub(super) op: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct UpdateMemoryBody {
    #[serde(default)]
    pub(super) text: Option<String>,
    #[serde(default)]
    pub(super) title: Option<String>,
    #[serde(default)]
    pub(super) project: Option<String>,
    #[serde(default)]
    pub(super) until: Option<String>,
    pub(super) base: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct NewMemoryBody {
    pub(super) title: String,
    pub(super) text: String,
    #[serde(default)]
    pub(super) project: Option<String>,
    #[serde(default)]
    pub(super) until: Option<String>,
    #[serde(default)]
    pub(super) source: Option<String>,
    #[serde(default)]
    pub(super) pinned: bool,
    #[serde(default)]
    pub(super) not_same_as: Vec<String>,
}

/// `POST /api/terminals`（PLAN §4.26 WB1）：只有起点目录。没有程序、参数、环境变量的字段，
/// 带了就 400（`deny_unknown_fields`），所以这条路起不了员工、也派不了活。
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ShellBody {
    #[serde(default)]
    pub(super) cwd: Option<String>,
}

/// `POST /api/hc/install`、`POST /api/update`（PLAN §4.37.3、§4.41.6）：必须是 `{}`，带任何字段都 400（`deny_unknown_fields`）。
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct EmptyBody {}

/// `POST /api/terminals/<addr>/seen`（PLAN §4.23 第 18 项）：人看过的轮次，必填。
/// 能不能写、往不往上写由库判断（[`crate::hc::instances::seen_from_page`]）。
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct SeenBody {
    pub(super) turn: u64,
}

/// `POST /api/terminals/<addr>/alias`（PLAN §4.8）：只接显示名，`null` 或省了就是恢复默认。
/// 校验（长度、控制字符、凭据）在库（[`crate::hc::instances::alias`]），这里只反序列化。
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AliasBody {
    #[serde(default)]
    pub(super) alias: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct HireBody {
    pub(super) name: String,
    pub(super) agent: Agent,
    pub(super) title: String,
    #[serde(default = "global")]
    pub(super) scope: Scope,
    #[serde(default)]
    pub(super) projects: Vec<String>,
    #[serde(default)]
    pub(super) model: Option<String>,
    #[serde(default)]
    pub(super) effort: Option<Effort>,
    #[serde(default)]
    pub(super) skills: Vec<String>,
    #[serde(default)]
    pub(super) mcp: Vec<String>,
    #[serde(default)]
    pub(super) args: Vec<String>,
    /// PROFILE.md 模板（PLAN §4.32）；省略为 `default`。
    #[serde(default)]
    pub(super) template: ProfileTemplate,
    /// 页面当前界面语言（`zh-CN` / `en`），决定模板语言；省略时按系统语言（PLAN §4.32）。
    #[serde(default)]
    pub(super) ui_lang: Option<String>,
}

fn global() -> Scope {
    Scope::Global
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct EditBody {
    pub(super) title: String,
    pub(super) agent: Agent,
    pub(super) model: Option<String>,
    /// `null` 或缺省：不设，用 agent 自己的默认。
    pub(super) effort: Option<Effort>,
    pub(super) scope: Scope,
    pub(super) projects: Vec<String>,
    pub(super) skills: Vec<String>,
    pub(super) mcp: Vec<String>,
    pub(super) args: Vec<String>,
}

/// 解析 JSON 请求体；空请求体按 `{}` 处理。serde 的“类型不对”错误会回显字段值，
/// 而字段值可能就是凭据，所以只报位置和缺失 / 多余的字段名。
pub(super) fn parse_body<T: DeserializeOwned>(raw: &[u8]) -> Result<T> {
    let raw = if raw.iter().all(u8::is_ascii_whitespace) {
        b"{}".as_slice()
    } else {
        raw
    };
    serde_json::from_slice(raw).map_err(|e| {
        let text = e.to_string();
        let detail = if text.starts_with("unknown field") || text.starts_with("missing field") {
            text.split(" at line").next().unwrap_or("").to_owned()
        } else {
            format!(
                "bad format or type near line {} column {}",
                e.line(),
                e.column()
            )
        };
        Error::invalid(
            format!("request body is not valid JSON: {detail}"),
            "see docs/PLAN.md §4.7 for the request body fields",
        )
    })
}

/// `If-Match` 去掉引号和弱校验前缀后的版本号；缺失时 428 由调用方映射。
pub(super) fn require_if_match(req: &Req<'_>) -> Result<String> {
    let raw = req.if_match.as_deref().map(str::trim).unwrap_or("");
    let value = raw.strip_prefix("W/").unwrap_or(raw).trim_matches('"');
    if value.is_empty() {
        return Err(Error::usage(
            MISSING_IF_MATCH,
            "read the ETag first (the GET response carries it) and send it as If-Match: <ETag> on the edit",
        ));
    }
    Ok(value.to_owned())
}

pub(super) const MISSING_IF_MATCH: &str =
    "the edit request is missing If-Match (the version returned by the read)";

pub(super) fn parse_date(raw: &str) -> Result<chrono::NaiveDate> {
    chrono::NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d").map_err(|_| {
        Error::invalid(
            format!("until = {raw:?} is not a date in YYYY-MM-DD format"),
            "use a date like 2026-12-31; leave it empty for no expiry",
        )
    })
}

pub(super) fn query_param<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    query
        .split('&')
        .find_map(|pair| pair.strip_prefix(key)?.strip_prefix('='))
}

pub(super) fn query_value(query: &str, key: &str) -> Result<Option<String>> {
    query_param(query, key)
        .map(|raw| {
            let invalid = || {
                Error::invalid(
                    format!("invalid encoding for query parameter {key}"),
                    "use percent-encoded UTF-8 without NUL bytes",
                )
            };
            let mut input = raw.bytes();
            let mut value = Vec::with_capacity(raw.len());
            while let Some(byte) = input.next() {
                let byte = match byte {
                    b'%' => {
                        let mut hex = || {
                            input
                                .next()
                                .and_then(|b| char::from(b).to_digit(16))
                                .map(|n| n as u8)
                                .ok_or_else(invalid)
                        };
                        hex()? * 16 + hex()?
                    }
                    b'+' => b' ',
                    b => b,
                };
                if byte == 0 {
                    return Err(invalid());
                }
                value.push(byte);
            }
            String::from_utf8(value).map_err(|_| invalid())
        })
        .transpose()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_value_decodes_utf8_and_rejects_invalid_values() {
        assert_eq!(
            query_value("other=path&path=%E4%B8%AD+%26%23%2B", "path")
                .unwrap()
                .as_deref(),
            Some("中 &#+")
        );
        assert_eq!(query_value("other=path", "path").unwrap(), None);
        assert_eq!(query_value("path=", "path").unwrap().as_deref(), Some(""));
        for raw in ["%", "%2", "%ZZ", "%FF", "%00"] {
            assert!(
                query_value(&format!("path={raw}"), "path").is_err(),
                "{raw}"
            );
        }
    }
}
