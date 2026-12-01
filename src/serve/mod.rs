//! `crew serve`：本机网页的 HTTP 薄壳。
//!
//! 只做请求解析 → 安全校验（[`guard`]）→ 调库 → 序列化；员工可用性、JSON 结构
//! 都在 `crate::staff`，hc 调用在 `crate::hc`（在岗实例树在 `crate::hc::instances`）。同步 `tiny_http`，单线程逐个处理请求：
//! demo 的并发只有一个浏览器标签，换来的是没有共享状态和锁。接口清单见 docs/PLAN.md §4.6–§4.9。
//!
//! 例外是终端实时画面（[`term`]，PLAN §4.23）：握手在同一线程里做完，之后这条连接交给
//! 一个单独的线程，主循环继续处理别的请求（DESIGN 第 12 条）。

pub mod guard;
pub mod open;
pub mod token;

mod body;
mod reply;
mod staff_api;
mod term;
mod ws;

use crate::error::{Error, Result};
use crate::infra::home::CrewHome;
use crate::infra::project::Project;
use crate::launch::prompt::PROFILE_MAX_CHARS;
use crate::memory;
use crate::{config, flow, hc, hc::instances, lint, staff, view, view::markdown};
use body::{Req, ShellBody, TextBody, parse_body, query_param};
use guard::{Guard, MAX_BODY, RequestMeta, Via, WriteMeta};
use reply::{APP_CSS, APP_JS, Reply, index_page, method_not_allowed, rejected, status_for};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// `stop_on_eof` 停止接收新请求后，最多再等正在处理的请求这么久；超时就直接退出，
/// 宁可打断一个卡住的请求（例如卡在外部命令上），也不让父进程死后留下进程。
pub const STOP_GRACE: Duration = Duration::from_secs(5);

/// stdin 为什么读不下去了。
#[derive(Debug)]
pub enum InputClosed {
    Eof,
    Error(std::io::Error),
}

impl std::fmt::Display for InputClosed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            InputClosed::Eof => f.write_str("stdin is closed"),
            InputClosed::Error(e) => write!(f, "error reading stdin ({e})"),
        }
    }
}

/// 读 `input` 直到 EOF 或出错，读到的字节全部丢弃。
pub fn drain(mut input: impl Read) -> InputClosed {
    let mut buf = [0u8; 1024];
    loop {
        match input.read(&mut buf) {
            Ok(0) => return InputClosed::Eof,
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return InputClosed::Error(e),
        }
    }
}

/// 把请求行里的 url 切成路径和查询串（都不带 `?`）。
fn split_url(url: &str) -> (&str, &str) {
    url.split_once('?').unwrap_or((url, ""))
}

