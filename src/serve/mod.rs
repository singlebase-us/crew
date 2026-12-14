//! `crew serve`：本机接口的薄壳。桌面 app 走 [`stdio`]（PLAN §4.31）；HTTP 监听只留给测试和调试，
//! 不再提供网页（页面打进 app）。
//!
//! 只做请求解析 → 安全校验（[`guard`]）→ 调库 → 序列化；员工可用性、JSON 结构
//! 都在 `crate::staff`，hc 调用在 `crate::hc`（在岗实例树在 `crate::hc::instances`）。接口清单见
//! docs/PLAN.md §4.6–§4.9。
//!
//! 分发（ADR 0002、PLAN §4.27）：同步 `tiny_http`，主循环只做鉴权、说明页和分发——读请求进
//! [`dispatch::Pool`]（4 个线程、有界队列，满了回 503），写请求进唯一的写线程（按到达顺序逐个执行，
//! 写与写之间仍然串行），终端实时画面（[`term`]，PLAN §4.23）每条连接一个线程、attach 也在那条
//! 线程里做。这样一个卡在 hc 上的请求不会挡住别的请求；hc 调用本身带期限（`hc::HC_CALL_DEADLINE`）。

pub mod guard;
pub mod stdio;
pub mod token;

mod body;
mod dispatch;
mod events;
mod reply;
mod staff_api;
mod term;
mod ws;

use crate::error::{Error, Result};
use crate::infra::home::CrewHome;
use crate::infra::project::Project;
use crate::launch::prompt::PROFILE_MAX_CHARS;
use crate::memory;
use crate::{config, flow, hc, hc::instances, lint, staff, update, view, view::markdown};
use body::{EmptyBody, Req, ShellBody, TextBody, parse_body, query_param, query_value};
use guard::{Guard, MAX_BODY, RequestMeta, WriteMeta};
use reply::{Reply, method_not_allowed, notice_page, rejected, status_for};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// 接口版本（PLAN §4.31.3）：hello 帧与 `GET /api/meta` 的 `api`。外壳编进同一个数，严格相等才开窗口。
/// 回复里只加字段不升；**请求里新增字段要升**（请求体 `deny_unknown_fields`，新页面带着新字段打旧 serve 会 400）；
/// 删改字段、改语义、改 stdio 帧协议也升。历史：1 是 serve 自带网页的那一代，2 是 stdio（PLAN §4.31），
/// 3 是招聘的 `template` / `ui_lang`（PLAN §4.32），4 是删掉 `reviews_to`、加汇报标签（PLAN §4.33），
/// 6 是 stdio 帧 `EVENT` 与 `GET /api/events/ws`（PLAN §4.35），7 是 hc 的安装与更新（`/api/hc*`、
/// `EVENT` topic `hc`，PLAN §4.37），8 是已读路由
/// `POST /api/terminals/<addr>/seen`（PLAN §4.23 第 18 项），9 是自更新（`/api/update*`、`EVENT` topic `update`，PLAN §4.41）。
pub const API_LEVEL: u32 = 9;

/// 构建信息：`build.rs` 取的 git commit 与包版本，只用于提示（不参与版本判断）。
pub fn build_info() -> Value {
    json!({ "version": env!("CARGO_PKG_VERSION"), "commit": env!("BUILD_GIT_COMMIT") })
}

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

/// 库的回复结构 → JSON。
fn to_json(value: &impl serde::Serialize) -> Result<Value> {
    serde_json::to_value(value).map_err(view::json_error)
}

/// 把请求行里的 url 切成路径和查询串（都不带 `?`）。
fn split_url(url: &str) -> (&str, &str) {
    url.split_once('?').unwrap_or((url, ""))
}

pub struct Server {
    http: Arc<tiny_http::Server>,
    port: u16,
    guard: Guard,
    app: Arc<App>,
}

