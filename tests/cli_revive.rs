//! `crew revive` 与 `crew dispatch` 预设会话 ID 的集成测试（PLAN §4.15）。假 hc 用
//! `FAKE_HC_LS_ALL_REPLY` 模拟 `stopped_by_restart` 的终端，用 `FAKE_HC_GET_DIR` 模拟 `hc get`。
//!
//! 只在 unix 上跑：完整 argv 里有系统提示原文和 env 包装；原生 Windows 上派活走 `hc connect`、
//! 系统提示写成文件，那条路径由 cli_run 的 windows_* 测试覆盖，会话参数由同一个适配层拼出。
#![cfg(not(windows))]

mod common;

use common::Sandbox;
use crew::infra::project::{Project, project_key};
use crew::launch::prompt::{self, Input, Vars};
use crew::launch::run::REVIVE_MESSAGE;
use crew::memory::Memory;
use serde_json::json;
use std::path::PathBuf;

const PROFILE_MD: &str = "# 前端工程师\n\n负责页面。\n";
const REPORT_TO: &str = "t-boss";
const OLD: &str = "t10";
const INSTANCE: &str = "fe-dev-old";
const SID: &str = "0b7c2a4e-3f1d-4c5b-9a8e-1d2c3b4a5f60";
const CODEX_SID: &str = "01a203e9-eb80-7fa1-8567-cef713a52a23";
/// 2026-11-24T09:00:00Z
const CREATED_MS: i64 = 1_795_510_800_000;

fn sandbox(agent: &str) -> Sandbox {
    let mut sb = Sandbox::new();
    sb.add_staff(
        "fe-dev",
        &format!(
            "name = \"fe-dev\"\ntitle = \"前端工程师\"\nagent = \"{agent}\"\nscope = \"global\"\n"
        ),
    );
    sb.write_crew_file("staff/fe-dev/PROFILE.md", PROFILE_MD);
    let var = match agent {
        "pi" => "CREW_PI",
        "claude" => "CREW_CLAUDE",
        _ => "CREW_CODEX",
    };
    sb.set_env(var, common::fake_agent());
    sb.set_env("FAKE_HC_GET_DIR", get_dir(&sb));
    std::fs::create_dir_all(get_dir(&sb)).unwrap();
    // `--report-to` 必须是在岗的终端（PLAN §4.33）。
    sb.set_env("FAKE_HC_LS_REPLY", LIVE_BOSS);
    sb
}

const LIVE_BOSS: &str = r#"{"terminals":[{"address":"t1","name":"t-boss","state":"live"}]}"#;

fn get_dir(sb: &Sandbox) -> PathBuf {
    sb.root().join("hc-get")
}

/// 一个已结束的终端：`hc ls --all` 里一项，`hc get` 一个文件。
struct Stopped<'a> {
    address: &'a str,
    name: &'a str,
    reason: &'a str,
    labels: serde_json::Value,
    argv: Vec<String>,
}

impl<'a> Stopped<'a> {
    fn crew(sb: &Sandbox, address: &'a str, name: &'a str, session: Option<&str>) -> Self {
        let mut labels = json!({
            "crew": "1",
            "crew.staff": "fe-dev",
            "crew.project": project_key(sb.repo()),
        });
        if let Some(id) = session {
            labels["crew.session"] = id.into();
        }
        Stopped {
            address,
            name,
            reason: "stopped_by_restart",
            labels,
            argv: vec![
                "/usr/bin/env".to_owned(),
                "CREW_STAFF=fe-dev".to_owned(),
                "/n/pi".to_owned(),
            ],
        }
    }
}

fn set_stopped(sb: &mut Sandbox, terminals: &[Stopped]) {
    let mut ls = Vec::new();
    for t in terminals {
        ls.push(
            json!({"address": t.address, "name": t.name, "state": "finished",
            "reason": t.reason, "agent": "pi", "cwd": sb.repo().display().to_string()}),
        );
        let get = json!({"address": t.address, "name": t.name, "argv": t.argv,
            "cwd": sb.repo().display().to_string(), "created_ms": CREATED_MS,
            "finished_ms": CREATED_MS + 60_000, "reason": t.reason, "state": "finished",
            "labels": t.labels});
        std::fs::write(
            get_dir(sb).join(format!("{}.json", t.address)),
            get.to_string(),
        )
        .unwrap();
    }
    // 再加一个不是 crew 的 live 终端：不该被 get。
    ls.push(json!({"address": "t1", "name": null, "state": "live", "reason": null}));
    sb.set_env(
        "FAKE_HC_LS_ALL_REPLY",
        json!({ "terminals": ls }).to_string(),
    );
}

