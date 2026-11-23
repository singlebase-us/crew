//! `crew serve`：本机只读网页的 HTTP 薄壳。
//!
//! 只做请求解析 → 安全校验（[`guard`]）→ 调库 → 序列化；员工可用性、JSON 结构、交接读取
//! 都在 `crate::staff`，hc 调用在 `crate::hc`。同步 `tiny_http`，单线程逐个处理请求：
//! demo 的并发只有一个浏览器标签，换来的是没有共享状态和锁。接口清单见 docs/PLAN.md §4.6。

pub mod guard;
pub mod open;
pub mod token;

use crate::error::{Error, ErrorKind, Result};
use crate::home::{CrewHome, StaffName};
use crate::project::Project;
use crate::{hc, lint, staff};
use guard::{Guard, RequestMeta, Via};
use serde_json::{Value, json};

const INDEX_HTML: &str = include_str!("../../web/index.html");
const APP_CSS: &str = include_str!("../../web/app.css");
const APP_JS: &str = include_str!("../../web/app.js");

const JSON: &str = "application/json; charset=utf-8";
const MARKDOWN: &str = "text/markdown; charset=utf-8";

/// 每个响应都带的头：不缓存（数据随时会变、token 不进缓存）、不嗅探类型、
/// 不带 Referer（首次地址里有 token）、只允许本源资源（前端无内联脚本、无 CDN）。
const COMMON_HEADERS: &[(&str, &str)] = &[
    ("Cache-Control", "no-store"),
    ("X-Content-Type-Options", "nosniff"),
    ("Referrer-Policy", "no-referrer"),
    ("Content-Security-Policy", "default-src 'self'"),
];

pub struct Server {
    http: tiny_http::Server,
    port: u16,
    guard: Guard,
    home: CrewHome,
    project: Project,
}

