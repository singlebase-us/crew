//! 手写的 RFC 6455 服务端子集（DESIGN 第 13、19 条：不加依赖、CSP 指令集不变）。
//!
//! 只写不读：M1 是只读画面，流控回执（CREDIT）由服务端按已写字节数直接回给 hc，
//! 不经过浏览器，所以这条连接上不存在客户端→服务端的帧。M2 的输入转发需要读客户端帧，
//! 挂载点见 [`super::term`] 里 `pump` 的说明。

use sha1_smol::Sha1;

/// RFC 6455 §1.3 的固定 GUID。
const GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub(super) const OPCODE_TEXT: u8 = 0x1;
pub(super) const OPCODE_BINARY: u8 = 0x2;
pub(super) const OPCODE_CLOSE: u8 = 0x8;
pub(super) const OPCODE_PING: u8 = 0x9;
/// 16 位长度编码的上限；再长用 64 位。
const MAX_U16_PAYLOAD: usize = 65_535;

/// `Sec-WebSocket-Accept`：`base64(sha1(key + GUID))`（RFC 6455 §4.2.2）。
pub(super) fn accept_key(key: &str) -> String {
    let mut hasher = Sha1::new();
    hasher.update(key.as_bytes());
    hasher.update(GUID.as_bytes());
    base64(&hasher.digest().bytes())
}

/// 服务端帧：不加掩码（RFC 6455 §5.1），长度按 125 / 16 位 / 64 位选编码。
pub(super) fn frame(opcode: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 10);
    // FIN 恒为 1：不分片。
    out.push(0x80 | opcode);
    match payload.len() {
        len if len <= 125 => out.push(len as u8),
        len if len <= MAX_U16_PAYLOAD => {
            out.push(126);
            out.extend_from_slice(&(len as u16).to_be_bytes());
        }
        len => {
            out.push(127);
            out.extend_from_slice(&(len as u64).to_be_bytes());
        }
    }
    out.extend_from_slice(payload);
    out
}

/// 标准 base64（RFC 4648 §4，带 `=` 补齐）；只要 12 行，不值得引一个 crate。
fn base64(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let bytes = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let triple = (u32::from(bytes[0]) << 16) | (u32::from(bytes[1]) << 8) | u32::from(bytes[2]);
        out.push(char::from(ALPHABET[(triple >> 18) as usize & 0x3f]));
        out.push(char::from(ALPHABET[(triple >> 12) as usize & 0x3f]));
        let third = if chunk.len() > 1 {
            char::from(ALPHABET[(triple >> 6) as usize & 0x3f])
        } else {
            '='
        };
        let fourth = if chunk.len() > 2 {
            char::from(ALPHABET[triple as usize & 0x3f])
        } else {
            '='
        };
        out.push(third);
        out.push(fourth);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{OPCODE_BINARY, OPCODE_CLOSE, OPCODE_PING, OPCODE_TEXT, accept_key, frame};

    /// RFC 6455 §1.3 的官方向量。
    #[test]
    fn accept_key_matches_the_rfc_example() {
        assert_eq!(
            accept_key("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
    }

    #[test]
    fn base64_pads_and_matches_the_rfc_4648_vectors() {
        assert_eq!(super::base64(b""), "");
        assert_eq!(super::base64(b"f"), "Zg==");
        assert_eq!(super::base64(b"fo"), "Zm8=");
        assert_eq!(super::base64(b"foo"), "Zm9v");
        assert_eq!(super::base64(b"foob"), "Zm9vYg==");
        assert_eq!(super::base64(b"hello"), "aGVsbG8=");
    }

    #[test]
    fn frames_carry_fin_and_choose_the_length_encoding() {
        assert_eq!(frame(OPCODE_BINARY, b"hi"), vec![0x82, 0x02, b'h', b'i']);
        assert_eq!(&frame(OPCODE_PING, b"")[..2], &[0x89_u8, 0x00][..]);
        assert_eq!(&frame(OPCODE_TEXT, b"{}")[..2], &[0x81_u8, 0x02][..]);
        let medium = frame(OPCODE_BINARY, &[0_u8; 200]);
        assert_eq!(&medium[..4], &[0x82_u8, 126, 0x00, 200][..]);
        let large = frame(OPCODE_BINARY, &[0_u8; 70_000]);
        assert_eq!(&large[..2], &[0x82_u8, 127][..]);
        assert_eq!(&large[2..10], &70_000_u64.to_be_bytes()[..]);
        assert_eq!(large.len(), 10 + 70_000);
    }

    #[test]
    fn close_frames_carry_the_status_code() {
        assert_eq!(
            frame(OPCODE_CLOSE, &1000_u16.to_be_bytes()),
            vec![0x88, 0x02, 0x03, 0xe8]
        );
    }
}
