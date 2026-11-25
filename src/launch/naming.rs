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
            format!("invalid instance name {name:?}"),
            "an hc terminal name may only use 1–32 lowercase letters, digits, - and _",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_instance_normalizes_and_truncates() {
        let s = StaffName::parse("fe-dev").unwrap();
        assert_eq!(
            default_instance(&s, Path::new("/home/u/HabiMotion")),
            "fe-dev-habimotion"
        );
        assert_eq!(
            default_instance(&s, Path::new("/home/u/my app.v2")),
            "fe-dev-my-app-v2"
        );
        let long = default_instance(&s, Path::new("/x/abcdefghijklmnopqrstuvwxyz0123456789"));
        assert_eq!(long.len(), NAME_MAX);
        assert!(long.starts_with("fe-dev-abcdef"));
        assert_eq!(default_instance(&s, Path::new("/")), "fe-dev");
    }

    #[test]
    fn dedupe_appends_suffix_within_limit() {
        let live = vec!["fe-dev-app".to_owned(), "fe-dev-app-2".to_owned()];
        assert_eq!(dedupe("fe-dev-app", &live), "fe-dev-app-3");
        assert_eq!(dedupe("other", &live), "other");
        let base = "a".repeat(NAME_MAX);
        let taken = vec![base.clone()];
        let next = dedupe(&base, &taken);
        assert_eq!(next.len(), NAME_MAX);
        assert!(next.ends_with("-2"));
    }

    #[test]
    fn explicit_name_rules() {
        assert!(check_name("fe-dev_1").is_ok());
        for bad in ["", "Fe", "a b", "a.b", &"a".repeat(33)] {
            assert!(check_name(bad).is_err(), "{bad}");
        }
    }
}
