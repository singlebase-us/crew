//! `crew serve` 的写接口（PLAN §4.7）：写请求的安全校验、记忆 / 档案 / profile 编辑、
//! 招聘、删除员工、Markdown 渲染。每个成功路径都拿磁盘或对应 CLI 的 `--json` 输出核对。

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

fn cli_json(sb: &Sandbox, args: &[&str]) -> Value {
    let out = sb.run(args);
    out.assert_code(0);
    out.json()
}

// ---- 写请求的安全校验 ----

/// 除 `skip` 指定的头之外，带齐写请求的全部头。
fn write_headers<'a>(serve: &'a Serve, host: &'a str) -> Vec<(&'a str, &'a str)> {
    vec![
        ("Host", host),
        ("X-Crew-Token", serve.token.as_str()),
        ("Content-Type", "application/json"),
    ]
}

fn send_without(serve: &Serve, skip: &str, replace: Option<(&str, &str)>) -> Response {
    let host = serve.host();
    let mut headers: Vec<(&str, &str)> = write_headers(serve, &host)
        .into_iter()
        .filter(|(k, _)| *k != skip)
        .collect();
    if let Some(extra) = replace {
        headers.push(extra);
    }
    let body = json!({ "text": "不该写进去", "title": "不该写进去" }).to_string();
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

/// 浏览器发的写请求（带 Origin，同源的也一样）一律拒绝，什么都不写（PLAN §4.31）。
#[test]
fn write_with_any_origin_rejected() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let same = format!("http://{}", serve.host());
    for origin in [
        "http://evil.example",
        "null",
        same.as_str(),
        "tauri://localhost",
    ] {
        send_without(&serve, "Origin", Some(("Origin", origin))).assert_rejected(403);
    }
    assert_memory_untouched(&sb);
}

