//! `~/.crew/config.toml`：全局设置。第一版只有 `skill_paths`（Q10）。
//!
//! 配置文件是可选的。字段缺省时由 `skills` 模块使用默认搜索路径；
//! 显式写成空数组则表示不使用任何全局搜索路径。

use crate::error::{Error, Result};
use crate::home::CrewHome;
use serde::Deserialize;
use std::path::Path;

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// skill 的全局搜索路径。`None` 表示使用默认值，`Some([])` 表示不搜索。
    #[serde(default)]
    pub skill_paths: Option<Vec<String>>,
}

impl Config {
    pub fn parse(text: &str) -> Result<Self> {
        toml::from_str(text).map_err(|e| {
            let line = e
                .span()
                .map(|span| bytecount_newlines(&text.as_bytes()[..span.start.min(text.len())]) + 1);
            let at = line.map(|l| format!("第 {l} 行：")).unwrap_or_default();
            Error::invalid(
                format!("config.toml 解析失败：{at}{}", e.message().trim_end()),
                "按 docs/DESIGN.md 的 config.toml 字段修正；第一版只支持 skill_paths",
            )
        })
    }

    /// 读取数据目录下的 `config.toml`；文件不存在时返回默认配置。
    pub fn load(home: &CrewHome) -> Result<Self> {
        let path = home.config_toml();
        match std::fs::read_to_string(&path) {
            Ok(text) => Self::parse(&text).map_err(|e| e.context(path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(Error::io(
                "读取",
                &path,
                e,
                "检查 config.toml 是否存在且可读，或删除它以使用默认配置",
            )),
        }
    }
}

fn bytecount_newlines(bytes: &[u8]) -> usize {
    bytes.iter().filter(|&&b| b == b'\n').count()
}

/// 把配置里的 `~` 展开成用户 home；相对路径保持原样，由调用方解释。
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
        assert!(err.message().contains("第 2 行"), "{}", err.message());
        assert!(!err.hint().is_empty());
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
}
