//! 实例名：默认名、与在线终端去重、合法性校验（hc 终端名 1–32 个 `[a-z0-9_-]`）。

use crate::error::{Error, Result};
use crate::infra::home::StaffName;
use std::path::Path;

/// hc 终端名的规则：1–32 个 `a-z 0-9 - _`。
pub const NAME_MAX: usize = 32;

/// 默认实例名：`<staff>-<项目根 basename>`，字符规整成 `[a-z0-9_-]`，截到 32 个字符。
pub fn default_instance(staff: &StaffName, project_root: &Path) -> String {
    let base = project_root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let normalized: String = base
        .chars()
        .map(|c| c.to_ascii_lowercase())
        .map(|c| {
            if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let name = if normalized.is_empty() {
        staff.to_string()
    } else {
        format!("{staff}-{normalized}")
    };
    truncate(&name, NAME_MAX)
}

/// 与在线终端重名时依次追加 `-2`、`-3`……，总长仍不超过 32。
pub fn dedupe(base: &str, live: &[String]) -> String {
    if !live.iter().any(|n| n == base) {
        return base.to_owned();
    }
    (2..)
        .map(|n| {
            let suffix = format!("-{n}");
            format!("{}{suffix}", truncate(base, NAME_MAX - suffix.len()))
        })
        .find(|candidate| !live.iter().any(|n| n == candidate))
        .unwrap_or_else(|| base.to_owned())
}

fn truncate(s: &str, max: usize) -> String {
    // 名字只含 ASCII，按字节截断是安全的。
    s.chars().take(max).collect()
}

pub(super) fn check_name(name: &str) -> Result<String> {
    let ok = !name.is_empty()
        && name.len() <= NAME_MAX
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
    if ok {
        Ok(name.to_owned())
    } else {
        Err(Error::invalid(
            format!("实例名 {name:?} 不合法"),
            "hc 终端名只能是 1–32 个小写字母、数字、- 和 _",
        ))
    }
}
