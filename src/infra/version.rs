//! 受管文件的内容版本号，供网页编辑做乐观并发检查（PLAN §4.7）。
//!
//! 版本号 = `<字节数>-<FNV-1a 64 位十六进制>`，文件不存在时为 [`ABSENT`]。只用来发现
//! “读取之后被别处改过”，不是安全边界：碰撞的后果只是少报一次冲突，所以不引入加密哈希。

use crate::error::{Error, Result};
use std::path::Path;

/// 文件不存在时的版本号。新建文件时调用方传它作为期望版本。
pub const ABSENT: &str = "absent";

/// 一段内容的版本号。
pub fn of_bytes(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{}-{hash:016x}", bytes.len())
}

/// 磁盘上文件当前的版本号；不存在返回 [`ABSENT`]。
pub fn of_file(path: &Path) -> Result<String> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(of_bytes(&bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(ABSENT.to_owned()),
        Err(e) => Err(Error::io(
            "read",
            path,
            e,
            "check that the file is readable",
        )),
    }
}

/// 当前版本与 `expected` 不同时返回 `Conflict`。调用方必须已经持有对应员工的锁，
/// 这样“检查 → 写入”之间不会插进别的 crew 写入。
pub fn check(path: &Path, expected: &str, what: &str) -> Result<()> {
    let current = of_file(path)?;
    if current == expected {
        return Ok(());
    }
    Err(Error::conflict(
        format!(
            "{what} was modified elsewhere after it was read ({}); nothing written",
            path.display()
        ),
        "reload to see the latest content; if you still want to overwrite, save again based on the latest version",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    #[test]
    fn version_has_length_and_fixed_width_hash() {
        assert_eq!(of_bytes(b""), "0-cbf29ce484222325");
        assert_eq!(of_bytes(b"a"), "1-af63dc4c8601ec8c");
        assert_ne!(of_bytes(b"ab"), of_bytes(b"ba"));
    }

    #[test]
    fn missing_file_is_absent_and_check_detects_change() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.md");
        assert_eq!(of_file(&path).unwrap(), ABSENT);
        check(&path, ABSENT, "x").unwrap();

        std::fs::write(&path, "one").unwrap();
        let v1 = of_file(&path).unwrap();
        check(&path, &v1, "x").unwrap();
        let err = check(&path, ABSENT, "x").unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Conflict);

        std::fs::write(&path, "two").unwrap();
        assert_eq!(
            check(&path, &v1, "x").unwrap_err().kind(),
            ErrorKind::Conflict
        );
    }
}
