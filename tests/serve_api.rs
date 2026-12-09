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
        .request(
            "GET",
            "/api/staff",
            &[("Host", &host), ("X-Crew-Token", "0123")],
        )
        .assert_rejected(401);
    // cookie 与地址里的 `?token=` 都不再算数，只认 `X-Crew-Token` 头（PLAN §4.31）。
    let cookie = format!("crew_token_{}={}", serve.port, serve.token);
    serve
        .request("GET", "/api/staff", &[("Host", &host), ("Cookie", &cookie)])
        .assert_rejected(401);
    let query = format!("/api/staff?token={}", serve.token);
    serve
        .request("GET", &query, &[("Host", &host)])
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

/// serve 不再提供页面（PLAN §4.31）：带 Origin 的请求（浏览器发的）一律 403，同源的也一样。
#[test]
fn any_origin_rejected() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let (host, token) = (serve.host(), serve.token.clone());
    for origin in [
        "http://evil.example".to_owned(),
        "null".to_owned(),
        format!("http://localhost:{}", serve.port),
        format!("http://{host}"),
        "tauri://localhost".to_owned(),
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
}

/// `GET /` 是给旧版 app 的说明页：不要 token（旧版 app 不带头），纯 HTML、不许加载任何资源。
#[test]
fn root_is_a_notice_for_old_apps() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let host = serve.host();
    let path = format!("/?token={}", serve.token);
    let page = serve.request("GET", &path, &[("Host", &host)]);
    assert_eq!(page.status, 200, "{}", page.body);
    assert_eq!(
        page.header("content-type"),
        Some("text/html; charset=utf-8")
    );
    assert_eq!(
        page.header("content-security-policy"),
        Some("default-src 'none'")
    );
    assert!(page.body.contains("Update the crew app"), "{}", page.body);
    assert!(!page.body.contains("<script"), "{}", page.body);
    for gone in ["/app.js", "/app.css", "/index.html"] {
        serve.get(gone).assert_rejected(404);
    }
    serve
        .request("GET", "/", &[("Host", "evil.example")])
        .assert_rejected(403);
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
    // 一个 lint 问题：残留的 reviews_to（DESIGN 第 32 条删掉了这个字段）。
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
    let mut expected: Value = serde_json::from_str(reply).unwrap();
    with_relations(&mut expected["terminals"][0]);
    // 旧字段原样保留，只新增 tree（PLAN §4.8）、shells（PLAN §4.26 WB1，假 hc 默认没有 shell）
    // 与每个实例的汇报关系（PLAN §4.33；假 hc 没有 get 文件，三项为空）。
    let mut rest = api.as_object().unwrap().clone();
    assert!(rest.remove("tree").is_some(), "缺少 tree 字段：{api}");
    assert_eq!(rest.remove("shells"), Some(serde_json::json!([])), "{api}");
    // 显示名（§4.8 的 `alias`）对每个地址都问一次；假 hc 没有这个终端，所以是 `null`。
    assert_eq!(rest["terminals"][0]["alias"], Value::Null, "{api}");
    rest["terminals"][0]
        .as_object_mut()
        .unwrap()
        .remove("alias")
        .expect("terminals[] 有 alias");
    assert_eq!(Value::Object(rest), expected);
    let log = std::fs::read(sb.hc_log()).expect("假 hc 有调用记录");
    // 显示名与汇报关系在同一次 `hc get` 里现问（§4.8：不吃缓存），所以一个终端一轮只问一次。
    assert_eq!(
        String::from_utf8_lossy(&log),
        "ls\0--json\0--label\0crew=1\0__CALL__\0ls\0--json\0--all\0__CALL__\0\
         ls\0--json\0--label\0crew.interactive=1\0__CALL__\0\
         ls\0--json\0--label\0crew.shell=1\0__CALL__\0\
         get\0t3\0--json\0__CALL__\0"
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
    // 每个终端都多一个显示名（`alias`，§4.8）：没有 label 时是 `null`，其它字段原样；
    // 汇报关系（PLAN §4.33）三项也照旧补上。
    let mut terminals = crew["terminals"].clone();
    for terminal in terminals.as_array_mut().unwrap() {
        terminal["alias"] = serde_json::json!(null);
        with_relations(terminal);
    }
    assert_eq!(api["terminals"], terminals);
    assert_eq!(
        api["tree"],
        serde_json::json!([
            {"parent": {"address": "t1", "name": "commander", "alias": null, "agent": "pi", "status": "working", "state": "live", "where": "crew-rs / 1", "present": true,
                        "doing": null, "reports_to": null, "liaisons": [], "work": null, "seen_turn": null},
             "children": [
                {"address": "t10", "children": [{"address": "t11", "children": []}]},
                {"address": "t12", "children": []}
             ]},
            {"parent": {"address": "t99", "name": null, "alias": null, "staff": null, "agent": null, "status": null, "state": null, "where": null, "present": false,
                        "doing": null, "reports_to": null, "liaisons": [], "work": null, "seen_turn": null},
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
    // 有名字的终端也要 `hc get` 一次看显示名（`crew.alias` 只在 label 里）。
    std::fs::write(
        get.join("t21.json"),
        r#"{"address":"t21","labels":{"crew":"1"}}"#,
    )
    .unwrap();
    sb.set_env("FAKE_HC_GET_DIR", get);
    let serve = Serve::start(&sb);

    let api = serve.get_json("/api/instances");
    assert_eq!(api["terminals"][0]["staff"], "fe-dev", "{api}");
    assert_eq!(api["tree"][0]["parent"]["staff"], "architect", "{api}");
    // 显示名与汇报关系在同一次 `hc get` 里现问：没名字的 t20、t1 先为员工名问一次（认领核对），
    // 有名字的 t21 只为这一次现问问一遍。
    let log = String::from_utf8(std::fs::read(sb.hc_log()).unwrap()).unwrap();
    assert_eq!(log.matches("get\0t21\0--json\0").count(), 1, "{log}");
    assert_eq!(log.matches("get\0t20\0--json\0").count(), 2, "{log}");
    assert_eq!(log.matches("get\0t1\0--json\0").count(), 2, "{log}");

    // 第二次请求：员工名已缓存，不再为它问；显示名与汇报关系照样每轮现问。
    serve.get_json("/api/instances");
    let log = String::from_utf8(std::fs::read(sb.hc_log()).unwrap()).unwrap();
    assert_eq!(log.matches("get\0t20\0--json\0").count(), 3, "{log}");
    assert_eq!(log.matches("get\0t21\0--json\0").count(), 2, "{log}");
}

/// 用户 2026-12-03：在网页 shell 里前台 `crew run <员工>` 后，左栏把这一行当员工显示（名字仍是
/// `shell-1`，但带上 `staff`，界面才显示 title）；前台退出、标签摘掉后恢复成 shell 行。
#[test]
fn a_page_shell_running_a_staff_member_is_listed_as_the_staff() {
    let mut sb = sandbox();
    let shell = serde_json::json!({ "hidden_finished": 0, "terminals": [
        { "address": "t20", "name": "shell-1", "state": "live" }
    ]});
    sb.set_env("FAKE_HC_LS_REPLY", shell.to_string());
    sb.set_env("FAKE_HC_LS_CLAIMED_REPLY", shell.to_string());
    let get = sb.root().join("hc-get");
    std::fs::create_dir_all(&get).unwrap();
    std::fs::write(
        get.join("t20.json"),
        serde_json::json!({
            "address": "t20",
            "argv": ["crew", "run", "glob"],
            "labels": {
                "crew": "1", "crew.shell": "1", "crew.interactive": "1",
                "crew.pid": "7120", "crew.staff": "glob"
            },
            "foreground": { "pid": 7120, "argv": ["crew", "run", "glob"] }
        })
        .to_string(),
    )
    .unwrap();
    sb.set_env("FAKE_HC_GET_DIR", get);
    let serve = Serve::start(&sb);

    let api = serve.get_json("/api/instances");
    assert_eq!(api["terminals"][0]["name"], "shell-1", "{api}");
    assert_eq!(api["terminals"][0]["staff"], "glob", "{api}");
    assert_eq!(api["tree"][0]["parent"]["address"], "t20", "{api}");
    assert_eq!(api["tree"][0]["parent"]["staff"], "glob", "{api}");
}

/// `/api/instances` 的实例对象另带汇报关系与「在干什么」（PLAN §4.33）：标签指向在岗的名字时
/// `source` 是 `label`；指向不在岗的名字时退到同项目的 Commander；没有标签是 `null`。
#[test]
fn instances_carry_doing_and_resolved_report_target() {
    let mut sb = sandbox();
    sb.add_staff(
        "boss",
        "name = \"boss\"\nagent = \"pi\"\nscope = \"global\"\nrole = \"commander\"\n",
    );
    let crew = serde_json::json!({"hidden_finished": 0, "terminals": [
        {"address": "t1", "name": "boss-x", "state": "live"},
        {"address": "t2", "name": "senior-x", "parent": "t1", "state": "live"},
        {"address": "t3", "name": "fe-x", "parent": "t1", "state": "live"},
        {"address": "t4", "name": "fe-y", "parent": "t1", "state": "live"},
        {"address": "t5", "name": "fe-z", "parent": "t1", "state": "live"}
    ]});
    sb.set_env("FAKE_HC_LS_REPLY", crew.to_string());
    let get = sb.root().join("hc-get");
    std::fs::create_dir_all(&get).unwrap();
    let labels = |address: &str, staff: &str, extra: Value| {
        let mut labels = serde_json::json!({"crew": "1", "crew.staff": staff, "crew.project": "k"});
        labels
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        std::fs::write(
            get.join(format!("{address}.json")),
            serde_json::json!({"address": address, "labels": labels}).to_string(),
        )
        .unwrap();
    };
    labels("t1", "boss", serde_json::json!({}));
    labels(
        "t2",
        "senior",
        serde_json::json!({"crew.reports_to": "boss-x", "crew.doing": "review"}),
    );
    labels(
        "t3",
        "fe",
        serde_json::json!({"crew.reports_to": "senior-x", "crew.liaison": "fe-y", "crew.doing": "build the page"}),
    );
    labels("t4", "fe", serde_json::json!({"crew.reports_to": "gone-x"}));
    // `^commander`：本项目当前的 Commander（PLAN §4.33）。
    labels(
        "t5",
        "fe",
        serde_json::json!({"crew.reports_to": "^commander"}),
    );
    sb.set_env("FAKE_HC_GET_DIR", get);
    let serve = Serve::start(&sb);

    let api = serve.get_json("/api/instances");
    let pick = |i: usize| {
        let t = &api["terminals"][i];
        serde_json::json!([t["address"], t["doing"], t["reports_to"], t["liaisons"]])
    };
    assert_eq!(pick(0), serde_json::json!(["t1", null, null, []]));
    assert_eq!(
        pick(1),
        serde_json::json!(["t2", "review", {"name": "boss-x", "address": "t1", "source": "label"}, []])
    );
    assert_eq!(
        pick(2),
        serde_json::json!(["t3", "build the page", {"name": "senior-x", "address": "t2", "source": "label"}, ["fe-y"]])
    );
    assert_eq!(
        pick(3),
        serde_json::json!(["t4", null, {"name": "boss-x", "address": "t1", "source": "commander"}, []])
    );
    assert_eq!(
        pick(4),
        serde_json::json!(["t5", null, {"name": "boss-x", "address": "t1", "source": "label"}, []])
    );
}

/// crew 给每个实例对象补上的三项（PLAN §4.33）、工作时长（PLAN §4.38）与已读轮次（§4.8）：`hc get` 拿不到时都是空的。
fn with_relations(terminal: &mut Value) {
    let map = terminal.as_object_mut().unwrap();
    map.insert("doing".to_owned(), Value::Null);
    map.insert("reports_to".to_owned(), Value::Null);
    map.insert("liaisons".to_owned(), serde_json::json!([]));
    map.insert("work".to_owned(), Value::Null);
    // 已读标签 `herdr.seen`（PLAN §4.8）：没有时是 `null`。
    map.insert("seen_turn".to_owned(), Value::Null);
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
