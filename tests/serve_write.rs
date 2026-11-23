//! `crew serve` 的写接口（PLAN §4.7）：写请求的安全校验、记忆 / 交接 / 档案 / profile 编辑、
//! 招聘、归档、Markdown 渲染。每个成功路径都拿磁盘或对应 CLI 的 `--json` 输出核对。

mod common;

use common::Sandbox;
use common::serve::{Response, Serve};
use serde_json::{Value, json};

const GLOBAL: &str = r#"
name = "glob"
title = "全局员工"
agent = "pi"
scope = "global"
"#;

const MEMORY: &str = r#"
[[entry]]
id = "0001"
text = "第一条记忆"
created = 2026-11-20
"#;

const PROFILE_MD: &str = "# glob\n\n全局员工的档案。\n";

/// 凭据样例：命中 `token = …` 模式，响应里不能出现这串原文。
const FAKE_SECRET: &str = "FAKEnotarealsecret0001";

/// 共享 MCP 池：`jira` 可以被任何员工按名字引用。
const CONFIG_MCP: &str = r#"
[mcp.jira]
command = "/opt/jira-mcp"
args = ["--stdio"]
"#;

fn sandbox() -> Sandbox {
    let sb = Sandbox::new();
    sb.write_crew_file("config.toml", CONFIG_MCP);
    sb.add_staff("glob", GLOBAL);
    sb.write_crew_file("staff/glob/memory.toml", MEMORY);
    sb.write_crew_file("staff/glob/PROFILE.md", PROFILE_MD);
    sb
}

fn read(sb: &Sandbox, rel: &str) -> Option<String> {
    std::fs::read_to_string(sb.crew_home().join(rel)).ok()
}

/// 响应头 `ETag` 去掉引号后的版本号。
fn etag(res: &Response) -> String {
    res.header("etag")
        .unwrap_or_else(|| panic!("缺少 ETag：{}", res.body))
        .trim_matches('"')
        .to_owned()
}

fn ok(res: Response, status: u16) -> Value {
    assert_eq!(res.status, status, "{}", res.body);
    res.json()
}

fn handoff_rel(sb: &Sandbox) -> (String, String) {
    let key = crew::project::project_key(sb.repo());
    (
        format!("staff/glob/handoffs/{key}.md"),
        format!("staff/glob/handoffs/{key}.prev.md"),
    )
}

fn cli_json(sb: &Sandbox, args: &[&str]) -> Value {
    let out = sb.run(args);
    out.assert_code(0);
    out.json()
}

// ---- 写请求的安全校验 ----

/// 除 `skip` 指定的头之外，带齐页面写请求的全部头。
fn write_headers<'a>(serve: &'a Serve, host: &'a str, origin: &'a str) -> Vec<(&'a str, &'a str)> {
    vec![
        ("Host", host),
        ("X-Crew-Token", serve.token.as_str()),
        ("Origin", origin),
        ("X-Crew-Request", "1"),
        ("Content-Type", "application/json"),
    ]
}

fn send_without(serve: &Serve, skip: &str, replace: Option<(&str, &str)>) -> Response {
    let host = serve.host();
    let origin = format!("http://{host}");
    let mut headers: Vec<(&str, &str)> = write_headers(serve, &host, &origin)
        .into_iter()
        .filter(|(k, _)| *k != skip)
        .collect();
    if let Some(extra) = replace {
        headers.push(extra);
    }
    let body = json!({ "text": "不该写进去" }).to_string();
    serve.send(
        "POST",
        "/api/staff/glob/memory",
        &headers,
        Some(body.as_bytes()),
    )
}

fn assert_memory_untouched(sb: &Sandbox) {
    assert_eq!(read(sb, "staff/glob/memory.toml").as_deref(), Some(MEMORY));
    assert_eq!(read(sb, "staff/glob/memory.log"), None);
}

#[test]
fn write_without_origin_rejected() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    send_without(&serve, "Origin", None).assert_rejected(403);
    assert_memory_untouched(&sb);
}

#[test]
fn write_with_foreign_origin_rejected() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    for origin in ["http://evil.example", "null"] {
        send_without(&serve, "Origin", Some(("Origin", origin))).assert_rejected(403);
    }
    assert_memory_untouched(&sb);
}

#[test]
fn write_without_custom_header_rejected() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    send_without(&serve, "X-Crew-Request", None).assert_rejected(403);
    send_without(&serve, "X-Crew-Request", Some(("X-Crew-Request", "0"))).assert_rejected(403);
    assert_memory_untouched(&sb);
}

