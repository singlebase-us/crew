//! 响应一侧：`Reply`、错误到状态码的映射、拒绝与 405，以及嵌入的前端产物和带 nonce 的首页。

use super::body::{MISSING_IF_MATCH, Req};
use super::{guard, token};
use crate::error::{Error, ErrorKind, Result};
use crate::view;
use serde_json::{Value, json};

// 前端产物：`make web` 由 Vite 生成到 web/dist/（不入库），build.rs 在缺失时报错提示。
// 文件名固定（app.js / app.css），CSP 不允许内联脚本，所以只有一个 js 文件、CodeMirror 也在里面。
const INDEX_HTML: &str = include_str!("../../web/dist/index.html");
pub(super) const APP_CSS: &str = include_str!("../../web/dist/app.css");
pub(super) const APP_JS: &str = include_str!("../../web/dist/app.js");

const JSON: &str = "application/json; charset=utf-8";
pub(super) const MARKDOWN: &str = "text/markdown; charset=utf-8";

/// 每个响应都带的头：不缓存（数据随时会变、token 不进缓存）、不嗅探类型、
/// 不带 Referer（首次地址里有 token）、只允许本源资源（前端无内联脚本、无 CDN）。
/// 首页另有带 style nonce 的 CSP，见 `index_page`。
const COMMON_HEADERS: &[(&str, &str)] = &[
    ("Cache-Control", "no-store"),
    ("X-Content-Type-Options", "nosniff"),
    ("Referrer-Policy", "no-referrer"),
    ("Content-Security-Policy", "default-src 'self'"),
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

/// index.html 里 nonce 的占位符；每次响应换成新的随机值。
const NONCE_SLOT: &str = "__CREW_STYLE_NONCE__";

/// 首页。CodeMirror 6 的样式经 style-mod 写进一个 `<style>` 元素（`adoptedStyleSheets`
/// 只用于 shadow root），`default-src 'self'` 会拦掉它。CSP 不加 `'unsafe-inline'`，而是
/// 每次响应生成一个 nonce：写进 `style-src` 和页面的 `<meta name="crew-style-nonce">`，
/// app.js 经 `EditorView.cspNonce` 交给 CodeMirror（PLAN §4.9）。nonce 不放行行内 style 属性。
pub(super) fn index_page() -> Result<Reply> {
    let nonce = token::nonce()?;
    let html = INDEX_HTML.replace(NONCE_SLOT, &nonce);
    Ok(Reply::text("text/html; charset=utf-8", &html).header(
        "Content-Security-Policy",
        format!("default-src 'self'; style-src 'self' 'nonce-{nonce}'"),
    ))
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
        // 响应自己设了同名头（首页的 CSP）就不再加公共的那个。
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
