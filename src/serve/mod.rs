//! `crew serve`：本机网页的 HTTP 薄壳。
//!
//! 只做请求解析 → 安全校验（[`guard`]）→ 调库 → 序列化；员工可用性、JSON 结构、交接读取
//! 都在 `crate::staff`，hc 调用在 `crate::hc`（在岗实例树在 `crate::instances`）。同步 `tiny_http`，单线程逐个处理请求：
//! demo 的并发只有一个浏览器标签，换来的是没有共享状态和锁。接口清单见 docs/PLAN.md §4.6–§4.9。

pub mod guard;
pub mod open;
pub mod token;

use crate::agent::AgentKind;
use crate::error::{Error, ErrorKind, Result};
use crate::fsutil::StaffLock;
use crate::hire::HireSpec;
use crate::home::{CrewHome, StaffName};
use crate::memlog::{self, Actor, Log};
use crate::memory::{self, NewEntry};
use crate::profile::{Agent, Scope};
use crate::project::Project;
use crate::prompt::PROFILE_MAX_CHARS;
use crate::skillinstall::{self, InstallEnv};
use crate::staff_edit::{self, ProfileEdit};
use crate::{handoff, instances, lint, markdown, staff, version};
use guard::{Guard, MAX_BODY, RequestMeta, Via, WriteMeta};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::sync::Arc;
use std::time::Duration;

const INDEX_HTML: &str = include_str!("../../web/index.html");
const APP_CSS: &str = include_str!("../../web/app.css");
const APP_JS: &str = include_str!("../../web/app.js");
/// CodeMirror 6 的 vendoring 产物（PLAN §4.9），由 scripts/vendor-codemirror.sh 生成。
const CODEMIRROR_JS: &str = include_str!("../../web/vendor/codemirror.js");

const JSON: &str = "application/json; charset=utf-8";
const MARKDOWN: &str = "text/markdown; charset=utf-8";

/// 每个响应都带的头：不缓存（数据随时会变、token 不进缓存）、不嗅探类型、
/// 不带 Referer（首次地址里有 token）、只允许本源资源（前端无内联脚本、无 CDN）。
/// 首页另有带 style nonce 的 CSP，见 `index_page`。
const COMMON_HEADERS: &[(&str, &str)] = &[
    ("Cache-Control", "no-store"),
    ("X-Content-Type-Options", "nosniff"),
    ("Referrer-Policy", "no-referrer"),
    ("Content-Security-Policy", "default-src 'self'"),
];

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
            InputClosed::Eof => f.write_str("stdin 已关闭"),
            InputClosed::Error(e) => write!(f, "读 stdin 出错（{e}）"),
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