#[test]
fn write_with_wrong_content_type_returns_415() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    send_without(&serve, "Content-Type", Some(("Content-Type", "text/plain"))).assert_rejected(415);
    send_without(&serve, "Content-Type", None).assert_rejected(415);
    assert_memory_untouched(&sb);
}

#[test]
fn write_body_too_large_returns_413() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let host = serve.host();
    let origin = format!("http://{host}");
    // 只声明长度不发请求体：服务端按 Content-Length 先行拒绝，不读请求体。
    let mut headers = write_headers(&serve, &host, &origin);
    headers.push(("Content-Length", "262145"));
    serve
        .send("POST", "/api/staff/glob/memory", &headers, None)
        .assert_rejected(413);
    assert_memory_untouched(&sb);
}

// ---- 记忆 ----

/// CLI `mem list --all --json` 里 id 对应的那一行，去掉 `injected`，便于和写接口返回的 entry 比较。
fn cli_entry(sb: &Sandbox, id: &str) -> Option<Value> {
    let list = cli_json(sb, &["mem", "glob", "list", "--all", "--json"]);
    list.as_array()?.iter().find(|e| e["id"] == id).map(|e| {
        let mut e = e.clone();
        e.as_object_mut().unwrap().remove("injected");
        e
    })
}

#[test]
fn memory_add_update_retire_undo_match_cli() {
    let sb = sandbox();
    let serve = Serve::start(&sb);

    let added = ok(
        serve.write(
            "POST",
            "/api/staff/glob/memory",
            &json!({ "text": "网页加的一条", "until": "2099-12-31", "source": "网页", "pinned": true }),
            None,
        ),
        201,
    );
    assert_eq!(added["action"], "add");
    let id = added["id"].as_str().unwrap().to_owned();
    assert_eq!(cli_entry(&sb, &id).as_ref(), Some(&added["entry"]));
    assert_eq!(added["entry"]["pinned"], true);
    assert_eq!(added["entry"]["until"], "2099-12-31");

    // human 可以改 pinned 条目。
    let path = format!("/api/staff/glob/memory/{id}");
    let updated = ok(
        serve.write(
            "PUT",
            &path,
            &json!({ "text": "改过的一条", "base": "网页加的一条" }),
            None,
        ),
        200,
    );
    assert_eq!(updated["action"], "update");
    assert_eq!(cli_entry(&sb, &id).as_ref(), Some(&updated["entry"]));

    let retired = ok(
        serve.write("DELETE", &path, &json!({ "base": "改过的一条" }), None),
        200,
    );
    assert_eq!(retired["action"], "retire");
    assert_eq!(retired["entry"], Value::Null);
    assert_eq!(cli_entry(&sb, &id), None);

    let undone = ok(
        serve.write(
            "POST",
            "/api/staff/glob/memory/undo",
            &json!({ "op": retired["op"] }),
            None,
        ),
        200,
    );
    assert_eq!(cli_entry(&sb, &id).as_ref(), Some(&undone["entry"]));
    assert_eq!(undone["entry"]["text"], "改过的一条");

    // 网页写入在日志里记为 human。
    let log = cli_json(&sb, &["mem", "glob", "log", "--json", "-n", "0"]);
    let by: Vec<&str> = log
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["by"].as_str().unwrap())
        .collect();
    assert_eq!(by, vec!["human"; 4]);
    assert_eq!(
        serve.get_json("/api/staff/glob/memory"),
        cli_json(&sb, &["mem", "glob", "list", "--all", "--json"])
    );
}

#[test]
fn memory_log_matches_cli_json() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    for text in ["一", "二", "三"] {
        ok(
            serve.write(
                "POST",
                "/api/staff/glob/memory",
                &json!({ "text": text }),
                None,
            ),
            201,
        );
    }
    assert_eq!(
        serve.get_json("/api/staff/glob/memory/log"),
        cli_json(&sb, &["mem", "glob", "log", "--json"])
    );
    assert_eq!(
        serve.get_json("/api/staff/glob/memory/log?n=2"),
        cli_json(&sb, &["mem", "glob", "log", "--json", "-n", "2"])
    );
    serve
        .get("/api/staff/glob/memory/log?n=x")
        .assert_rejected(400);
}

#[test]
fn memory_update_with_stale_base_returns_409() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    for (method, body) in [
        ("PUT", json!({ "text": "新内容", "base": "读到的旧内容" })),
        ("DELETE", json!({ "base": "读到的旧内容" })),
    ] {
        let res = serve.write(method, "/api/staff/glob/memory/0001", &body, None);
        res.assert_rejected(409);
        assert_eq!(res.json()["conflict"], true, "{}", res.body);
    }
    assert_memory_untouched(&sb);
}

