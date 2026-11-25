//! 每个请求的安全校验：Host → Origin → token。纯函数，不碰网络，便于单元测试。
//!
//! 威胁模型：本机其他网页（恶意站点、DNS rebinding）通过浏览器访问 127.0.0.1 上的接口。
//! Host 白名单挡住 rebinding，Origin 同源挡住跨站 fetch，token 挡住不知道地址的本机进程
//! 和浏览器里的其他来源。同一系统用户的进程能读 /proc 拿到 token，这不在防护范围内（DESIGN 第 9 条）。

/// 校验需要的请求信息，由 HTTP 壳从原始请求里抽出来。
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RequestMeta<'a> {
    pub host: Option<&'a str>,
    pub origin: Option<&'a str>,
    pub cookie: Option<&'a str>,
    pub token_header: Option<&'a str>,
    pub query_token: Option<&'a str>,
}

/// 通过校验时 token 的来源；`Query` 表示需要下发 cookie。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Via {
    Query,
    Header,
    Cookie,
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
    pub origin: Option<&'a str>,
    pub crew_request: Option<&'a str>,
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

    /// cookie 不区分端口，名字带上端口，几个 `crew serve` 同时开不会互相覆盖。
    pub fn cookie_name(&self) -> String {
        format!("crew_token_{}", self.port)
    }

    pub fn check(&self, req: &RequestMeta<'_>) -> Result<Via, Reject> {
        let host = req.host.map(str::trim).unwrap_or("");
        if !self.host_allowed(host) {
            return Err(Reject {
                status: 403,
                error: "host is not in the allowlist",
                hint: "open the http://127.0.0.1:<port>/ address printed by crew serve, or use localhost:<port>",
            });
        }
        if let Some(origin) = req.origin {
            let same = origin
                .strip_prefix("http://")
                .is_some_and(|rest| rest.eq_ignore_ascii_case(host));
            if !same {
                return Err(Reject {
                    status: 403,
                    error: "cross-origin request refused",
                    hint: "only requests from the crew serve page are accepted; open the page at the address crew serve printed",
                });
            }
        }
        if req.query_token.is_some_and(|t| self.matches(t)) {
            return Ok(Via::Query);
        }
        if req.token_header.is_some_and(|t| self.matches(t)) {
            return Ok(Via::Header);
        }
        let name = self.cookie_name();
        let from_cookie = req
            .cookie
            .into_iter()
            .flat_map(|c| c.split(';'))
            .filter_map(|pair| pair.trim().split_once('='))
            .any(|(k, v)| k == name && self.matches(v));
        if from_cookie {
            return Ok(Via::Cookie);
        }
        Err(Reject {
            status: 401,
            error: "missing or wrong token",
            hint: "open the full address crew serve printed on startup (with ?token=); with curl, send the X-Crew-Token header",
        })
    }

    /// 写请求在 [`Guard::check`] 之后的附加校验（PLAN §4.7）：必须带 Origin（同源已由
    /// `check` 核对）、必须带 `X-Crew-Request: 1`、有请求体时只收 JSON、请求体不超过 [`MAX_BODY`]。
    /// 跨站页面能让浏览器带上 cookie，但加不了自定义头；缺 Origin 的请求不是浏览器页面发出的写请求。
    pub fn check_write(&self, req: &WriteMeta<'_>) -> Result<(), Reject> {
        if req.origin.is_none() {
            return Err(Reject {
                status: 403,
                error: "write request is missing Origin",
                hint: "writes are only accepted from the crew serve page; when testing with curl, add -H 'Origin: http://127.0.0.1:<port>'",
            });
        }
        if req.crew_request.map(str::trim) != Some("1") {
            return Err(Reject {
                status: 403,
                error: "write request is missing X-Crew-Request: 1",
                hint: "use the crew serve page; when testing with curl, add -H 'X-Crew-Request: 1'",
            });
        }
        if req.content_length.is_some_and(|n| n > MAX_BODY) {
            return Err(Reject {
                status: 413,
                error: "request body is over 256 KiB",
                hint: "shorten the content; PROFILE.md and the handoff have smaller character limits",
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
            assert_eq!(g.check(&meta), Ok(Via::Header), "{host}");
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

    #[test]
    fn origin_must_match_host() {
        let g = guard();
        let same = RequestMeta {
            origin: Some("http://127.0.0.1:7878"),
            ..ok_meta()
        };
        assert_eq!(g.check(&same), Ok(Via::Header));
        for origin in [
            "http://localhost:7878",
            "https://127.0.0.1:7878",
            "http://evil.example",
            "null",
        ] {
            let meta = RequestMeta {
                origin: Some(origin),
                ..ok_meta()
            };
            assert_eq!(g.check(&meta).unwrap_err().status, 403, "{origin}");
        }
    }

    #[test]
    fn token_sources() {
        let g = guard();
        let base = RequestMeta {
            host: Some("localhost:7878"),
            ..RequestMeta::default()
        };
        assert_eq!(g.check(&base).unwrap_err().status, 401);
        let query = RequestMeta {
            query_token: Some(TOKEN),
            ..base.clone()
        };
        assert_eq!(g.check(&query), Ok(Via::Query));
        let cookie = RequestMeta {
            cookie: Some("other=1; crew_token_7878=abc123"),
            ..base.clone()
        };
        assert_eq!(g.check(&cookie), Ok(Via::Cookie));
        for bad in [
            "crew_token_7879=abc123",
            "crew_token_7878=abc12",
            "crew_token_7878=",
        ] {
            let meta = RequestMeta {
                cookie: Some(bad),
                ..base.clone()
            };
            assert_eq!(g.check(&meta).unwrap_err().status, 401, "{bad}");
        }
        let wrong = RequestMeta {
            token_header: Some("abc124"),
            query_token: Some(""),
            ..base
        };
        assert_eq!(g.check(&wrong).unwrap_err().status, 401);
    }

    fn write_meta() -> WriteMeta<'static> {
        WriteMeta {
            origin: Some("http://127.0.0.1:7878"),
            crew_request: Some("1"),
            content_type: Some("application/json; charset=utf-8"),
            content_length: Some(10),
        }
    }

    #[test]
    fn write_requires_origin_and_custom_header() {
        let g = guard();
        assert_eq!(g.check_write(&write_meta()), Ok(()));
        let no_origin = WriteMeta {
            origin: None,
            ..write_meta()
        };
        assert_eq!(g.check_write(&no_origin).unwrap_err().status, 403);
        for bad in [None, Some("0"), Some("")] {
            let meta = WriteMeta {
                crew_request: bad,
                ..write_meta()
            };
            assert_eq!(g.check_write(&meta).unwrap_err().status, 403, "{bad:?}");
        }
    }

    #[test]
    fn write_body_type_and_size() {
        let g = guard();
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
            ..write_meta()
        };
        assert_eq!(g.check_write(&empty), Ok(()));
        let big = WriteMeta {
            content_length: Some(MAX_BODY + 1),
            ..write_meta()
        };
        assert_eq!(g.check_write(&big).unwrap_err().status, 413);
    }
}
