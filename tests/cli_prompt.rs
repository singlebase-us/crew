//! 预渲染的 Commander 提示与 `crew prompt`（PLAN §4.20 第三步）。

mod common;

use common::{Sandbox, write_file};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const BOSS: &str = "name = \"boss\"\ntitle = \"Commander\"\nrole = \"commander\"\nagent = \"pi\"\nscope = \"global\"\n";
const FE_DEV: &str = "name = \"fe-dev\"\nagent = \"pi\"\nscope = \"global\"\n";

fn sandbox() -> Sandbox {
    let mut sb = Sandbox::new();
    sb.add_staff("boss", BOSS);
    sb.write_crew_file("staff/boss/PROFILE.md", "# boss\n\nruns the team\n");
    sb.add_staff("fe-dev", FE_DEV);
    sb.set_env("CREW_PI", common::fake_agent());
    sb
}

fn prompts_dir(sb: &Sandbox) -> PathBuf {
    sb.crew_home()
        .join("cache")
        .join("pi-commander")
        .join("prompts")
}

fn index(sb: &Sandbox) -> Value {
    let text = std::fs::read_to_string(prompts_dir(sb).join("index.json")).expect("index.json");
    serde_json::from_str(&text).unwrap()
}

/// boss 在 `root` 这个项目的那份（`index.json` 里的条目）。
fn entry_for(sb: &Sandbox, root: Option<&Path>) -> Value {
    let root = root.map(|r| r.display().to_string());
    index(sb)["commanders"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["staff"] == "boss")
        .expect("boss 在 index.json 里")["prompts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["root"].as_str().map(str::to_owned) == root)
        .cloned()
        .unwrap_or_else(|| panic!("没有 root = {root:?} 的条目：{}", index(sb)))
}

fn prompt_text(sb: &Sandbox, entry: &Value) -> String {
    std::fs::read_to_string(prompts_dir(sb).join(entry["file"].as_str().unwrap())).unwrap()
}

fn add_memory(sb: &Sandbox, staff: &str, title: &str) -> common::RunOutput {
    let repo = sb.repo().display().to_string();
    sb.run(&[
        "mem",
        staff,
        "add",
        "--title",
        title,
        "--project",
        &repo,
        "body text",
    ])
}

#[test]
fn prompt_file_equals_run_dry_run() {
    let sb = sandbox();
    add_memory(&sb, "boss", "uses pnpm").assert_code(0);
    let task = sb.root().join("task.md");
    write_file(&task, "do it\n");
    let out = sb.run(&[
        "dispatch",
        "boss",
        "--task",
        task.to_str().unwrap(),
        "--report-to",
        "t1",
        "--dry-run",
        "--json",
    ]);
    out.assert_code(0);
    let argv: Vec<String> = if cfg!(windows) {
        common::connect::dry_run_argv(&out.json())
    } else {
        serde_json::from_value(out.json()).unwrap()
    };
    let at = argv
        .iter()
        .position(|a| a == "--append-system-prompt")
        .expect("pi 的系统提示参数");
    let system = if cfg!(windows) {
        std::fs::read_to_string(&argv[at + 1]).unwrap()
    } else {
        argv[at + 1].clone()
    };
    let entry = entry_for(&sb, Some(sb.repo()));
    assert_eq!(prompt_text(&sb, &entry), system);
    assert!(system.contains("## 你的记忆"), "{system}");
    assert!(!system.contains("## 成员规程"), "{system}");
}

/// 直接 `pi --commander` 时扩展按 `index.json` 的 `mcp` 注册：必须与 `crew run` 写的扩展文件
/// 逐个服务器相同（名字、顺序、配置，含 `exposure`），且不含 `crew` 记忆服务器。
#[test]
fn index_mcp_equals_run_extension_servers() {
    let sb = sandbox();
    sb.add_staff("boss", &format!("{BOSS}mcp = [\"kanzo\"]\n"));
    sb.write_crew_file(
        "config.toml",
        "[mcp.kanzo]\nurl = \"http://localhost:4242/mcp\"\nexposure = \"direct\"\n",
    );
    sb.write_crew_file(
        "staff/boss/mcp.toml",
        "[mcp.notes]\ncommand = \"/opt/notes\"\nenv = { NOTES_DIR = \"/tmp/n\" }\n",
    );
    let out = sb.run(&["prompt", "--write"]);
    out.assert_code(0);
    let task = sb.root().join("task.md");
    write_file(&task, "do it\n");
    sb.run(&[
        "dispatch",
        "boss",
        "--task",
        task.to_str().unwrap(),
        "--report-to",
        "t1",
        "--dry-run",
    ])
    .assert_code(0);
    let ext = sb
        .crew_home()
        .join("cache")
        .join("pi-extension")
        .join("boss.js");
    let ext = std::fs::read_to_string(&ext).unwrap();
    let from_run: Vec<Value> = ext
        .lines()
        .filter_map(|l| l.strip_prefix("  pi.registerMcpServer("))
        .filter_map(|l| l.strip_suffix(");"))
        .map(|args| serde_json::from_str(&format!("[{args}]")).unwrap())
        .filter(|pair: &Value| pair[0] != "crew")
        .collect();
    let boss = index(&sb)["commanders"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["staff"] == "boss")
        .cloned()
        .unwrap();
    let from_index: Vec<Value> = boss["mcp"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| json!([s["name"], s["config"]]))
        .collect();
    assert_eq!(from_index, from_run, "{ext}");
    assert_eq!(
        from_index,
        [
            json!(["notes", {"command": "/opt/notes", "env": {"NOTES_DIR": "/tmp/n"}}]),
            json!(["kanzo", {"url": "http://localhost:4242/mcp", "exposure": "direct"}]),
        ]
    );
    assert!(boss.get("mcp_error").is_none(), "{boss}");
}

/// `toolExposure` 的模式按顺序首个匹配生效：`index.json` 原文必须保持声明顺序（不是字母序）。
#[test]
fn index_mcp_keeps_tool_exposure_order() {
    let sb = sandbox();
    sb.add_staff("boss", &format!("{BOSS}mcp = [\"github\"]\n"));
    sb.write_crew_file(
        "config.toml",
        "[mcp.github]\nurl = \"https://api.githubcopilot.com/mcp/\"\nexposure = \"deferred\"\ntoolExposure = { search_code = \"direct\", \"get_*\" = \"codemode\", \"delete_*\" = \"hidden\" }\n",
    );
    sb.run(&["prompt", "--write"]).assert_code(0);
    let text = std::fs::read_to_string(prompts_dir(&sb).join("index.json")).unwrap();
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    assert!(
        compact.contains(
            r#"{"name":"github","config":{"url":"https://api.githubcopilot.com/mcp/","exposure":"deferred","toolExposure":{"search_code":"direct","get_*":"codemode","delete_*":"hidden"}}}"#
        ),
        "{text}"
    );
}

#[test]
fn mem_add_rerenders_commander_prompt() {
    let sb = sandbox();
    let out = add_memory(&sb, "boss", "uses pnpm");
    out.assert_code(0);
    assert!(!out.stderr.contains("pre-render"), "{}", out.stderr);
    let entry = entry_for(&sb, Some(sb.repo()));
    assert!(prompt_text(&sb, &entry).contains("uses pnpm"));
    let global = entry_for(&sb, None);
    assert!(
        !prompt_text(&sb, &global).contains("uses pnpm"),
        "_.md 不注入带 project 的条目"
    );

    // stdout 是 op id；条目 id 在 stderr 的 `added memory <id>` 里。
    let id = out
        .stderr
        .split("added memory ")
        .nth(1)
        .and_then(|rest| rest.split_whitespace().next())
        .unwrap_or_else(|| panic!("{}", out.stderr))
        .to_owned();
    let file = prompts_dir(&sb).join(entry["file"].as_str().unwrap());
    sb.run(&["mem", "boss", "retire", &id]).assert_code(0);
    // 项目只由这条记忆引出：退役后这份连同文件一起删掉，只剩 `_.md`。
    let prompts = index(&sb)["commanders"][0]["prompts"].clone();
    assert_eq!(prompts.as_array().unwrap().len(), 1, "{prompts}");
    assert_eq!(prompts[0]["root"], Value::Null);
    assert!(!file.exists());
}

#[test]
fn staff_mem_add_writes_no_prompt() {
    let sb = sandbox();
    add_memory(&sb, "fe-dev", "uses pnpm").assert_code(0);
    assert!(
        !sb.crew_home().join("cache").join("pi-commander").exists(),
        "普通员工的写入不碰 Commander 缓存"
    );
}

#[test]
fn render_failure_keeps_the_write_and_warns() {
    let sb = sandbox();
    sb.write_crew_file("staff/boss/PROFILE.md", &"字".repeat(24_001));
    let out = add_memory(&sb, "boss", "uses pnpm");
    out.assert_code(0);
    assert!(
        std::fs::read_to_string(sb.crew_home().join("staff/boss/memory.toml"))
            .unwrap()
            .contains("uses pnpm"),
        "记忆照常写入"
    );
    assert!(
        out.stderr
            .contains("crew: the pre-rendered Commander prompt of boss was not written: "),
        "{}",
        out.stderr
    );
    assert!(out.stderr.contains("\nhint: "), "{}", out.stderr);
    let entry = entry_for(&sb, Some(sb.repo()));
    assert_eq!(entry["file"], Value::Null);
    assert!(entry["error"].as_str().unwrap().contains("characters"));

    // crew prompt --write：条目渲染失败时 exit 1，错误与 crew run 的拒绝同文（渲染在启动 agent 之前就失败）。
    let out = sb.run(&["prompt", "--write"]);
    out.assert_refused_with_hint();
    let run = sb.run(&["run", "boss"]);
    run.assert_refused_with_hint();
    let first = run.stderr.lines().next().unwrap();
    assert!(
        out.stderr.contains(first),
        "{}\n---\n{}",
        out.stderr,
        run.stderr
    );
}

#[test]
fn prompt_lists_stale_entries() {
    let sb = sandbox();
    sb.run(&["prompt", "--write"]).assert_code(0);
    let out = sb.run(&["prompt"]);
    out.assert_code(0);
    let chars = entry_for(&sb, None)["chars"].as_u64().unwrap();
    assert_eq!(out.stdout, format!("boss  (no project)  {chars} chars\n"));

    let profile_md = sb.crew_home().join("staff").join("boss").join("PROFILE.md");
    write_file(&profile_md, "# boss\n\nruns the whole team\n");
    let out = sb.run(&["prompt"]);
    out.assert_code(0);
    assert_eq!(
        out.stdout,
        format!(
            "boss  (no project)  {chars} chars, stale: {} changed\n",
            profile_md.display()
        )
    );

    sb.run(&["prompt", "--write"]).assert_code(0);
    assert!(!sb.run(&["prompt"]).stdout.contains("stale"));
}

#[test]
fn prompt_write_refused_in_staff_session() {
    let mut sb = sandbox();
    let dir = sb.root().join("hc-get");
    let reply = json!({
        "address": "t5",
        "argv": [
            "/usr/bin/env",
            format!("CREW_HOME={}", sb.crew_home().display()),
            "CREW_STAFF=fe-dev",
            "/n/pi",
        ],
        "labels": { "crew": "1", "crew.staff": "fe-dev" },
    });
    write_file(&dir.join("t5.json"), &reply.to_string());
    sb.set_env("FAKE_HC_GET_DIR", &dir);
    sb.set_env("HC_TERMINAL_ID", "t5");
    sb.set_env("CREW_STAFF", "fe-dev");

    let out = sb.run(&["prompt", "--write"]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains("crew prompt --write is not allowed"),
        "{}",
        out.stderr
    );
    assert!(!prompts_dir(&sb).exists());
    // 只读的列出在员工会话里也能跑。
    sb.run(&["prompt"]).assert_code(0);
}

#[test]
fn prompt_json_shape() {
    let sb = sandbox();
    let out = sb.run(&["prompt", "--json"]);
    out.assert_code(0);
    assert_eq!(out.json(), json!({ "prompts": [] }));

    add_memory(&sb, "boss", "uses pnpm").assert_code(0);
    let out = sb.run(&["prompt", "--write", "--json"]);
    out.assert_code(0);
    let global = entry_for(&sb, None);
    let project = entry_for(&sb, Some(sb.repo()));
    assert_eq!(
        out.json(),
        json!({ "prompts": [
            { "staff": "boss", "root": null, "file": "boss/_.md",
              "chars": global["chars"], "error": null, "stale": [] },
            { "staff": "boss", "root": sb.repo().display().to_string(),
              "file": project["file"], "chars": project["chars"], "error": null, "stale": [] },
        ]})
    );
    // index.json：扩展只读 format / commanders[].staff / prompts[].root / file / error。
    let index = index(&sb);
    assert_eq!(index["format"], 1);
    assert_eq!(index["teamup"]["file"], "../teamup.md");
    assert!(index["crew_exe"]["mtime_ns"].is_string());
    let sources: Vec<String> = project["sources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["path"].as_str().unwrap().to_owned())
        .collect();
    let staff_dir = sb.crew_home().join("staff").join("boss");
    assert_eq!(
        sources,
        ["profile.toml", "PROFILE.md", "memory.toml", "mcp.toml"]
            .map(|f| staff_dir.join(f).display().to_string())
    );
}