#[test]
fn memory_secret_refused_without_echo() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let text = format!("token = {FAKE_SECRET}");
    for (method, path, body) in [
        ("POST", "/api/staff/glob/memory", json!({ "text": text })),
        (
            "PUT",
            "/api/staff/glob/memory/0001",
            json!({ "text": text, "base": "第一条记忆" }),
        ),
    ] {
        let res = serve.write(method, path, &body, None);
        res.assert_rejected(409);
        assert!(!res.body.contains(FAKE_SECRET), "{}", res.body);
        assert_eq!(res.json().get("conflict"), None, "{}", res.body);
    }
    // 类型不对的字段值也不能被 serde 的错误信息回显。
    let res = serve.write(
        "POST",
        "/api/staff/glob/memory",
        &json!({ "text": "x", "pinned": FAKE_SECRET }),
        None,
    );
    res.assert_rejected(400);
    assert!(!res.body.contains(FAKE_SECRET), "{}", res.body);
    assert_memory_untouched(&sb);
}

// ---- 交接 ----

#[test]
fn handoff_put_then_clear_rotates_prev() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let (current, prev) = handoff_rel(&sb);

    let empty = serve.get("/api/staff/glob/docs/handoff");
    assert_eq!(etag(&empty), "absent");
    assert_eq!(empty.json()["exists"], false);

    let first = ok(
        serve.write(
            "PUT",
            "/api/staff/glob/docs/handoff",
            &json!({ "text": "- 做到第一步。" }),
            Some("absent"),
        ),
        200,
    );
    assert_eq!(first["written"], true);
    assert_eq!(first["rotated"], false);
    let on_disk = read(&sb, &current).expect("交接已写入");
    assert!(on_disk.ends_with("- 做到第一步。\n"), "{on_disk}");
    let shown = serve.get("/api/staff/glob/docs/handoff");
    assert_eq!(etag(&shown), first["version"].as_str().unwrap());
    assert_eq!(
        shown.json()["text"].as_str().unwrap().trim(),
        "- 做到第一步。"
    );
    assert!(shown.json()["html"].as_str().unwrap().contains("<li>"));
    // 与 CLI 读到的交接一致。
    assert_eq!(
        cli_json(&sb, &["staff", "glob", "--json"]),
        serve.get_json("/api/staff/glob")
    );

    let second = ok(
        serve.write(
            "PUT",
            "/api/staff/glob/docs/handoff",
            &json!({ "text": "- 做到第二步。" }),
            first["version"].as_str(),
        ),
        200,
    );
    assert_eq!(second["rotated"], true);
    assert_eq!(read(&sb, &prev), Some(on_disk));

    let version = second["version"].as_str().unwrap().to_owned();
    let second_disk = read(&sb, &current).unwrap();
    let host = serve.host();
    let origin = format!("http://{host}");
    let quoted = format!("\"{version}\"");
    let mut headers = write_headers(&serve, &host, &origin);
    headers.push(("If-Match", &quoted));
    let cleared = serve.send("DELETE", "/api/staff/glob/docs/handoff", &headers, None);
    let cleared = ok(cleared, 200);
    assert_eq!(cleared["cleared"], true);
    assert_eq!(read(&sb, &current), None);
    assert_eq!(read(&sb, &prev), Some(second_disk));
}

#[test]
fn handoff_stale_if_match_returns_409_and_file_unchanged() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let (current, _) = handoff_rel(&sb);
    ok(
        serve.write(
            "PUT",
            "/api/staff/glob/docs/handoff",
            &json!({ "text": "- 网页写的。" }),
            Some("absent"),
        ),
        200,
    );
    let before = read(&sb, &current);
    // 别处（CLI / agent）已经建了交接，网页还以为不存在。
    let res = serve.write(
        "PUT",
        "/api/staff/glob/docs/handoff",
        &json!({ "text": "- 覆盖。" }),
        Some("absent"),
    );
    res.assert_rejected(409);
    assert_eq!(res.json()["conflict"], true);
    assert_eq!(read(&sb, &current), before);
    assert_eq!(read(&sb, &handoff_rel(&sb).1), None);
}

#[test]
fn handoff_put_without_if_match_returns_428() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    serve
        .write(
            "PUT",
            "/api/staff/glob/docs/handoff",
            &json!({ "text": "- x" }),
            None,
        )
        .assert_rejected(428);
    assert_eq!(read(&sb, &handoff_rel(&sb).0), None);
}