/// 与传输无关的那一半：路由、处理函数和两个缓存。HTTP（[`Server`]）和 stdio（[`stdio`]，PLAN §4.31）
/// 共用同一个 `App`，所以两种传输的接口行为逐字相同。
struct App {
    home: CrewHome,
    project: Project,
    /// `hc get` 的 label 缓存（PLAN §4.16）。读请求并发，**不在持锁时调用 hc**：锁内取快照、
    /// 锁外调 hc、锁内写回（[`Cached`]，只在没人先写回过时才写）。
    labels: Mutex<Cached<flow::LabelCache>>,
    /// 网页 shell 的 argv 核对结果（PLAN §4.26 WB1），只有 `/api/instances` 用；用法同 `labels`。
    shells: Mutex<Cached<hc::ShellCache>>,
    /// 员工数据变化的推送（PLAN §4.35）：第一个订阅者到来时才起监听。
    events: Arc<events::Hub>,
    /// hc 的安装与更新（PLAN §4.37）：同一时间一个任务，进度经 `events` 发 `topic: "hc"`。
    installer: hc::install::Installer,
    /// crew 自己的更新（PLAN §4.41）：同一时间一个任务，进度经 `events` 发 `topic: "update"`。
    updater: update::Updater,
    /// 工作时长的计时表（PLAN §4.38）：由跟随 `hc events` 的线程写，`/api/instances`、`/api/flow/graph`
    /// 查。只在查表、写一行时持锁，hc 调用都在锁外。
    work: Arc<Mutex<hc::WorkClock>>,
    /// 跟随线程在第一次请求在岗实例或协作图时才起（页面一打开就会请求；只跑 `/api/staff` 的测试不起 hc）。
    work_follow: std::sync::Once,
    changes_slots: std::sync::atomic::AtomicUsize,
    changes_costs: Mutex<Cached<crate::changes::SummaryCosts>>,
}

impl App {
    fn new(home: CrewHome, project: Project) -> App {
        let events = events::Hub::new(home.clone());
        let hub = Arc::downgrade(&events);
        let update_hub = Arc::downgrade(&events);
        App {
            installer: hc::install::Installer::new(move || {
                if let Some(hub) = hub.upgrade() {
                    hub.publish(events::HC_EVENT);
                }
            }),
            updater: update::Updater::new(move || {
                if let Some(hub) = update_hub.upgrade() {
                    hub.publish(events::UPDATE_EVENT);
                }
            }),
            events,
            home,
            project,
            labels: Mutex::new(Cached::new(flow::LabelCache::new())),
            shells: Mutex::new(Cached::new(hc::ShellCache::new())),
            work: Arc::new(Mutex::new(hc::WorkClock::new())),
            work_follow: std::sync::Once::new(),
            changes_slots: std::sync::atomic::AtomicUsize::new(0),
            changes_costs: Mutex::new(Cached::new(crate::changes::SummaryCosts::new())),
        }
    }

    /// 计时表；第一次调用时起跟随 `hc events` 的线程。起不来只记一行：看不到完成后的时长，
    /// 工作中的时长不受影响（PLAN §4.38.4）。
    fn work_clock(&self) -> &Mutex<hc::WorkClock> {
        self.work_follow.call_once(|| {
            if let Err(e) = hc::follow_work(Arc::clone(&self.work)) {
                eprintln!("crew serve: cannot start following hc events: {e}; work times of finished agents are not shown");
            }
        });
        &self.work
    }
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
            app: Arc::new(App::new(home, project)),
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// 打在 stdout 上的那一行：端口和 token（格式沿用旧版，测试与联调脚本按它解析；token 只认
    /// `X-Crew-Token` 头，地址里的 `?token=` 不再起作用）。
    pub fn url(&self) -> String {
        format!(
            "http://127.0.0.1:{}/?token={}",
            self.port,
            self.guard.token()
        )
    }

