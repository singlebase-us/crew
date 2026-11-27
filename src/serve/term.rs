//! 终端查看（DESIGN 第 12 条）：M0 只读快照 `GET /api/terminals/<addr>/screen`。
//!
//! 请求先过 [`guard`](super::guard)：`Host` 白名单、`Origin` 同源、token 三选一。
//! 实时画面（M1）与接管输入（M2）不在这里。

use super::Server;
use super::reply::Reply;
use crate::hc;

/// `/api/terminals/<address>/<sub>` 的子路径。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Sub {
    /// M0：`hc read` 的快照。
    Screen,
}

/// 切出终端地址与子路径。地址里可能有 `/`（远端终端 `wsl/t67`），所以从最后一段切。
pub(super) fn split(path: &str) -> Option<(&str, Sub)> {
    let rest = path.strip_prefix("/api/terminals/")?;
    let (address, tail) = rest.rsplit_once('/')?;
    let sub = match tail {
        "screen" => Sub::Screen,
        _ => return None,
    };
    if address.is_empty() || address.contains("..") {
        return None;
    }
    Some((address, sub))
}

impl Server {
    /// M0：`GET /api/terminals/<addr>/screen`，字段名照 `hc read --json`。
    pub(super) fn terminal_screen(&self, address: &str) -> crate::error::Result<Reply> {
        let screen = hc::screen(address)?;
        Reply::json(&serde_json::to_value(screen).map_err(crate::view::json_error)?)
    }
}

#[cfg(test)]
mod tests {
    use super::{Sub, split};

    #[test]
    fn split_accepts_the_screen_path() {
        assert_eq!(split("/api/terminals/t1/screen"), Some(("t1", Sub::Screen)));
    }

    #[test]
    fn split_keeps_remote_addresses_whole() {
        assert_eq!(
            split("/api/terminals/wsl/t67/screen"),
            Some(("wsl/t67", Sub::Screen))
        );
    }

    #[test]
    fn split_rejects_other_paths() {
        assert_eq!(split("/api/terminals"), None);
        assert_eq!(split("/api/terminals/t1"), None);
        assert_eq!(split("/api/terminals/t1/other"), None);
        assert_eq!(split("/api/terminals//screen"), None);
        assert_eq!(split("/api/terminals/../screen"), None);
    }
}