fn pi_session_file(sb: &Sandbox, id: &str) {
    common::write_file(
        &sb.home()
            .join(".pi/agent/sessions/--w-repo--")
            .join(format!("2026-11-24T09-00-01-000Z_{id}.jsonl")),
        "{\"type\":\"session\"}\n",
    );
}

fn hc_calls(sb: &Sandbox) -> Vec<Vec<String>> {
    let Ok(raw) = std::fs::read(sb.hc_log()) else {
        return Vec::new();
    };
    let mut calls = vec![Vec::new()];
    for part in raw.split(|b| *b == 0).filter(|p| !p.is_empty()) {
        let s = String::from_utf8(part.to_vec()).unwrap();
        if s == "__CALL__" {
            calls.push(Vec::new());
        } else {
            calls.last_mut().unwrap().push(s);
        }
    }
    calls.pop();
    calls
}

fn call(args: &[&str]) -> Vec<String> {
    args.iter().map(|a| (*a).to_owned()).collect()
}

fn discovery_calls(addresses: &[&str]) -> Vec<Vec<String>> {
    let mut calls = vec![call(&["ls", "--json", "--all"])];
    calls.extend(addresses.iter().map(|a| call(&["get", a, "--json"])));
    calls.push(call(&["ls", "--json"]));
    calls
}

fn expected_system(sb: &Sandbox, instance: &str) -> String {
    let crew_exe = common::canonical(&common::crew_bin());
    let project = Project::new(sb.repo(), sb.repo());
    // 「关于你」段由 crew 从 profile.toml 现算（DESIGN 第 30 条），期望也用沙箱里那份。
    let text = std::fs::read_to_string(sb.crew_home().join("staff/fe-dev/profile.toml")).unwrap();
    let profile = crew::staff::profile::Profile::parse(&text).unwrap();
    prompt::system_prompt(&Input {
        protocol: prompt::BUILTIN_PROTOCOL,
        vars: Vars {
            staff: "fe-dev",
            title: "前端工程师",
            instance,
            project_root: sb.repo(),
            report_to: REPORT_TO,
            crew: &crew_exe,
        },
        profile_md: PROFILE_MD,
        profile: Some(&profile),
        memory: &Memory::default(),
        today: crew::memory::today(),
        project: &project,
        interactive: false,
    })
    .unwrap()
}

/// `hc run` 到 env 包装为止的部分；`session` 为 `Some` 时带 `crew.session` label。
fn hc_head(sb: &Sandbox, instance: &str, session: Option<&str>) -> Vec<String> {
    let mut head = call(&["run", "--bg", "--json", "--name", instance, "--cwd"]);
    head.push(sb.repo().display().to_string());
    head.extend(call(&["--label", "crew=1", "--label", "crew.staff=fe-dev"]));
    head.extend([
        "--label".to_owned(),
        format!("crew.project={}", project_key(sb.repo())),
    ]);
    if let Some(id) = session {
        head.extend(["--label".to_owned(), format!("crew.session={id}")]);
    }
    head.extend(["--label".to_owned(), format!("crew.reports_to={REPORT_TO}")]);
    head.extend([
        "--".to_owned(),
        "/usr/bin/env".to_owned(),
        format!("PATH={}", std::env::var("PATH").unwrap()),
        format!("CREW_HOME={}", sb.crew_home().display()),
        "CREW_STAFF=fe-dev".to_owned(),
    ]);
    head
}

fn crew_exe() -> String {
    common::canonical(&common::crew_bin()).display().to_string()
}

fn expected_pi_resume(sb: &Sandbox) -> Vec<String> {
    let mut argv = hc_head(sb, INSTANCE, Some(SID));
    argv.extend([
        "PI_PROGRAM_STATUS=1".to_owned(),
        common::fake_agent().display().to_string(),
        "--session".to_owned(),
        SID.to_owned(),
        "--append-system-prompt".to_owned(),
        expected_system(sb, INSTANCE),
        "-e".to_owned(),
        sb.crew_home()
            .join("cache")
            .join("pi-extension")
            .join("fe-dev.js")
            .display()
            .to_string(),
        "--".to_owned(),
        REVIVE_MESSAGE.to_owned(),
    ]);
    argv
}

