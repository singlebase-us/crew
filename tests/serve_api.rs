//! `crew serve` 的接口与安全校验：在 Sandbox 里起 `crew serve --port 0 --no-open`，
//! 从 stdout 读地址，用 std 的 TcpStream 发原始 HTTP 请求（可以随意伪造 Host / Origin）。

mod common;

use common::Sandbox;
use common::serve::Serve;
use serde_json::Value;
use std::io::{Read, Write};
use std::process::Stdio;
use std::time::{Duration, Instant};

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
        .stdout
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
    // 首页的 CSP 多一个每次响应都不同的 style nonce（PLAN §4.9），页面 meta 里是同一个值。
    let csp = page.header("content-security-policy").unwrap_or_default();
    let nonce = csp
        .strip_prefix("default-src 'self'; style-src 'self' 'nonce-")
        .and_then(|rest| rest.strip_suffix('\''))
        .unwrap_or_else(|| panic!("首页 CSP 不对：{csp}"));
    assert_eq!(nonce.len(), 32, "{csp}");
    assert!(nonce.bytes().all(|b| b.is_ascii_hexdigit()), "{csp}");
    assert!(
        page.body.contains(&format!(
            "<meta name=\"crew-style-nonce\" content=\"{nonce}\">"
        )),
        "{}",
        page.body
    );
    assert!(!page.body.contains("__CREW_STYLE_NONCE__"), "{}", page.body);
    assert!(page.body.contains("/app.js"), "{}", page.body);
    let again = serve.request("GET", "/", &[("Host", &host), ("Cookie", &jar)]);
    assert_ne!(again.header("content-security-policy"), Some(csp));
}

#[test]
fn app_js_served_with_js_content_type() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let res = serve.get("/app.js");
    assert_eq!(res.status, 200);
    assert_eq!(
        res.header("content-type"),
        Some("text/javascript; charset=utf-8")
    );
    assert_eq!(
        res.header("content-security-policy"),
        Some("default-src 'self'")
    );
    // 编译期读入：测试二进制会被拷到原生 Windows 上运行，那里没有源码树。
    let bundle = include_str!("../web/dist/app.js");
    assert_eq!(res.body.len(), bundle.len());
    assert!(res.body == bundle, "响应体与 web/dist/app.js 不同");
    // 同样要 token。
    let host = serve.host();
    serve
        .request("GET", "/app.js", &[("Host", &host)])
        .assert_rejected(401);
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
    let expected: Value = serde_json::from_str(reply).unwrap();
    // 旧字段原样保留，只新增 tree（PLAN §4.8）与 shells（PLAN §4.26 WB1，假 hc 默认没有 shell）。
    let mut rest = api.as_object().unwrap().clone();
    assert!(rest.remove("tree").is_some(), "缺少 tree 字段：{api}");
    assert_eq!(rest.remove("shells"), Some(serde_json::json!([])), "{api}");
    assert_eq!(Value::Object(rest), expected);
    let log = std::fs::read(sb.hc_log()).expect("假 hc 有调用记录");
    assert_eq!(
        String::from_utf8_lossy(&log),
        "ls\0--json\0--label\0crew=1\0__CALL__\0ls\0--json\0--all\0__CALL__\0\
         ls\0--json\0--label\0crew.interactive=1\0__CALL__\0\
         ls\0--json\0--label\0crew.shell=1\0__CALL__\0"
    );
}

#[test]
fn instances_tree_groups_by_parent() {
    let mut sb = sandbox();
    // t10 是 crew 实例，t11 的父是 t10（crew）；t12 的父 t1 是非 crew 终端；
    // t13 的父 t99 已不在全量列表里。
    let crew = serde_json::json!({"hidden_finished": 0, "terminals": [
        {"address": "t10", "name": "glob-repo", "parent": "t1", "status": "working"},
        {"address": "t11", "name": "glob-sub", "parent": "t10", "status": "idle"},
        {"address": "t12", "name": "other-x", "parent": "t1", "status": "done"},
        {"address": "t13", "name": "orphan", "parent": "t99", "status": "blocked"}
    ]});
    let mut all = crew.clone();
    all["terminals"].as_array_mut().unwrap().push(serde_json::json!(
        {"address": "t1", "name": "commander", "agent": "pi", "status": "working", "state": "live", "where": "crew-rs / 1"}
    ));
    sb.set_env("FAKE_HC_LS_REPLY", crew.to_string());
    sb.set_env("FAKE_HC_LS_ALL_REPLY", all.to_string());
    let serve = Serve::start(&sb);

    let api = serve.get_json("/api/instances");
    assert_eq!(api["terminals"], crew["terminals"]);
    assert_eq!(
        api["tree"],
        serde_json::json!([
            {"parent": {"address": "t1", "name": "commander", "agent": "pi", "status": "working", "state": "live", "where": "crew-rs / 1", "present": true},
             "children": [
                {"address": "t10", "children": [{"address": "t11", "children": []}]},
                {"address": "t12", "children": []}
             ]},
            {"parent": {"address": "t99", "name": null, "staff": null, "agent": null, "status": null, "state": null, "where": null, "present": false},
             "children": [{"address": "t13", "children": []}]}
        ])
    );
}

