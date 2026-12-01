//! 终端的当前目录（PLAN §4.26 WK4-cwd）：`hc get` 的 `cwd` 一直是启动目录，实时目录在
//! `foreground.cwd`（前台进程的目录，随 `cd` 变）。终端结束后 `foreground` 为 `null`，回退启动目录。

use super::TerminalInfo;
use crate::error::{Error, Result};
use serde::Serialize;

/// `GET /api/terminals/<addr>/cwd` 的回复。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TerminalCwd {
    pub address: String,
    pub cwd: String,
    pub source: CwdSource,
}

/// 目录从哪来，前端据此决定要不要提示「这是启动目录」。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CwdSource {
    /// `foreground.cwd`：此刻前台进程的目录。
    Foreground,
    /// 启动目录：hc 没给 `foreground.cwd`（终端已结束，或这一版 hc 不报）。
    Launch,
}

impl TerminalCwd {
    pub fn from_info(info: &TerminalInfo) -> Result<TerminalCwd> {
        let non_empty =
            |s: &Option<String>| s.as_deref().filter(|s| !s.is_empty()).map(str::to_owned);
        let foreground = info.foreground.as_ref().and_then(|f| non_empty(&f.cwd));
        let (cwd, source) = match (foreground, non_empty(&info.cwd)) {
            (Some(cwd), _) => (cwd, CwdSource::Foreground),
            (None, Some(cwd)) => (cwd, CwdSource::Launch),
            (None, None) => {
                return Err(Error::external(
                    format!("hc get {} reports no directory", info.address),
                    "check that the hc version matches herdr-core (hc --version), then look at hc get <address> --json",
                ));
            }
        };
        Ok(TerminalCwd {
            address: info.address.clone(),
            cwd,
            source,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn info(value: serde_json::Value) -> TerminalInfo {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn terminal_cwd_prefers_the_foreground_directory() {
        // hc 0.1.21 实测的形状：cd 之后 foreground.cwd 变了，cwd 仍是启动目录。
        let live = info(json!({
            "address": "t5", "cwd": "/w",
            "foreground": { "argv": ["/bin/bash"], "cwd": "/w/sub", "name": "bash", "pid": 7 },
        }));
        let got = TerminalCwd::from_info(&live).unwrap();
        assert_eq!(
            serde_json::to_value(&got).unwrap(),
            json!({ "address": "t5", "cwd": "/w/sub", "source": "foreground" })
        );
    }

    #[test]
    fn terminal_cwd_falls_back_to_the_launch_directory() {
        // 已结束：foreground 是 null；字段缺失或 cwd 为空串同样回退。
        for value in [
            json!({ "address": "t5", "cwd": "/w", "foreground": null }),
            json!({ "address": "t5", "cwd": "/w" }),
            json!({ "address": "t5", "cwd": "/w", "foreground": { "cwd": "" } }),
            json!({ "address": "t5", "cwd": "/w", "foreground": { "name": "bash" } }),
        ] {
            let got = TerminalCwd::from_info(&info(value.clone())).unwrap();
            assert_eq!(
                serde_json::to_value(&got).unwrap(),
                json!({ "address": "t5", "cwd": "/w", "source": "launch" }),
                "{value}"
            );
        }
        let err = TerminalCwd::from_info(&info(json!({ "address": "t5" }))).unwrap_err();
        assert_eq!(err.exit_code(), 3);
        assert_eq!(err.message(), "hc get t5 reports no directory");
    }
}
