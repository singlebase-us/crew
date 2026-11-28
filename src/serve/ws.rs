//! 手写的 RFC 6455 服务端子集（DESIGN 第 13、19 条：不加依赖、CSP 指令集不变）。
//!
//! 服务端帧只发文本 / 二进制 / 关闭 / ping；客户端帧只读小帧（[`read_client_frame`]）：
//! 终端页只发尺寸、接管 / 释放消息和接管期间的按键（页面按 [`MAX_CLIENT_PAYLOAD`] 切块），
//! 外加浏览器自动回的 pong 和关页面时的 close。流控回执（CREDIT）
//! 由服务端按已写字节数直接回给 hc，不经过浏览器。

use sha1_smol::Sha1;
use std::io::{Error, ErrorKind, Read, Result};

/// RFC 6455 §1.3 的固定 GUID。
const GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub(super) const OPCODE_TEXT: u8 = 0x1;
pub(super) const OPCODE_BINARY: u8 = 0x2;
pub(super) const OPCODE_CLOSE: u8 = 0x8;
pub(super) const OPCODE_PING: u8 = 0x9;
pub(super) const OPCODE_PONG: u8 = 0xA;
/// 客户端帧的 payload 上限。尺寸消息只有二十几个字节，控制帧按 RFC 不超过 125，
/// 按键帧由页面切成不超过这么大（`web/src/term/input.ts` 的 `MAX_FRAME_BYTES`）；
/// 更大的帧不是终端页发的，不为它分配内存，直接断开。
pub(super) const MAX_CLIENT_PAYLOAD: usize = 1024;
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

/// 一帧客户端帧（已去掩码）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ClientFrame {
    /// 分片消息的后续帧 `fin` 为 false 或 opcode 为 0；终端页不发分片，调用方直接丢。
    pub fin: bool,
    pub opcode: u8,
    pub payload: Vec<u8>,
}

/// 读一帧客户端帧（RFC 6455 §5.2）。没加掩码（§5.1 要求服务端断开）、超过
/// [`MAX_CLIENT_PAYLOAD`]、或流断了，都是 `Err`：调用方关连接。
pub(super) fn read_client_frame<R: Read + ?Sized>(input: &mut R) -> Result<ClientFrame> {
    let mut head = [0_u8; 2];
    input.read_exact(&mut head)?;
    let fin = head[0] & 0x80 != 0;
    let opcode = head[0] & 0x0f;
    if head[1] & 0x80 == 0 {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "client frame is not masked",
        ));
    }
    let len = match head[1] & 0x7f {
        126 => {
            let mut ext = [0_u8; 2];
            input.read_exact(&mut ext)?;
            usize::from(u16::from_be_bytes(ext))
        }
        // 64 位长度一定超过上限，不必读出来。
        127 => usize::MAX,
        short => usize::from(short),
    };
    if len > MAX_CLIENT_PAYLOAD {
        return Err(Error::new(
            ErrorKind::InvalidData,
            "client frame is over the size limit",
        ));
    }
    let mut mask = [0_u8; 4];
    input.read_exact(&mut mask)?;
    let mut payload = vec![0_u8; len];
    input.read_exact(&mut payload)?;
    for (index, byte) in payload.iter_mut().enumerate() {
        *byte ^= mask[index % 4];
    }
    Ok(ClientFrame {
        fin,
        opcode,
        payload,
    })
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
    use super::{
        ClientFrame, MAX_CLIENT_PAYLOAD, OPCODE_BINARY, OPCODE_CLOSE, OPCODE_PING, OPCODE_PONG,
        OPCODE_TEXT, accept_key, frame, read_client_frame,
    };

    /// 客户端帧：FIN + opcode、掩码位 + 长度、4 字节掩码、异或后的 payload。
    fn masked(first: u8, payload: &[u8]) -> Vec<u8> {
        let mask = [0x37, 0xfa, 0x21, 0x3d];
        let mut out = vec![first];
        if payload.len() <= 125 {
            out.push(0x80 | payload.len() as u8);
        } else {
            out.push(0x80 | 126);
            out.extend_from_slice(&(payload.len() as u16).to_be_bytes());
        }
        out.extend_from_slice(&mask);
        out.extend(payload.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
        out
    }

    /// RFC 6455 §5.7 的例子：掩码过的文本帧 "Hello"。
    #[test]
    fn read_client_frame_unmasks_the_rfc_example() {
        let bytes = [
            0x81, 0x85, 0x37, 0xfa, 0x21, 0x3d, 0x7f, 0x9f, 0x4d, 0x51, 0x58,
        ];
        assert_eq!(
            read_client_frame(&mut bytes.as_slice()).expect("frame"),
            ClientFrame {
                fin: true,
                opcode: OPCODE_TEXT,
                payload: b"Hello".to_vec(),
            }
        );
    }

    #[test]
    fn read_client_frame_reads_consecutive_frames_and_16_bit_lengths() {
        let long = vec![b'x'; 300];
        let mut stream = masked(0x80 | OPCODE_PONG, &[0, 0, 0, 7]);
        stream.extend_from_slice(&masked(0x80 | OPCODE_TEXT, &long));
        stream.extend_from_slice(&masked(OPCODE_TEXT, b"part"));
        let mut input = stream.as_slice();
        let pong = read_client_frame(&mut input).expect("pong");
        assert_eq!((pong.opcode, pong.payload), (OPCODE_PONG, vec![0, 0, 0, 7]));
        let text = read_client_frame(&mut input).expect("text");
        assert_eq!((text.fin, text.payload.len()), (true, 300));
        let part = read_client_frame(&mut input).expect("fragment");
        assert!(!part.fin, "FIN 位要原样报出来");
        assert!(read_client_frame(&mut input).is_err(), "流结束是错误");
    }

    #[test]
    fn read_client_frame_rejects_unmasked_and_oversized_frames() {
        let unmasked = [0x81, 0x02, b'h', b'i'];
        let error = read_client_frame(&mut unmasked.as_slice()).expect_err("unmasked");
        assert!(error.to_string().contains("not masked"));
        let big = masked(0x80 | OPCODE_BINARY, &vec![0_u8; MAX_CLIENT_PAYLOAD + 1]);
        let error = read_client_frame(&mut big.as_slice()).expect_err("too big");
        assert!(error.to_string().contains("size limit"));
        // 64 位长度：只给出头部，不该去读（更不该分配）后面的 8 字节长度和 payload。
        let huge = [0x82, 0x80 | 127];
        let error = read_client_frame(&mut huge.as_slice()).expect_err("64-bit length");
        assert!(error.to_string().contains("size limit"));
    }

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
