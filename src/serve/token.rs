//! 启动 token 和首页 style nonce 的随机源。选型理由见 docs/PLAN.md §2：unix 读 `/dev/urandom`，Windows 调 `BCryptGenRandom`（`crate::sys`），不引入 crate。

use crate::error::{Error, Result};

const TOKEN_BYTES: usize = 32;
const NONCE_BYTES: usize = 16;

/// 32 字节随机数的十六进制（64 个字符）。
pub fn generate() -> Result<String> {
    random_hex::<TOKEN_BYTES>()
}

/// 首页 CSP `style-src` 的 nonce（PLAN §4.9）：16 字节随机数的十六进制，每次响应一个。
pub fn nonce() -> Result<String> {
    random_hex::<NONCE_BYTES>()
}

fn random_hex<const N: usize>() -> Result<String> {
    let bytes = random_bytes::<N>()?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(unix)]
fn random_bytes<const N: usize>() -> Result<[u8; N]> {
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

#[cfg(windows)]
fn random_bytes<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0u8; N];
    crate::sys::random_bytes(&mut bytes).map_err(|e| {
        Error::external(
            format!("BCryptGenRandom 取随机数失败：{e}"),
            "这是系统随机源的故障，重试一次；仍失败请带上报错报告问题",
        )
    })?;
    Ok(bytes)
}

#[cfg(not(any(unix, windows)))]
fn random_bytes<const N: usize>() -> Result<[u8; N]> {
    Err(Error::refused(
        "当前平台没有可用的随机源，crew serve 只支持 unix（含 WSL）和 Windows",
        "在 WSL、Linux、macOS 或 Windows 上运行 crew serve",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_is_64_hex_and_differs() {
        let a = generate().unwrap();
        let b = generate().unwrap();
        assert_eq!(a.len(), 64);
        assert!(
            a.bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        );
        assert_ne!(a, b);
    }

    #[test]
    fn nonce_is_32_hex_and_differs() {
        let a = nonce().unwrap();
        assert_eq!(a.len(), 32);
        assert!(a.bytes().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, nonce().unwrap());
    }
}