#[test]
fn write_without_token_rejected() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    send_without(&serve, "X-Crew-Token", None).assert_rejected(401);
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
    // 只声明长度不发请求体：服务端按 Content-Length 先行拒绝，不读请求体。
    let mut headers = write_headers(&serve, &host);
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
            &json!({
                "title": "网页加的一条",
                "text": "网页加的一条的正文",
                "until": "2099-12-31",
                "source": "网页",
                "pinned": true,
            }),
            None,
        ),
        201,
    );
    assert_eq!(added["action"], "add");
    let id = added["id"].as_str().unwrap().to_owned();
    assert_eq!(cli_entry(&sb, &id).as_ref(), Some(&added["entry"]));
    assert_eq!(added["entry"]["pinned"], true);
    assert_eq!(added["entry"]["title"], "网页加的一条");
    assert_eq!(added["entry"]["until"], "2099-12-31");

    // human 可以改 pinned 条目。
    let path = format!("/api/staff/glob/memory/{id}");
    let updated = ok(
        serve.write(
            "PUT",
            &path,
            &json!({ "title": "改过的标题", "text": "改过的一条", "base": "网页加的一条的正文" }),
            None,
        ),
        200,
    );
    assert_eq!(updated["action"], "update");
    assert_eq!(updated["entry"]["title"], "改过的标题");
    assert_eq!(updated["entry"]["text"], "改过的一条");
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
    for (title, text) in [
        (
            "改依赖前先跑 install",
            "改 pnpm-lock 之前先跑 pnpm install --frozen-lockfile",
        ),
        (
            "汇报前跑检查",
            "写完代码先跑 make check，别把失败的测试留给下一个人",
        ),
        (
            "路径取绝对路径",
            "需要路径的地方先取绝对路径再用，不依赖当前目录",
        ),
    ] {
        ok(
            serve.write(
                "POST",
                "/api/staff/glob/memory",
                &json!({ "title": title, "text": text }),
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
fn memory_add_similar_returns_409_with_candidates() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    // MEMORY 里的 0001 是「第一条记忆」，用几乎一样的内容再写一次。
    let res = serve.write(
        "POST",
        "/api/staff/glob/memory",
        &json!({ "title": "第一条记忆", "text": "第一条记忆" }),
        None,
    );
    res.assert_rejected(409);
    let body = res.json();
    assert!(
        body["error"].as_str().unwrap().contains("similar"),
        "{body}"
    );
    assert!(
        body["hint"].as_str().unwrap().contains("not_same_as"),
        "{body}"
    );
    // 与版本冲突的 409 区分开：不带 conflict 标记。
    assert_eq!(body.get("conflict"), None, "{body}");
    let similar = body["similar"].as_array().unwrap();
    assert_eq!(similar.len(), 1, "{body}");
    assert_eq!(similar[0]["id"], "0001");
    assert!(similar[0]["score"].as_f64().unwrap() >= 0.15, "{body}");
    assert_memory_untouched(&sb);

    // not_same_as 带上候选 id 就能写进去。
    let added = ok(
        serve.write(
            "POST",
            "/api/staff/glob/memory",
            &json!({ "title": "第一条记忆", "text": "第一条记忆", "not_same_as": ["0001"] }),
            None,
        ),
        201,
    );
    assert_eq!(added["action"], "add");
}

#[test]
fn meta_limits_follow_memory_plan() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let meta = serve.get_json("/api/meta");
    let limits = &meta["limits"];
    assert_eq!(limits["memory_entry_chars"], crew::memory::ENTRY_MAX_CHARS);
    assert_eq!(
        limits["memory_untitled_chars"],
        crew::memory::UNTITLED_MAX_CHARS
    );
    assert_eq!(limits["memory_title_chars"], crew::memory::TITLE_MAX_CHARS);
    assert_eq!(
        limits["memory_inject_chars"],
        crew::memory::INJECT_MAX_CHARS
    );
    assert_eq!(limits["memory_entries"], crew::memory::MAX_ENTRIES);
    // MI4 删掉了过渡字段 memory_total_chars：网页改读 memory_inject_chars。
    assert!(limits.get("memory_total_chars").is_none(), "{limits}");
}

/// PLAN §4.31.3：`api` 与外壳编进去的数严格比较；`build` 只用于提示。
#[test]
fn meta_reports_api_level_and_build() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let meta = serve.get_json("/api/meta");
    assert_eq!(meta["api"], crew::serve::API_LEVEL);
    assert_eq!(meta["build"]["version"], env!("CARGO_PKG_VERSION"));
    let commit = meta["build"]["commit"].as_str().unwrap();
    assert!(!commit.is_empty(), "{meta}");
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
        (
            "POST",
            "/api/staff/glob/memory",
            json!({ "title": "带密钥的", "text": text }),
        ),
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
        &json!({ "title": "x", "text": "x", "pinned": FAKE_SECRET }),
        None,
    );
    res.assert_rejected(400);
    assert!(!res.body.contains(FAKE_SECRET), "{}", res.body);
    assert_memory_untouched(&sb);
}

// ---- PROFILE.md ----

#[test]
fn profile_md_put_without_if_match_returns_428() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let before = read(&sb, "staff/glob/PROFILE.md");
    serve
        .write(
            "PUT",
            "/api/staff/glob/docs/profile",
            &json!({ "text": "# x" }),
            None,
        )
        .assert_rejected(428);
    assert_eq!(read(&sb, "staff/glob/PROFILE.md"), before);
}

/// 档案里又抄了 profile.toml 的字段：存下来了，但响应里带行号提示（DESIGN 第 30 条，只提示不拒绝）。
#[test]
fn profile_md_put_reports_lines_that_repeat_profile_toml() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let v0 = etag(&serve.get("/api/staff/glob/docs/profile"));
    let text = "# glob\n\n- 使用的 agent：`claude`\n\n## 常用 skill\n";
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
    assert_eq!(
        saved["warnings"],
        json!([
            { "line": 3, "message": "PROFILE.md says agent is claude, but profile.toml says pi" },
            { "line": 5, "message": "this section lists skills, which profile.toml already loads" },
        ])
    );
}

