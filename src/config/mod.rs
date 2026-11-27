//! `~/.crew/config.toml`：全局设置：`skill_paths`（Q10）和共享的 MCP 服务器池 `[mcp.*]`（PLAN §3.5）。
//!
//! 配置文件是可选的。字段缺省时由 `skills` 模块使用默认搜索路径；
//! 显式写成空数组则表示不使用任何全局搜索路径。

pub mod mcp;
pub mod skills;
pub mod view;

use crate::config::mcp::{self as mcpconf, ServerDef};
use crate::error::{Error, Result};
use crate::infra::home::CrewHome;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// skill 的全局搜索路径。`None` 表示使用默认值，`Some([])` 表示不搜索。
    #[serde(default)]
    pub skill_paths: Option<Vec<String>>,
    /// 共享的 MCP 服务器池，员工用 `profile.toml` 的 `mcp` 按名字引用。
    #[serde(default)]
    pub mcp: BTreeMap<String, ServerDef>,
}

impl Config {
    pub fn parse(text: &str) -> Result<Self> {
        let config: Config = toml::from_str(text).map_err(|e| {
            Error::toml_parse(
                "config.toml",
                text,
                &e,
                "fix the config.toml fields as described in docs/DESIGN.md; only skill_paths and [mcp.<name>] are supported",
            )
        })?;
        config.validate()?;
        Ok(config)
    }

    /// 相对路径会按调用方的当前目录（通常是项目目录）解释，结果随上岗位置变化，
    /// 所以 `skill_paths` 只接受绝对路径或 `~` 开头的路径。
    fn validate(&self) -> Result<()> {
        for path in self.skill_paths.iter().flatten() {
            if !(path == "~" || path.starts_with("~/") || Path::new(path).is_absolute()) {
                return Err(Error::invalid(
                    format!("skill_paths in config.toml contains a relative path {path:?}"),
                    "use an absolute path or a path starting with ~/, e.g. ~/.agents/skills",
                ));
            }
        }
        mcpconf::validate_servers(&self.mcp, "config.toml")
    }

    /// 读取数据目录下的 `config.toml`；文件不存在时返回默认配置。
    pub fn load(home: &CrewHome) -> Result<Self> {
        let path = home.config_toml();
        match std::fs::read_to_string(&path) {
            Ok(text) => Self::parse(&text).map_err(|e| e.context(path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(Error::io(
                "read",
                &path,
                e,
                "check that config.toml exists and is readable, or delete it to use the default configuration",
            )),
        }
    }
}

/// 把配置里开头的 `~` 展开成用户 home；其余路径原样返回（`Config` 已拒绝相对路径）。
pub fn expand_home(path: &str, user_home: &Path) -> std::path::PathBuf {
    if path == "~" {
        user_home.to_path_buf()
    } else if let Some(rest) = path.strip_prefix("~/") {
        user_home.join(rest)
    } else {
        std::path::PathBuf::from(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_field_fails() {
        let err = Config::parse("skill_paths = []\nunknown = true\n").unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Invalid);
        assert!(err.message().contains("at line 2"), "{}", err.message());
        assert!(!err.hint().is_empty());
    }

    #[test]
    fn pool_exposure_parsed_and_checked() {
        let config = Config::parse(
            "[mcp.kanzo]\nurl = \"http://localhost:4242/mcp\"\nexposure = \"direct\"\n",
        )
        .unwrap();
        assert_eq!(config.mcp["kanzo"].exposure.as_deref(), Some("direct"));
        let err = Config::parse(
            "[mcp.kanzo]\nurl = \"http://localhost:4242/mcp\"\nexposure = \"loud\"\n",
        )
        .unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Invalid);
        assert_eq!(
            err.message(),
            "invalid exposure \"loud\" in [mcp.kanzo] of config.toml"
        );
        assert!(err.hint().contains("direct"), "{}", err.hint());
    }

    #[test]
    fn missing_skill_paths_means_defaults() {
        let config = Config::parse("").unwrap();
        assert_eq!(config.skill_paths, None);
        let config = Config::parse("skill_paths = []").unwrap();
        assert_eq!(config.skill_paths, Some(Vec::new()));
    }

    #[test]
    fn expand_home_only_expands_leading_tilde() {
        let home = Path::new("/home/u");
        assert_eq!(expand_home("~/skills", home), Path::new("/home/u/skills"));
        assert_eq!(expand_home("~", home), Path::new("/home/u"));
        assert_eq!(expand_home("/abs/~x", home), Path::new("/abs/~x"));
    }

    #[test]
    fn relative_skill_paths_rejected() {
        let err = Config::parse("skill_paths = [\"~/ok\", \"skills\"]").unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Invalid);
        assert!(err.message().contains("\"skills\""), "{}", err.message());
        assert!(Config::parse("skill_paths = [\"./x\"]").is_err());
        assert!(Config::parse("skill_paths = [\"~user/x\"]").is_err());
        let opt = crate::testutil::toml_str(&crate::testutil::native_str("/opt/s"));
        assert!(Config::parse(&format!("skill_paths = [\"~\", \"~/a\", {opt}]")).is_ok());
    }
}