    /// `crew serve --exit-on-stdin-close`（PLAN §4.6）：后台线程读 `input`，读到 EOF 或出错就
    /// 停止接收新请求，在途的读、写请求（含已排队的）做完后 [`Server::run`] 返回；超过 [`STOP_GRACE`]
    /// 仍未返回就以 0 退出进程。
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
                "crew: requests in flight did not finish within {} seconds, exiting",
                STOP_GRACE.as_secs()
            );
            std::process::exit(0);
        });
    }

    /// 前台处理请求，直到进程被信号终止（Ctrl-C），或 [`Server::stop_on_eof`] 让它停下
    /// （停下时等读线程、写线程把在途和排队的请求做完）。分发规则见模块注释。
    pub fn run(self) {
        let server = Arc::new(self);
        let reads = {
            let server = Arc::clone(&server);
            dispatch::Pool::new(
                dispatch::READ_WORKERS,
                dispatch::READ_QUEUE,
                "crew-read",
                move |request| server.respond(request),
            )
        };
        let writes = {
            let server = Arc::clone(&server);
            dispatch::Pool::new(1, dispatch::WRITE_QUEUE, "crew-write", move |request| {
                server.respond(request)
            })
        };
        for request in server.http.incoming_requests() {
            // 事件流（PLAN §4.35.6）：同终端 WS，拿走 request 的所有权，校验在 `events_stream` 开头。
            if events::wants_events(&request) {
                server.events_stream(request);
                continue;
            }
            // WebSocket 要拿走 request 的所有权（`upgrade` 会消费它），所以先单独判一次。
            // 每条连接一个线程，attach（会调 hc）也在那条线程里做；鉴权在 `terminal_stream` 开头。
            if term::wants_websocket(&request) {
                let url = request.url().to_owned();
                let (path, _) = split_url(&url);
                // `wants_websocket` 已经确认过能切出地址。
                if let Some((address, _)) = term::split(path) {
                    let address = address.to_owned();
                    let server = Arc::clone(&server);
                    let spawned = std::thread::Builder::new()
                        .name("crew-term-open".to_owned())
                        .spawn(move || server.terminal_stream(&address, request));
                    if let Err(e) = spawned {
                        eprintln!("crew: cannot start a terminal stream thread: {e}");
                    }
                }
                continue;
            }
            // 说明页、不认识的方法：不碰 hc，主循环直接回。
            let write = match request.method() {
                tiny_http::Method::Get if is_static(request.url()) => {
                    server.respond(request);
                    continue;
                }
                tiny_http::Method::Get => false,
                tiny_http::Method::Post | tiny_http::Method::Put | tiny_http::Method::Delete => {
                    true
                }
                _ => {
                    server.respond(request);
                    continue;
                }
            };
            // 鉴权在主循环里先做一次：没过的不进队列（工作线程里的 `handle` 会再查一次，结果相同）。
            if let Err(reply) = server.authorize(&request) {
                respond(request, reply);
                continue;
            }
            let queued = if write {
                writes.submit(request)
            } else {
                reads.submit(request)
            };
            if let Err(request) = queued {
                respond(request, dispatch::busy());
            }
        }
        reads.finish();
        writes.finish();
    }

    /// 处理一个请求并回复（读线程、写线程、主循环共用）。
    fn respond(&self, mut request: tiny_http::Request) {
        let reply = self.handle(&mut request);
        respond(request, reply);
    }

    /// 过 [`guard`]：`Host` 白名单、不带 `Origin`、`X-Crew-Token` 头。
    fn authorize(&self, request: &tiny_http::Request) -> std::result::Result<(), Reply> {
        let url = request.url().to_owned();
        let (path, _) = split_url(&url);
        let header = |name: &'static str| {
            request
                .headers()
                .iter()
                .find(|h| h.field.equiv(name))
                .map(|h| h.value.as_str().to_owned())
        };
        let (host, origin, token_header) =
            (header("Host"), header("Origin"), header("X-Crew-Token"));
        let meta = RequestMeta {
            host: host.as_deref(),
            origin: origin.as_deref(),
            token_header: token_header.as_deref(),
        };
        self.guard
            .check(&meta)
            .map_err(|reject| rejected(request.method(), path, reject))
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
        let (host, origin, token_header) =
            (header("Host"), header("Origin"), header("X-Crew-Token"));
        let (content_type, if_match) = (header("Content-Type"), header("If-Match"));
        let meta = RequestMeta {
            host: host.as_deref(),
            origin: origin.as_deref(),
            token_header: token_header.as_deref(),
        };
        let method = request.method().clone();
        // 说明页给拉起新版 crew 的旧版 app 看（它按旧流程打开 `/?token=`，不带 token 头）：
        // 只过 Host 白名单，不含任何数据。
        if method == tiny_http::Method::Get && path == "/" {
            return match self.guard.check_host(meta.host) {
                Ok(()) => notice_page(),
                Err(reject) => rejected(&method, path, reject),
            };
        }
        if let Err(reject) = self.guard.check(&meta) {
            return rejected(&method, path, reject);
        }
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
        let req = Req {
            method,
            path,
            query,
            if_match,
            body: &body,
        };
        self.app.dispatch(&req)
    }
}

