//! `crew serve --stdio` 的帧（PLAN §4.31.2）：9 字节头 `channel u32 LE`、`kind u8`、`len u32 LE`，
//! 然后 `len` 字节 payload；布局与 hc connect 相同。外壳（`desktop/src/wire.rs`）有一份对应的
//! 实现：它不依赖主 crate，两边各写一份，由两边的单测钉住同一组字节。

use std::io::Read;

/// hello 之前的那一行：外壳跳过它之前的任何输出（例如 `wsl.exe` 自己打的提示）。
pub const MAGIC: &[u8] = b"CREW-STDIO/1\n";

/// 单帧上限，同 hc connect。
pub const MAX_FRAME: u32 = 16 * 1024 * 1024;

const HEADER: usize = 9;

/// 帧的种类；方向与 payload 见 PLAN §4.31.2 的表。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Hello = 0x01,
    Request = 0x10,
    Response = 0x11,
    TermOpen = 0x20,
    TermText = 0x21,
    TermData = 0x22,
    TermCredit = 0x23,
    TermClose = 0x24,
    TermError = 0x25,
    /// serve 主动推送（PLAN §4.35.6）：channel 0，payload 如 `{"topic":"staff"}`。
    Event = 0x30,
}

impl Kind {
    pub fn from_u8(value: u8) -> Option<Kind> {
        Some(match value {
            0x01 => Kind::Hello,
            0x10 => Kind::Request,
            0x11 => Kind::Response,
            0x20 => Kind::TermOpen,
            0x21 => Kind::TermText,
            0x22 => Kind::TermData,
            0x23 => Kind::TermCredit,
            0x24 => Kind::TermClose,
            0x25 => Kind::TermError,
            0x30 => Kind::Event,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub channel: u32,
    pub kind: u8,
    pub payload: Vec<u8>,
}

/// 一帧的字节。payload 超过 [`MAX_FRAME`] 是调用方的 bug（终端数据由 hc 分帧，远小于上限）。
pub fn encode(channel: u32, kind: Kind, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER + payload.len());
    out.extend_from_slice(&channel.to_le_bytes());
    out.push(kind as u8);
    let len = u32::try_from(payload.len()).unwrap_or(MAX_FRAME);
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(payload);
    out
}

/// 读一帧；`Ok(None)` 是在帧边界上读到 EOF。帧读到一半断了、或声称超过上限，是错误。
pub fn read_frame<R: Read>(input: &mut R) -> std::io::Result<Option<Frame>> {
    let mut header = [0_u8; HEADER];
    let mut filled = 0;
    while filled < HEADER {
        match input.read(&mut header[filled..]) {
            Ok(0) if filled == 0 => return Ok(None),
            Ok(0) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "the stream ended inside a frame header",
                ));
            }
            Ok(n) => filled += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    let channel = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    let len = u32::from_le_bytes([header[5], header[6], header[7], header[8]]);
    if len > MAX_FRAME {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("a frame claims {len} bytes, over the 16 MiB limit"),
        ));
    }
    let mut payload = vec![0_u8; len as usize];
    input.read_exact(&mut payload)?;
    Ok(Some(Frame {
        channel,
        kind: header[4],
        payload,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 与 `desktop/src/wire.rs` 的同名测试钉住同一组字节：两边各写一份编解码，不能各改各的。
    #[test]
    fn frame_bytes_match_the_desktop_wire() {
        let bytes = encode(7, Kind::TermData, b"hi");
        assert_eq!(bytes, [7, 0, 0, 0, 0x22, 2, 0, 0, 0, b'h', b'i']);
        let back = read_frame(&mut bytes.as_slice()).unwrap().unwrap();
        assert_eq!(
            back,
            Frame {
                channel: 7,
                kind: 0x22,
                payload: b"hi".to_vec()
            }
        );
    }

    #[test]
    fn eof_on_a_boundary_is_none_and_inside_a_frame_is_an_error() {
        assert!(read_frame(&mut [].as_slice()).unwrap().is_none());
        let cut = &encode(1, Kind::Request, b"{}")[..5];
        assert!(read_frame(&mut &cut[..]).is_err());
        let body_cut = &encode(1, Kind::Request, b"{}")[..10];
        assert!(read_frame(&mut &body_cut[..]).is_err());
    }

    #[test]
    fn oversized_frames_are_refused() {
        let mut bytes = vec![1, 0, 0, 0, 0x10];
        bytes.extend_from_slice(&(MAX_FRAME + 1).to_le_bytes());
        let err = read_frame(&mut bytes.as_slice()).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
    }

    #[test]
    fn every_kind_round_trips_through_its_byte() {
        for kind in [
            Kind::Hello,
            Kind::Request,
            Kind::Response,
            Kind::TermOpen,
            Kind::TermText,
            Kind::TermData,
            Kind::TermCredit,
            Kind::TermClose,
            Kind::TermError,
            Kind::Event,
        ] {
            assert_eq!(Kind::from_u8(kind as u8), Some(kind));
        }
        assert_eq!(Kind::from_u8(0x99), None);
    }
}