// ---- PROFILE.md ----

#[test]
fn profile_md_put_matches_disk() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let doc = serve.get("/api/staff/glob/docs/profile");
    let v0 = etag(&doc);
    assert_eq!(doc.json()["text"], PROFILE_MD);
    assert_eq!(doc.json()["version"], v0.as_str());

    let text = "# glob\n\n- 见 [[glob]]\n";
    let saved = ok(
        serve.write(
            "PUT",
            "/api/staff/glob/docs/profile",
            &json!({ "text": text }),
            Some(&v0),
        ),
        200,
    );
    assert_eq!(read(&sb, "staff/glob/PROFILE.md").as_deref(), Some(text));
    let again = serve.get("/api/staff/glob/docs/profile");
    assert_eq!(etag(&again), saved["version"].as_str().unwrap());
    assert!(
        again.json()["html"]
            .as_str()
            .unwrap()
            .contains("href=\"#staff/glob\"")
    );
    assert_eq!(serve.get("/api/staff/glob/profile").body, text);
}

#[test]
fn profile_md_stale_if_match_returns_409_and_file_unchanged() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let v0 = etag(&serve.get("/api/staff/glob/docs/profile"));
    // agent 在网页读取之后改了文件。
    sb.write_crew_file("staff/glob/PROFILE.md", "# glob\n\nagent 改的。\n");
    let res = serve.write(
        "PUT",
        "/api/staff/glob/docs/profile",
        &json!({ "text": "网页的版本" }),
        Some(&v0),
    );
    res.assert_rejected(409);
    assert_eq!(res.json()["conflict"], true);
    assert_eq!(
        read(&sb, "staff/glob/PROFILE.md").as_deref(),
        Some("# glob\n\nagent 改的。\n")
    );
}

#[test]
fn profile_md_secret_refused_without_echo() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let v0 = etag(&serve.get("/api/staff/glob/docs/profile"));
    let res = serve.write(
        "PUT",
        "/api/staff/glob/docs/profile",
        &json!({ "text": format!("# glob\n\napi_key: {FAKE_SECRET}\n") }),
        Some(&v0),
    );
    res.assert_rejected(409);
    assert!(!res.body.contains(FAKE_SECRET), "{}", res.body);
    assert_eq!(
        read(&sb, "staff/glob/PROFILE.md").as_deref(),
        Some(PROFILE_MD)
    );
}

// ---- profile.toml ----

fn edit_body() -> Value {
    json!({
        "title": "改过的头衔",
        "model": "some-model",
        "scope": "global",
        "projects": [],
        "reviews_to": null,
        "skills": [],
        "mcp": ["jira"],
        "args": ["--verbose"],
    })
}

#[test]
fn profile_edit_matches_cli_json() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let v0 = etag(&serve.get("/api/staff/glob"));
    let res = serve.write("PUT", "/api/staff/glob", &edit_body(), Some(&v0));
    let v1 = etag(&res);
    let detail = ok(res, 200);
    assert_eq!(detail, cli_json(&sb, &["staff", "glob", "--json"]));
    assert_eq!(detail["title"], "改过的头衔");
    assert_eq!(detail["model"], "some-model");
    assert_eq!(detail["mcp"], json!(["jira"]));
    assert_eq!(etag(&serve.get("/api/staff/glob")), v1);

    // 用旧版本号再改一次：冲突，文件不变。
    let toml = read(&sb, "staff/glob/profile.toml");
    let res = serve.write("PUT", "/api/staff/glob", &edit_body(), Some(&v0));
    res.assert_rejected(409);
    assert_eq!(read(&sb, "staff/glob/profile.toml"), toml);
}

#[test]
fn profile_edit_forbidden_arg_refused() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let v0 = etag(&serve.get("/api/staff/glob"));
    let before = read(&sb, "staff/glob/profile.toml");
    for (field, value) in [
        ("args", json!(["--model=x"])),
        ("reviews_to", json!("nobody")),
        ("projects", json!(["relative/app"])),
    ] {
        let mut body = edit_body();
        body[field] = value;
        serve
            .write("PUT", "/api/staff/glob", &body, Some(&v0))
            .assert_rejected(400);
    }
    let mut body = edit_body();
    body["args"] = json!([format!("--token={FAKE_SECRET}")]);
    let res = serve.write("PUT", "/api/staff/glob", &body, Some(&v0));
    res.assert_rejected(409);
    assert!(!res.body.contains(FAKE_SECRET), "{}", res.body);
    assert_eq!(read(&sb, "staff/glob/profile.toml"), before);
}

