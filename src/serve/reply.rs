//! 响应一侧：`Reply`、错误到状态码的映射、拒绝与 405，以及给旧版 app 的说明页。

use super::body::{MISSING_IF_MATCH, Req};
use super::guard;
use crate::error::{Error, ErrorKind, Result};
use crate::view;
use serde_json::{Value, json};

const JSON: &str = "application/json; charset=utf-8";
pub(super) const MARKDOWN: &str = "text/markdown; charset=utf-8";

/// 每个响应都带的头：不缓存（数据随时会变）、不嗅探类型、不带 Referer、不许加载任何资源
/// （serve 不再提供页面；说明页是纯 HTML，没有脚本和样式）。
const COMMON_HEADERS: &[(&str, &str)] = &[
    ("Cache-Control", "no-store"),
    ("X-Content-Type-Options", "nosniff"),
    ("Referrer-Policy", "no-referrer"),
    ("Content-Security-Policy", "default-src 'none'"),
];

pub(super) fn method_not_allowed(req: &Req<'_>) -> Reply {
    Reply::error(
        405,
        &format!("{} does not support {}", req.path, req.method),
        "see docs/PLAN.md §4.6 and §4.7 for the endpoints and allowed methods",
    )
}

pub(super) fn rejected(method: &tiny_http::Method, path: &str, reject: guard::Reject) -> Reply {
    eprintln!("crew: refused {method} {path}: {}", reject.error);
    Reply::error(reject.status, reject.error, reject.hint)
}

pub(super) fn status_for(kind: ErrorKind) -> u16 {
    match kind {
        ErrorKind::NotFound => 404,
        ErrorKind::Invalid | ErrorKind::Usage => 400,
        ErrorKind::Refused | ErrorKind::Conflict => 409,
        ErrorKind::External => 502,
        ErrorKind::Busy | ErrorKind::Io => 500,
    }
}

/// `GET /` 的说明页：页面已经打进 crew app（PLAN §4.31），serve 只提供接口。旧版 app 拉起新版
/// crew 时打开的就是这一页，所以写清该做什么；纯 HTML，没有脚本、样式和数据。
const NOTICE_HTML: &str = "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>crew</title></head><body>\n<h1>This crew serve only provides the API</h1>\n<p>The crew page now ships inside the crew app. Update the crew app to the version that matches this crew (on Windows: make install-windows, or the matching installer), then start it again.</p>\n</body></html>\n";

pub(super) fn notice_page() -> Reply {
    Reply::text("text/html; charset=utf-8", NOTICE_HTML)
}

pub(super) struct Reply {
    status: u16,
    content_type: &'static str,
    body: Vec<u8>,
    headers: Vec<(&'static str, String)>,
}

impl Reply {
    pub(super) fn new(status: u16, content_type: &'static str, body: Vec<u8>) -> Self {
        Reply {
            status,
            content_type,
            body,
            headers: Vec::new(),
        }
    }

    pub(super) fn text(content_type: &'static str, body: &str) -> Self {
        Reply::new(200, content_type, body.as_bytes().to_vec())
    }

    pub(super) fn json(value: &Value) -> Result<Self> {
        Ok(Reply::new(
            200,
            JSON,
            serde_json::to_vec(value).map_err(view::json_error)?,
        ))
    }

    pub(super) fn error(status: u16, error: &str, hint: &str) -> Self {
        let body = json!({ "error": error, "hint": hint }).to_string();
        Reply::new(status, JSON, body.into_bytes())
    }

    /// 库错误 → 响应。`Conflict` 多带 `"conflict": true`，前端靠它弹“文件已被别处修改”；
    /// 缺 `If-Match` 映射为 428。
    pub(super) fn from_error(err: &Error) -> Self {
        if err.kind() == ErrorKind::Usage && err.message() == MISSING_IF_MATCH {
            return Reply::error(428, err.message(), err.hint());
        }
        let status = status_for(err.kind());
        let mut body = json!({ "error": err.message(), "hint": err.hint() });
        if err.kind() == ErrorKind::Conflict {
            body["conflict"] = Value::Bool(true);
        }
        Reply::new(status, JSON, body.to_string().into_bytes())
    }

    pub(super) fn status(mut self, status: u16) -> Self {
        self.status = status;
        self
    }

    /// `ETag` 头：版本号加上引号，前端原样放进 `If-Match`。
    pub(super) fn etag(self, version: &str) -> Self {
        self.header("ETag", format!("\"{version}\""))
    }

    pub(super) fn header(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.headers.push((name, value.into()));
        self
    }

    pub(super) fn status_code(&self) -> u16 {
        self.status
    }

    pub(super) fn content_type(&self) -> &'static str {
        self.content_type
    }

    /// 处理函数自己加的头（不含公共头）；stdio 只转 `ETag`（PLAN §4.31.2）。
    pub(super) fn header_value(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    pub(super) fn body(&self) -> &[u8] {
        &self.body
    }

    pub(super) fn into_response(self) -> tiny_http::Response<std::io::Cursor<Vec<u8>>> {
        let mut response = tiny_http::Response::from_data(self.body).with_status_code(self.status);
        // 响应自己设了同名头就不再加公共的那个。
        let fixed = COMMON_HEADERS
            .iter()
            .filter(|(k, _)| {
                !self
                    .headers
                    .iter()
                    .any(|(name, _)| name.eq_ignore_ascii_case(k))
            })
            .map(|&(k, v)| (k, v))
            .chain([("Content-Type", self.content_type)]);
        let extra = self.headers.iter().map(|(k, v)| (*k, v.as_str()));
        // 头名和值都是本模块的 ASCII 常量或十六进制 token，from_bytes 不会失败；
        // 万一失败就少一个头，不让一个头拖垮整个响应。
        for (name, value) in fixed.chain(extra) {
            if let Ok(h) = tiny_http::Header::from_bytes(name.as_bytes(), value.as_bytes()) {
                response.add_header(h);
            }
        }
        response
    }
}
