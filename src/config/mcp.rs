//! 员工的额外 MCP 服务器（PLAN §3.5）：定义、校验与按名字解析。
//!
//! 结构与 skill 对应：`config.toml` 的 `[mcp.<名字>]` 是共享池，员工私有的
//! `staff/<name>/mcp.toml` 自动加载，`profile.toml` 的 `mcp` 按名字引用。
//! 这些服务器追加在 agent 自己的全局 MCP 配置之上，crew 不屏蔽后者。

use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// 按会话注册给 claude、codex 的 MCP 服务器名。
pub const MCP_SERVER_NAME: &str = "crew";

const NAME_MAX: usize = 32;

/// `exposure` 的合法取值，对齐 pi `registerMcpServer` 的同名字段（pi 文档 mcp.md「Control tool exposure」）。
pub const EXPOSURES: [&str; 4] = ["codemode", "deferred", "direct", "hidden"];

/// 一个服务器的定义。stdio 用 `command`/`args`/`env`，HTTP 用 `url`/`headers`，二选一。
/// `exposure` 只有 pi 用得上，原样写进 `registerMcpServer`；claude、codex 没有对应概念，适配层不读它。
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ServerDef {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    /// 存成字符串而不是枚举：非法值在 [`validate_servers`] 里报，错误能指明是哪个服务器、给出合法取值。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exposure: Option<String>,
}

/// 传输方式，适配层按它决定字段写法。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transport {
    Stdio,
    Http,
}

impl ServerDef {
    /// 已通过 [`validate_servers`] 的定义一定有且只有一种传输方式。
    pub fn transport(&self) -> Transport {
        if self.url.is_some() {
            Transport::Http
        } else {
            Transport::Stdio
        }
    }

    fn validate(&self, name: &str, origin: &str) -> Result<()> {
        if let Some(exposure) = &self.exposure
            && !EXPOSURES.contains(&exposure.as_str())
        {
            return Err(Error::invalid(
                format!("invalid exposure {exposure:?} in [mcp.{name}] of {origin}"),
                "exposure must be one of codemode, deferred, direct, hidden (only pi uses it); remove the field to keep the pi default codemode",
            ));
        }
        // 键名会拼进 codex 的 `-c mcp_servers.<名字>.env.<键>=…`，只接受 TOML 裸键字符，
        // 免得 codex 和 crew 对带引号的键路径理解不一致。
        if let Some(key) = self.env.keys().chain(self.headers.keys()).find(|k| {
            k.is_empty()
                || !k
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        }) {
            return Err(Error::invalid(
                format!("invalid key {key:?} for env / headers in [mcp.{name}] of {origin}"),
                "keys may only contain letters, digits, _ and -",
            ));
        }
        let stdio = self.command.is_some() || !self.args.is_empty() || !self.env.is_empty();
        let http = self.url.is_some() || !self.headers.is_empty();
        let ok = match (stdio, http) {
            (true, false) => self.command.as_deref().is_some_and(|c| !c.is_empty()),
            (false, true) => self.url.as_deref().is_some_and(|u| !u.is_empty()),
            _ => false,
        };
        if ok {
            Ok(())
        } else {
            Err(Error::invalid(
                format!(
                    "[mcp.{name}] in {origin} must be exactly one of stdio (command/args/env) or HTTP (url/headers)"
                ),
                "write command for a stdio server (optionally with args and env); write url for an HTTP server (optionally with headers); do not mix the two sets of fields",
            ))
        }
    }
}

/// 一个已解析、可以交给适配层的服务器。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedServer {
    pub name: String,
    pub def: ServerDef,
}

/// 名字规则：和 skill 名一致，并且不能占用记忆工具的 `crew`。
pub fn is_valid_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= NAME_MAX
        && (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
        && bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-' || *b == b'_')
        && name != MCP_SERVER_NAME
}