#[test]
fn profile_edit_unknown_mcp_refused() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let v0 = etag(&serve.get("/api/staff/glob"));
    let before = read(&sb, "staff/glob/profile.toml");
    for value in [
        json!(["jira", "nope"]),
        json!(["crew"]),
        json!(["Bad Name"]),
    ] {
        let mut body = edit_body();
        body["mcp"] = value;
        let res = serve.write("PUT", "/api/staff/glob", &body, Some(&v0));
        res.assert_rejected(400);
    }
    let mut body = edit_body();
    body["mcp"] = json!(["nope"]);
    let res = serve
        .write("PUT", "/api/staff/glob", &body, Some(&v0))
        .json();
    assert!(res["error"].as_str().unwrap().contains("nope"), "{res}");
    assert!(
        res["hint"].as_str().unwrap().contains("[mcp.nope]"),
        "{res}"
    );
    // 请求体缺 mcp：PUT 的字段全部必填。
    let mut body = edit_body();
    body.as_object_mut().unwrap().remove("mcp");
    serve
        .write("PUT", "/api/staff/glob", &body, Some(&v0))
        .assert_rejected(400);
    assert_eq!(read(&sb, "staff/glob/profile.toml"), before);
}

#[test]
fn profile_edit_unknown_skill_refused_400() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let v0 = etag(&serve.get("/api/staff/glob"));
    let before = read(&sb, "staff/glob/profile.toml");
    // skill 未定义是请求体写错了名字，按 400 报，不让前端误以为员工不存在（404）。
    for value in [
        json!(["ghost"]),
        json!(["commit", "ghost"]),
        json!(["Bad Name"]),
    ] {
        let mut body = edit_body();
        body["skills"] = value;
        let res = serve.write("PUT", "/api/staff/glob", &body, Some(&v0));
        res.assert_rejected(400);
    }
    let mut body = edit_body();
    body["skills"] = json!(["ghost"]);
    let res = serve
        .write("PUT", "/api/staff/glob", &body, Some(&v0))
        .json();
    assert!(res["error"].as_str().unwrap().contains("ghost"), "{res}");
    assert!(res["hint"].as_str().unwrap().contains("SKILL.md"), "{res}");
    assert_eq!(read(&sb, "staff/glob/profile.toml"), before);

    // 能解析的名字照常写入，并出现在 CLI 输出里。
    std::fs::create_dir_all(sb.home().join(".agents/skills/commit")).unwrap();
    std::fs::write(
        sb.home().join(".agents/skills/commit/SKILL.md"),
        "# commit\n",
    )
    .unwrap();
    let mut body = edit_body();
    body["skills"] = json!(["commit", " "]);
    let detail = ok(serve.write("PUT", "/api/staff/glob", &body, Some(&v0)), 200);
    assert_eq!(detail["skills"], json!(["commit"]));
    assert_eq!(
        cli_json(&sb, &["staff", "glob", "--json"])["skills"],
        json!(["commit"])
    );
}