#[test]
fn run_presets_session_id() {
    for agent in ["pi", "claude", "codex"] {
        let sb = sandbox(agent);
        let task = sb.root().join("task.md");
        std::fs::write(&task, "做 A\n").unwrap();
        let task = task.display().to_string();
        let out = sb.run(&[
            "dispatch",
            "fe-dev",
            "--task",
            &task,
            "--report-to",
            REPORT_TO,
            "--json",
        ]);
        out.assert_code(0);
        let calls = hc_calls(&sb);
        let run = &calls[1];
        let at = run.iter().position(|a| a == "--").unwrap();
        let labels: Vec<&String> = run[..at]
            .iter()
            .filter(|a| a.starts_with("crew.session="))
            .collect();
        // env 包装之后第一个参数是 agent 路径（pi 前面多一个 PI_PROGRAM_STATUS=1）。
        let agent_at = run
            .iter()
            .position(|a| *a == common::fake_agent().display().to_string())
            .unwrap();
        if agent == "codex" {
            assert!(labels.is_empty(), "{run:?}");
            assert!(!run.iter().any(|a| a == "--session-id"), "{run:?}");
            assert_eq!(out.json()["session"], serde_json::Value::Null);
            continue;
        }
        assert_eq!(labels.len(), 1, "{run:?}");
        let id = labels[0].strip_prefix("crew.session=").unwrap();
        assert!(crew::agent::is_session_id(id), "{id}");
        assert_eq!(id.as_bytes()[14], b'4', "UUID v4：{id}");
        assert_eq!(
            run[agent_at + 1..agent_at + 3],
            ["--session-id".to_owned(), id.to_owned()],
            "{agent}"
        );
        assert_eq!(out.json()["session"], id, "{agent}");
    }
}

#[test]
fn lists_stopped_crew_terminals_without_starting() {
    let mut sb = sandbox("pi");
    pi_session_file(&sb, SID);
    let mut plain = Stopped::crew(&sb, "t11", "zsh-x", None);
    plain.labels = json!(null);
    plain.argv = vec!["/usr/bin/zsh".to_owned()];
    let mut killed = Stopped::crew(&sb, "t12", "fe-dev-killed", Some(SID));
    killed.reason = "killed";
    let stopped = [
        Stopped::crew(&sb, OLD, INSTANCE, Some(SID)),
        Stopped::crew(&sb, "t13", "fe-dev-nosess", None),
        plain,
        killed,
    ];
    set_stopped(&mut sb, &stopped);
    let out = sb.run(&["revive"]);
    // 只列出：按实例名排序，exit 0，不能恢复的在 stderr 给提示。
    out.assert_code(0);
    assert!(out.stderr.contains("\nhint: "), "{}", out.stderr);
    let repo = sb.repo().display().to_string();
    assert_eq!(
        out.stdout,
        format!(
            "t13  fe-dev-nosess  fe-dev  pi  no_session  {repo}\n{OLD}  {INSTANCE}     fe-dev  pi  ready       {repo}\n"
        )
    );
    assert!(out.stderr.contains("crew dispatch"), "{}", out.stderr);
    assert_eq!(hc_calls(&sb), discovery_calls(&[OLD, "t13", "t11"]));

    let out = sb.run(&["revive", "--json"]);
    out.assert_code(0);
    let v = out.json();
    let terms = v["terminals"].as_array().unwrap();
    assert_eq!(terms.len(), 2);
    let mut keys: Vec<&str> = terms[0]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort();
    assert_eq!(
        keys,
        [
            "address",
            "agent",
            "cwd",
            "error",
            "instance",
            "new_address",
            "resume",
            "session",
            "staff",
            "status"
        ]
    );
    assert_eq!(
        terms[1],
        json!({"address": OLD, "instance": INSTANCE, "staff": "fe-dev", "agent": "pi",
            "cwd": repo, "session": SID, "resume": "id", "status": "ready",
            "new_address": null, "error": null})
    );
    assert_eq!(terms[0]["status"], "no_session");
    assert_eq!(terms[0]["resume"], serde_json::Value::Null);
    assert!(
        terms[0]["error"].as_str().unwrap().contains("\nhint: "),
        "{}",
        terms[0]
    );
    assert!(
        !hc_calls(&sb)
            .iter()
            .any(|c| c[0] == "run" || c[0] == "label"),
        "只列出时不 run、不 label"
    );
}

#[test]
fn revive_all_resumes_pi_with_full_argv() {
    let mut sb = sandbox("pi");
    pi_session_file(&sb, SID);
    let stopped = [Stopped::crew(&sb, OLD, INSTANCE, Some(SID))];
    set_stopped(&mut sb, &stopped);
    let out = sb.run(&["revive", "--all", "--report-to", REPORT_TO, "--json"]);
    out.assert_code(0);
    let v = out.json();
    assert_eq!(v["terminals"][0]["status"], "started");
    assert_eq!(v["terminals"][0]["new_address"], "t9");
    let mut expected = discovery_calls(&[OLD]);
    expected.push(expected_pi_resume(&sb));
    expected.push(call(&["label", OLD, "crew.revived=t9"]));
    assert_eq!(hc_calls(&sb), expected);
}

