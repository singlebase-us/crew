//! 结束终端：`hc kill <addr> --json`（DESIGN 第 12 条，网页右键「退出」）。
//!
//! hc 先挂断、程序不退再升级信号；终端已经结束时照样 exit 0 并给出它的详情（实测 hc 0.1.22），
//! 所以重复点「退出」不会报错。失败时 hc 把 `{"error":{…}}` 打到 stderr（老版本是 stdout），和 `hc read` 一样映射。

use super::invoke::invoke_output;
use super::read::failed;
use crate::error::Result;
use std::ffi::OsStr;
use std::path::Path;

/// `hc kill` 的完整参数（不含可执行文件）。
pub(super) fn args(address: &str) -> [String; 3] {
    ["kill", address, "--json"].map(str::to_owned)
}

pub(super) fn kill_with(program: &Path, address: &str, envs: &[(&str, &OsStr)]) -> Result<()> {
    let output = invoke_output(program, &args(address), envs)?;
    if output.status.success() {
        return Ok(());
    }
    Err(failed(
        "kill",
        address,
        &String::from_utf8_lossy(&output.stdout),
        &String::from_utf8_lossy(&output.stderr),
    ))
}