#[test]
fn profile_edit_writes_mcp_visible_in_cli() {
    let sb = sandbox();
    sb.write_crew_file(
        "staff/glob/mcp.toml",
        "[mcp.notes]\nurl = \"https://notes.example/mcp\"\n",
    );
    let serve = Serve::start(&sb);
    let v0 = etag(&serve.get("/api/staff/glob"));
    let mut body = edit_body();
    // 私有 mcp.toml 的、共享池的各一个，空行去掉，顺序保留。
    body["mcp"] = json!(["notes", " ", "jira"]);
    let res = serve.write("PUT", "/api/staff/glob", &body, Some(&v0));
    let v1 = etag(&res);
    let detail = ok(res, 200);
    assert_eq!(detail["mcp"], json!(["notes", "jira"]));
    let cli = cli_json(&sb, &["staff", "glob", "--json"]);
    assert_eq!(cli["mcp"], json!(["notes", "jira"]));
    assert_eq!(serve.get_json("/api/staff/glob"), cli);
    let toml = read(&sb, "staff/glob/profile.toml").unwrap();
    assert!(toml.contains(r#"mcp = ["notes", "jira"]"#), "{toml}");
    sb.run(&["lint"]).assert_code(0);

    // 清空：再 PUT 空数组，详情回到 []。
    body["mcp"] = json!([]);
    let detail = ok(serve.write("PUT", "/api/staff/glob", &body, Some(&v1)), 200);
    assert_eq!(detail["mcp"], json!([]));
    assert_eq!(
        cli_json(&sb, &["staff", "glob", "--json"])["mcp"],
        json!([])
    );
}

// ---- 招聘 ----

#[test]
fn hire_creates_staff_listed_by_cli() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let hired = ok(
        serve.write(
            "POST",
            "/api/staff",
            &json!({ "name": "newbie", "agent": "claude", "title": "新人", "reviews_to": "glob" }),
            None,
        ),
        201,
    );
    assert_eq!(hired["name"], "newbie");
    assert_eq!(hired["agent"], "claude");
    assert_eq!(hired["scope"], "global");
    assert!(read(&sb, "staff/newbie/profile.toml").is_some());
    assert!(read(&sb, "staff/newbie/PROFILE.md").is_some());

    let list = cli_json(&sb, &["staff", "--json"]);
    assert_eq!(serve.get_json("/api/staff"), list);
    assert!(
        list.as_array()
            .unwrap()
            .iter()
            .any(|s| s["name"] == "newbie"),
        "{list}"
    );
    assert_eq!(
        cli_json(&sb, &["staff", "newbie", "--json"])["reviews_to"],
        "glob"
    );
    sb.run(&["lint"]).assert_code(0);
}

#[test]
fn hire_existing_name_refused() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let before = read(&sb, "staff/glob/profile.toml");
    serve
        .write(
            "POST",
            "/api/staff",
            &json!({ "name": "glob", "agent": "pi", "title": "重名" }),
            None,
        )
        .assert_rejected(409);
    assert_eq!(read(&sb, "staff/glob/profile.toml"), before);
    // lint 规则：适配层参数在招聘时就拒绝，不留下员工目录。
    serve
        .write(
            "POST",
            "/api/staff",
            &json!({ "name": "bad", "agent": "pi", "title": "x", "args": ["--model=x"] }),
            None,
        )
        .assert_rejected(400);
    assert!(!sb.crew_home().join("staff/bad").exists());
}

#[test]
fn hire_with_mcp_listed_by_cli() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    ok(
        serve.write(
            "POST",
            "/api/staff",
            &json!({ "name": "ops", "agent": "codex", "title": "运维", "mcp": ["jira", ""] }),
            None,
        ),
        201,
    );
    let detail = cli_json(&sb, &["staff", "ops", "--json"]);
    assert_eq!(detail["mcp"], json!(["jira"]));
    assert_eq!(serve.get_json("/api/staff/ops"), detail);
    sb.run(&["lint"]).assert_code(0);
}

#[test]
fn hire_unknown_mcp_refused() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let res = serve.write(
        "POST",
        "/api/staff",
        &json!({ "name": "ops", "agent": "pi", "title": "运维", "mcp": ["nope"] }),
        None,
    );
    res.assert_rejected(400);
    assert!(
        res.json()["hint"].as_str().unwrap().contains("[mcp.nope]"),
        "{}",
        res.body
    );
    assert!(!sb.crew_home().join("staff/ops").exists());
}

#[test]
fn hire_unknown_skill_refused_400() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let res = serve.write(
        "POST",
        "/api/staff",
        &json!({ "name": "ops", "agent": "pi", "title": "运维", "skills": ["ghost"] }),
        None,
    );
    res.assert_rejected(400);
    assert!(
        res.json()["hint"].as_str().unwrap().contains("SKILL.md"),
        "{}",
        res.body
    );
    assert!(!sb.crew_home().join("staff/ops").exists());
}

// ---- 归档 ----

fn archived_dirs(sb: &Sandbox) -> Vec<String> {
    match std::fs::read_dir(sb.crew_home().join("archive/staff")) {
        Ok(entries) => entries
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect(),
        Err(_) => Vec::new(),
    }
}

#[test]
fn archive_refused_with_live_instance() {
    let mut sb = sandbox();
    sb.set_env(
        "FAKE_HC_LS_REPLY",
        r#"{"terminals":[{"address":"t3","name":"glob-repo","status":"working"}]}"#,
    );
    let serve = Serve::start(&sb);
    let res = serve.write(
        "DELETE",
        "/api/staff/glob",
        &json!({ "confirm": "glob" }),
        None,
    );
    res.assert_rejected(409);
    assert!(res.body.contains("glob-repo"), "{}", res.body);
    assert!(sb.crew_home().join("staff/glob/profile.toml").is_file());
    assert_eq!(archived_dirs(&sb), Vec::<String>::new());
    let log = std::fs::read(sb.hc_log()).expect("假 hc 有调用记录");
    assert_eq!(
        String::from_utf8_lossy(&log),
        "ls\0--json\0--label\0crew.staff=glob\0__CALL__\0"
    );
}

