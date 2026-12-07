//! The frames of `crew serve --stdio` (PLAN §4.31.2): a 9-byte header
//! `channel u32 LE`, `kind u8`, `len u32 LE`, then `len` bytes of payload,
//! the same layout as hc connect. The shell does not depend on the main
//! crate, so this is its own copy of `crew::serve::stdio::frame`; the two
//! `frame_bytes_match_the_desktop_wire` tests pin the same bytes.

use std::io::{BufRead, Read};

/// The line serve writes before the hello frame. Anything before it (a
/// notice `wsl.exe` printed, say) is skipped.
pub const MAGIC: &[u8] = b"CREW-STDIO/1\n";

/// At most this much output may come before [`MAGIC`].
pub const PREAMBLE_LIMIT: usize = 64 * 1024;

pub const MAX_FRAME: u32 = 16 * 1024 * 1024;

const HEADER: usize = 9;

pub const HELLO: u8 = 0x01;
pub const REQUEST: u8 = 0x10;
pub const RESPONSE: u8 = 0x11;
pub const TERM_OPEN: u8 = 0x20;
pub const TERM_TEXT: u8 = 0x21;
pub const TERM_DATA: u8 = 0x22;
pub const TERM_CREDIT: u8 = 0x23;
pub const TERM_CLOSE: u8 = 0x24;
pub const TERM_ERROR: u8 = 0x25;
/// serve pushes this on its own (PLAN §4.35.6): channel 0, a JSON text
/// such as `{"topic":"staff"}` that the shell never reads.
pub const EVENT: u8 = 0x30;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub channel: u32,
    pub kind: u8,
    pub payload: Vec<u8>,
}

pub fn encode(channel: u32, kind: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER + payload.len());
    out.extend_from_slice(&channel.to_le_bytes());
    out.push(kind);
    let len = u32::try_from(payload.len()).unwrap_or(MAX_FRAME);
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(payload);
    out
}

/// One frame; `Ok(None)` is EOF on a frame boundary.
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

/// Reads up to and including the [`MAGIC`] line and returns what came before
/// it, line by line, for the log.
pub fn skip_preamble<R: BufRead>(input: &mut R) -> std::io::Result<Vec<String>> {
    let mut skipped = Vec::new();
    let mut seen = 0usize;
    loop {
        let mut line = Vec::new();
        let n = input
            .by_ref()
            .take((PREAMBLE_LIMIT + MAGIC.len()) as u64)
            .read_until(b'\n', &mut line)?;
        if n == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "crew serve ended its output before the CREW-STDIO/1 line",
            ));
        }
        if line == MAGIC {
            return Ok(skipped);
        }
        seen += n;
        if seen > PREAMBLE_LIMIT {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "crew serve wrote over 64 KiB before the CREW-STDIO/1 line",
            ));
        }
        skipped.push(String::from_utf8_lossy(&line).trim_end().to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Same bytes as `crew::serve::stdio::frame::tests::frame_bytes_match_the_desktop_wire`.
    #[test]
    fn frame_bytes_match_the_desktop_wire() {
        let bytes = encode(7, TERM_DATA, b"hi");
        assert_eq!(bytes, [7, 0, 0, 0, 0x22, 2, 0, 0, 0, b'h', b'i']);
        let back = read_frame(&mut bytes.as_slice()).unwrap().unwrap();
        assert_eq!(
            back,
            Frame {
                channel: 7,
                kind: TERM_DATA,
                payload: b"hi".to_vec()
            }
        );
        assert!(read_frame(&mut [].as_slice()).unwrap().is_none());
        assert!(read_frame(&mut &bytes[..4]).is_err());
    }

    #[test]
    fn the_preamble_is_skipped_up_to_the_magic_line() {
        let mut input = b"wsl: a notice\r\nCREW-STDIO/1\n\x01".as_slice();
        let skipped = skip_preamble(&mut input).unwrap();
        assert_eq!(skipped, ["wsl: a notice"]);
        assert_eq!(input, b"\x01");

        let mut none = b"no magic here\n".as_slice();
        assert!(skip_preamble(&mut none).is_err());

        let flood = vec![b'x'; PREAMBLE_LIMIT + 10];
        let mut flood = flood.as_slice();
        assert!(skip_preamble(&mut flood).is_err());
    }
}