fn name_error(name: &str, origin: &str) -> Error {
    if name == MCP_SERVER_NAME {
        Error::invalid(
            format!("{origin} uses the reserved MCP name {name:?}"),
            "the name crew is reserved for the memory tool; pick another name for the server",
        )
    } else {
        Error::invalid(
            format!("invalid MCP name {name:?} in {origin}"),
            "names must match ^[a-z0-9][a-z0-9_-]{0,31}$",
        )
    }
}

/// 校验一组 `[mcp.*]` 定义；`origin` 用于错误信息（例如 `config.toml`）。
pub fn validate_servers(servers: &BTreeMap<String, ServerDef>, origin: &str) -> Result<()> {
    for (name, def) in servers {
        if !is_valid_name(name) {
            return Err(name_error(name, origin));
        }
        def.validate(name, origin)?;
    }
    Ok(())
}

/// 校验 `profile.toml` 的 `mcp` 引用名。
pub fn validate_refs(refs: &[String]) -> Result<()> {
    match refs.iter().find(|name| !is_valid_name(name)) {
        Some(name) => Err(name_error(name, "mcp in profile.toml")),
        None => Ok(()),
    }
}

/// 员工私有的 `mcp.toml`：和 `config.toml` 一样写 `[mcp.<名字>]`，方便互相搬运。
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
struct McpFile {
    #[serde(default)]
    mcp: BTreeMap<String, ServerDef>,
}

/// 解析员工私有 `mcp.toml` 的文本。
pub fn parse_private(text: &str) -> Result<BTreeMap<String, ServerDef>> {
    let file: McpFile = toml::from_str(text).map_err(|e| {
        Error::toml_parse(
            "mcp.toml",
            text,
            &e,
            "write a [mcp.<name>] table as described in docs/PLAN.md §3.5; the only fields are command, args, env, url, headers, exposure",
        )
    })?;
    validate_servers(&file.mcp, "mcp.toml")?;
    Ok(file.mcp)
}