pub struct Server {
    http: Arc<tiny_http::Server>,
    port: u16,
    guard: Guard,
    home: CrewHome,
    project: Project,
    /// `hc get` 的 label 缓存（PLAN §4.16）。tiny_http 单线程逐个处理请求，锁只为保持 `&self`。
    labels: Mutex<flow::LabelCache>,
    /// 网页 shell 的 argv 核对结果（PLAN §4.26 WB1），`/api/instances` 每次轮询复用。
    shells: Mutex<hc::ShellCache>,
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
                    format!("port {port} is already in use"),
                    "pick another port (crew serve --port 7879), or use --port 0 to let the system choose one",
                )
            } else {
                Error::refused(
                    format!("cannot listen on 127.0.0.1:{port}: {e}"),
                    "pick another port, or use --port 0 to let the system choose one",
                )
            }
        })?;
        let port = http
            .server_addr()
            .to_ip()
            .map(|addr| addr.port())
            .ok_or_else(|| {
                Error::refused(
                    "the listen address is not a TCP address",
                    view::INTERNAL_HINT,
                )
            })?;
        let guard = Guard::new(port, token::generate()?);
        Ok(Server {
            http: Arc::new(http),
            port,
            guard,
            home,
            project,
            labels: Mutex::new(flow::LabelCache::new()),
            shells: Mutex::new(hc::ShellCache::new()),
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

    /// `crew serve --exit-on-stdin-close`（PLAN §4.6）：后台线程读 `input`，读到 EOF 或出错就
    /// 停止接收新请求，正在处理的请求做完后 [`Server::run`] 返回；超过 [`STOP_GRACE`] 仍未返回
    /// 就以 0 退出进程。
    ///
    /// 父进程持有管道写端、从不写入；父进程无论怎么结束（含被强杀），系统都会关闭写端，
    /// 这里就读到 EOF。不需要信号、Job Object 或轮询父 PID，`wsl.exe` 中继的管道同样成立。
    /// 收尾与 Ctrl-C 相同：serve 不持有跨请求的临时文件或锁，只需不打断写到一半的请求。
    pub fn stop_on_eof(&self, input: impl Read + Send + 'static) {
        let http = Arc::clone(&self.http);
        std::thread::spawn(move || {
            let reason = drain(input);
            // 父进程已死时 stderr 也可能是断的管道：写失败就算了，不能让这个线程 panic，
            // 否则后面的兜底退出也没了。
            //
            // 必须先写这一行、再放开主线程：`unblock` 之后 `Server::run` 可能立刻返回、main
            // 随之退出进程，分片写 stderr 会被切断（原先 200 次里 13 次只剩 `crew: `）。整行
            // 拼好一次 `write_all`，管道上的短写是一条 write，不会被拆开。
            let line = format!("crew: {reason}, stopping the server\n");
            let _ = std::io::stderr().write_all(line.as_bytes());
            http.unblock();
            std::thread::sleep(STOP_GRACE);
            let _ = writeln!(
                std::io::stderr(),
                "crew: the current request did not finish within {} seconds, exiting",
                STOP_GRACE.as_secs()
            );
            std::process::exit(0);
        });
    }

    /// 前台处理请求，直到进程被信号终止（Ctrl-C），或 [`Server::stop_on_eof`] 让它停下。
    pub fn run(self) {
        for mut request in self.http.incoming_requests() {
            // WebSocket 要拿走 request 的所有权（`upgrade` 会消费它），所以先单独判一次。
            if term::wants_websocket(&request) {
                let url = request.url().to_owned();
                let (path, _) = split_url(&url);
                // `wants_websocket` 已经确认过能切出地址。
                if let Some((address, _)) = term::split(path) {
                    let address = address.to_owned();
                    self.terminal_stream(&address, request);
                }
                continue;
            }
            let reply = self.handle(&mut request);
            if let Err(e) = request.respond(reply.into_response()) {
                eprintln!("crew: failed to write the response: {e}");
            }
        }
    }

    fn handle(&self, request: &mut tiny_http::Request) -> Reply {
        let url = request.url().to_owned();
        let (path, query) = split_url(&url);
        let header = |name: &'static str| {
            request
                .headers()
                .iter()
                .find(|h| h.field.equiv(name))
                .map(|h| h.value.as_str().to_owned())
        };
        let (host, origin, cookie, token_header) = (
            header("Host"),
            header("Origin"),
            header("Cookie"),
            header("X-Crew-Token"),
        );
        let (crew_request, content_type, if_match) = (
            header("X-Crew-Request"),
            header("Content-Type"),
            header("If-Match"),
        );
        let meta = RequestMeta {
            host: host.as_deref(),
            origin: origin.as_deref(),
            cookie: cookie.as_deref(),
            token_header: token_header.as_deref(),
            query_token: query_param(query, "token"),
        };
        let method = request.method().clone();
        let via = match self.guard.check(&meta) {
            Ok(via) => via,
            Err(reject) => return rejected(&method, path, reject),
        };
        let write = match method {
            tiny_http::Method::Get => false,
            tiny_http::Method::Post | tiny_http::Method::Put | tiny_http::Method::Delete => true,
            _ => {
                return Reply::error(
                    405,
                    "unsupported request method",
                    "serve accepts only GET, POST, PUT and DELETE; see docs/PLAN.md §4.7 for the endpoints",
                );
            }
        };
        let mut body = Vec::new();
        if write {
            let write_meta = WriteMeta {
                origin: origin.as_deref(),
                crew_request: crew_request.as_deref(),
                content_type: content_type.as_deref(),
                content_length: request.body_length(),
            };
            if let Err(reject) = self.guard.check_write(&write_meta) {
                return rejected(&method, path, reject);
            }
            // Content-Length 可能缺失（分块传输），实际读取时再限制一次。
            let limit = u64::try_from(MAX_BODY + 1).unwrap_or(u64::MAX);
            if let Err(e) = request.as_reader().take(limit).read_to_end(&mut body) {
                return Reply::error(
                    400,
                    &format!("failed to read the request body: {e}"),
                    "retry the request",
                );
            }
            if body.len() > MAX_BODY {
                return Reply::error(
                    413,
                    "request body is over 256 KiB",
                    "shorten the content; PROFILE.md has a smaller character limit",
                );
            }
        }
        // 首次带 ?token= 打开页面：换成 cookie 后重定向，地址栏和历史里不再留 token。
        if via == Via::Query && path == "/" && !write {
            let cookie = format!(
                "{}={}; HttpOnly; SameSite=Strict; Path=/",
                self.guard.cookie_name(),
                self.guard.token()
            );
            return Reply::new(302, "text/plain; charset=utf-8", Vec::new())
                .header("Location", "/")
                .header("Set-Cookie", cookie);
        }
        let req = Req {
            method,
            path,
            query,
            if_match,
            body: &body,
        };
        match self.route(&req) {
            Ok(reply) => reply,
            Err(err) => {
                if status_for(err.kind()) >= 500 {
                    eprintln!("{}", err.render());
                }
                Reply::from_error(&err)
            }
        }
    }

    fn route(&self, req: &Req<'_>) -> Result<Reply> {
        use tiny_http::Method::{Get, Post};
        // 终端查看（PLAN §4.23）：地址里可能有 `/`（远端终端），先按前缀切，再按子路径分派。
        if let Some((address, sub)) = term::split(req.path) {
            return match (&req.method, sub) {
                (Get, term::Sub::Screen) => self.terminal_screen(address),
                (Post, term::Sub::Kill) => self.terminal_kill(address),
                (Get, term::Sub::Cwd) => self.terminal_cwd(address),
                (Get, term::Sub::Stream) => Err(Error::invalid(
                    "the terminal stream must be opened as a WebSocket",
                    "the terminal page connects with `Upgrade: websocket`; nothing else is served at this path",
                )),
                _ => Ok(method_not_allowed(req)),
            };
        }
        match (&req.method, req.path) {
            (Get, "/" | "/index.html") => index_page(),
            (Get, "/app.css") => Ok(Reply::text("text/css; charset=utf-8", APP_CSS)),
            (Get, "/app.js") => Ok(Reply::text("text/javascript; charset=utf-8", APP_JS)),
            (Get, "/api/staff") => {
                let all = staff::available(&self.home, &self.project)?;
                Reply::json(&view::list_json(&all))
            }
            (Post, "/api/staff") => self.hire(req),
            (Get, "/api/lint") => {
                let findings = lint::check(&self.home)?;
                Reply::json(&serde_json::to_value(findings).map_err(view::json_error)?)
            }
            (Get, "/api/instances") => Reply::json(&self.instances()?),
            (Post, "/api/terminals") => self.open_shell(req),
            (Get, "/api/meta") => Reply::json(&self.meta()),
            // 设置页只读：`config::view` 负责把 env / headers 的值打码成键名（PLAN §4.6）。
            (Get, "/api/config") => Reply::json(
                &serde_json::to_value(config::view::view(&self.home)).map_err(view::json_error)?,
            ),
            (Get, "/api/flow/graph") => Reply::json(&self.flow_graph()?),
            (Post, "/api/render") => {
                let body: TextBody = parse_body(req.body)?;
                Reply::json(&json!({ "html": markdown::render(&body.text) }))
            }
            (_, path) => match path.strip_prefix("/api/staff/") {
                Some(rest) => self.staff_route(req, rest),
                None if matches!(
                    path,
                    "/" | "/index.html"
                        | "/app.css"
                        | "/app.js"
                        | "/api/staff"
                        | "/api/lint"
                        | "/api/instances"
                        | "/api/terminals"
                        | "/api/meta"
                        | "/api/config"
                        | "/api/flow/graph"
                        | "/api/render"
                ) =>
                {
                    Ok(method_not_allowed(req))
                }
                None => Err(Error::not_found(
                    format!("no such path: {path}"),
                    "see docs/PLAN.md §4.6 and §4.7 for the endpoints",
                )),
            },
        }
    }

    /// `/api/instances`：`hc ls` 的两次调用 + 没有终端名的终端补 `staff`（前台 `crew run`），
    /// label 缓存与协作图共用（PLAN §4.8）。
    fn instances(&self) -> Result<Value> {
        let mut labels = self.labels.lock().unwrap_or_else(|e| e.into_inner());
        let mut shells = self.shells.lock().unwrap_or_else(|e| e.into_inner());
        instances::list(&mut labels, &mut shells)
    }

    /// `POST /api/terminals`：网页新开 shell（DESIGN 第 29 条）。写请求校验已在 `handle` 里过了；
    /// 判断在 `crate::shell`。
    fn open_shell(&self, req: &Req<'_>) -> Result<Reply> {
        let body: ShellBody = parse_body(req.body)?;
        let opened = crate::shell::open(&self.home, self.project.root(), body.cwd.as_deref())?;
        Ok(Reply::json(&serde_json::to_value(opened).map_err(view::json_error)?)?.status(201))
    }

    /// `/api/flow/graph`：与 `instances::list()` 相同的三次 `hc ls`（实例、`--all`、前台认领；
    /// `--all` 的结果同时给 `others` 用，不再多调一次），按需 `hc get` 补齐 label，再交给 `flow::graph`。
    fn flow_graph(&self) -> Result<Value> {
        let crew = hc::list_crew_instances()?;
        let all = hc::list_all_terminals().ok();
        let claimed = hc::list_claimed().ok();
        let profiles: Vec<_> = crate::staff::profile::Profile::load_all(&self.home)?
            .into_iter()
            .filter_map(|(_, p)| p.ok())
            .collect();
        let mut labels = self.labels.lock().unwrap_or_else(|e| e.into_inner());
        // 与左栏同一套：失效的前台认领不算实例，有效的自己当组头（`instances::checked`）。
        let tree = instances::checked(
            crew,
            all.as_ref(),
            claimed.as_ref(),
            &mut labels,
            hc::get_terminal,
        );
        let nodes = flow::node_set(&tree);
        let wanted: Vec<&str> = nodes
            .iter()
            .filter(|n| n.wants_staff())
            .map(|n| n.address.as_str())
            .collect();
        labels.fill(wanted, hc::get_terminal);
        Ok(flow::graph(&tree, all.as_ref(), &mut labels, &profiles))
    }

    fn meta(&self) -> Value {
        json!({
            "project": { "root": self.project.root().display().to_string(), "key": self.project.key() },
            "actor": "human",
            "limits": {
                "memory_entry_chars": memory::ENTRY_MAX_CHARS,
                "memory_title_chars": memory::TITLE_MAX_CHARS,
                "memory_untitled_chars": memory::UNTITLED_MAX_CHARS,
                "memory_inject_chars": memory::INJECT_MAX_CHARS,
                "memory_entries": memory::MAX_ENTRIES,
                "profile_md_chars": PROFILE_MAX_CHARS,
            },
            "agents": ["pi", "claude", "codex"],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Failing;

    impl Read for Failing {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("坏管道"))
        }
    }

    #[test]
    fn drain_reports_eof_and_read_error() {
        let long = vec![b'x'; 5000];
        let eof = drain(std::io::Cursor::new(long));
        assert!(matches!(eof, InputClosed::Eof), "{eof:?}");
        assert_eq!(eof.to_string(), "stdin is closed");

        let err = drain(Failing);
        assert!(matches!(err, InputClosed::Error(_)), "{err:?}");
        assert_eq!(err.to_string(), "error reading stdin (坏管道)");
    }
}
