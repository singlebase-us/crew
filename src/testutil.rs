//! 单元测试共用的小工具。

use std::path::PathBuf;

/// 测试里写的 unix 绝对路径（`/home/u/app`）在原生 Windows 上换成 `C:\home\u\app`：
/// 没有盘符的 `/a` 在 Windows 上不是绝对路径（PLAN §4.11）。unix 上原样返回。
pub fn native(unix: &str) -> PathBuf {
    PathBuf::from(native_str(unix))
}

/// 同 [`native`]，返回字符串。
pub fn native_str(unix: &str) -> String {
    if cfg!(windows) {
        format!("C:{}", unix.replace('/', "\\"))
    } else {
        unix.to_owned()
    }
}

/// 写成 TOML 基本字符串（含引号）：Windows 路径里的 `\` 要转义。
pub fn toml_str(value: &str) -> String {
    toml::Value::String(value.to_owned()).to_string()
}