#[test]
fn revive_claude_and_codex_resume_args() {
    // claude：--resume <id>。
    let mut sb = sandbox("claude");
    common::write_file(
        &sb.home()
            .join(".claude/projects/-w-repo")
            .join(format!("{SID}.jsonl")),
        "{}\n",
    );
    let stopped = [Stopped::crew(&sb, OLD, INSTANCE, Some(SID))];
    set_stopped(&mut sb, &stopped);
    sb.run(&["revive", INSTANCE, "--report-to", REPORT_TO])
        .assert_code(0);
    let mut expected = hc_head(&sb, INSTANCE, Some(SID));
    expected.extend([
        common::fake_agent().display().to_string(),
        "--resume".to_owned(),
        SID.to_owned(),
        "--append-system-prompt".to_owned(),
        expected_system(&sb, INSTANCE),
        "--mcp-config".to_owned(),
        json!({"mcpServers": {"crew": {
            "command": crew_exe(),
            "args": ["mcp", "--staff", "fe-dev"],
            "env": {"CREW_HOME": sb.crew_home().display().to_string()},
        }}})
        .to_string(),
        "--".to_owned(),
        REVIVE_MESSAGE.to_owned(),
    ]);
    assert_eq!(hc_calls(&sb)[3], expected);

    // codex：按 cwd 和创建时间找到会话 → resume <id>，并打上 crew.session。
    let codex_tail = |sb: &Sandbox| -> Vec<String> {
        let system = expected_system(sb, INSTANCE);
        vec![
            "-c".to_owned(),
            format!(
                "developer_instructions={}",
                crew::agent::codex::toml_basic_string(&system)
            ),
            "-c".to_owned(),
            format!(
                "mcp_servers.crew.command={}",
                crew::agent::codex::toml_basic_string(&crew_exe())
            ),
            "-c".to_owned(),
            "mcp_servers.crew.args=[\"mcp\", \"--staff\", \"fe-dev\"]".to_owned(),
            "-c".to_owned(),
            format!(
                "mcp_servers.crew.env.CREW_HOME={}",
                crew::agent::codex::toml_basic_string(&sb.crew_home().display().to_string())
            ),
            "-c".to_owned(),
            "mcp_servers.crew.default_tools_approval_mode=\"approve\"".to_owned(),
            "--no-daemon".to_owned(),
            crew::agent::codex::YOLO.to_owned(),
            "--".to_owned(),
            REVIVE_MESSAGE.to_owned(),
        ]
    };
    let mut sb = sandbox("codex");
    let meta = json!({"timestamp": "2026-11-24T09:00:02.000Z", "type": "session_meta",
        "payload": {"id": CODEX_SID, "timestamp": "2026-11-24T09:00:02.000Z",
            "cwd": sb.repo().display().to_string()}});
    common::write_file(
        &sb.home()
            .join(".codex/sessions/2026/11/24")
            .join(format!("rollout-2026-11-24T17-00-02-{CODEX_SID}.jsonl")),
        &format!("{meta}\n"),
    );
    let stopped = [Stopped::crew(&sb, OLD, INSTANCE, None)];
    set_stopped(&mut sb, &stopped);
    let out = sb.run(&["revive", "--all", "--report-to", REPORT_TO]);
    out.assert_code(0);
    let mut expected = hc_head(&sb, INSTANCE, Some(CODEX_SID));
    expected.extend([
        common::fake_agent().display().to_string(),
        "resume".to_owned(),
        CODEX_SID.to_owned(),
    ]);
    expected.extend(codex_tail(&sb));
    assert_eq!(hc_calls(&sb)[3], expected);
    assert!(!out.stderr.contains("--last"), "{}", out.stderr);

    // codex 找不到会话文件 → resume --last，stderr 说明。
    let mut sb = sandbox("codex");
    let stopped = [Stopped::crew(&sb, OLD, INSTANCE, None)];
    set_stopped(&mut sb, &stopped);
    let out = sb.run(&["revive", "--all", "--report-to", REPORT_TO]);
    out.assert_code(0);
    let mut expected = hc_head(&sb, INSTANCE, None);
    expected.extend([
        common::fake_agent().display().to_string(),
        "resume".to_owned(),
        "--last".to_owned(),
    ]);
    expected.extend(codex_tail(&sb));
    assert_eq!(hc_calls(&sb)[3], expected);
    assert!(out.stderr.contains("codex resume --last"), "{}", out.stderr);
}