/// 没有重复时 `warnings` 是空数组，老前端读到也不会多弹东西。
#[test]
fn profile_md_put_without_repeats_has_no_warnings() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let v0 = etag(&serve.get("/api/staff/glob/docs/profile"));
    let text = "# glob\n\n负责全局配置。\n";
    let saved = ok(
        serve.write(
            "PUT",
            "/api/staff/glob/docs/profile",
            &json!({ "text": text }),
            Some(&v0),
        ),
        200,
    );
    assert_eq!(saved["warnings"], json!([]));
}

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
        "agent": "pi",
        "model": "some-model",
        "effort": null,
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

#[test]
fn profile_edit_changes_agent_and_effort() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let v0 = etag(&serve.get("/api/staff/glob"));
    let mut body = edit_body();
    body["agent"] = json!("claude");
    body["effort"] = json!("max");
    let res = serve.write("PUT", "/api/staff/glob", &body, Some(&v0));
    let v1 = etag(&res);
    let detail = ok(res, 200);
    assert_eq!(detail["agent"], "claude");
    assert_eq!(detail["effort"], "max");
    assert_eq!(detail, cli_json(&sb, &["staff", "glob", "--json"]));
    let toml = read(&sb, "staff/glob/profile.toml").unwrap();
    assert!(
        toml.contains("agent = \"claude\"\nmodel = \"some-model\"\neffort = \"max\"\n"),
        "{toml}"
    );
    sb.run(&["lint"]).assert_code(0);

    // effort 为 null（或缺省）：清掉，详情回到 null。
    body["agent"] = json!("codex");
    body["effort"] = json!(null);
    let detail = ok(serve.write("PUT", "/api/staff/glob", &body, Some(&v1)), 200);
    assert_eq!(detail["agent"], "codex");
    assert_eq!(detail["effort"], Value::Null);
    assert!(
        !read(&sb, "staff/glob/profile.toml")
            .unwrap()
            .contains("effort")
    );
}

#[test]
fn profile_edit_effort_conflicts_refused() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let v0 = etag(&serve.get("/api/staff/glob"));
    let before = read(&sb, "staff/glob/profile.toml");
    let refused = |body: &Value| {
        let res = serve.write("PUT", "/api/staff/glob", body, Some(&v0));
        res.assert_rejected(400);
        res.json()
    };

    // args 里的同类参数：hint 指向 effort 字段。
    for (agent, args) in [
        ("pi", json!(["--thinking", "high"])),
        ("claude", json!(["--effort", "high"])),
        ("codex", json!(["-c", "model_reasoning_effort=high"])),
    ] {
        let mut body = edit_body();
        body["agent"] = json!(agent);
        body["args"] = args;
        let res = refused(&body);
        assert!(
            res["hint"].as_str().unwrap().contains("set effort = "),
            "{agent}: {res}"
        );
    }
    // pi 的 model 带 :<thinking> 后缀，又设了 effort。
    let mut body = edit_body();
    body["model"] = json!("magpie/ds:high");
    body["effort"] = json!("low");
    let res = refused(&body);
    assert!(res["error"].as_str().unwrap().contains(":high"), "{res}");
    // 不认识的档位、缺 agent：请求体错误。
    for (field, value) in [("effort", Some(json!("ultra"))), ("agent", None)] {
        let mut body = edit_body();
        match value {
            Some(v) => body[field] = v,
            None => {
                body.as_object_mut().unwrap().remove(field);
            }
        }
        refused(&body);
    }
    // 换成 codex：它只能用自己扫描的目录里的 skill，skill_paths 里的那个上不了岗（与 crew run 同一条）。
    let skills = sb.home().join("my-skills");
    std::fs::create_dir_all(skills.join("commit")).unwrap();
    std::fs::write(skills.join("commit/SKILL.md"), "# commit\n").unwrap();
    std::fs::write(
        sb.crew_home().join("config.toml"),
        format!(
            "skill_paths = [{}]\n{CONFIG_MCP}",
            common::toml_str(skills.display())
        ),
    )
    .unwrap();
    let mut body = edit_body();
    body["agent"] = json!("codex");
    body["skills"] = json!(["commit"]);
    let res = refused(&body);
    assert!(
        res["error"]
            .as_str()
            .unwrap()
            .contains("codex cannot load skill commit"),
        "{res}"
    );
    assert_eq!(read(&sb, "staff/glob/profile.toml"), before);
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

