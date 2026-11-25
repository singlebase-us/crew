//! 系统随机源与 UUID v4。选型理由见 docs/PLAN.md §2、§4.15：unix 读 `/dev/urandom`，Windows 调 `BCryptGenRandom`（`crate::infra::sys`），不引入 crate。

use crate::error::{Error, Result};

/// `N` 字节系统随机数。
#[cfg(unix)]
pub fn bytes<const N: usize>() -> Result<[u8; N]> {
    use std::io::Read;
    let path = std::path::Path::new("/dev/urandom");
    let mut bytes = [0u8; N];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut bytes))
        .map_err(|e| {
            Error::io(
                "读取随机数",
                path,
                e,
                "确认 /dev/urandom 存在且可读（容器里可能需要挂载 /dev）",
            )
        })?;
    Ok(bytes)
}

/// `N` 字节系统随机数。
#[cfg(windows)]
pub fn bytes<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0u8; N];
    crate::infra::sys::random_bytes(&mut bytes).map_err(|e| {
        Error::external(
            format!("BCryptGenRandom 取随机数失败：{e}"),
            "这是系统随机源的故障，重试一次；仍失败请带上报错报告问题",
        )
    })?;
    Ok(bytes)
}

/// `N` 字节系统随机数。
#[cfg(not(any(unix, windows)))]
pub fn bytes<const N: usize>() -> Result<[u8; N]> {
    Err(Error::refused(
        "当前平台没有可用的随机源，crew 只支持 unix（含 WSL）和 Windows",
        "在 WSL、Linux、macOS 或 Windows 上运行 crew",
    ))
}

/// `N` 字节随机数的小写十六进制。
pub fn hex<const N: usize>() -> Result<String> {
    Ok(bytes::<N>()?.iter().map(|b| format!("{b:02x}")).collect())
}

/// RFC 4122 随机 UUID（版本 4），小写、带连字符。pi、claude 的 `--session-id` 都接受这个格式。
pub fn uuid_v4() -> Result<String> {
    let mut b = bytes::<16>()?;
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &h[0..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..32]
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuid_v4_format() {
        let a = uuid_v4().unwrap();
        let parts: Vec<&str> = a.split('-').collect();
        assert_eq!(
            parts.iter().map(|p| p.len()).collect::<Vec<_>>(),
            [8, 4, 4, 4, 12]
        );
        assert!(
            a.bytes()
                .all(|c| c == b'-' || (c.is_ascii_hexdigit() && !c.is_ascii_uppercase()))
        );
        assert!(parts[2].starts_with('4'));
        assert!(matches!(parts[3].as_bytes()[0], b'8' | b'9' | b'a' | b'b'));
        assert_ne!(a, uuid_v4().unwrap());
    }
}