/// 远端机器（`address` 含 `/`，例如连上的 WSL core）的同名员工实例是另一份数据，
/// 不挡本机的归档（PLAN §4.11 第 4 项）。
#[test]
fn archive_ignores_remote_machine_instance() {
    let mut sb = sandbox();
    sb.set_env(
        "FAKE_HC_LS_REPLY",
        r#"{"terminals":[{"address":"wsl/t3","name":"glob-repo","status":"working"}]}"#,
    );
    let serve = Serve::start(&sb);
    ok(
        serve.write(
            "DELETE",
            "/api/staff/glob",
            &json!({ "confirm": "glob" }),
            None,
        ),
        200,
    );
    assert_eq!(archived_dirs(&sb).len(), 1);
    assert!(!sb.crew_home().join("staff/glob").exists());
}

#[test]
fn archive_moves_dir_and_hides_from_list() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let res = ok(
        serve.write(
            "DELETE",
            "/api/staff/glob",
            &json!({ "confirm": "glob" }),
            None,
        ),
        200,
    );
    let dirs = archived_dirs(&sb);
    assert_eq!(dirs.len(), 1, "{dirs:?}");
    let dir = &dirs[0];
    let stamp = dir.strip_prefix("glob-").expect("目录名以 glob- 开头");
    assert_eq!(stamp.len(), "YYYYmmdd-HHMMSS".len(), "{dir}");
    assert!(
        stamp.chars().all(|c| c.is_ascii_digit() || c == '-'),
        "{dir}"
    );
    let archived = sb.crew_home().join("archive").join("staff").join(dir);
    assert_eq!(res["archived_to"], archived.display().to_string());
    assert_eq!(
        std::fs::read_to_string(archived.join("memory.toml")).unwrap(),
        MEMORY
    );
    assert!(!sb.crew_home().join("staff/glob").exists());

    assert_eq!(cli_json(&sb, &["staff", "--json"]), json!([]));
    assert_eq!(serve.get_json("/api/staff"), json!([]));
    sb.run(&["lint"]).assert_code(0);
    serve.get("/api/staff/glob").assert_rejected(404);
}

#[test]
fn archive_requires_typed_name() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    for body in [json!({ "confirm": "glo" }), json!({})] {
        serve
            .write("DELETE", "/api/staff/glob", &body, None)
            .assert_rejected(400);
    }
    assert!(sb.crew_home().join("staff/glob/profile.toml").is_file());
    assert_eq!(archived_dirs(&sb), Vec::<String>::new());
}

// ---- 渲染 ----

fn render(serve: &Serve, text: &str) -> String {
    let res = ok(
        serve.write("POST", "/api/render", &json!({ "text": text }), None),
        200,
    );
    res["html"].as_str().unwrap().to_owned()
}

#[test]
fn render_escapes_raw_html_and_drops_javascript_links() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let html = render(
        &serve,
        "<script>alert(1)</script>\n\n<img src=x onerror=alert(1)> [x](javascript:alert(1)) [y](JAVASCRIPT:y) [ok](https://example.com)\n",
    );
    assert!(!html.contains("<script"), "{html}");
    assert!(!html.contains("<img"), "{html}");
    assert!(html.contains("&lt;script&gt;"), "{html}");
    assert!(!html.to_ascii_lowercase().contains("javascript:"), "{html}");
    assert!(html.contains("href=\"https://example.com\""), "{html}");
    assert_eq!(html.matches("<a ").count(), 1, "{html}");
}

#[test]
fn render_wikilink_points_to_staff() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let html = render(
        &serve,
        "找 [[glob]] 或 [[glob|全局员工]]；`[[glob]]` 不是链接。",
    );
    assert!(
        html.contains("<a class=\"wikilink\" href=\"#staff/glob\">glob</a>"),
        "{html}"
    );
    assert!(
        html.contains("<a class=\"wikilink\" href=\"#staff/glob\">全局员工</a>"),
        "{html}"
    );
    assert_eq!(html.matches("<a ").count(), 2, "{html}");
}

// ---- Skill 页（PLAN §4.13）----

/// Skill 页的沙箱。`crew serve` 启动时要调 git 找项目根，所以不能像 CLI 的 skill 测试那样把
/// PATH 清空；改成用指向不存在文件的 `CREW_*` 覆盖变量把 agent 检测钉死，于是开发机上真装着的
/// pi / claude / codex 不会让「检测到哪些 agent」变得不确定。
fn skills_sandbox() -> Sandbox {
    let mut sb = Sandbox::new();
    for (key, name) in [
        ("CREW_PI", "pi"),
        ("CREW_CLAUDE", "claude"),
        ("CREW_CODEX", "codex"),
    ] {
        sb.set_env(key, sb.root().join("missing-agents").join(name));
    }
    sb
}