/// PLAN §4.32：网页招聘带 `ui_lang`（页面当前界面语言）决定模板语言，`template` 选 Commander 模板；
/// 不认识的 `ui_lang` 是 400 带 hint，什么都不写。
#[test]
fn hire_takes_the_template_and_the_page_language() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let hired = ok(
        serve.write(
            "POST",
            "/api/staff",
            &json!({ "name": "boss", "agent": "pi", "title": "主管", "template": "commander", "ui_lang": "zh-CN" }),
            None,
        ),
        201,
    );
    assert_eq!(hired["role"], "commander");
    assert_eq!(hired["template"], "commander");
    let md = read(&sb, "staff/boss/PROFILE.md").unwrap();
    assert!(md.contains("一句话职责：用户的唯一入口"), "{md}");
    assert!(
        read(&sb, "staff/boss/profile.toml")
            .unwrap()
            .contains("role = \"commander\"")
    );

    let en = ok(
        serve.write(
            "POST",
            "/api/staff",
            &json!({ "name": "helper", "agent": "pi", "title": "Helper", "ui_lang": "en" }),
            None,
        ),
        201,
    );
    assert_eq!(en["template"], "default");
    assert!(
        read(&sb, "staff/helper/PROFILE.md")
            .unwrap()
            .contains("One-line role:")
    );

    let res = serve.write(
        "POST",
        "/api/staff",
        &json!({ "name": "nope", "agent": "pi", "title": "x", "ui_lang": "fr" }),
        None,
    );
    res.assert_rejected(400);
    assert!(
        res.json()["hint"].as_str().unwrap().contains("zh-CN or en"),
        "{}",
        res.body
    );
    let res = serve.write(
        "POST",
        "/api/staff",
        &json!({ "name": "nope", "agent": "pi", "title": "x", "template": "boss" }),
        None,
    );
    res.assert_rejected(400);
    assert!(read(&sb, "staff/nope/profile.toml").is_none());
}

#[test]
fn hire_with_effort_listed_by_cli() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    ok(
        serve.write(
            "POST",
            "/api/staff",
            &json!({ "name": "deep", "agent": "codex", "title": "深思", "effort": "xhigh" }),
            None,
        ),
        201,
    );
    let cli = cli_json(&sb, &["staff", "deep", "--json"]);
    assert_eq!(cli["effort"], "xhigh");
    assert_eq!(serve.get_json("/api/staff/deep"), cli);
    sb.run(&["lint"]).assert_code(0);

    // 与 pi 的 model 后缀冲突：拒绝，什么都不写。
    let res = serve.write(
        "POST",
        "/api/staff",
        &json!({ "name": "clash", "agent": "pi", "title": "冲突", "model": "p/id:high", "effort": "low" }),
        None,
    );
    res.assert_rejected(400);
    assert!(!sb.crew_home().join("staff/clash").exists());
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

/// title 必填（DESIGN 第 24 条）：招聘和改档案都拒绝空 title，什么都不写。
#[test]
fn hire_and_profile_edit_refuse_an_empty_title() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    for title in ["", "  "] {
        let res = serve.write(
            "POST",
            "/api/staff",
            &json!({ "name": "untitled", "agent": "pi", "title": title }),
            None,
        );
        res.assert_rejected(400);
        assert_eq!(res.json()["error"], "title is empty", "{title:?}");
    }
    assert!(!sb.crew_home().join("staff/untitled").exists());

    let before = read(&sb, "staff/glob/profile.toml");
    let v0 = etag(&serve.get("/api/staff/glob"));
    let mut body = edit_body();
    body["title"] = json!(" ");
    let res = serve.write("PUT", "/api/staff/glob", &body, Some(&v0));
    res.assert_rejected(400);
    assert_eq!(res.json()["error"], "title is empty");
    assert_eq!(read(&sb, "staff/glob/profile.toml"), before);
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

// ---- 删除员工（PLAN §4.24）----

