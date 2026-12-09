mod common;

use common::{RunOutput, Sandbox, write_file};
use serde_json::{Value, json};
use std::io::Write;
use std::process::Stdio;

const PROFILE: &str = "name = \"fe-dev\"\ntitle = \"前端\"\nagent = \"pi\"\nscope = \"global\"\n";

fn initialize(id: u64) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": "crew-test", "version": "0" },
        },
    })
}

fn tool_call(id: u64, name: &str, arguments: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "tools/call",
        "params": { "name": name, "arguments": arguments },
    })
}

fn tool_call_with_meta(id: u64, name: &str, arguments: Value, meta: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "tools/call",
        "params": { "name": name, "arguments": arguments, "_meta": meta },
    })
}

fn session(sb: &Sandbox, staff: Option<&str>, requests: &[Value]) -> RunOutput {
    let mut command = sb.command();
    command.arg("mcp");
    if let Some(staff) = staff {
        command.args(["--staff", staff]);
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("启动 crew mcp");
    {
        let mut stdin = child.stdin.take().expect("stdin");
        for request in requests {
            writeln!(stdin, "{}", serde_json::to_string(request).unwrap()).unwrap();
        }
    }
    RunOutput::from(child.wait_with_output().unwrap())
}

fn responses(out: &RunOutput) -> Vec<Value> {
    out.stdout
        .lines()
        .map(|line| serde_json::from_str(line).expect("stdout 每行都是 JSON-RPC"))
        .collect()
}

fn result_text(response: &Value) -> &str {
    response["result"]["content"][0]["text"]
        .as_str()
        .expect("工具结果 content[0].text")
}

#[test]
fn scripted_session() {
    let sb = Sandbox::new();
    sb.add_staff("fe-dev", PROFILE);
    let out = session(
        &sb,
        Some("fe-dev"),
        &[
            initialize(1),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
            tool_call(
                3,
                "crew_mem_add",
                json!({ "title": "脚本里绕过 lsd", "text": "用 command ls" }),
            ),
            tool_call(4, "crew_mem_list", json!({})),
        ],
    );
    out.assert_code(0);

    let responses = responses(&out);
    let ids: Vec<&Value> = responses.iter().map(|response| &response["id"]).collect();
    assert_eq!(ids, [&json!(1), &json!(2), &json!(3), &json!(4)]);

    let tools = responses[1]["result"]["tools"]
        .as_array()
        .expect("tools/list 返回数组");
    let names: Vec<&str> = tools
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    for expected in [
        "crew_profile",
        "crew_mem_list",
        "crew_mem_search",
        "crew_mem_get",
        "crew_mem_add",
        "crew_mem_update",
        "crew_mem_retire",
        "crew_mem_undo",
        "crew_mem_log",
    ] {
        assert!(names.contains(&expected), "缺少工具 {expected}: {names:?}");
    }
    for tool in tools {
        assert!(tool["description"].is_string(), "{tool}");
        assert!(tool["inputSchema"]["type"] == "object", "{tool}");
    }
    // 员工倾向用英文写 doing（用户 2026-12-09）：说明里要按任务的语言写，并给中英两个例子。
    let doing = tools
        .iter()
        .find(|tool| tool["name"] == "crew_doing")
        .expect("缺少 crew_doing");
    // 工具说明是给 agent 的契约，整句锁住；改措辞时这里要一起改。
    assert_eq!(
        doing["description"].as_str().unwrap(),
        "Set what you are doing now on your own hc terminal (label crew.doing, shown in the crew app's sidebar and to the Commander): a short phrase (<= 32 columns, a CJK character counts as 2), not a sentence; no paths, no details. Write it in the language of your task: a Chinese task gets a Chinese doing, e.g. \"修标签页闪烁\"; an English task gets an English one, e.g. \"fixing tab flash\". Update it when your phase changes; empty text removes it. Never a status word (\"done\", \"waiting for review\", \"blocked\", \"已完成\", \"等待评审\"): it says the work, so when you deliver, wait for review or are blocked, keep the last one instead of changing it."
    );
    assert_eq!(
        doing["inputSchema"]["properties"]["text"]["description"]
            .as_str()
            .unwrap(),
        "A short phrase of at most 32 columns (a CJK character counts as 2), in the language of your task; longer text is refused, not cut. Whitespace and newlines collapse to single spaces."
    );

    assert_eq!(responses[2]["result"]["isError"], false);
    let added: Value = serde_json::from_str(result_text(&responses[2])).unwrap();
    assert_eq!(added["action"], "add");
    assert_eq!(added["title"], "脚本里绕过 lsd");
    assert_eq!(added["text"], "用 command ls");

    assert_eq!(responses[3]["result"]["isError"], false);
    let listed: Value = serde_json::from_str(result_text(&responses[3])).unwrap();
    let entries = listed.as_array().expect("list 结果是数组");
    assert!(
        entries
            .iter()
            .any(|entry| entry["text"] == "用 command ls" && entry["title"] == "脚本里绕过 lsd"),
        "{listed}"
    );

    let memory = std::fs::read_to_string(sb.crew_home().join("staff/fe-dev/memory.toml")).unwrap();
    assert!(memory.contains("用 command ls"), "{memory}");
}

#[test]
fn mem_add_normalizes_worktree_project_to_main_root() {
    let sb = Sandbox::new();
    sb.add_staff("fe-dev", PROFILE);
    sb.commit_all("init");
    let wt = sb.add_worktree("feat");
    let out = session(
        &sb,
        Some("fe-dev"),
        &[
            initialize(1),
            tool_call(
                2,
                "crew_mem_add",
                json!({
                    "title": "worktree 里记的",
                    "text": "worktree 里记的正文",
                    "project": wt.display().to_string(),
                }),
            ),
        ],
    );
    out.assert_code(0);
    let responses = responses(&out);
    assert_eq!(responses[1]["result"]["isError"], false);

    let main = common::canonical(sb.repo());
    let memory = std::fs::read_to_string(sb.crew_home().join("staff/fe-dev/memory.toml")).unwrap();
    assert!(
        memory.contains(&format!("project = {}\n", common::toml_str(main.display()))),
        "{memory}"
    );
    assert!(!memory.contains(&*wt.to_string_lossy()), "{memory}");
}

#[test]
fn mem_add_refuses_credential() {
    let sb = Sandbox::new();
    sb.add_staff("fe-dev", PROFILE);
    let path = sb.crew_home().join("staff/fe-dev/memory.toml");
    let before = std::fs::read(&path).ok();

    let out = session(
        &sb,
        Some("fe-dev"),
        &[
            initialize(1),
            tool_call(
                2,
                "crew_mem_add",
                json!({ "title": "凭据", "text": "token = ghp_FAKE0000000000000000" }),
            ),
        ],
    );
    out.assert_code(0);
    let responses = responses(&out);
    assert_eq!(responses[1]["result"]["isError"], true);
    let text = result_text(&responses[1]);
    assert!(text.contains("looks like it contains a secret"), "{text}");
    assert!(text.contains("\nhint: "), "{text}");
    assert!(!text.contains("ghp_FAKE"), "{text}");
    assert_eq!(std::fs::read(&path).ok(), before);
}

#[test]
fn pinned_update_is_error_result() {
    let sb = Sandbox::new();
    sb.add_staff("fe-dev", PROFILE);
    write_file(
        &sb.crew_home().join("staff/fe-dev/memory.toml"),
        "[[entry]]\nid = \"0001\"\ntext = \"pinned\"\ncreated = 2026-11-20\npinned = true\n",
    );
    let before = std::fs::read(sb.crew_home().join("staff/fe-dev/memory.toml")).unwrap();

    let out = session(
        &sb,
        Some("fe-dev"),
        &[
            initialize(1),
            tool_call(
                2,
                "crew_mem_update",
                json!({ "id": "0001", "text": "员工不能改 pinned" }),
            ),
        ],
    );
    out.assert_code(0);
    let responses = responses(&out);
    assert_eq!(responses[1]["result"]["isError"], true);
    let text = result_text(&responses[1]);
    assert!(text.contains("pinned"), "{text}");
    assert!(text.contains("\nhint: "), "{text}");
    assert_eq!(
        std::fs::read(sb.crew_home().join("staff/fe-dev/memory.toml")).unwrap(),
        before
    );
}

#[test]
fn no_identity_fails_fast() {
    let out = Sandbox::new().run(&["mcp"]);
    out.assert_code(1);
    assert!(out.stderr.contains("\nhint: "), "{}", out.stderr);
    assert!(out.stdout.is_empty(), "{}", out.stdout);
}

#[test]
fn crew_staff_env_is_accepted() {
    let mut sb = Sandbox::new();
    sb.add_staff("fe-dev", PROFILE);
    sb.set_env("CREW_STAFF", "fe-dev");
    let out = sb.run(&["mcp"]);
    out.assert_code(0);
    assert!(out.stdout.is_empty(), "{}", out.stdout);
}

#[test]
fn profile_tool_reads_profile_and_md() {
    let sb = Sandbox::new();
    sb.add_staff("fe-dev", PROFILE);
    write_file(
        &sb.crew_home().join("staff/fe-dev/PROFILE.md"),
        "# fe-dev\n前端。\n",
    );
    let out = session(
        &sb,
        Some("fe-dev"),
        &[initialize(1), tool_call(2, "crew_profile", json!({}))],
    );
    out.assert_code(0);
    let responses = responses(&out);
    assert_eq!(responses[1]["result"]["isError"], false);
    let text = result_text(&responses[1]);
    assert!(text.contains("name = \"fe-dev\""), "{text}");
    assert!(text.contains("# fe-dev"), "{text}");
    assert!(text.contains("前端。"), "{text}");
}

#[test]
fn tools_call_accepts_meta() {
    let sb = Sandbox::new();
    sb.add_staff("fe-dev", PROFILE);
    let out = session(
        &sb,
        Some("fe-dev"),
        &[
            initialize(1),
            tool_call_with_meta(
                2,
                "crew_mem_add",
                json!({ "title": "带 _meta 的调用", "text": "claude 带 _meta 的调用" }),
                json!({ "progressToken": 1 }),
            ),
            tool_call_with_meta(
                3,
                "crew_mem_list",
                json!({ "_meta": { "progressToken": 2 } }),
                json!({ "progressToken": 3, "futureField": { "nested": true } }),
            ),
        ],
    );
    out.assert_code(0);
    let responses = responses(&out);
    assert_eq!(responses.len(), 3);
    for response in &responses[1..] {
        assert!(response.get("error").is_none(), "{response}");
        assert_eq!(response["result"]["isError"], false, "{response}");
    }
    let listed: Value = serde_json::from_str(result_text(&responses[2])).unwrap();
    assert!(
        listed
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["text"] == "claude 带 _meta 的调用"),
        "{listed}"
    );
}