pub struct Server {
    http: Arc<tiny_http::Server>,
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
            http: Arc::new(http),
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
            http.unblock();
            // 父进程已死时 stderr 也可能是断的管道：写失败就算了，不能让这个线程 panic，
            // 否则后面的兜底退出也没了。
            let _ = writeln!(std::io::stderr(), "crew: {reason}，停止服务");
            std::thread::sleep(STOP_GRACE);
            let _ = writeln!(
                std::io::stderr(),
                "crew: 当前请求 {} 秒内没有结束，直接退出",
                STOP_GRACE.as_secs()
            );
            std::process::exit(0);
        });
    }

    /// 前台处理请求，直到进程被信号终止（Ctrl-C），或 [`Server::stop_on_eof`] 让它停下。
    pub fn run(self) {
        for mut request in self.http.incoming_requests() {
            let reply = self.handle(&mut request);
            if let Err(e) = request.respond(reply.into_response()) {
                eprintln!("crew: 写响应失败：{e}");
            }
        }
    }

    fn handle(&self, request: &mut tiny_http::Request) -> Reply {
        let url = request.url().to_owned();
        let (path, query) = url.split_once('?').unwrap_or((&url, ""));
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
                    "不支持的请求方法",
                    "crew serve 只接受 GET、POST、PUT、DELETE；接口清单见 docs/PLAN.md §4.7",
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
                return Reply::error(400, &format!("读取请求体失败：{e}"), "重试请求");
            }
            if body.len() > MAX_BODY {
                return Reply::error(
                    413,
                    "请求体超过 256 KiB",
                    "缩短内容；PROFILE.md 和交接本身有更小的字数上限",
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
        match (&req.method, req.path) {
            (Get, "/" | "/index.html") => index_page(),
            (Get, "/app.css") => Ok(Reply::text("text/css; charset=utf-8", APP_CSS)),
            (Get, "/app.js") => Ok(Reply::text("text/javascript; charset=utf-8", APP_JS)),
            (Get, "/vendor/codemirror.js") => {
                Ok(Reply::text("text/javascript; charset=utf-8", CODEMIRROR_JS))
            }
            (Get, "/api/staff") => {
                let all = staff::available(&self.home, &self.project)?;
                Reply::json(&staff::list_json(&all))
            }
            (Post, "/api/staff") => self.hire(req),
            (Get, "/api/lint") => {
                let findings = lint::check(&self.home)?;
                Reply::json(&serde_json::to_value(findings).map_err(staff::json_error)?)
            }
            (Get, "/api/instances") => Reply::json(&instances::list()?),
            (Get, "/api/meta") => Reply::json(&self.meta()),
            (Get, "/api/skills") => Reply::json(&report_value()?),
            (Post, "/api/skills/install" | "/api/skills/uninstall") => self.skills_action(req),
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
                        | "/vendor/codemirror.js"
                        | "/api/staff"
                        | "/api/lint"
                        | "/api/instances"
                        | "/api/meta"
                        | "/api/render"
                        | "/api/skills"
                        | "/api/skills/install"
                        | "/api/skills/uninstall"
                ) =>
                {
                    Ok(method_not_allowed(req))
                }
                None => Err(Error::not_found(
                    format!("没有这个路径：{path}"),
                    "接口清单见 docs/PLAN.md §4.6、§4.7",
                )),
            },
        }
    }

    fn staff_route(&self, req: &Req<'_>, rest: &str) -> Result<Reply> {
        use tiny_http::Method::{Delete, Get, Post, Put};
        let mut parts = rest.split('/');
        let name = StaffName::parse(parts.next().unwrap_or(""))?;
        let sub: Vec<&str> = parts.collect();
        let all = staff::available(&self.home, &self.project)?;
        let entry = staff::find(&all, &name, &self.project)?;
        let home = &self.home;
        match (&req.method, sub.as_slice()) {
            (Get, []) => {
                let etag = version::of_file(&entry.paths.profile_toml())?;
                Ok(Reply::json(&staff::detail_json(home, &self.project, entry)?)?.etag(&etag))
            }
            (Put, []) => self.edit_profile(req, entry),
            (Delete, []) => {
                let body: ConfirmBody = parse_body(req.body)?;
                if body.confirm != name.as_str() {
                    return Err(Error::invalid(
                        format!(
                            "归档确认的名字 {:?} 与员工名 {name} 不一致，未归档",
                            body.confirm
                        ),
                        "在确认框里完整输入员工名后再提交",
                    ));
                }
                let target = staff_edit::archive(home, &name)?;
                Reply::json(
                    &json!({ "name": name.as_str(), "archived_to": target.display().to_string() }),
                )
            }
            (Get, ["memory"]) => {
                Reply::json(&staff::memory_json(&entry.memory, &self.project, true))
            }
            (Post, ["memory"]) => {
                let body: NewMemoryBody = parse_body(req.body)?;
                let new = NewEntry {
                    text: body.text,
                    project: body.project,
                    source: body.source,
                    created: memory::today(),
                    until: body.until.as_deref().map(parse_date).transpose()?,
                    pinned: body.pinned,
                };
                let applied = memory::add(home, &name, &Actor::Human, new)?;
                Ok(Reply::json(&staff::applied_json(&applied)?)?.status(201))
            }
            (Get, ["memory", "log"]) => {
                let n = match query_param(req.query, "n") {
                    Some(raw) => raw.parse::<usize>().map_err(|_| {
                        Error::invalid(format!("n = {raw:?} 不是非负整数"), "n 写条数，0 表示全部")
                    })?,
                    None => 20,
                };
                let log = Log::load(&entry.paths.memory_log())?;
                Reply::json(&staff::memory_log_json(&log, n)?)
            }
            (Post, ["memory", "undo"]) => {
                let body: UndoBody = parse_body(req.body)?;
                let applied = memlog::undo(home, &name, &Actor::Human, body.op.as_deref())?;
                Reply::json(&staff::applied_json(&applied)?)
            }
            (Put, ["memory", id]) => {
                let body: UpdateMemoryBody = parse_body(req.body)?;
                let applied = memory::update_if(
                    home,
                    &name,
                    &Actor::Human,
                    id,
                    &body.text,
                    Some(&body.base),
                )?;
                Reply::json(&staff::applied_json(&applied)?)
            }
            (Delete, ["memory", id]) => {
                let body: BaseBody = parse_body(req.body)?;
                let applied = memory::retire_if(home, &name, &Actor::Human, id, Some(&body.base))?;
                Reply::json(&staff::applied_json(&applied)?)
            }
            (Get, ["docs", "profile"]) => {
                let text = staff::profile_md(entry)?;
                let etag = version::of_file(&entry.paths.profile_md())?;
                let shown = text.as_deref().unwrap_or("");
                Ok(Reply::json(&json!({
                    "text": shown,
                    "html": markdown::render(shown),
                    "exists": text.is_some(),
                    "version": etag,
                }))?
                .etag(&etag))
            }
            (Put, ["docs", "profile"]) => {
                let expected = require_if_match(req)?;
                let body: TextBody = parse_body(req.body)?;
                let etag = staff_edit::save_profile_md(home, &name, &body.text, &expected)?;
                Ok(
                    Reply::json(&json!({ "version": etag, "chars": body.text.chars().count() }))?
                        .etag(&etag),
                )
            }
            (Get, ["docs", "handoff"]) => {
                let path = entry.paths.handoff(self.project.key())?;
                let current = handoff::load(&entry.paths, &self.project)?;
                let etag = version::of_file(&path)?;
                let text = current.as_ref().map(|h| h.body.as_str()).unwrap_or("");
                Ok(Reply::json(&json!({
                    "project": self.project.key(),
                    "text": text,
                    "html": markdown::render(text),
                    "exists": current.is_some(),
                    "version": etag,
                }))?
                .etag(&etag))
            }
            (Put, ["docs", "handoff"]) => {
                let expected = require_if_match(req)?;
                let body: TextBody = parse_body(req.body)?;
                self.save_handoff(entry, &body.text, &expected)
            }
            (Delete, ["docs", "handoff"]) => {
                let expected = require_if_match(req)?;
                self.save_handoff(entry, "- 无", &expected)
            }
            (
                _,
                []
                | ["memory"]
                | ["memory", "log" | "undo"]
                | ["memory", _]
                | ["docs", "profile" | "handoff"],
            ) => Ok(method_not_allowed(req)),
            (Get, ["profile"]) => match staff::profile_md(entry)? {
                Some(text) => Ok(Reply::text(MARKDOWN, &text)),
                None => Err(Error::not_found(
                    format!("员工 {name} 没有 PROFILE.md"),
                    "用 crew hire 重新生成，或手工在员工目录里补上 PROFILE.md",
                )),
            },
            (Get, ["handoff"]) => match staff::handoff_text(entry, &self.project)? {
                Some(text) => Ok(Reply::text(MARKDOWN, &text)),
                None => Err(Error::not_found(
                    format!("员工 {name} 在当前项目没有交接"),
                    "员工下岗前用 crew handoff 保存交接后再来看",
                )),
            },
            (_, ["profile" | "handoff"]) => Ok(method_not_allowed(req)),
            _ => Err(Error::not_found(
                format!("没有这个路径：/api/staff/{rest}"),
                "员工接口见 docs/PLAN.md §4.6、§4.7",
            )),
        }
    }

    fn meta(&self) -> Value {
        json!({
            "project": { "root": self.project.root().display().to_string(), "key": self.project.key() },
            "actor": "human",
            "limits": {
                "memory_entry_chars": memory::ENTRY_MAX_CHARS,
                "memory_total_chars": memory::TOTAL_MAX_CHARS,
                "memory_entries": memory::MAX_ENTRIES,
                "handoff_chars": handoff::MAX_CHARS,
                "profile_md_chars": PROFILE_MAX_CHARS,
            },
            "agents": ["pi", "claude", "codex"],
        })
    }

    /// `POST /api/skills/install` 与 `/uninstall`（PLAN §4.13）：用进程自己的 HOME 与 PATH 判断
    /// 装了哪些 agent、该写哪个目录，和 `crew skills` 走同一个 `InstallEnv`。
    fn skills_action(&self, req: &Req<'_>) -> Result<Reply> {
        let body: SkillsBody = parse_body(req.body)?;
        let targets = agent_kinds(body.agents);
        let env = InstallEnv::from_process()?;
        let outcome = if req.path == "/api/skills/install" {
            skillinstall::install(&env, targets.as_deref())?
        } else {
            skillinstall::uninstall(&env, targets.as_deref())?
        };
        let value = serde_json::to_value(outcome).map_err(staff::json_error)?;
        Reply::json(&value)
    }

    fn hire(&self, req: &Req<'_>) -> Result<Reply> {
        let body: HireBody = parse_body(req.body)?;
        let spec = HireSpec {
            name: StaffName::parse(&body.name)?,
            agent: body.agent,
            title: body.title,
            scope: body.scope,
            projects: body.projects,
            model: body.model,
            reviews_to: body.reviews_to,
            skills: body.skills,
            mcp: body.mcp,
            args: body.args,
        };
        let hired = staff_edit::hire_checked(&self.home, spec)?;
        Ok(Reply::json(&staff::hired_json(&hired))?.status(201))
    }

    fn edit_profile(&self, req: &Req<'_>, entry: &staff::Available) -> Result<Reply> {
        let expected = require_if_match(req)?;
        let body: EditBody = parse_body(req.body)?;
        let name = entry.paths.name().clone();
        let edit = ProfileEdit {
            title: body.title,
            model: body.model,
            scope: body.scope,
            projects: body.projects,
            reviews_to: body.reviews_to,
            skills: body.skills,
            mcp: body.mcp,
            args: body.args,
        };
        let profile = staff_edit::edit_profile(&self.home, &name, edit, &expected)?;
        // 改完后员工可能已不在当前项目可用（改了 scope / projects），详情照样按新 profile 返回。
        let updated = staff::Available {
            profile,
            paths: entry.paths.clone(),
            memory: entry.memory.clone(),
        };
        let etag = version::of_file(&entry.paths.profile_toml())?;
        Ok(Reply::json(&staff::detail_json(&self.home, &self.project, &updated)?)?.etag(&etag))
    }

    fn save_handoff(&self, entry: &staff::Available, text: &str, expected: &str) -> Result<Reply> {
        let lock = StaffLock::acquire(&self.home, entry.paths.name())?;
        let written = handoff::save_if(&entry.paths, &lock, &self.project, text, expected)?;
        drop(lock);
        let etag = version::of_file(&entry.paths.handoff(self.project.key())?)?;
        let mut value = staff::handoff_written_json(&written, self.project.key());
        if let Value::Object(map) = &mut value {
            map.insert("version".to_owned(), Value::String(etag.clone()));
        }
        Ok(Reply::json(&value)?.etag(&etag))
    }
}