/// 读取员工私有 `mcp.toml`；文件不存在表示没有私有服务器。
pub fn load_private(path: &Path) -> Result<BTreeMap<String, ServerDef>> {
    match std::fs::read_to_string(path) {
        Ok(text) => parse_private(&text).map_err(|e| e.context(path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(e) => Err(Error::io(
            "read",
            path,
            e,
            "check permissions on the staff-private mcp.toml, or delete it",
        )),
    }
}

/// 私有服务器全部带上，再按 `refs` 的顺序追加引用的服务器（先找私有，再找共享池）。
/// 同名只保留一次。
pub fn resolve(
    private: &BTreeMap<String, ServerDef>,
    pool: &BTreeMap<String, ServerDef>,
    refs: &[String],
) -> Result<Vec<ResolvedServer>> {
    let mut out: Vec<ResolvedServer> = private
        .iter()
        .map(|(name, def)| ResolvedServer {
            name: name.clone(),
            def: def.clone(),
        })
        .collect();
    for name in refs {
        if out.iter().any(|s| &s.name == name) {
            continue;
        }
        let def = pool.get(name).ok_or_else(|| {
            Error::not_found(
                format!(
                    "MCP server {name:?} is not defined (searched: staff-private mcp.toml, [mcp.*] in config.toml)"
                ),
                format!(
                    "add [mcp.{name}] to config.toml, or write it into the staff-private mcp.toml, or remove it from mcp in profile.toml"
                ),
            )
        })?;
        out.push(ResolvedServer {
            name: name.clone(),
            def: def.clone(),
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stdio(command: &str) -> ServerDef {
        ServerDef {
            command: Some(command.to_owned()),
            ..ServerDef::default()
        }
    }

    fn map(items: &[(&str, ServerDef)]) -> BTreeMap<String, ServerDef> {
        items
            .iter()
            .map(|(n, d)| ((*n).to_owned(), d.clone()))
            .collect()
    }

    #[test]
    fn private_first_then_pool() {
        let private = map(&[("notes", stdio("/p/notes")), ("kanzo", stdio("/p/kanzo"))]);
        let pool = map(&[
            ("kanzo", stdio("/pool/kanzo")),
            ("jira", stdio("/pool/jira")),
        ]);
        let refs = vec!["jira".to_owned(), "kanzo".to_owned(), "jira".to_owned()];
        let got = resolve(&private, &pool, &refs).unwrap();
        let names: Vec<(&str, &str)> = got
            .iter()
            .map(|s| (s.name.as_str(), s.def.command.as_deref().unwrap()))
            .collect();
        assert_eq!(
            names,
            [
                ("kanzo", "/p/kanzo"),
                ("notes", "/p/notes"),
                ("jira", "/pool/jira"),
            ]
        );
        assert!(resolve(&BTreeMap::new(), &pool, &[]).unwrap().is_empty());
    }

    #[test]
    fn unknown_name_not_found() {
        let err = resolve(&BTreeMap::new(), &BTreeMap::new(), &["kanzo".to_owned()]).unwrap_err();
        assert_eq!(err.exit_code(), 1);
        assert!(err.message().contains("kanzo"), "{}", err.message());
        assert!(err.hint().contains("[mcp.kanzo]"), "{}", err.hint());
    }

    #[test]
    fn def_requires_exactly_one_transport() {
        let ok = parse_private(
            "[mcp.a]\ncommand = \"/bin/a\"\nargs = [\"x\"]\nenv = { K = \"v\" }\n\n[mcp.b]\nurl = \"https://h/mcp\"\nheaders = { X = \"y\" }\n",
        )
        .unwrap();
        assert_eq!(ok["a"].transport(), Transport::Stdio);
        assert_eq!(ok["b"].transport(), Transport::Http);
        for bad in [
            "[mcp.a]\n",
            "[mcp.a]\nargs = [\"x\"]\n",
            "[mcp.a]\ncommand = \"/bin/a\"\nurl = \"https://h\"\n",
            "[mcp.a]\nheaders = { X = \"y\" }\n",
            "[mcp.a]\ncommand = \"\"\n",
            "[mcp.a]\ncommand = \"/bin/a\"\ncwd = \"/tmp\"\n",
            "[mcp.a]\ncommand = \"/bin/a\"\nenv = { \"A B\" = \"v\" }\n",
            "[other]\n",
        ] {
            assert!(parse_private(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn exposure_accepts_pi_values_and_rejects_others() {
        for value in EXPOSURES {
            let got = parse_private(&format!(
                "[mcp.a]\ncommand = \"/bin/a\"\nexposure = \"{value}\"\n\n[mcp.b]\nurl = \"https://h/mcp\"\nexposure = \"{value}\"\n"
            ))
            .unwrap();
            assert_eq!(got["a"].exposure.as_deref(), Some(value));
            assert_eq!(got["b"].exposure.as_deref(), Some(value));
        }
        assert_eq!(
            parse_private("[mcp.a]\ncommand = \"/bin/a\"\n").unwrap()["a"].exposure,
            None
        );
        for bad in ["Direct", "codemode-deferred", "", "always"] {
            let err = parse_private(&format!(
                "[mcp.a]\ncommand = \"/bin/a\"\nexposure = \"{bad}\"\n"
            ))
            .unwrap_err();
            assert_eq!(err.exit_code(), 1, "{bad}");
            assert_eq!(
                err.message(),
                format!("invalid exposure {bad:?} in [mcp.a] of mcp.toml")
            );
            assert!(
                err.hint().contains("codemode, deferred, direct, hidden"),
                "{}",
                err.hint()
            );
        }
        // 取值必须是字符串；类型错由 TOML 解析报。
        assert!(parse_private("[mcp.a]\ncommand = \"/bin/a\"\nexposure = true\n").is_err());
    }

    #[test]
    fn reserved_and_invalid_names_rejected() {
        for bad in ["crew", "Kanzo", "-a", "a b", ""] {
            assert!(!is_valid_name(bad), "{bad}");
            assert!(validate_refs(&[bad.to_owned()]).is_err(), "{bad}");
        }
        assert!(is_valid_name("kanzo_2-x"));
        let err = parse_private("[mcp.crew]\ncommand = \"/bin/a\"\n").unwrap_err();
        assert!(err.hint().contains("memory tool"), "{}", err.hint());
    }
}