fn skills_dir(sb: &Sandbox) -> std::path::PathBuf {
    sb.home().join(".claude").join("skills")
}

/// 不带 `X-Crew-Request` 的安装请求：其余头齐全，方便测拒绝路径。
fn send_install_without(serve: &Serve, skip: &str) -> Response {
    let host = serve.host();
    let origin = format!("http://{host}");
    let mut headers: Vec<(&str, &str)> = write_headers(serve, &host, &origin)
        .into_iter()
        .filter(|(k, _)| *k != skip)
        .collect();
    if skip == "X-Crew-Request" {
        headers.push(("X-Crew-Request", "0"));
    }
    let body = json!({ "agents": ["claude"] }).to_string();
    serve.send(
        "POST",
        "/api/skills/install",
        &headers,
        Some(body.as_bytes()),
    )
}

#[test]
fn skills_install_matches_cli() {
    let sb = skills_sandbox();
    let serve = Serve::start(&sb);

    let body = json!({ "agents": ["claude"] });
    let value = ok(serve.write("POST", "/api/skills/install", &body, None), 200);
    let results = value["results"].as_array().expect("results 是数组");
    assert_eq!(results.len(), 1);
    assert_eq!(results[0]["action"], "installed");
    assert_eq!(results[0]["status"], "current");
    assert_eq!(results[0]["agents"], json!(["claude"]));
    let target = skills_dir(&sb).join("teamup");
    assert_eq!(results[0]["path"], json!(target));
    // 装进去的字节就是编进二进制的那份（原生 Windows 上没有仓库目录，不能按路径读源文件）。
    assert_eq!(
        std::fs::read(target.join("SKILL.md")).expect("读装好的 SKILL.md"),
        crew::bundled::SKILLS[0].files[0].bytes,
        "安装内容应与自带 skill 一致"
    );

    // 已是最新时，接口的输出与 `crew skills install --agent claude --json` 逐字段相同。
    let cli = cli_json(&sb, &["skills", "install", "--agent", "claude", "--json"]);
    assert_eq!(cli["results"][0]["action"], "unchanged");
    assert_eq!(
        ok(serve.write("POST", "/api/skills/install", &body, None), 200),
        cli
    );
}

#[test]
fn skills_uninstall_matches_cli() {
    let sb = skills_sandbox();
    cli_json(&sb, &["skills", "install", "--agent", "claude", "--json"]);
    let serve = Serve::start(&sb);

    let body = json!({ "agents": ["claude"] });
    let value = ok(
        serve.write("POST", "/api/skills/uninstall", &body, None),
        200,
    );
    let results = value["results"].as_array().expect("results 是数组");
    assert_eq!(results.len(), 1);
    assert_eq!(results[0]["action"], "removed");
    assert!(!skills_dir(&sb).join("teamup").exists(), "目录应该被删掉");

    // 已经没了时同样与 CLI 的输出一致。
    let cli = cli_json(&sb, &["skills", "uninstall", "--agent", "claude", "--json"]);
    assert_eq!(cli["results"][0]["action"], "absent");
    assert_eq!(
        ok(
            serve.write("POST", "/api/skills/uninstall", &body, None),
            200
        ),
        cli
    );
}

#[test]
fn skills_install_without_custom_header_rejected() {
    let sb = skills_sandbox();
    let serve = Serve::start(&sb);
    send_install_without(&serve, "X-Crew-Request").assert_rejected(403);
    assert!(!skills_dir(&sb).exists(), "拒绝的请求不能写盘");
}

#[test]
fn skills_install_unknown_agent_400() {
    let sb = skills_sandbox();
    let serve = Serve::start(&sb);
    let body = json!({ "agents": ["vim"] });
    serve
        .write("POST", "/api/skills/install", &body, None)
        .assert_rejected(400);
    assert!(!skills_dir(&sb).exists(), "拒绝的请求不能写盘");
    assert!(!sb.home().join(".agents").exists());
}

/// 一个 agent 都没检测到时，`agents` 省略的安装返回 409 和提示（PLAN §4.13）。
#[test]
fn skills_install_without_detected_agent_returns_409() {
    let sb = skills_sandbox();
    let serve = Serve::start(&sb);
    serve
        .write("POST", "/api/skills/install", &json!({}), None)
        .assert_rejected(409);
    assert!(!skills_dir(&sb).exists());
}