impl Server {
    /// 绑定 `127.0.0.1:<port>`（`0` 由系统分配）并生成 token。
    pub fn bind(port: u16, home: CrewHome, project: Project) -> Result<Self> {
        let http = tiny_http::Server::http(("127.0.0.1", port)).map_err(|e| {
            let in_use = e
                .downcast_ref::<std::io::Error>()
                .is_some_and(|io| io.kind() == std::io::ErrorKind::AddrInUse);
            if in_use {
                Error::refused(
                    format!("端口 {port} 已被占用"),
                    "换一个端口（crew serve --port 7879），或用 --port 0 让系统分配",
                )
            } else {
                Error::refused(
                    format!("无法监听 127.0.0.1:{port}：{e}"),
                    "换一个端口，或用 --port 0 让系统分配",
                )
            }
        })?;
        let port = http
            .server_addr()
            .to_ip()
            .map(|addr| addr.port())
            .ok_or_else(|| {
                Error::refused(
                    "监听地址不是 TCP 地址",
                    "这是 crew 的内部错误，请带上触发它的命令报告问题",
                )
            })?;
        let guard = Guard::new(port, token::generate()?);
        Ok(Server {
            http,
            port,
            guard,
            home,
            project,
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// 带 token 的首次访问地址。
    pub fn url(&self) -> String {
        format!(
            "http://127.0.0.1:{}/?token={}",
            self.port,
            self.guard.token()
        )
    }

    /// 前台处理请求，直到进程被信号终止（Ctrl-C）。
    pub fn run(self) {
        for request in self.http.incoming_requests() {
            let reply = self.handle(&request);
            if let Err(e) = request.respond(reply.into_response()) {
                eprintln!("crew: 写响应失败：{e}");
            }
        }
    }

    fn handle(&self, request: &tiny_http::Request) -> Reply {
        let url = request.url();
        let (path, query) = url.split_once('?').unwrap_or((url, ""));
        let header = |name: &'static str| {
            request
                .headers()
                .iter()
                .find(|h| h.field.equiv(name))
                .map(|h| h.value.as_str())
        };
        let meta = RequestMeta {
            host: header("Host"),
            origin: header("Origin"),
            cookie: header("Cookie"),
            token_header: header("X-Crew-Token"),
            query_token: query
                .split('&')
                .find_map(|pair| pair.strip_prefix("token=")),
        };
        let via = match self.guard.check(&meta) {
            Ok(via) => via,
            Err(reject) => {
                eprintln!("crew: 拒绝 {} {path}：{}", request.method(), reject.error);
                return Reply::error(reject.status, reject.error, reject.hint);
            }
        };
        if *request.method() != tiny_http::Method::Get {
            return Reply::error(
                405,
                "只支持 GET",
                "crew serve 的 demo 是只读的；改数据请用 crew mem / crew handoff 等命令",
            );
        }
        // 首次带 ?token= 打开页面：换成 cookie 后重定向，地址栏和历史里不再留 token。
        if via == Via::Query && path == "/" {
            let cookie = format!(
                "{}={}; HttpOnly; SameSite=Strict; Path=/",
                self.guard.cookie_name(),
                self.guard.token()
            );
            return Reply::new(302, "text/plain; charset=utf-8", Vec::new())
                .header("Location", "/")
                .header("Set-Cookie", cookie);
        }
        match self.route(path) {
            Ok(reply) => reply,
            Err(err) => {
                let status = status_for(err.kind());
                if status >= 500 {
                    eprintln!("{}", err.render());
                }
                Reply::error(status, err.message(), err.hint())
            }
        }
    }

    fn route(&self, path: &str) -> Result<Reply> {
        match path {
            "/" | "/index.html" => Ok(Reply::text("text/html; charset=utf-8", INDEX_HTML)),
            "/app.css" => Ok(Reply::text("text/css; charset=utf-8", APP_CSS)),
            "/app.js" => Ok(Reply::text("text/javascript; charset=utf-8", APP_JS)),
            "/api/staff" => {
                let all = staff::available(&self.home, &self.project)?;
                Reply::json(&staff::list_json(&all))
            }
            "/api/lint" => {
                let findings = lint::check(&self.home)?;
                Reply::json(&serde_json::to_value(findings).map_err(json_error)?)
            }
            "/api/instances" => Reply::json(&hc::list_crew_instances()?),
            _ => match path.strip_prefix("/api/staff/") {
                Some(rest) => self.staff_route(rest),
                None => Err(Error::not_found(
                    format!("没有这个路径：{path}"),
                    "接口清单见 docs/PLAN.md §4.6",
                )),
            },
        }
    }

    fn staff_route(&self, rest: &str) -> Result<Reply> {
        let (name, part) = rest.split_once('/').unwrap_or((rest, ""));
        let name = StaffName::parse(name)?;
        let all = staff::available(&self.home, &self.project)?;
        let entry = staff::find(&all, &name, &self.project)?;
        match part {
            "" => Reply::json(&staff::detail_json(&self.home, &self.project, entry)?),
            "memory" => Reply::json(&staff::memory_json(&entry.memory, &self.project, true)),
            "profile" => match staff::profile_md(entry)? {
                Some(text) => Ok(Reply::text(MARKDOWN, &text)),
                None => Err(Error::not_found(
                    format!("员工 {name} 没有 PROFILE.md"),
                    "用 crew hire 重新生成，或手工在员工目录里补上 PROFILE.md",
                )),
            },
            "handoff" => match staff::handoff_text(entry, &self.project)? {
                Some(text) => Ok(Reply::text(MARKDOWN, &text)),
                None => Err(Error::not_found(
                    format!("员工 {name} 在当前项目没有交接"),
                    "员工下岗前用 crew handoff 保存交接后再来看",
                )),
            },
            _ => Err(Error::not_found(
                format!("没有这个路径：/api/staff/{rest}"),
                "员工接口只有 memory、profile、handoff 三个子路径",
            )),
        }
    }
}

fn status_for(kind: ErrorKind) -> u16 {
    match kind {
        ErrorKind::NotFound => 404,
        ErrorKind::Invalid | ErrorKind::Usage => 400,
        ErrorKind::Refused | ErrorKind::Conflict => 409,
        ErrorKind::External => 502,
        ErrorKind::Busy | ErrorKind::Io => 500,
    }
}

fn json_error(e: serde_json::Error) -> Error {
    Error::invalid(
        format!("序列化 JSON 失败：{e}"),
        "这是 crew 的内部错误，请带上触发它的请求报告问题",
    )
}

struct Reply {
    status: u16,
    content_type: &'static str,
    body: Vec<u8>,
    headers: Vec<(&'static str, String)>,
}

impl Reply {
    fn new(status: u16, content_type: &'static str, body: Vec<u8>) -> Self {
        Reply {
            status,
            content_type,
            body,
            headers: Vec::new(),
        }
    }

    fn text(content_type: &'static str, body: &str) -> Self {
        Reply::new(200, content_type, body.as_bytes().to_vec())
    }

    fn json(value: &Value) -> Result<Self> {
        Ok(Reply::new(
            200,
            JSON,
            serde_json::to_vec(value).map_err(json_error)?,
        ))
    }

    fn error(status: u16, error: &str, hint: &str) -> Self {
        let body = json!({ "error": error, "hint": hint }).to_string();
        Reply::new(status, JSON, body.into_bytes())
    }

    fn header(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.headers.push((name, value.into()));
        self
    }

    fn into_response(self) -> tiny_http::Response<std::io::Cursor<Vec<u8>>> {
        let mut response = tiny_http::Response::from_data(self.body).with_status_code(self.status);
        let fixed = COMMON_HEADERS
            .iter()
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
