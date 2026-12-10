//! Image sniffing and bounded previews.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ImageKind {
    Png,
    Jpeg,
    Gif,
    Webp,
    Bmp,
    Ico,
    Avif,
    Svg,
}

impl ImageKind {
    pub fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::Webp => "image/webp",
            Self::Bmp => "image/bmp",
            Self::Ico => "image/x-icon",
            Self::Avif => "image/avif",
            Self::Svg => "image/svg+xml",
        }
    }
}

pub(super) fn sniff(path: &str, data: &[u8]) -> Option<ImageKind> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(ImageKind::Png);
    }
    if data.starts_with(&[0xff, 0xd8, 0xff]) {
        return Some(ImageKind::Jpeg);
    }
    if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        return Some(ImageKind::Gif);
    }
    if data.len() >= 12 && data.starts_with(b"RIFF") && &data[8..12] == b"WEBP" {
        return Some(ImageKind::Webp);
    }
    if data.starts_with(b"BM") {
        return Some(ImageKind::Bmp);
    }
    if data.starts_with(&[0, 0, 1, 0]) {
        return Some(ImageKind::Ico);
    }
    if data.len() >= 12 && &data[4..8] == b"ftyp" && matches!(&data[8..12], b"avif" | b"avis") {
        return Some(ImageKind::Avif);
    }
    if path.to_ascii_lowercase().ends_with(".svg") && svg(data).unwrap_or(false) {
        return Some(ImageKind::Svg);
    }
    None
}

fn svg(data: &[u8]) -> Option<bool> {
    let text = String::from_utf8_lossy(&data[..data.len().min(4096)]);
    let mut s = text.trim_start_matches('\u{feff}').trim_start();
    loop {
        if let Some(rest) = s.strip_prefix("<?xml") {
            s = rest.split_once("?>")?.1.trim_start();
        } else if let Some(rest) = s.strip_prefix("<!--") {
            s = rest.split_once("-->")?.1.trim_start();
        } else if let Some(rest) = s.strip_prefix("<!DOCTYPE") {
            s = rest.split_once('>')?.1.trim_start();
        } else {
            return Some(
                s.strip_prefix("<svg")
                    .and_then(|rest| rest.chars().next())
                    .is_some_and(|ch| ch.is_whitespace() || matches!(ch, '>' | '/')),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_supported_headers_and_svg_prologues() {
        let cases: &[(&str, &[u8], ImageKind)] = &[
            ("f.png", b"\x89PNG\r\n\x1a\n", ImageKind::Png),
            ("f.jpg", b"\xff\xd8\xff", ImageKind::Jpeg),
            ("f.gif", b"GIF89a", ImageKind::Gif),
            ("f.webp", b"RIFF0000WEBP", ImageKind::Webp),
            ("f.bmp", b"BM", ImageKind::Bmp),
            ("f.ico", &[0, 0, 1, 0], ImageKind::Ico),
            ("f.avif", b"0000ftypavif", ImageKind::Avif),
            (
                "f.svg",
                b"\xef\xbb\xbf<?xml version=\"1.0\"?><!-- note --><!DOCTYPE svg><svg xmlns=\"x\">",
                ImageKind::Svg,
            ),
        ];
        for (path, bytes, kind) in cases {
            assert_eq!(sniff(path, bytes), Some(*kind), "{path}");
        }
        assert_eq!(sniff("f.svg", b"<html/>"), None);
        assert_eq!(sniff("f.bin", b"<svg/>"), None);
        assert_eq!(ImageKind::Png.mime(), "image/png");
        assert_eq!(sniff("pointer.svg", b"version https://git-lfs.github.com/spec/v1\noid sha256:0123456789abcdef\nsize 123"), None);
    }
}
