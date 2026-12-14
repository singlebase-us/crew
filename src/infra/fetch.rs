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
/// 协议只放行 https（含重定向）；`allow_file` 为真（`CREW_RELEASES_URL` 是 `file://`，测试与本地镜像）时
/// 改为只放行 file。`max_bytes` 是 curl 自己的 `--max-filesize`。
pub fn argv(
    os: Platform,
    system_root: &str,
    url: &str,
    max_time_secs: u64,
    max_bytes: u64,
    allow_file: bool,
) -> Vec<String> {
    let curl = match os {
        Platform::Unix => "curl".to_owned(),
        Platform::Windows => format!("{system_root}\\System32\\curl.exe"),
    };
    let protocols: &[&str] = if allow_file {
        &["--proto", "=file"]
    } else {
        &["--proto", "=https", "--proto-redir", "=https"]
    };
    let mut argv: Vec<String> = [curl.as_str(), "-fsSL"].map(str::to_owned).to_vec();
    argv.extend(protocols.iter().map(|p| (*p).to_owned()));
    argv.extend(
        [
            "--max-time",
            &max_time_secs.to_string(),
            "--max-filesize",
            &max_bytes.to_string(),
            url,
        ]
        .map(str::to_owned),
    );
    argv
}

/// 这次请求能不能走 `file://`：地址本身是 `file://`，并且 `CREW_RELEASES_URL` 覆盖也是 `file://`。
/// 只看环境变量不够：有 file 覆盖时，别的 https 地址（例如 hc 的 `latest.json`）仍只许 https。
pub fn allow_file(url: &str, releases_url_override: Option<&str>) -> bool {
    url.starts_with("file://") && releases_url_override.is_some_and(|v| v.starts_with("file://"))
}

/// 取 `url` 的内容。`deadline` 是外层期限（curl 自己的 `--max-time` 另算），`max_bytes` 是 stdout 上限，
/// 调用方看长度判断超没超。不带查询参数、cookie 或自定义 User-Agent。
pub fn get(url: &str, max_time_secs: u64, deadline: Duration, max_bytes: u64) -> Result<Vec<u8>> {
    let allow_file = allow_file(url, std::env::var("CREW_RELEASES_URL").ok().as_deref());
    let argv = argv(
        Platform::NATIVE,
        &super::sys::system_root(),
        url,
        max_time_secs,
        max_bytes,
        allow_file,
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

#[cfg(test)]
mod tests;