#[test]
fn missing_session_file_exits_1_with_hint() {
    let mut sb = sandbox("pi");
    let stopped = [Stopped::crew(&sb, OLD, INSTANCE, Some(SID))];
    set_stopped(&mut sb, &stopped);
    let out = sb.run(&["revive", "--all", "--report-to", REPORT_TO]);
    out.assert_refused_with_hint();
    assert!(out.stderr.contains("crew dispatch"), "{}", out.stderr);
    assert!(out.stderr.contains(SID), "{}", out.stderr);
    assert_eq!(hc_calls(&sb), discovery_calls(&[OLD]), "不调 run、label");
}

#[test]
fn live_same_name_skipped() {
    let mut sb = sandbox("pi");
    pi_session_file(&sb, SID);
    let stopped = [Stopped::crew(&sb, OLD, INSTANCE, Some(SID))];
    set_stopped(&mut sb, &stopped);
    sb.set_env(
        "FAKE_HC_LS_REPLY",
        json!({"terminals": [{"address": "t20", "name": INSTANCE, "state": "live"}]}).to_string(),
    );
    let out = sb.run(&["revive", "--all", "--report-to", REPORT_TO, "--json"]);
    out.assert_code(0);
    assert_eq!(out.json()["terminals"][0]["status"], "live");
    assert!(out.stderr.contains("already running"), "{}", out.stderr);
    assert!(out.stderr.contains("\nhint: "), "{}", out.stderr);
    assert_eq!(hc_calls(&sb), discovery_calls(&[OLD]));
}

#[test]
fn already_revived_ignored() {
    let mut sb = sandbox("pi");
    pi_session_file(&sb, SID);
    let mut done = Stopped::crew(&sb, OLD, INSTANCE, Some(SID));
    done.labels["crew.revived"] = "t9".into();
    set_stopped(&mut sb, &[done]);
    let out = sb.run(&["revive", "--json"]);
    out.assert_code(0);
    assert_eq!(out.json(), json!({"terminals": []}));
    let out = sb.run(&["revive"]);
    out.assert_code(0);
    assert_eq!(out.stdout, "");
    assert!(out.stderr.contains("no staff to revive"), "{}", out.stderr);
}

#[test]
fn unknown_name_exits_1_with_hint() {
    let mut sb = sandbox("pi");
    pi_session_file(&sb, SID);
    let stopped = [Stopped::crew(&sb, OLD, INSTANCE, Some(SID))];
    set_stopped(&mut sb, &stopped);
    let out = sb.run(&["revive", "nobody", "--report-to", REPORT_TO]);
    out.assert_refused_with_hint();
    assert!(out.stderr.contains("nobody"), "{}", out.stderr);
    assert!(out.stderr.contains("crew revive"), "{}", out.stderr);
    assert!(!hc_calls(&sb).iter().any(|c| c[0] == "run"));
}

#[test]
fn missing_report_to_refused() {
    let mut sb = sandbox("pi");
    pi_session_file(&sb, SID);
    let stopped = [Stopped::crew(&sb, OLD, INSTANCE, Some(SID))];
    set_stopped(&mut sb, &stopped);
    let out = sb.run(&["revive", "--all"]);
    out.assert_refused_with_hint();
    assert!(out.stderr.contains("--report-to"), "{}", out.stderr);
    assert!(!sb.hc_log().exists(), "不应调用 hc");
}

#[test]
fn revive_dry_run_prints_argv_no_start() {
    let mut sb = sandbox("pi");
    pi_session_file(&sb, SID);
    let stopped = [Stopped::crew(&sb, OLD, INSTANCE, Some(SID))];
    set_stopped(&mut sb, &stopped);
    let out = sb.run(&[
        "revive",
        "--all",
        "--dry-run",
        "--json",
        "--report-to",
        REPORT_TO,
    ]);
    out.assert_code(0);
    let entry = &out.json()["terminals"][0];
    assert_eq!(entry["status"], "ready");
    let mut argv = vec![common::fake_hc().display().to_string()];
    argv.extend(expected_pi_resume(&sb));
    assert_eq!(entry["argv"], json!(argv));
    assert_eq!(hc_calls(&sb), discovery_calls(&[OLD]), "不 run、不 label");

    // 文本模式：一行一条可复制执行的命令。
    let out = sb.run(&["revive", "--all", "--dry-run", "--report-to", REPORT_TO]);
    out.assert_code(0);
    let rest = out
        .stdout
        .strip_prefix(&format!("{} ", argv[0]))
        .expect("以 hc 路径开头");
    let printed = std::process::Command::new("sh")
        .arg("-c")
        .arg(format!("printf '%s\\0' {}", rest.trim_end_matches('\n')))
        .output()
        .unwrap();
    let parsed: Vec<String> = printed
        .stdout
        .split(|b| *b == 0)
        .filter(|p| !p.is_empty())
        .map(|p| String::from_utf8(p.to_vec()).unwrap())
        .collect();
    assert_eq!(parsed, argv[1..]);
}