#[test]
fn nameless_terminals_get_their_staff_from_hc_get() {
    // 前台 `crew run fe-dev` 跑在 Commander 的终端（t1）里：两个都没有终端名，只有 `crew.staff`。
    let mut sb = sandbox();
    sb.set_env(
        "FAKE_HC_LS_REPLY",
        r#"{"hidden_finished":0,"terminals":[{"address":"t20","parent":"t1","state":"live"},{"address":"t21","name":"fe-dev-x","parent":"t1","state":"live"}]}"#,
    );
    sb.set_env(
        "FAKE_HC_LS_ALL_REPLY",
        r#"{"hidden_finished":0,"terminals":[{"address":"t1","agent":"zsh","state":"live"}]}"#,
    );
    let get = sb.root().join("hc-get");
    std::fs::create_dir_all(&get).unwrap();
    std::fs::write(
        get.join("t20.json"),
        r#"{"address":"t20","labels":{"crew":"1","crew.staff":"fe-dev"}}"#,
    )
    .unwrap();
    std::fs::write(
        get.join("t1.json"),
        r#"{"address":"t1","labels":{"crew":"1","crew.staff":"architect"}}"#,
    )
    .unwrap();
    sb.set_env("FAKE_HC_GET_DIR", get);
    let serve = Serve::start(&sb);

    let api = serve.get_json("/api/instances");
    assert_eq!(api["terminals"][0]["staff"], "fe-dev", "{api}");
    assert_eq!(api["tree"][0]["parent"]["staff"], "architect", "{api}");
    // 有名字的 t21 不问 hc get。
    let log = String::from_utf8(std::fs::read(sb.hc_log()).unwrap()).unwrap();
    assert!(!log.contains("get\0t21"), "{log}");
    assert!(log.contains("get\0t20\0--json\0"), "{log}");
    assert!(log.contains("get\0t1\0--json\0"), "{log}");

    // 第二次请求：label 已缓存，不再问。
    serve.get_json("/api/instances");
    let log = String::from_utf8(std::fs::read(sb.hc_log()).unwrap()).unwrap();
    assert_eq!(log.matches("get\0t20\0--json\0").count(), 1, "{log}");
}

#[test]
fn instances_hc_failure_returns_502() {
    let mut sb = sandbox();
    sb.set_env("FAKE_HC_EXIT", "4");
    let serve = Serve::start(&sb);
    serve.get("/api/instances").assert_rejected(502);
}

/// 最多等 `limit`，返回子进程的退出状态；到时仍在运行返回 `None`。
fn wait_exit(child: &mut std::process::Child, limit: Duration) -> Option<std::process::ExitStatus> {
    let deadline = Instant::now() + limit;
    loop {
        if let Some(status) = child.try_wait().expect("查询 crew serve 状态") {
            return Some(status);
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn exit_on_stdin_close_exits_0_when_pipe_closes() {
    let sb = sandbox();
    let mut serve = Serve::start_with(
        &sb,
        &["--exit-on-stdin-close"],
        Stdio::piped(),
        Stdio::piped(),
    );
    assert_eq!(serve.get("/").status, 200);
    drop(serve.child.stdin.take());
    // 兜底超时是 5 秒；3 秒内退出说明走的是「停止接收 → run 返回」而不是兜底。
    let status =
        wait_exit(&mut serve.child, Duration::from_secs(3)).expect("stdin 关闭后 3 秒内应当退出");
    assert_eq!(status.code(), Some(0), "{status}");
    let mut stderr = String::new();
    serve
        .child
        .stderr
        .take()
        .expect("stderr 已接管道")
        .read_to_string(&mut stderr)
        .expect("读 stderr");
    assert!(
        stderr.contains("crew: stdin is closed, stopping the server"),
        "{stderr}"
    );
    assert!(!stderr.contains("did not finish"), "{stderr}");
}

#[test]
fn exit_on_stdin_close_keeps_serving_while_pipe_open() {
    let sb = sandbox();
    let mut serve = Serve::start_with(
        &sb,
        &["--exit-on-stdin-close"],
        Stdio::piped(),
        Stdio::null(),
    );
    let mut stdin = serve.child.stdin.take().expect("stdin 已接管道");
    stdin.write_all(b"ignored bytes\n").expect("写 stdin");
    stdin.flush().expect("flush stdin");
    assert!(
        wait_exit(&mut serve.child, Duration::from_millis(500)).is_none(),
        "管道没关就不能退出"
    );
    assert_eq!(serve.get("/").status, 200);
    let staff = serve.get_json("/api/staff");
    assert!(staff.to_string().contains("glob"), "{staff}");
    drop(stdin);
}

#[test]
fn without_flag_null_stdin_keeps_serving() {
    let sb = sandbox();
    let mut serve = Serve::start(&sb);
    assert!(
        wait_exit(&mut serve.child, Duration::from_millis(500)).is_none(),
        "不带开关时 stdin 为 null 也要继续运行"
    );
    assert_eq!(serve.get("/").status, 200);
}

#[test]
fn serve_help_lists_exit_on_stdin_close() {
    let sb = Sandbox::new();
    let out = sb.run(&["serve", "--help"]);
    out.assert_code(0);
    assert!(
        out.stdout.contains("--exit-on-stdin-close"),
        "{}",
        out.stdout
    );
}
