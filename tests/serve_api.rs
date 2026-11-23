//! `crew serve` 的接口与安全校验：在 Sandbox 里起 `crew serve --port 0 --no-open`，
//! 从 stdout 读地址，用 std 的 TcpStream 发原始 HTTP 请求（可以随意伪造 Host / Origin）。

mod common;

use common::Sandbox;
use serde_json::Value;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, ChildStdout, Stdio};
use std::time::Duration;

const GLOBAL: &str = r#"
name = "glob"
title = "全局员工"
agent = "pi"
scope = "global"
"#;

const OTHER: &str = r#"
name = "other"
title = "别的项目"
agent = "claude"
scope = "project"
projects = ["/tmp/elsewhere"]
"#;

const MEMORY: &str = r#"
[[entry]]
id = "0001"
text = "第一条记忆"
created = 2026-11-20

[[entry]]
id = "0002"
text = "只在别处注入"
project = "/tmp/elsewhere"
created = 2026-11-20
"#;

/// 运行中的 `crew serve`；析构时杀掉子进程并回收，测试失败也不会留下孤儿进程。
struct Serve {
    child: Child,
    _stdout: BufReader<ChildStdout>,
    url: String,
    port: u16,
    token: String,
}

impl Serve {
    fn start(sb: &Sandbox) -> Serve {
        let mut child = sb
            .command()
            .args(["serve", "--port", "0", "--no-open"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("启动 crew serve");
        let mut stdout = BufReader::new(child.stdout.take().expect("stdout 已接管道"));
        let mut line = String::new();
        stdout.read_line(&mut line).expect("读 crew serve 的地址行");
        let url = line.trim_end().to_owned();
        let rest = url
            .strip_prefix("http://127.0.0.1:")
            .unwrap_or_else(|| panic!("地址格式不对：{url:?}"));
        let (port, token) = rest.split_once("/?token=").expect("地址带 /?token=");
        Serve {
            port: port.parse().expect("端口是数字"),
            token: token.to_owned(),
            url,
            child,
            _stdout: stdout,
        }
    }

    fn host(&self) -> String {
        format!("127.0.0.1:{}", self.port)
    }

    /// 带正确 Host 与 token 头的 GET。
    fn get(&self, path: &str) -> Response {
        let token = self.token.clone();
        self.request(
            "GET",
            path,
            &[("Host", &self.host()), ("X-Crew-Token", &token)],
        )
    }

    fn get_json(&self, path: &str) -> Value {
        let res = self.get(path);
        assert_eq!(res.status, 200, "GET {path}：{}", res.body);
        res.json()
    }

    /// 只带 `headers` 里的请求头（不自动加 Host），便于测拒绝路径。
    fn request(&self, method: &str, path: &str, headers: &[(&str, &str)]) -> Response {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).expect("连接 crew serve");
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .expect("设置读超时");
        let mut req = format!("{method} {path} HTTP/1.1\r\nConnection: close\r\n");
        for (k, v) in headers {
            req.push_str(&format!("{k}: {v}\r\n"));
        }
        req.push_str("\r\n");
        stream.write_all(req.as_bytes()).expect("发请求");
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).expect("读响应");
        Response::parse(&raw)
    }
}

impl Drop for Serve {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Debug)]
struct Response {
    status: u16,
    headers: Vec<(String, String)>,
    body: String,
}

impl Response {
    fn parse(raw: &[u8]) -> Response {
        let text = String::from_utf8(raw.to_vec()).expect("响应是 UTF-8");
        let (head, body) = text.split_once("\r\n\r\n").expect("响应有头和体");
        let mut lines = head.split("\r\n");
        let status = lines
            .next()
            .and_then(|l| l.split(' ').nth(1))
            .and_then(|s| s.parse().ok())
            .expect("状态行");
        let headers = lines
            .filter_map(|l| l.split_once(':'))
            .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_owned()))
            .collect();
        Response {
            status,
            headers,
            body: body.to_owned(),
        }
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    fn json(&self) -> Value {
        serde_json::from_str(&self.body)
            .unwrap_or_else(|e| panic!("响应不是 JSON：{e}\n{}", self.body))
    }

    /// 拒绝路径的统一形状：指定状态码，JSON 体带 error 和 hint。
    fn assert_rejected(&self, status: u16) {
        assert_eq!(self.status, status, "{}", self.body);
        let body = self.json();
        assert!(
            body["error"].as_str().is_some_and(|s| !s.is_empty()),
            "{body}"
        );
        assert!(
            body["hint"].as_str().is_some_and(|s| !s.is_empty()),
            "{body}"
        );
    }
}

