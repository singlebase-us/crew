//! HTTP 模式的启动 token。随机源在 `crate::infra::random`（选型理由见 docs/PLAN.md §2）。

use crate::error::Result;

const TOKEN_BYTES: usize = 32;

/// 32 字节随机数的十六进制（64 个字符）。
pub fn generate() -> Result<String> {
    crate::infra::random::hex::<TOKEN_BYTES>()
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
}