impl App {
    /// 一个已通过传输层校验的请求 → 回复（HTTP 与 stdio 共用）。库错误映射成 `{error,hint}`。
    fn dispatch(&self, req: &Req<'_>) -> Reply {
        match self.route(req) {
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
        if req.path == "/api/changes" || req.path.starts_with("/api/changes/") {
            if req.method != Get {
                return Ok(method_not_allowed(req));
            }
            let _slot = match ChangesSlot::try_take(&self.changes_slots) {
                Some(slot) => slot,
                None => {
                    return Ok(Reply::error(
                        503,
                        "crew serve is already answering 2 changes requests",
                        "changes are still loading; the page retries on the next refresh",
                    ));
                }
            };
            return self.changes_route(req);
        }
        // 终端查看（PLAN §4.23）：地址里可能有 `/`（远端终端），先按前缀切，再按子路径分派。
        if let Some((address, sub)) = term::split(req.path) {
            return match (&req.method, sub) {
                (Get, term::Sub::Screen) => self.terminal_screen(address),
                (Post, term::Sub::Kill) => self.terminal_kill(address),
                (Post, term::Sub::Alias) => self.terminal_alias(address, req),
                (Post, term::Sub::Seen) => self.terminal_seen(address, req),
                (Get, term::Sub::Cwd) => self.terminal_cwd(address),
                (Get, term::Sub::Stream) => Err(Error::invalid(
                    "the terminal stream must be opened as a WebSocket",
                    "the terminal page connects with `Upgrade: websocket`; nothing else is served at this path",
                )),
                _ => Ok(method_not_allowed(req)),
            };
        }
        match (&req.method, req.path) {
            (Get, "/api/hc") => Reply::json(&to_json(&self.installer.view())?),
            (Get, "/api/hc/latest") => Reply::json(&to_json(&hc::install::latest_view()?)?),
            (Post, "/api/hc/install") => {
                parse_body::<EmptyBody>(req.body)?;
                Ok(Reply::json(&to_json(&self.installer.start()?)?)?.status(202))
            }
            (Get, "/api/update") => Reply::json(&to_json(&self.updater.view()?)?),
            (Get, "/api/update/latest") => Reply::json(&to_json(&update::check()?)?),
            (Post, "/api/update") => {
                parse_body::<EmptyBody>(req.body)?;
                Ok(Reply::json(&to_json(&self.updater.start()?)?)?.status(202))
            }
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
            (Get, "/api/events/ws") => Err(Error::invalid(
                "the event stream must be opened as a WebSocket",
                "connect with `Upgrade: websocket` and the X-Crew-Token header; see docs/PLAN.md §4.35.6",
            )),
            (Post, "/api/render") => {
                let body: TextBody = parse_body(req.body)?;
                Reply::json(&json!({ "html": markdown::render(&body.text) }))
            }
            (_, path) => match path.strip_prefix("/api/staff/") {
                Some(rest) => self.staff_route(req, rest),
                None if matches!(
                    path,
                    "/" | "/api/staff"
                        | "/api/lint"
                        | "/api/instances"
                        | "/api/terminals"
                        | "/api/meta"
                        | "/api/config"
                        | "/api/flow/graph"
                        | "/api/events/ws"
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

    fn changes_route(&self, req: &Req<'_>) -> Result<Reply> {
        use crate::changes::{self, Deadline};

        if req.path == "/api/changes" {
            let deadline = Deadline::after(changes::SUMMARY_BUDGET);
            let (generation, mut costs) = Cached::snapshot(&self.changes_costs);
            let summaries = changes::summaries(&mut costs, deadline)?;
            Cached::put_back(&self.changes_costs, generation, costs);
            return Reply::json(&to_json(&summaries)?);
        }

        let deadline = Deadline::after(changes::REQUEST_DEADLINE);
        let rest = req.path.strip_prefix("/api/changes/").unwrap_or_default();
        let (address, sub) = match rest.rsplit_once('/') {
            Some((address, sub @ ("log" | "files" | "diff" | "image"))) => (address, sub),
            _ => (rest, ""),
        };
        if address.is_empty() || address.contains('/') {
            return Err(Error::not_found(
                "no such changes path",
                "use the address of a local live crew instance",
            ));
        }
        let optional = |key| query_value(req.query, key);
        let required = |key| {
            optional(key)?
                .filter(|value| !value.is_empty())
                .ok_or_else(|| {
                    Error::invalid(
                        format!("missing query parameter {key}"),
                        "supply the required changes query parameter",
                    )
                })
        };
        let integer = |key, default, min, max| -> Result<usize> {
            let Some(raw) = optional(key)? else {
                return Ok(default);
            };
            if !raw.is_empty()
                && raw.bytes().all(|byte| byte.is_ascii_digit())
                && let Ok(value) = raw.parse::<usize>()
                && (min..=max).contains(&value)
            {
                return Ok(value);
            }
            Err(Error::invalid(
                format!("invalid query parameter {key}"),
                format!("use a decimal integer from {min} through {max}"),
            ))
        };
        let value = match sub {
            "log" => to_json(&changes::log(
                address,
                integer("skip", 0, 0, 1_000_000)?,
                integer("limit", 30, 1, 1000)?,
                deadline,
            )?)?,
            "files" => to_json(&changes::commit_files(
                address,
                &required("commit")?,
                deadline,
            )?)?,
            "diff" | "image" => {
                let path = required("path")?;
                let orig = optional("orig")?;
                let commit = optional("commit")?;
                let staged = match optional("staged")?.as_deref() {
                    None => false,
                    Some("1") => true,
                    _ => {
                        return Err(Error::invalid(
                            "invalid staged parameter",
                            "use staged=1 or omit it",
                        ));
                    }
                };
                let query = changes::FileQuery {
                    path: &path,
                    orig: orig.as_deref(),
                    commit: commit.as_deref(),
                    staged,
                };
                if sub == "diff" {
                    to_json(&changes::diff(address, query, deadline)?)?
                } else {
                    to_json(&changes::image(
                        address,
                        query,
                        &required("side")?,
                        deadline,
                    )?)?
                }
            }
            _ => to_json(&changes::detail(address, deadline)?)?,
        };
        Reply::json(&value)
    }

    /// `/api/instances`：`hc ls` 的两次调用 + 没有终端名的终端补 `staff`（前台 `crew run`），
    /// label 缓存与协作图共用（PLAN §4.8）。
    fn instances(&self) -> Result<Value> {
        let commanders = commander_names(&self.home)?;
        let clock = self.work_clock();
        self.with_caches(|labels, shells| instances::list(labels, shells, &commanders, clock))
    }

    /// 锁内取两个缓存的快照 → 锁外跑 `work`（会调 hc）→ 锁内写回（[`Cached::put_back`]）。两个并发
    /// 请求不会因为一个卡在 hc 上而互相等锁（ADR 0002）。
    fn with_caches<T>(
        &self,
        work: impl FnOnce(&mut flow::LabelCache, &mut hc::ShellCache) -> T,
    ) -> T {
        let (label_gen, mut labels) = Cached::snapshot(&self.labels);
        let (shell_gen, mut shells) = Cached::snapshot(&self.shells);
        let out = work(&mut labels, &mut shells);
        Cached::put_back(&self.labels, label_gen, labels);
        Cached::put_back(&self.shells, shell_gen, shells);
        out
    }

    /// 同 [`Server::with_caches`]，只用 label 缓存（协作图）：不碰 shell 缓存，也就不会把它的旧快照
    /// 写回去（架构评审 R2）。
    fn with_labels<T>(&self, work: impl FnOnce(&mut flow::LabelCache) -> T) -> T {
        let (generation, mut labels) = Cached::snapshot(&self.labels);
        let out = work(&mut labels);
        Cached::put_back(&self.labels, generation, labels);
        out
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
        let commanders: Vec<&str> = profiles
            .iter()
            .filter(|p| p.role == crate::staff::profile::Role::Commander)
            .map(|p| p.name.as_str())
            .collect();
        self.with_labels(|labels| {
            // 与左栏同一套：失效的前台认领不算实例，有效的自己当组头（`instances::checked`）。
            let mut tree = instances::checked(
                crew,
                all.as_ref(),
                claimed.as_ref(),
                labels,
                hc::get_terminal,
            );
            // 节点的 doing 与汇报对象（PLAN §4.33）同左栏，每次现问；工作时长（PLAN §4.38）用同一轮的 hc get。
            let infos = instances::with_relations(
                &mut tree,
                all.as_ref(),
                &[],
                |staff| commanders.contains(&staff),
                hc::get_terminal,
            );
            instances::with_work(&mut tree, &infos, self.work_clock());
            let nodes = flow::node_set(&tree);
            // 补还缺员工名的节点：显示名不用再问一遍，`with_relations` 已经把 `alias` 写在终端对象上。
            let staff: Vec<&str> = nodes
                .iter()
                .filter(|n| n.wants_staff())
                .map(|n| n.address.as_str())
                .collect();
            labels.fill(staff, hc::get_terminal);
            Ok(flow::graph(&tree, all.as_ref(), labels, &profiles))
        })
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
            "api": API_LEVEL,
            "build": build_info(),
        })
    }
}

/// `role = commander` 的员工名（汇报对象不在岗时回退到 Commander，PLAN §4.33）。读不了的档案跳过：
/// 那是 `crew lint` 的事，不让左栏失败。
fn commander_names(home: &CrewHome) -> Result<Vec<String>> {
    Ok(crate::staff::profile::Profile::load_all(home)?
        .into_iter()
        .filter_map(|(_, p)| p.ok())
        .filter(|p| p.role == crate::staff::profile::Role::Commander)
        .map(|p| p.name)
        .collect())
}

/// 并发读请求共用的缓存：值加一个代数。取快照时记下代数，写回时代数没变才写（并加一），变了说明
/// 别人先写回了更新的结果，丢掉自己这份（少掉的条目下次轮询再问 hc；缓存只省调用，不影响结果）。
/// 这样慢的请求不会把开始时的旧快照盖在新结果上，已经删掉的条目也不会被写回来（架构评审 R2）。
struct Cached<T> {
    generation: u64,
    value: T,
}

impl<T: Clone> Cached<T> {
    fn new(value: T) -> Self {
        Cached {
            generation: 0,
            value,
        }
    }

    fn snapshot(cache: &Mutex<Cached<T>>) -> (u64, T) {
        let cache = cache.lock().unwrap_or_else(|e| e.into_inner());
        (cache.generation, cache.value.clone())
    }

    /// 写回成功返回 `true`；期间别人已经写回过时返回 `false`，什么都不改。
    fn put_back(cache: &Mutex<Cached<T>>, generation: u64, value: T) -> bool {
        let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
        if cache.generation != generation {
            return false;
        }
        cache.value = value;
        cache.generation += 1;
        true
    }
}

struct ChangesSlot<'a>(&'a std::sync::atomic::AtomicUsize);

impl<'a> ChangesSlot<'a> {
    fn try_take(slots: &'a std::sync::atomic::AtomicUsize) -> Option<Self> {
        use std::sync::atomic::Ordering::Relaxed;
        slots
            .fetch_update(Relaxed, Relaxed, |count| {
                (count < crate::changes::CHANGES_SLOTS).then_some(count + 1)
            })
            .ok()?;
        Some(Self(slots))
    }
}

impl Drop for ChangesSlot<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
    }
}

/// 不碰 hc、不读数据目录的说明页：主循环直接回（仍先过 guard，见 `respond`）。
fn is_static(url: &str) -> bool {
    split_url(url).0 == "/"
}

fn respond(request: tiny_http::Request, reply: Reply) {
    if let Err(e) = request.respond(reply.into_response()) {
        eprintln!("crew: failed to write the response: {e}");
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

    /// 慢的请求写回时，期间已经有别人写回过：丢掉自己的旧快照，不盖掉新结果（架构评审 R2）。
    #[test]
    fn a_stale_snapshot_is_not_written_back() {
        let cache = Mutex::new(Cached::new(vec!["t20"]));
        let (slow_gen, slow) = Cached::snapshot(&cache);
        let (fast_gen, mut fast) = Cached::snapshot(&cache);
        fast.clear();
        assert!(Cached::put_back(&cache, fast_gen, fast));
        assert!(!Cached::put_back(&cache, slow_gen, slow), "旧快照不写回");
        assert_eq!(Cached::snapshot(&cache), (1, Vec::<&str>::new()));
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