/// 一个已通过安全校验的请求。
struct Req<'a> {
    method: tiny_http::Method,
    path: &'a str,
    query: &'a str,
    if_match: Option<String>,
    body: &'a [u8],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TextBody {
    text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BaseBody {
    base: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfirmBody {
    confirm: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UndoBody {
    #[serde(default)]
    op: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateMemoryBody {
    text: String,
    base: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewMemoryBody {
    text: String,
    #[serde(default)]
    project: Option<String>,
    #[serde(default)]
    until: Option<String>,
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    pinned: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HireBody {
    name: String,
    agent: Agent,
    title: String,
    #[serde(default = "global")]
    scope: Scope,
    #[serde(default)]
    projects: Vec<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    reviews_to: Option<String>,
    #[serde(default)]
    skills: Vec<String>,
    #[serde(default)]
    mcp: Vec<String>,
    #[serde(default)]
    args: Vec<String>,
}

fn global() -> Scope {
    Scope::Global
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EditBody {
    title: String,
    model: Option<String>,
    scope: Scope,
    projects: Vec<String>,
    reviews_to: Option<String>,
    skills: Vec<String>,
    mcp: Vec<String>,
    args: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SkillsBody {
    /// 省略（或空数组）就是「检测到的 agent」/「所有带 crew 标记的目录」，与 CLI 一致。
    #[serde(default)]
    agents: Option<Vec<AgentName>>,
}

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum AgentName {
    Pi,
    Claude,
    Codex,
}

impl AgentName {
    fn kind(self) -> AgentKind {
        match self {
            AgentName::Pi => AgentKind::Pi,
            AgentName::Claude => AgentKind::Claude,
            AgentName::Codex => AgentKind::Codex,
        }
    }
}

/// 去重后的目标列表；空列表交给库当作「没指定」（PLAN §4.13）。
fn agent_kinds(agents: Option<Vec<AgentName>>) -> Option<Vec<AgentKind>> {
    let mut kinds: Vec<AgentKind> = Vec::new();
    for kind in agents.unwrap_or_default().into_iter().map(AgentName::kind) {
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    (!kinds.is_empty()).then_some(kinds)
}

fn report_value() -> Result<Value> {
    let env = InstallEnv::from_process()?;
    serde_json::to_value(skillinstall::status(&env)?).map_err(staff::json_error)
}

/// 解析 JSON 请求体；空请求体按 `{}` 处理。serde 的“类型不对”错误会回显字段值，
/// 而字段值可能就是凭据，所以只报位置和缺失 / 多余的字段名。
fn parse_body<T: DeserializeOwned>(raw: &[u8]) -> Result<T> {
    let raw = if raw.iter().all(u8::is_ascii_whitespace) {
        b"{}".as_slice()
    } else {
        raw
    };
    serde_json::from_slice(raw).map_err(|e| {
        let text = e.to_string();
        let detail = if text.starts_with("unknown field") || text.starts_with("missing field") {
            text.split(" at line").next().unwrap_or("").to_owned()
        } else {
            format!("第 {} 行第 {} 列附近格式或类型不对", e.line(), e.column())
        };
        Error::invalid(
            format!("请求体 JSON 不合法：{detail}"),
            "请求体字段见 docs/PLAN.md §4.7",
        )
    })
}

/// `If-Match` 去掉引号和弱校验前缀后的版本号；缺失时 428 由调用方映射。
fn require_if_match(req: &Req<'_>) -> Result<String> {
    let raw = req.if_match.as_deref().map(str::trim).unwrap_or("");
    let value = raw.strip_prefix("W/").unwrap_or(raw).trim_matches('"');
    if value.is_empty() {
        return Err(Error::usage(
            MISSING_IF_MATCH,
            "先 GET 拿到 ETag，编辑请求带上 If-Match: <ETag>；新建交接用 If-Match: \"absent\"",
        ));
    }
    Ok(value.to_owned())
}

const MISSING_IF_MATCH: &str = "编辑请求缺少 If-Match（读取时拿到的版本号）";

fn parse_date(raw: &str) -> Result<chrono::NaiveDate> {
    chrono::NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d").map_err(|_| {
        Error::invalid(
            format!("until = {raw:?} 不是 YYYY-MM-DD 格式的日期"),
            "例如 2026-12-31；不设期限就留空",
        )
    })
}

fn query_param<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    query
        .split('&')
        .find_map(|pair| pair.strip_prefix(key)?.strip_prefix('='))
}

fn method_not_allowed(req: &Req<'_>) -> Reply {
    Reply::error(
        405,
        &format!("{} 不支持 {}", req.path, req.method),
        "接口和允许的方法见 docs/PLAN.md §4.6、§4.7",
    )
}

fn rejected(method: &tiny_http::Method, path: &str, reject: guard::Reject) -> Reply {
    eprintln!("crew: 拒绝 {method} {path}：{}", reject.error);
    Reply::error(reject.status, reject.error, reject.hint)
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

/// index.html 里 nonce 的占位符；每次响应换成新的随机值。
const NONCE_SLOT: &str = "__CREW_STYLE_NONCE__";

/// 首页。CodeMirror 6 的样式经 style-mod 写进一个 `<style>` 元素（`adoptedStyleSheets`
/// 只用于 shadow root），`default-src 'self'` 会拦掉它。CSP 不加 `'unsafe-inline'`，而是
/// 每次响应生成一个 nonce：写进 `style-src` 和页面的 `<meta name="crew-style-nonce">`，
/// app.js 经 `EditorView.cspNonce` 交给 CodeMirror（PLAN §4.9）。nonce 不放行行内 style 属性。
fn index_page() -> Result<Reply> {
    let nonce = token::nonce()?;
    let html = INDEX_HTML.replace(NONCE_SLOT, &nonce);
    Ok(Reply::text("text/html; charset=utf-8", &html).header(
        "Content-Security-Policy",
        format!("default-src 'self'; style-src 'self' 'nonce-{nonce}'"),
    ))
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
            serde_json::to_vec(value).map_err(staff::json_error)?,
        ))
    }

    fn error(status: u16, error: &str, hint: &str) -> Self {
        let body = json!({ "error": error, "hint": hint }).to_string();
        Reply::new(status, JSON, body.into_bytes())
    }

    /// 库错误 → 响应。`Conflict` 多带 `"conflict": true`，前端靠它弹“文件已被别处修改”；
    /// 缺 `If-Match` 映射为 428。
    fn from_error(err: &Error) -> Self {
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

    fn status(mut self, status: u16) -> Self {
        self.status = status;
        self
    }

    /// `ETag` 头：版本号加上引号，前端原样放进 `If-Match`。
    fn etag(self, version: &str) -> Self {
        self.header("ETag", format!("\"{version}\""))
    }

    fn header(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.headers.push((name, value.into()));
        self
    }

    fn into_response(self) -> tiny_http::Response<std::io::Cursor<Vec<u8>>> {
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
        assert_eq!(eof.to_string(), "stdin 已关闭");

        let err = drain(Failing);
        assert!(matches!(err, InputClosed::Error(_)), "{err:?}");
        assert_eq!(err.to_string(), "读 stdin 出错（坏管道）");
    }
}
