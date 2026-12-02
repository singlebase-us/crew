//! HTTP 模式下每个请求的安全校验：Host → Origin → token。纯函数，不碰网络，便于单元测试。
//!
//! 2026-12-03 起 app 走 `crew serve --stdio`（PLAN §4.31），HTTP 监听只留给测试和调试，
//! 合法客户端只有不带 `Origin` 的程序（测试、`curl`、联调脚本）。威胁模型：本机其他网页
//! （恶意站点、DNS rebinding）通过浏览器访问 127.0.0.1 上的接口。Host 白名单挡住 rebinding；
//! 浏览器对跨源 fetch、非 GET 请求和所有 WebSocket 握手都带 `Origin`，所以**带 `Origin` 的请求
//! 一律拒绝**就挡住了网页；`<img src>` 这类不带 `Origin` 的 GET 读不到响应，也过不了 token。
//! token 只认请求头 `X-Crew-Token`（不进 URL、不下发 cookie）。同一系统用户的进程能读 /proc
//! 拿到 token，这不在防护范围内（DESIGN 第 9 条）。

/// 校验需要的请求信息，由 HTTP 壳从原始请求里抽出来。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RequestMeta<'a> {
    pub host: Option<&'a str>,
    pub origin: Option<&'a str>,
    pub token_header: Option<&'a str>,
}

/// 拒绝原因：HTTP 状态码、错误与提示。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reject {
    pub status: u16,
    pub error: &'static str,
    pub hint: &'static str,
}

/// 写请求（POST / PUT / DELETE）请求体的上限。
pub const MAX_BODY: usize = 256 * 1024;

/// 写请求额外需要的请求信息。`content_length` 为 `None` 表示没有该头（例如分块传输）。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct WriteMeta<'a> {
    pub content_type: Option<&'a str>,
    pub content_length: Option<usize>,
}

pub struct Guard {
    port: u16,
    token: String,
}

impl Guard {
    pub fn new(port: u16, token: String) -> Self {
        Guard { port, token }
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    /// 只查 Host 白名单（说明页 `/` 用：不含数据，旧版 app 不带 token 也要看得到）。
    pub fn check_host(&self, host: Option<&str>) -> Result<(), Reject> {
        if self.host_allowed(host.map(str::trim).unwrap_or("")) {
            return Ok(());
        }
        Err(Reject {
            status: 403,
            error: "host is not in the allowlist",
            hint: "use the http://127.0.0.1:<port>/ address printed by crew serve, or localhost:<port>",
        })
    }

    pub fn check(&self, req: &RequestMeta<'_>) -> Result<(), Reject> {
        self.check_host(req.host)?;
        if req.origin.is_some() {
            return Err(Reject {
                status: 403,
                error: "requests from web pages are refused",
                hint: "crew serve over HTTP is for tests and debugging; send requests without an Origin header (the crew app uses crew serve --stdio)",
            });
        }
        if req.token_header.is_some_and(|t| self.matches(t)) {
            return Ok(());
        }
        Err(Reject {
            status: 401,
            error: "missing or wrong token",
            hint: "send the token from the address crew serve printed on startup in the X-Crew-Token header",
        })
    }

    /// 写请求在 [`Guard::check`] 之后的附加校验（PLAN §4.7）：有请求体时只收 JSON、请求体不超过
    /// [`MAX_BODY`]。
    pub fn check_write(&self, req: &WriteMeta<'_>) -> Result<(), Reject> {
        if req.content_length.is_some_and(|n| n > MAX_BODY) {
            return Err(Reject {
                status: 413,
                error: "request body is over 256 KiB",
                hint: "shorten the content; PROFILE.md has a smaller character limit",
            });
        }
        let has_body = req.content_length.is_none_or(|n| n > 0);
        let is_json = req.content_type.is_some_and(|ct| {
            ct.split(';')
                .next()
                .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("application/json"))
        });
        if has_body && !is_json {
            return Err(Reject {
                status: 415,
                error: "a write request body must be application/json",
                hint: "send Content-Type: application/json with a JSON object",
            });
        }
        Ok(())
    }