#[test]
fn delete_refused_with_live_instance() {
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
    let log = std::fs::read(sb.hc_log()).expect("假 hc 有调用记录");
    assert_eq!(
        String::from_utf8_lossy(&log),
        "ls\0--json\0--label\0crew.staff=glob\0__CALL__\0"
    );
}

/// 远端机器（`address` 含 `/`，例如连上的 WSL core）的同名员工实例是另一份数据，
/// 不挡本机的删除（PLAN §4.11 第 4 项）。
#[test]
fn delete_ignores_remote_machine_instance() {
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
    assert!(!sb.crew_home().join("staff/glob").exists());
}

#[test]
fn delete_removes_dir_and_hides_from_list() {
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
    let dir = sb.crew_home().join("staff").join("glob");
    assert_eq!(
        res,
        json!({ "name": "glob", "dir": dir.display().to_string() })
    );
    assert!(!dir.exists());
    assert!(!sb.crew_home().join("archive").exists());

    assert_eq!(cli_json(&sb, &["staff", "--json"]), json!([]));
    assert_eq!(serve.get_json("/api/staff"), json!([]));
    sb.run(&["lint"]).assert_code(0);
    serve.get("/api/staff/glob").assert_rejected(404);
}

#[test]
fn delete_requires_typed_name() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    for body in [json!({ "confirm": "glo" }), json!({})] {
        serve
            .write("DELETE", "/api/staff/glob", &body, None)
            .assert_rejected(400);
    }
    assert!(sb.crew_home().join("staff/glob/profile.toml").is_file());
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

#[test]
fn serve_memory_add_rerenders_commander_prompt() {
    let sb = sandbox();
    let profile = GLOBAL.replace(
        "scope = \"global\"",
        "role = \"commander\"\nscope = \"global\"",
    );
    sb.write_crew_file("staff/glob/profile.toml", &profile);
    let serve = Serve::start(&sb);
    ok(
        serve.write(
            "POST",
            "/api/staff/glob/memory",
            &json!({ "title": "网页加的一条", "text": "网页加的一条的正文" }),
            None,
        ),
        201,
    );
    let text = read(&sb, "cache/pi-commander/prompts/glob/_.md").expect("预渲染的 _.md");
    assert!(text.contains("网页加的一条"), "{text}");
}

/// 网页改名与 `crew rename --json` 同一份结构；改完旧名 404、新名可读（PLAN §4.28）。
#[test]
fn rename_via_api_moves_the_staff() {
    let sb = sandbox();
    let serve = Serve::start(&sb);
    let res = ok(
        serve.write(
            "POST",
            "/api/staff/glob/rename",
            &json!({ "name": "world" }),
            None,
        ),
        200,
    );
    let dir = sb.crew_home().join("staff").join("world");
    assert_eq!(
        res,
        json!({
            "from": "glob",
            "name": "world",
            "dir": dir.display().to_string(),
            "reviews_to_updated": [],
            "relabeled": [],
            "warnings": [],
        })
    );
    serve.get("/api/staff/glob").assert_rejected(404);
    assert_eq!(serve.get_json("/api/staff/world")["name"], "world");
    assert_eq!(
        serve.get_json("/api/staff/world"),
        cli_json(&sb, &["staff", "world", "--json"])
    );
    sb.run(&["lint"]).assert_code(0);
}

#[test]
fn rename_via_api_refuses_an_existing_name() {
    let sb = sandbox();
    sb.add_staff(
        "other",
        "name = \"other\"\ntitle = \"另一个\"\nagent = \"pi\"\nscope = \"global\"\n",
    );
    let serve = Serve::start(&sb);
    let res = serve.write(
        "POST",
        "/api/staff/glob/rename",
        &json!({ "name": "other" }),
        None,
    );
    res.assert_rejected(409);
    assert!(res.body.contains("already taken"), "{}", res.body);
    serve
        .write(
            "POST",
            "/api/staff/glob/rename",
            &json!({ "name": "Bad Name" }),
            None,
        )
        .assert_rejected(400);
    serve
        .write("POST", "/api/staff/glob/rename", &json!({}), None)
        .assert_rejected(400);
    assert!(sb.crew_home().join("staff/glob/profile.toml").is_file());
}