#[test]
fn initialize_accepts_unknown_client_fields() {
    let sb = Sandbox::new();
    sb.add_staff("fe-dev", PROFILE);
    let out = session(
        &sb,
        Some("fe-dev"),
        &[json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "capabilities": {
                    "roots": { "listChanged": true },
                    "futureCapability": { "nested": [1, 2, 3] },
                },
                "clientInfo": { "name": "claude", "version": "0", "futureField": true },
                "_meta": { "progressToken": 1 },
            },
        })],
    );
    out.assert_code(0);
    let responses = responses(&out);
    assert_eq!(responses.len(), 1);
    assert!(responses[0].get("error").is_none(), "{}", responses[0]);
    assert_eq!(responses[0]["result"]["protocolVersion"], "2025-03-26");
}

#[test]
fn mem_search_tool_only_sees_own_memory() {
    let sb = Sandbox::new();
    sb.add_staff("fe-dev", PROFILE);
    write_file(
        &sb.crew_home().join("staff/fe-dev/memory.toml"),
        "[[entry]]\nid = \"0001\"\ntext = \"zsh 的 ls 别名成 lsd\"\ncreated = 2026-11-20\n\n\
         [[entry]]\nid = \"0002\"\ntext = \"Rust 用 cargo fmt\"\ncreated = 2026-11-20\n",
    );

    let out = session(
        &sb,
        Some("fe-dev"),
        &[
            initialize(1),
            tool_call(2, "crew_mem_search", json!({ "words": ["ZSH"] })),
            tool_call(
                3,
                "crew_mem_search",
                json!({ "words": ["cargo"], "all": true }),
            ),
            tool_call(4, "crew_mem_search", json!({ "words": ["nope"] })),
            tool_call(
                5,
                "crew_mem_search",
                json!({ "words": ["zsh"], "staff": "be-dev" }),
            ),
        ],
    );
    out.assert_code(0);
    let responses = responses(&out);

    let hits: Value = serde_json::from_str(result_text(&responses[1])).unwrap();
    assert_eq!(hits.as_array().unwrap().len(), 1, "{hits}");
    assert_eq!(hits[0]["id"], "0001");
    assert_eq!(hits[0]["status"], "active");

    let hits: Value = serde_json::from_str(result_text(&responses[2])).unwrap();
    assert_eq!(hits[0]["id"], "0002");

    let hits: Value = serde_json::from_str(result_text(&responses[3])).unwrap();
    assert_eq!(hits.as_array().unwrap().len(), 0, "{hits}");

    // 不接受 staff 参数：只能搜自己。
    assert_eq!(responses[4]["result"]["isError"], true);
    let text = result_text(&responses[4]);
    assert!(text.contains("\nhint: "), "{text}");
}