/// 旧终端上 Commander / `crew accept` 打的 `crew.` label 带到新终端，排在 crew run 自己的之后、按键排序；
/// 非 `crew.` 前缀的不带。dry-run 的 argv 与真正上岗的 argv 一致。
#[test]
fn revive_carries_crew_labels_to_new_terminal() {
    let mut sb = sandbox("pi");
    pi_session_file(&sb, SID);
    let mut old = Stopped::crew(&sb, OLD, INSTANCE, Some(SID));
    for (k, v) in [
        ("crew.task", "/runs/x/task.md"),
        ("crew.report", "/runs/x/report.md"),
        ("crew.branch", "feat-x"),
        ("crew.verdict", "PASS"),
        ("crew.accepted_at", "2026-11-26T10:00:00+08:00"),
        ("other", "kept-on-old-only"),
    ] {
        old.labels[k] = v.into();
    }
    set_stopped(&mut sb, &[old]);
    let mut expected_run = expected_pi_resume(&sb);
    // 带过来的标签排在 crew 自己的之后、汇报关系之前（汇报关系是这次上岗现定的）。
    let reports_to = format!("crew.reports_to={REPORT_TO}");
    let at = expected_run.iter().position(|a| *a == reports_to).unwrap() - 1;
    let carried = [
        "crew.accepted_at=2026-11-26T10:00:00+08:00",
        "crew.branch=feat-x",
        "crew.report=/runs/x/report.md",
        "crew.task=/runs/x/task.md",
        "crew.verdict=PASS",
    ];
    for (i, label) in carried.iter().enumerate() {
        expected_run.insert(at + 2 * i, "--label".to_owned());
        expected_run.insert(at + 2 * i + 1, (*label).to_owned());
    }

    let out = sb.run(&[
        "revive",
        "--all",
        "--dry-run",
        "--json",
        "--report-to",
        REPORT_TO,
    ]);
    out.assert_code(0);
    let mut argv = vec![common::fake_hc().display().to_string()];
    argv.extend(expected_run.iter().cloned());
    assert_eq!(out.json()["terminals"][0]["argv"], json!(argv));

    std::fs::remove_file(sb.hc_log()).unwrap();
    let out = sb.run(&["revive", "--all", "--report-to", REPORT_TO, "--json"]);
    out.assert_code(0);
    assert_eq!(out.json()["terminals"][0]["status"], "started");
    let mut expected = discovery_calls(&[OLD]);
    expected.push(expected_run);
    expected.push(call(&["label", OLD, "crew.revived=t9"]));
    assert_eq!(hc_calls(&sb), expected);
}