    fn host_allowed(&self, host: &str) -> bool {
        let Some((name, port)) = host.rsplit_once(':') else {
            return false;
        };
        port.parse::<u16>().ok() == Some(self.port)
            && (name == "127.0.0.1" || name.eq_ignore_ascii_case("localhost"))
    }

    /// 定长比较：耗时不随首个不同字节的位置变化。
    fn matches(&self, candidate: &str) -> bool {
        let (a, b) = (self.token.as_bytes(), candidate.as_bytes());
        a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "abc123";

    fn guard() -> Guard {
        Guard::new(7878, TOKEN.to_owned())
    }

    fn ok_meta() -> RequestMeta<'static> {
        RequestMeta {
            host: Some("127.0.0.1:7878"),
            token_header: Some(TOKEN),
            ..RequestMeta::default()
        }
    }

    #[test]
    fn host_whitelist() {
        let g = guard();
        for host in ["127.0.0.1:7878", "localhost:7878", "LOCALHOST:7878"] {
            let meta = RequestMeta {
                host: Some(host),
                ..ok_meta()
            };
            assert_eq!(g.check(&meta), Ok(()), "{host}");
        }
        for host in [
            "",
            "127.0.0.1",
            "127.0.0.1:7879",
            "evil.example:7878",
            "127.0.0.1.evil.example:7878",
            "[::1]:7878",
        ] {
            let meta = RequestMeta {
                host: Some(host),
                ..ok_meta()
            };
            assert_eq!(g.check(&meta).unwrap_err().status, 403, "{host}");
        }
        let meta = RequestMeta {
            host: None,
            ..ok_meta()
        };
        assert_eq!(g.check(&meta).unwrap_err().status, 403);
    }

    /// PLAN §4.31：serve 不再提供页面，浏览器发出的请求（都带 Origin）一律拒绝，同源的也一样。
    #[test]
    fn any_origin_is_refused() {
        let g = guard();
        for origin in [
            "http://127.0.0.1:7878",
            "http://localhost:7878",
            "http://tauri.localhost",
            "tauri://localhost",
            "http://evil.example",
            "null",
            "",
        ] {
            let meta = RequestMeta {
                origin: Some(origin),
                ..ok_meta()
            };
            let reject = g.check(&meta).unwrap_err();
            assert_eq!(reject.status, 403, "{origin}");
            assert!(reject.hint.contains("Origin"), "{origin}");
        }
    }

    #[test]
    fn only_the_token_header_counts() {
        let g = guard();
        let base = RequestMeta {
            host: Some("localhost:7878"),
            ..RequestMeta::default()
        };
        assert_eq!(g.check(&base).unwrap_err().status, 401);
        for bad in ["abc124", "abc12", "", "abc1234"] {
            let meta = RequestMeta {
                token_header: Some(bad),
                ..base.clone()
            };
            assert_eq!(g.check(&meta).unwrap_err().status, 401, "{bad}");
        }
        let good = RequestMeta {
            token_header: Some(TOKEN),
            ..base
        };
        assert_eq!(g.check(&good), Ok(()));
    }

    fn write_meta() -> WriteMeta<'static> {
        WriteMeta {
            content_type: Some("application/json; charset=utf-8"),
            content_length: Some(10),
        }
    }

    #[test]
    fn write_body_type_and_size() {
        let g = guard();
        assert_eq!(g.check_write(&write_meta()), Ok(()));
        for ct in [None, Some("text/plain"), Some("application/jsonx")] {
            let meta = WriteMeta {
                content_type: ct,
                ..write_meta()
            };
            assert_eq!(g.check_write(&meta).unwrap_err().status, 415, "{ct:?}");
        }
        let empty = WriteMeta {
            content_type: None,
            content_length: Some(0),
        };
        assert_eq!(g.check_write(&empty), Ok(()));
        let big = WriteMeta {
            content_length: Some(MAX_BODY + 1),
            ..write_meta()
        };
        assert_eq!(g.check_write(&big).unwrap_err().status, 413);
    }
}