#[test]
fn mcp_mem_add_rerenders_commander_prompt() {
    let sb = Sandbox::new();
    sb.add_staff(
        "boss",
        "name = \"boss\"\nrole = \"commander\"\nagent = \"pi\"\nscope = \"global\"\n",
    );
    let out = session(
        &sb,
        Some("boss"),
        &[
            initialize(1),
            tool_call(
                2,
                "crew_mem_add",
                json!({ "title": "经 MCP 记的", "text": "正文" }),
            ),
        ],
    );
    out.assert_code(0);
    assert_eq!(responses(&out)[1]["result"]["isError"], false);
    let text = std::fs::read_to_string(sb.crew_home().join("cache/pi-commander/prompts/boss/_.md"))
        .expect("预渲染的 _.md");
    assert!(text.contains("经 MCP 记的"), "{text}");
}

/// `crew_doing` 的假 hc：t3 是 fe-dev 的终端，t2 是 Commander boss 的终端。
fn doing_sandbox() -> Sandbox {
    let mut sb = Sandbox::new();
    sb.add_staff("fe-dev", PROFILE);
    sb.add_staff(
        "boss",
        "name = \"boss\"\nrole = \"commander\"\nagent = \"pi\"\nscope = \"global\"\n",
    );
    let dir = sb.root().join("hc-get");
    for (address, staff) in [("t2", "boss"), ("t3", "fe-dev")] {
        write_file(
            &dir.join(format!("{address}.json")),
            &json!({"address": address, "name": format!("{staff}-x"),
                    "labels": {"crew": "1", "crew.staff": staff}})
            .to_string(),
        );
    }
    sb.set_env("FAKE_HC_GET_DIR", &dir);
    sb
}

