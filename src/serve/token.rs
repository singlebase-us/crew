//! 启动 token 和首页 style nonce。随机源在 `crate::infra::random`（选型理由见 docs/PLAN.md §2）。

use crate::error::Result;

const TOKEN_BYTES: usize = 32;
const NONCE_BYTES: usize = 16;

/// 32 字节随机数的十六进制（64 个字符）。
pub fn generate() -> Result<String> {
    crate::infra::random::hex::<TOKEN_BYTES>()
}

/// 首页 CSP `style-src` 的 nonce（PLAN §4.9）：16 字节随机数的十六进制，每次响应一个。
pub fn nonce() -> Result<String> {
    crate::infra::random::hex::<NONCE_BYTES>()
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