fn sandbox() -> Sandbox {
    let sb = Sandbox::new();
    sb.add_staff("glob", GLOBAL);
    sb.add_staff("other", OTHER);
    sb.write_crew_file("staff/glob/memory.toml", MEMORY);
    sb.write_crew_file("staff/glob/PROFILE.md", "# glob\n\n全局员工的档案。\n");
    sb
}

#[test]
fn serve_prints_single_url_line() {
    let sb = sandbox();
    let mut serve = Serve::start(&sb);
    assert_eq!(serve.token.len(), 64, "{}", serve.url);
    assert!(
        serve.token.bytes().all(|b| b.is_ascii_hexdigit()),
        "{}",
        serve.url
    );
    assert_eq!(
        serve.url,
        format!("http://127.0.0.1:{}/?token={}", serve.port, serve.token)
    );
    // 服务确实在监听，且在处理过请求之后 stdout 仍然没有第二行。
    assert_eq!(serve.get("/").status, 200);
    let _ = serve.child.kill();
    let _ = serve.child.wait();
    let mut rest = String::new();
    serve
        ._stdout
        .read_to_string(&mut rest)
        .expect("读剩余 stdout");
    assert_eq!(rest, "", "stdout 只能有一行地址");
}

#[test]
fn missing_token_returns_401() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let host = serve.host();
    serve
        .request("GET", "/api/staff", &[("Host", &host)])
        .assert_rejected(401);
    serve
        .request("GET", "/", &[("Host", &host)])
        .assert_rejected(401);
    serve
        .request(
            "GET",
            "/api/staff",
            &[("Host", &host), ("X-Crew-Token", "0123")],
        )
        .assert_rejected(401);
    let wrong_port_cookie = format!("crew_token_{}={}", serve.port + 1, serve.token);
    serve
        .request(
            "GET",
            "/api/staff",
            &[("Host", &host), ("Cookie", &wrong_port_cookie)],
        )
        .assert_rejected(401);
}

#[test]
fn bad_host_rejected() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let token = serve.token.clone();
    for host in [
        "evil.example".to_owned(),
        format!("evil.example:{}", serve.port),
        format!("127.0.0.1:{}", serve.port + 1),
    ] {
        serve
            .request(
                "GET",
                "/api/staff",
                &[("Host", &host), ("X-Crew-Token", &token)],
            )
            .assert_rejected(403);
    }
    // localhost:<port> 是 WSL 下 Windows 浏览器常用的写法，必须放行。
    let localhost = format!("localhost:{}", serve.port);
    let res = serve.request(
        "GET",
        "/api/staff",
        &[("Host", &localhost), ("X-Crew-Token", &token)],
    );
    assert_eq!(res.status, 200, "{}", res.body);
}

#[test]
fn foreign_origin_rejected() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let (host, token) = (serve.host(), serve.token.clone());
    for origin in [
        "http://evil.example".to_owned(),
        "null".to_owned(),
        format!("http://localhost:{}", serve.port),
    ] {
        serve
            .request(
                "GET",
                "/api/staff",
                &[
                    ("Host", &host),
                    ("X-Crew-Token", &token),
                    ("Origin", &origin),
                ],
            )
            .assert_rejected(403);
    }
    let same = format!("http://{host}");
    let res = serve.request(
        "GET",
        "/api/staff",
        &[("Host", &host), ("X-Crew-Token", &token), ("Origin", &same)],
    );
    assert_eq!(res.status, 200, "{}", res.body);
}

#[test]
fn token_query_sets_cookie_and_redirects() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let host = serve.host();
    let path = format!("/?token={}", serve.token);
    let res = serve.request("GET", &path, &[("Host", &host)]);
    assert_eq!(res.status, 302, "{}", res.body);
    assert_eq!(res.header("location"), Some("/"));
    let cookie = format!(
        "crew_token_{}={}; HttpOnly; SameSite=Strict; Path=/",
        serve.port, serve.token
    );
    assert_eq!(res.header("set-cookie"), Some(cookie.as_str()));
    assert_eq!(res.header("referrer-policy"), Some("no-referrer"));

    let jar = format!("crew_token_{}={}", serve.port, serve.token);
    let page = serve.request("GET", "/", &[("Host", &host), ("Cookie", &jar)]);
    assert_eq!(page.status, 200);
    assert_eq!(
        page.header("content-type"),
        Some("text/html; charset=utf-8")
    );
    assert_eq!(
        page.header("content-security-policy"),
        Some("default-src 'self'")
    );
    assert!(page.body.contains("/app.js"), "{}", page.body);
}

