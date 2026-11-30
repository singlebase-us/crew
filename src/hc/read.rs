//! 终端画面的只读快照：`hc read <addr> --json`（DESIGN 第 12 条 M0）。
//!
//! 返回的就是 hc 的结构 `{complete, how, text}`，`text` 是带转义序列的原始屏幕文本，
//! 由前端决定怎么显示；这里不解码 VT，也不截断。

use super::invoke::{invoke_output, last_line_detail, parse_last_json_line};
use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

/// `hc read --json` 的形状。`complete` 为假表示 hc 省略了部分内容（`how` 说明怎么取的）。
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct Screen {
    pub complete: bool,
    pub how: String,
    pub text: String,
}

pub(super) fn screen_with(program: &Path, address: &str, envs: &[(&str, &str)]) -> Result<Screen> {
    let args = ["read", address, "--json"].map(str::to_owned);
    let output = invoke_output(program, &args, envs)?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() {
        return Err(failed(
            "read",
            address,
            &stdout,
            &String::from_utf8_lossy(&output.stderr),
        ));
    }
    let value = parse_last_json_line(&stdout)?;
    serde_json::from_value(value).map_err(|e| {
        Error::external(
            format!("cannot parse the hc read {address} JSON result: {e}"),
            "check that the hc version matches herdr-core, then look at the output of hc read <address> --json",
        )
    })
}

/// hc 把错误也写成 JSON 打到 **stdout**（实测 `hc read t999999 --json`、`hc kill t99999 --json`
/// → exit 3 + `{"error":{"hint":"…","kind":"not_found","message":…}}`）。取里面的 `message` /
/// `hint`，`kind` 是 `not_found` 时映射成 404，别把「地址不存在」当成 502。`verb` 是 hc 子命令名，
/// 只进错误信息。
pub(super) fn failed(verb: &str, address: &str, stdout: &str, stderr: &str) -> Error {
    let error = parse_last_json_line(stdout)
        .ok()
        .and_then(|value| value.get("error").cloned());
    let field = |name: &str| {
        error
            .as_ref()
            .and_then(|error| error.get(name))
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    let hint = field("hint").unwrap_or_else(|| {
        format!("run hc ls --all to list the terminals, then check the address of {address}")
    });
    let message = field("message");
    if field("kind").as_deref() == Some("not_found") || detail_says_no_terminal(&message) {
        let message = message.unwrap_or_else(|| format!("hc has no terminal {address}"));
        return Error::not_found(message, hint);
    }
    let message = match message {
        Some(message) => format!("hc {verb} {address} failed: {message}"),
        None => format!("hc {verb} {address} failed{}", last_line_detail(stderr)),
    };
    Error::external(message, hint)
}

/// 老版本 hc 的 `kind` 可能不是 `not_found`，但 message 仍是 `no terminal "t1"`。
fn detail_says_no_terminal(message: &Option<String>) -> bool {
    message
        .as_deref()
        .is_some_and(|message| message.starts_with("no terminal"))
}

#[cfg(test)]
mod tests {
    use super::failed;
    use crate::error::ErrorKind;

    #[test]
    fn json_error_on_stdout_maps_not_found_to_404() {
        let stdout = r#"{"error":{"hint":"see `hc ls --all`","kind":"not_found","message":"no terminal \"t999999\""}}"#;
        let error = failed("read", "t999999", stdout, "");
        assert_eq!(error.kind(), ErrorKind::NotFound);
        assert_eq!(error.hint(), "see `hc ls --all`");
        assert!(error.message().contains("t999999"));
    }

    #[test]
    fn other_hc_errors_stay_external_with_their_hint() {
        let stdout =
            r#"{"error":{"hint":"retry later","kind":"busy","message":"the terminal is busy"}}"#;
        let error = failed("read", "t1", stdout, "");
        assert_eq!(error.kind(), ErrorKind::External);
        assert_eq!(error.hint(), "retry later");
    }

    #[test]
    fn no_json_error_falls_back_to_stderr_and_a_default_hint() {
        let error = failed("kill", "t1", "", "hc: core is not running\n");
        assert_eq!(error.kind(), ErrorKind::External);
        assert_eq!(
            error.message(),
            "hc kill t1 failed: hc: core is not running"
        );
        assert!(error.hint().contains("t1"));
    }
}