/// cwd 现在算出的 project key 和旧终端的 `crew.project` 不同：这一条不接回，exit 1 + hint
/// （带旧终端的 `crew.task`），其余照常接回；`--json` 的 status 是 `project_changed`。
#[test]
fn project_changed_not_revived_others_are() {
    let mut sb = sandbox("pi");
    pi_session_file(&sb, SID);
    let mut moved = Stopped::crew(&sb, "t13", "fe-dev-moved", Some(SID));
    moved.labels["crew.project"] = "home-u-other_repo".into();
    moved.labels["crew.task"] = "/runs/y/task.md".into();
    let stopped = [Stopped::crew(&sb, OLD, INSTANCE, Some(SID)), moved];
    set_stopped(&mut sb, &stopped);
    let repo = sb.repo().display().to_string();
    let key = project_key(sb.repo());

    // 只列出：exit 0，stderr 说明两个 key 和下一步。
    let out = sb.run(&["revive", "--json"]);
    out.assert_code(0);
    let v = out.json();
    let moved = v["terminals"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["address"] == "t13")
        .unwrap()
        .clone();
    assert_eq!(moved["status"], "project_changed");
    assert_eq!(moved["resume"], serde_json::Value::Null);
    assert_eq!(moved["new_address"], serde_json::Value::Null);
    let error = moved["error"].as_str().unwrap();
    assert_eq!(
        error,
        format!(
            "its cwd {repo} now belongs to project {key}, but the old terminal ran in project home-u-other_repo (the directory was probably recreated after its worktree was removed), so it is not resumed there\nhint: start it in a directory of project home-u-other_repo with crew dispatch fe-dev --cwd <directory> --task /runs/y/task.md --name fe-dev-moved"
        )
    );
    let out = sb.run(&["revive"]);
    out.assert_code(0);
    assert!(out.stdout.contains("  project_changed  "), "{}", out.stdout);
    assert!(out.stderr.contains("home-u-other_repo"), "{}", out.stderr);

    // --all：另一条照常接回，这一条不 run，整体 exit 1 + hint。
    std::fs::remove_file(sb.hc_log()).unwrap();
    let out = sb.run(&["revive", "--all", "--report-to", REPORT_TO, "--json"]);
    out.assert_refused_with_hint();
    let v = out.json();
    let statuses: Vec<(&str, &str)> = v["terminals"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| {
            (
                t["address"].as_str().unwrap(),
                t["status"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(statuses, [("t13", "project_changed"), (OLD, "started")]);
    assert!(out.stderr.contains("fe-dev-moved"), "{}", out.stderr);
    let mut expected = discovery_calls(&[OLD, "t13"]);
    expected.push(expected_pi_resume(&sb));
    expected.push(call(&["label", OLD, "crew.revived=t9"]));
    assert_eq!(hc_calls(&sb), expected);
}

#[test]
fn other_home_terminals_not_listed_or_revived() {
    let mut sb = sandbox("pi");
    pi_session_file(&sb, SID);
    let other_home = sb.root().join("other-crew-home");
    let env_argv = |home: &std::path::Path, staff: &str| {
        vec![
            "/usr/bin/env".to_owned(),
            format!("CREW_HOME={}", home.display()),
            format!("CREW_STAFF={staff}"),
            "/n/pi".to_owned(),
        ]
    };
    let mut mine = Stopped::crew(&sb, OLD, INSTANCE, Some(SID));
    mine.argv = env_argv(sb.crew_home(), "fe-dev");
    // 同名员工 fe-dev，但 env 包装里是另一个 home：最容易接错的情形。
    let mut theirs = Stopped::crew(&sb, "t14", "fe-dev-elsewhere", Some(SID));
    theirs.argv = env_argv(&other_home, "fe-dev");
    // 没有 CREW_HOME（hc connect 启动的），员工在本 home 不存在。
    let mut stranger = Stopped::crew(&sb, "t15", "be-x", Some(SID));
    stranger.labels["crew.staff"] = "be-dev".into();
    stranger.argv = vec!["/n/pi".to_owned()];
    set_stopped(&mut sb, &[mine, theirs, stranger]);
    let discovery = discovery_calls(&[OLD, "t14", "t15"]);
    let repo = sb.repo().display().to_string();

    let out = sb.run(&["revive"]);
    out.assert_code(0);
    assert_eq!(
        out.stdout,
        format!("{OLD}  {INSTANCE}  fe-dev  pi  ready  {repo}\n")
    );
    assert_eq!(hc_calls(&sb), discovery);

    let out = sb.run(&["revive", "--json"]);
    out.assert_code(0);
    assert_eq!(
        out.json(),
        json!({"terminals": [{"address": OLD, "instance": INSTANCE, "staff": "fe-dev",
            "agent": "pi", "cwd": repo, "session": SID, "resume": "id", "status": "ready",
            "new_address": null, "error": null}]})
    );

    let _ = std::fs::remove_file(sb.hc_log());
    let out = sb.run(&["revive", "fe-dev-elsewhere", "--report-to", REPORT_TO]);
    out.assert_refused_with_hint();
    assert_eq!(
        out.stderr,
        format!(
            "crew: fe-dev-elsewhere (t14) is a terminal of staff fe-dev in crew home {}, not in {}\nhint: revive it from its own home: CREW_HOME={} crew revive fe-dev-elsewhere\n",
            other_home.display(),
            sb.crew_home().display(),
            other_home.display()
        )
    );
    assert_eq!(hc_calls(&sb), discovery, "不 run、不 label");

    let out = sb.run(&["revive", "t15", "--report-to", REPORT_TO]);
    out.assert_refused_with_hint();
    assert_eq!(
        out.stderr,
        format!(
            "crew: t15 (t15) is a terminal of staff be-dev, who does not exist in crew home {}; it belongs to another crew home\nhint: revive it from the crew home that has staff be-dev: CREW_HOME=<that home> crew revive t15\n",
            sb.crew_home().display()
        )
    );

    let _ = std::fs::remove_file(sb.hc_log());
    let out = sb.run(&["revive", "--all", "--report-to", REPORT_TO, "--json"]);
    out.assert_code(0);
    let v = out.json();
    assert_eq!(v["terminals"].as_array().unwrap().len(), 1);
    assert_eq!(v["terminals"][0]["status"], "started");
    let mut expected = discovery;
    expected.push(expected_pi_resume(&sb));
    expected.push(call(&["label", OLD, "crew.revived=t9"]));
    assert_eq!(hc_calls(&sb), expected, "只接回本 home 的");
}

/// revive 沿用旧终端的 `crew.reports_to`（PLAN §4.33.2）：它指向的实例还在岗就照旧，不在了退回
/// 运行 revive 的终端；`--report-to` 优先于两者。doing、对接人照旧带过去。
#[test]
fn revive_keeps_the_old_report_target_while_it_is_on_duty() {
    for (live_senior, flag, expected) in [
        (true, None, "senior-x"),
        (false, None, "t-boss"),
        (true, Some("t-boss"), "t-boss"),
    ] {
        let mut sb = sandbox("pi");
        pi_session_file(&sb, SID);
        let mut old = Stopped::crew(&sb, OLD, INSTANCE, Some(SID));
        old.labels["crew.reports_to"] = "senior-x".into();
        old.labels["crew.doing"] = "build the page".into();
        old.labels["crew.liaison"] = "ux-x".into();
        set_stopped(&mut sb, &[old]);
        let mut live = vec![json!({"address": "t1", "name": "t-boss", "state": "live"})];
        if live_senior {
            live.push(json!({"address": "t7", "name": "senior-x", "state": "live"}));
        }
        sb.set_env("FAKE_HC_LS_REPLY", json!({ "terminals": live }).to_string());
        sb.set_env("HC_TERMINAL_ID", "t1");
        let mut args = vec!["revive", "--all", "--dry-run", "--json"];
        if let Some(flag) = flag {
            args.extend(["--report-to", flag]);
        }
        let out = sb.run(&args);
        out.assert_code(0);
        let argv: Vec<String> =
            serde_json::from_value(out.json()["terminals"][0]["argv"].clone()).unwrap();
        let end = argv.iter().position(|a| a == "--").unwrap();
        let labels: Vec<&str> = argv[..end]
            .windows(2)
            .filter(|w| w[0] == "--label")
            .map(|w| w[1].as_str())
            .filter(|l| {
                l.starts_with("crew.reports_to=")
                    || l.starts_with("crew.doing=")
                    || l.starts_with("crew.liaison=")
            })
            .collect();
        assert_eq!(
            labels,
            [
                "crew.doing=build the page",
                "crew.liaison=ux-x",
                &format!("crew.reports_to={expected}"),
            ],
            "{live_senior} {flag:?}"
        );
    }
}

/// 旧终端汇报给 `^commander`：本项目的 Commander 来 revive 时沿用；别人来 revive 时换成它自己（PLAN §4.33）。
#[test]
fn revive_keeps_the_commander_symbol_only_for_the_projects_commander() {
    for (caller_is_commander, expected) in [(true, "^commander"), (false, "t-boss")] {
        let mut sb = sandbox("pi");
        sb.add_staff(
            "boss",
            "name = \"boss\"\nrole = \"commander\"\nagent = \"pi\"\nscope = \"global\"\n",
        );
        pi_session_file(&sb, SID);
        let mut old = Stopped::crew(&sb, OLD, INSTANCE, Some(SID));
        old.labels["crew.reports_to"] = "^commander".into();
        set_stopped(&mut sb, &[old]);
        let staff = if caller_is_commander {
            "boss"
        } else {
            "fe-dev"
        };
        let caller = json!({"address": "t1", "labels": {
            "crew": "1", "crew.staff": staff, "crew.project": project_key(sb.repo())}});
        std::fs::write(get_dir(&sb).join("t1.json"), caller.to_string()).unwrap();
        sb.set_env("HC_TERMINAL_ID", "t1");
        let out = sb.run(&["revive", "--all", "--dry-run", "--json"]);
        if !caller_is_commander {
            // fe-dev 的员工会话里 revive 被拒（CLI 只读）；换成不在任何员工终端里、显式给 --report-to。
            out.assert_code(1);
            sb.set_env("HC_TERMINAL_ID", "");
            let out = sb.run(&[
                "revive",
                "--all",
                "--dry-run",
                "--json",
                "--report-to",
                REPORT_TO,
            ]);
            out.assert_code(0);
            assert!(
                argv_of(&out).contains(&format!("crew.reports_to={expected}")),
                "{}",
                out.stdout
            );
            continue;
        }
        out.assert_code(0);
        assert!(
            argv_of(&out).contains(&format!("crew.reports_to={expected}")),
            "{}",
            out.stdout
        );
    }
}

fn argv_of(out: &common::RunOutput) -> Vec<String> {
    serde_json::from_value(out.json()["terminals"][0]["argv"].clone()).unwrap()
}
