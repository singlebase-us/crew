//! 用 `curl` 取一个 URL（ADR 0012 §4）：唯一拼 `curl` 的 argv、带期限与输出上限地跑它的地方。
//! 以后换 curl 参数或换 HTTP 库只改这里。

use super::proc::{Failure, run_bounded, scanned_detail};
use super::project::Platform;
use crate::error::{Error, Result};
use std::path::Path;
use std::process::Command;
use std::time::Duration;

pub const NETWORK_HINT: &str = "check the network or proxy, then try again";

/// `curl` 的程序与参数：unix 是 PATH 上的 `curl`，Windows 是 `%SystemRoot%\System32\curl.exe`。
pub fn argv(os: Platform, system_root: &str, url: &str, max_time_secs: u64) -> Vec<String> {
    let curl = match os {
        Platform::Unix => "curl".to_owned(),
        Platform::Windows => format!("{system_root}\\System32\\curl.exe"),
    };
    [
        curl.as_str(),
        "-fsSL",
        "--max-time",
        &max_time_secs.to_string(),
        url,
    ]
    .map(str::to_owned)
    .to_vec()
}

/// 取 `url` 的内容。`deadline` 是外层期限（curl 自己的 `--max-time` 另算），`max_bytes` 是 stdout 上限，
/// 调用方看长度判断超没超。不带查询参数、cookie 或自定义 User-Agent。
pub fn get(url: &str, max_time_secs: u64, deadline: Duration, max_bytes: u64) -> Result<Vec<u8>> {
    let argv = argv(
        Platform::NATIVE,
        &super::sys::system_root(),
        url,
        max_time_secs,
    );
    let (program, args) = argv
        .split_first()
        .ok_or_else(|| Error::external("no curl command to run", NETWORK_HINT))?;
    let output = run_bounded(
        Command::new(Path::new(program)).args(args),
        deadline,
        max_bytes,
        Duration::from_millis(100),
    )
    .map_err(|failure| {
        let why = match failure {
            Failure::Spawn(e) | Failure::Wait(e) => format!("cannot run {program}: {e}"),
            Failure::Deadline => {
                format!("{program} did not finish within {} s", deadline.as_secs())
            }
        };
        Error::external(format!("cannot fetch {url}: {why}"), NETWORK_HINT)
    })?;
    if !output.status.success() {
        let code = output
            .status
            .code()
            .map(|c| c.to_string())
            .unwrap_or_else(|| "signal".to_owned());
        let detail = scanned_detail(&output.stderr);
        return Err(Error::external(
            format!("cannot fetch {url}: curl exited with code {code}{detail}"),
            NETWORK_HINT,
        ));
    }
    Ok(output.stdout)
}