fn label_calls(sb: &Sandbox) -> Vec<String> {
    let log = std::fs::read(sb.hc_log()).unwrap_or_default();
    String::from_utf8_lossy(&log)
        .split("__CALL__\0")
        .filter(|c| c.starts_with("label\0"))
        .map(|c| c.trim_end_matches('\0').replace('\0', " "))
        .collect()
}

/// 员工经 MCP 改自己终端的 `crew.doing`（PLAN §4.33.2）：身份是 `HC_TERMINAL_ID` 的终端。
#[test]
fn crew_doing_sets_the_own_terminal_label() {
    let mut sb = doing_sandbox();
    sb.set_env("HC_TERMINAL_ID", "t3");
    let out = session(
        &sb,
        Some("fe-dev"),
        &[
            initialize(1),
            tool_call(2, "crew_doing", json!({ "text": "writing\nthe tests" })),
            tool_call(3, "crew_doing", json!({ "text": "" })),
        ],
    );
    out.assert_code(0);
    let res = responses(&out);
    assert_eq!(res[1]["result"]["isError"], false, "{}", res[1]);
    assert_eq!(
        result_text(&res[1]),
        "fe-dev-x: crew.doing=writing the tests"
    );
    assert_eq!(result_text(&res[2]), "removed crew.doing from fe-dev-x");
    assert_eq!(
        label_calls(&sb),
        [
            "label t3 crew.doing=writing the tests",
            "label t3 crew.doing="
        ]
    );
}

/// 改不了别人的终端，不在 hc 终端里也改不了；超长与凭据同样拒绝。都不打标签。
#[test]
fn crew_doing_refuses_other_terminals_and_bad_text() {
    // 凭据样本要短于 32 列，否则先被长度上限拒绝、测不到凭据扫描。
    let secret = "token sk-FAKEnotarealsecret0001".to_owned();
    let cases = [
        (
            Some("t2"),
            "x".to_owned(),
            "terminal t2 belongs to staff boss, not to fe-dev",
        ),
        (
            None,
            "x".to_owned(),
            "staff fe-dev is not running in an hc terminal started by crew",
        ),
        (
            Some("t3"),
            "y".repeat(33),
            "doing is 33 columns wide, over the limit of 32",
        ),
        (
            Some("t3"),
            "修".repeat(17),
            "Keep doing to a short phrase in the language of the task, at most 32 columns",
        ),
        (Some("t3"), secret.clone(), "crew.doing"),
    ];
    for (terminal, text, needle) in cases {
        let mut sb = doing_sandbox();
        if let Some(t) = terminal {
            sb.set_env("HC_TERMINAL_ID", t);
        }
        let out = session(
            &sb,
            Some("fe-dev"),
            &[
                initialize(1),
                tool_call(2, "crew_doing", json!({ "text": text })),
            ],
        );
        out.assert_code(0);
        let res = responses(&out);
        assert_eq!(res[1]["result"]["isError"], true, "{}", res[1]);
        let message = result_text(&res[1]);
        assert!(message.contains(needle), "{message}");
        assert!(message.contains("hint: "), "{message}");
        assert!(!message.contains(&secret), "不回显凭据：{message}");
        assert!(label_calls(&sb).is_empty(), "{terminal:?}: 不打标签");
    }
}