#[test]
fn staff_list_matches_cli_json() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let cli = sb.run(&["staff", "--json"]);
    cli.assert_code(0);
    let api = serve.get_json("/api/staff");
    assert_eq!(api, cli.json());
    assert_eq!(
        api.as_array().map(Vec::len),
        Some(1),
        "只列当前项目可用的员工"
    );
}

#[test]
fn staff_detail_matches_cli_json() {
    let sb = sandbox();
    let key = crew::project::project_key(sb.repo());
    let handoff = format!(
        "<!-- crew:project {} -->\n\n上次做到这里。\n",
        sb.repo().display()
    );
    sb.write_crew_file(format!("staff/glob/handoffs/{key}.md"), &handoff);
    let serve = Serve::start(&sb);

    let cli = sb.run(&["staff", "glob", "--json"]);
    cli.assert_code(0);
    assert_eq!(serve.get_json("/api/staff/glob"), cli.json());

    let profile = serve.get("/api/staff/glob/profile");
    assert_eq!(profile.status, 200);
    assert_eq!(
        profile.header("content-type"),
        Some("text/markdown; charset=utf-8")
    );
    assert_eq!(profile.body, "# glob\n\n全局员工的档案。\n");

    let text = serve.get("/api/staff/glob/handoff");
    assert_eq!(text.status, 200);
    assert_eq!(text.body, handoff);
}

#[test]
fn memory_matches_cli_json() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let cli = sb.run(&["mem", "glob", "list", "--all", "--json"]);
    cli.assert_code(0);
    let api = serve.get_json("/api/staff/glob/memory");
    assert_eq!(api, cli.json());
    let injected: Vec<_> = api
        .as_array()
        .unwrap()
        .iter()
        .map(|e| (e["id"].as_str().unwrap(), e["injected"].as_bool().unwrap()))
        .collect();
    assert_eq!(injected, vec![("0001", true), ("0002", false)]);
}

#[test]
fn lint_matches_cli_json() {
    let sb = sandbox();
    // 一个 lint 问题：评审线指向不存在的员工。
    sb.add_staff(
        "dangling",
        "name = \"dangling\"\ntitle = \"悬空评审\"\nagent = \"pi\"\nscope = \"global\"\nreviews_to = \"nobody\"\n",
    );
    let serve = Serve::start(&sb);
    let cli = sb.run(&["lint", "--json"]);
    cli.assert_refused_with_hint();
    let api = serve.get_json("/api/lint");
    assert_eq!(api, cli.json());
    assert!(!api.as_array().unwrap().is_empty(), "{api}");
}

#[test]
fn unknown_staff_returns_404_json() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    serve.get("/api/staff/nobody").assert_rejected(404);
    // 在当前项目不可用的员工与 crew staff <name> 一样按不存在处理。
    serve.get("/api/staff/other").assert_rejected(404);
    serve.get("/api/staff/glob/handoff").assert_rejected(404);
    serve.get("/api/staff/Bad!").assert_rejected(400);
    serve.get("/no/such/path").assert_rejected(404);
}

#[test]
fn unsupported_method_returns_405() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let (host, token) = (serve.host(), serve.token.clone());
    serve
        .request(
            "PATCH",
            "/api/staff",
            &[
                ("Host", &host),
                ("X-Crew-Token", &token),
                ("Content-Length", "0"),
            ],
        )
        .assert_rejected(405);
}

#[test]
fn instances_come_from_fake_hc() {
    let mut sb = sandbox();
    let reply = r#"{"hidden_finished":0,"terminals":[{"address":"t3","name":"glob-repo","state":"live","status":"blocked"}]}"#;
    sb.set_env("FAKE_HC_LS_REPLY", reply);
    let serve = Serve::start(&sb);

    let api = serve.get_json("/api/instances");
    assert_eq!(api, serde_json::from_str::<Value>(reply).unwrap());
    let log = std::fs::read(sb.hc_log()).expect("假 hc 有调用记录");
    assert_eq!(
        String::from_utf8_lossy(&log),
        "ls\0--json\0--label\0crew=1\0__CALL__\0"
    );
}

#[test]
fn instances_hc_failure_returns_502() {
    let mut sb = sandbox();
    sb.set_env("FAKE_HC_EXIT", "4");
    let serve = Serve::start(&sb);
    serve.get("/api/instances").assert_rejected(502);
}
