//! `crew run` 的集成测试：假 hc 用 NUL 分隔记录 argv（PLAN §5.3），断言完整 argv。
//! 期望的系统提示与首条消息由库函数独立算出，再和 crew 实际交给 hc 的逐字比较。

mod common;

use common::Sandbox;
use crew::agent::codex::toml_basic_string;
use crew::memory::Memory;
use crew::project::{Project, project_key};
use crew::prompt::{self, Input, Vars};
use std::path::PathBuf;

const PROFILE_MD: &str = "# 前端工程师\n\n负责页面。\n";
const TASK: &str = "# 任务\n\n- 做 A\n";
const REPORT_TO: &str = "t-boss";

fn sandbox(agent: &str) -> Sandbox {
    let mut sb = Sandbox::new();
    sb.add_staff(
        "fe-dev",
        &format!(
            "name = \"fe-dev\"\ntitle = \"前端工程师\"\nagent = \"{agent}\"\nscope = \"global\"\n"
        ),
    );
    sb.write_crew_file("staff/fe-dev/PROFILE.md", PROFILE_MD);
    std::fs::write(task_path(&sb), TASK).unwrap();
    let var = match agent {
        "pi" => "CREW_PI",
        "claude" => "CREW_CLAUDE",
        _ => "CREW_CODEX",
    };
    sb.set_env(var, fake_agent());
    sb
}

fn fake_agent() -> PathBuf {
    common::fake_agent()
}

fn task_path(sb: &Sandbox) -> PathBuf {
    sb.root().join("task.md")
}

fn run_args(sb: &Sandbox) -> Vec<String> {
    vec![
        "run".to_owned(),
        "fe-dev".to_owned(),
        "--task".to_owned(),
        task_path(sb).display().to_string(),
        "--report-to".to_owned(),
        REPORT_TO.to_owned(),
    ]
}

fn crew(sb: &Sandbox, extra: &[&str]) -> common::RunOutput {
    let mut args = run_args(sb);
    args.extend(extra.iter().map(|s| (*s).to_owned()));
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    sb.run(&refs)
}

/// 假 hc 的调用记录：每次调用一个 argv。
fn hc_calls(sb: &Sandbox) -> Vec<Vec<String>> {
    let raw = std::fs::read(sb.hc_log()).expect("假 hc 应被调用过");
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

/// crew 自身的规范化绝对路径（规程里的 `{crew}`、MCP 注册的 command）。
fn crew_exe() -> String {
    common::canonical(&common::crew_bin()).display().to_string()
}

/// 用库函数独立算出期望的系统提示（无记忆、无交接）。
fn expected_system(sb: &Sandbox, instance: &str) -> String {
    system_for(sb, instance, false)
}

fn system_for(sb: &Sandbox, instance: &str, interactive: bool) -> String {
    let crew_exe = common::canonical(&common::crew_bin());
    let project = Project::new(sb.repo(), sb.repo());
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
        memory: &Memory::default(),
        today: chrono_today(),
        project: &project,
        handoff: None,
        interactive,
    })
    .unwrap()
}

fn chrono_today() -> chrono::NaiveDate {
    crew::memory::today()
}

fn expected_first_message(sb: &Sandbox) -> String {
    prompt::first_message(&task_path(sb), TASK).unwrap()
}

/// `hc run` 的参数头（到 `--` 为止）加 env 包装的公共部分。
fn hc_head(sb: &Sandbox, instance: &str) -> Vec<String> {
    let repo = sb.repo().display().to_string();
    vec![
        "run".into(),
        "--bg".into(),
        "--json".into(),
        "--name".into(),
        instance.into(),
        "--cwd".into(),
        repo,
        "--label".into(),
        "crew=1".into(),
        "--label".into(),
        "crew.staff=fe-dev".into(),
        "--label".into(),
        format!("crew.project={}", project_key(sb.repo())),
        "--".into(),
        "/usr/bin/env".into(),
        format!("PATH={}", std::env::var("PATH").unwrap()),
        format!("CREW_HOME={}", sb.crew_home().display()),
        "CREW_STAFF=fe-dev".into(),
    ]
}

fn expected_pi(sb: &Sandbox, instance: &str) -> Vec<String> {
    let mut argv = hc_head(sb, instance);
    argv.extend([
        "PI_PROGRAM_STATUS=1".to_owned(),
        fake_agent().display().to_string(),
        "--append-system-prompt".to_owned(),
        expected_system(sb, instance),
        "--".to_owned(),
        expected_first_message(sb),
    ]);
    argv
}

fn ls_call() -> Vec<String> {
    vec!["ls".to_owned(), "--json".to_owned()]
}

#[test]
fn pi_argv_through_fake_hc() {
    let sb = sandbox("pi");
    let out = crew(&sb, &[]);
    out.assert_code(0);
    assert_eq!(out.stdout, "t9\tfe-dev-repo\n");
    assert_eq!(hc_calls(&sb), [ls_call(), expected_pi(&sb, "fe-dev-repo")]);
}

#[test]
fn claude_argv() {
    let sb = sandbox("claude");
    sb.write_crew_file("staff/fe-dev/skills/alpha/SKILL.md", "# alpha\n");
    crew(&sb, &[]).assert_code(0);

    let plugin = sb
        .crew_home()
        .join("cache")
        .join("claude-plugin")
        .join("fe-dev");
    let mut expected = hc_head(&sb, "fe-dev-repo");
    expected.extend([
        fake_agent().display().to_string(),
        "--append-system-prompt".to_owned(),
        expected_system(&sb, "fe-dev-repo"),
        "--plugin-dir".to_owned(),
        plugin.display().to_string(),
        "--mcp-config".to_owned(),
        serde_json::json!({"mcpServers": {"crew": {
            "command": crew_exe(),
            "args": ["mcp", "--staff", "fe-dev"],
            "env": {"CREW_HOME": sb.crew_home().display().to_string()},
        }}})
        .to_string(),
        "--".to_owned(),
        expected_first_message(&sb),
    ]);
    assert_eq!(hc_calls(&sb), [ls_call(), expected]);
    assert!(plugin.join(".claude-plugin/plugin.json").is_file());
    let source = sb.crew_home().join("staff/fe-dev/skills/alpha");
    if cfg!(windows) {
        // 原生 Windows 上复制目录而不是建软链（PLAN §4.11 第 3 项）。
        assert_eq!(
            std::fs::read(plugin.join("skills/alpha/SKILL.md")).unwrap(),
            std::fs::read(source.join("SKILL.md")).unwrap()
        );
    } else {
        assert_eq!(
            std::fs::read_link(plugin.join("skills/alpha")).unwrap(),
            source
        );
    }
}

#[test]
fn codex_argv() {
    let sb = sandbox("codex");
    crew(&sb, &[]).assert_code(0);
    let mut expected = hc_head(&sb, "fe-dev-repo");
    expected.extend([
        fake_agent().display().to_string(),
        "-c".to_owned(),
        format!(
            "developer_instructions={}",
            toml_basic_string(&expected_system(&sb, "fe-dev-repo"))
        ),
        "-c".to_owned(),
        format!(
            "mcp_servers.crew.command={}",
            toml_basic_string(&crew_exe())
        ),
        "-c".to_owned(),
        "mcp_servers.crew.args=[\"mcp\", \"--staff\", \"fe-dev\"]".to_owned(),
        "-c".to_owned(),
        format!(
            "mcp_servers.crew.env.CREW_HOME={}",
            toml_basic_string(&sb.crew_home().display().to_string())
        ),
        "-c".to_owned(),
        "mcp_servers.crew.default_tools_approval_mode=\"approve\"".to_owned(),
        "--no-daemon".to_owned(),
        "--".to_owned(),
        expected_first_message(&sb),
    ]);
    assert_eq!(hc_calls(&sb), [ls_call(), expected]);
}

#[test]
fn name_dedup_against_live() {
    let mut sb = sandbox("pi");
    sb.set_env(
        "FAKE_HC_LS_REPLY",
        r#"{"terminals":[{"name":"fe-dev-repo","address":"t3"},{"name":"other"}]}"#,
    );
    let out = crew(&sb, &["--json"]);
    out.assert_code(0);
    assert_eq!(out.json()["instance"], "fe-dev-repo-2");
    let calls = hc_calls(&sb);
    assert_eq!(calls, [ls_call(), expected_pi(&sb, "fe-dev-repo-2")]);
    // 系统提示里的实例名也是去重后的名字。
    assert!(calls[1].iter().any(|a| a.contains("实例 `fe-dev-repo-2`")));

    // 显式 --name 撞名时拒绝，不自动改名。
    let out = crew(&sb, &["--name", "fe-dev-repo"]);
    out.assert_refused_with_hint();
    assert_eq!(hc_calls(&sb).len(), 3, "只多了一次 ls，没有 run");
}

#[test]
fn unavailable_staff_refused_no_hc_call() {
    let sb = Sandbox::new();
    sb.add_staff(
        "fe-dev",
        &format!(
            "name = \"fe-dev\"\nagent = \"pi\"\nscope = \"project\"\nprojects = [{}]\n",
            common::toml_str(common::ELSEWHERE)
        ),
    );
    std::fs::write(task_path(&sb), TASK).unwrap();
    let out = crew(&sb, &[]);
    out.assert_refused_with_hint();
    assert!(out.stderr.contains("不可用"), "{}", out.stderr);
    assert!(!sb.hc_log().exists(), "不应调用 hc");
}

#[test]
fn missing_report_to_refused() {
    let sb = sandbox("pi");
    let task = task_path(&sb).display().to_string();
    let out = sb.run(&["run", "fe-dev", "--task", &task]);
    out.assert_refused_with_hint();
    assert!(out.stderr.contains("--report-to"), "{}", out.stderr);
    assert!(!sb.hc_log().exists(), "不应调用 hc");
}

#[test]
fn over_cap_refused() {
    let sb = sandbox("pi");
    sb.write_crew_file(
        "staff/fe-dev/PROFILE.md",
        &"字".repeat(prompt::PROFILE_MAX_CHARS + 1),
    );
    let out = crew(&sb, &[]);
    out.assert_refused_with_hint();
    assert!(out.stderr.contains("「你的档案」"), "{}", out.stderr);
    assert!(!sb.hc_log().exists(), "不应调用 hc");
}

#[test]
fn dry_run_prints_argv_no_hc_call() {
    let sb = sandbox("pi");
    let out = crew(&sb, &["--dry-run", "--json"]);
    out.assert_code(0);
    let argv: Vec<String> = serde_json::from_value(out.json()).unwrap();
    let mut expected = vec![common::fake_hc().display().to_string()];
    expected.extend(expected_pi(&sb, "fe-dev-repo"));
    assert_eq!(argv, expected);
    assert!(!sb.hc_log().exists(), "--dry-run 不应调用 hc（包括 ls）");

    // 原生 Windows 上文本模式的形状由 W1c 定（PLAN §4.11 第 2 项），这里只验 unix。
    if cfg!(windows) {
        return;
    }
    // 文本模式：一条可直接复制执行的 shell 命令（含换行的参数在单引号里跨行）。
    // 把开头的 hc 换成 printf 交给 sh 执行，按 NUL 切开后必须逐字等于期望的 argv。
    let out = crew(&sb, &["--dry-run"]);
    out.assert_code(0);
    let rest = out
        .stdout
        .strip_prefix(&format!("{} ", expected[0]))
        .expect("以 hc 路径开头");
    let script = format!("printf '%s\\0' {}", rest.trim_end_matches('\n'));
    let printed = std::process::Command::new("sh")
        .arg("-c")
        .arg(&script)
        .output()
        .unwrap();
    assert!(printed.status.success());
    let parsed: Vec<String> = printed
        .stdout
        .split(|b| *b == 0)
        .filter(|p| !p.is_empty())
        .map(|p| String::from_utf8(p.to_vec()).unwrap())
        .collect();
    assert_eq!(parsed, expected[1..]);
    assert!(!sb.hc_log().exists());
}

#[test]
fn json_output_shape() {
    let sb = sandbox("pi");
    let out = crew(&sb, &["--json"]);
    out.assert_code(0);
    let v = out.json();
    let mut keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort();
    assert_eq!(
        keys,
        [
            "address",
            "cwd",
            "instance",
            "project_key",
            "prompt_bytes",
            "sent",
            "staff"
        ]
    );
    assert_eq!(v["staff"], "fe-dev");
    assert_eq!(v["instance"], "fe-dev-repo");
    assert_eq!(v["address"], "t9");
    assert_eq!(v["project_key"], project_key(sb.repo()));
    assert_eq!(v["cwd"], sb.repo().display().to_string());
    assert_eq!(v["sent"], serde_json::Value::Null);
    assert_eq!(v["prompt_bytes"], expected_system(&sb, "fe-dev-repo").len());
}

#[test]
fn sent_false_warns_stderr() {
    let mut sb = sandbox("pi");
    sb.set_env(
        "FAKE_HC_RUN_REPLY",
        r#"{"address":"t5","name":"fe-dev-repo","state":"live","first_message":{"sent":false,"reason":"not_ready"}}"#,
    );
    let out = crew(&sb, &["--json"]);
    out.assert_code(0);
    assert_eq!(out.json()["sent"], false);
    assert!(out.stderr.contains("hc read t5"), "{}", out.stderr);
    assert!(out.stderr.contains("不要盲目重发"), "{}", out.stderr);

    // sent 为 null（套了 env 包装时的常态）不警告。
    sb.set_env(
        "FAKE_HC_RUN_REPLY",
        r#"{"address":"t6","name":"x","state":"live"}"#,
    );
    let out = crew(&sb, &[]);
    out.assert_code(0);
    assert!(!out.stderr.contains("hc read"), "{}", out.stderr);
}

#[test]
fn forbidden_args_refused_no_hc_call() {
    let sb = Sandbox::new();
    sb.add_staff(
        "fe-dev",
        "name = \"fe-dev\"\nagent = \"pi\"\nscope = \"global\"\nargs = [\"--model=x\"]\n",
    );
    std::fs::write(task_path(&sb), TASK).unwrap();
    let out = crew(&sb, &[]);
    out.assert_refused_with_hint();
    assert!(out.stderr.contains("--model"), "{}", out.stderr);
    assert!(!sb.hc_log().exists(), "不应调用 hc");
}

#[test]
fn missing_agent_binary_exit3_no_hc_call() {
    let mut sb = sandbox("pi");
    sb.set_env("CREW_PI", "/definitely/not/here/pi");
    let out = crew(&sb, &[]);
    out.assert_code(3);
    assert!(out.stderr.contains("提示："), "{}", out.stderr);
    assert!(!sb.hc_log().exists(), "不应调用 hc");
}

#[test]
fn worktree_cwd_shares_project_key() {
    let sb = sandbox("pi");
    sb.commit_all("init");
    let wt = sb.add_worktree("feat");
    let out = crew(&sb, &["--cwd", wt.to_str().unwrap(), "--json"]);
    out.assert_code(0);
    let v = out.json();
    assert_eq!(v["project_key"], project_key(sb.repo()));
    assert_eq!(v["cwd"], wt.display().to_string());
    let run = &hc_calls(&sb)[1];
    assert_eq!(run[6], wt.display().to_string(), "--cwd 是 worktree 本身");
}

/// 前台交互模式里 crew exec 成的完整 argv（pi，无 model、无 skill）。
fn expected_interactive_pi(sb: &Sandbox) -> Vec<String> {
    vec![
        "/usr/bin/env".into(),
        format!("PATH={}", std::env::var("PATH").unwrap()),
        format!("CREW_HOME={}", sb.crew_home().display()),
        "CREW_STAFF=fe-dev".into(),
        "PI_PROGRAM_STATUS=1".into(),
        fake_agent().display().to_string(),
        "--append-system-prompt".into(),
        system_for(sb, "fe-dev-repo", true),
    ]
}

/// 假 agent 的日志位置：crew 注入的 CREW_HOME 的上一级（见 fixtures/fake_agent.rs）。
fn agent_log(sb: &Sandbox) -> PathBuf {
    sb.crew_home().parent().unwrap().join("fake-agent.log")
}

fn agent_argv(sb: &Sandbox) -> Vec<String> {
    std::fs::read(agent_log(sb))
        .expect("假 agent 应被启动过")
        .split(|b| *b == 0)
        .filter(|p| !p.is_empty())
        .map(|p| String::from_utf8(p.to_vec()).unwrap())
        .collect()
}

fn interactive_sandbox() -> Sandbox {
    let mut sb = sandbox("pi");
    sb.set_env("FAKE_AGENT_NO_WAIT", "1");
    // 在 hc 终端里前台启动时，HC_TERMINAL_ID 是员工自己的终端，不能拿来当回报地址。
    sb.set_env("HC_TERMINAL_ID", "t-self");
    sb
}

#[test]
fn interactive_execs_agent_without_message() {
    let sb = interactive_sandbox();
    let out = sb.run(&["run", "fe-dev"]);
    out.assert_code(0);
    assert_eq!(
        out.stdout, "",
        "交互模式的 stdout 属于 agent，crew 不写结果"
    );
    assert_eq!(agent_argv(&sb), expected_interactive_pi(&sb)[6..]);
    let cwd = std::fs::read_to_string(agent_log(&sb).with_extension("log.cwd")).unwrap();
    assert_eq!(
        cwd.trim_end(),
        common::canonical(sb.repo()).display().to_string()
    );
    let env = std::fs::read_to_string(agent_log(&sb).with_extension("log.env")).unwrap();
    assert!(env.lines().any(|l| l == "CREW_STAFF=fe-dev"), "{env}");
    let system = system_for(&sb, "fe-dev-repo", true);
    assert!(system.contains("## 本次会话"), "{system}");
    assert!(!system.contains("t-self"), "{system}");
    assert!(!sb.hc_log().exists(), "交互模式不应调用 hc");
}

/// 原生 Windows 上前台交互是 spawn + wait（没有 exec），crew 要透传 agent 的退出码（PLAN §4.11 第 1 项）。
#[cfg(windows)]
#[test]
fn windows_foreground_passes_exit_code() {
    let mut sb = interactive_sandbox();
    sb.set_env("FAKE_AGENT_EXIT", "7");
    let out = sb.run(&["run", "fe-dev"]);
    out.assert_code(7);
    assert!(agent_log(&sb).is_file(), "假 agent 应被启动");
    assert!(!sb.hc_log().exists(), "交互模式不应调用 hc");
}

#[test]
fn interactive_dry_run_prints_exec_argv() {
    let sb = interactive_sandbox();
    let out = sb.run(&["run", "fe-dev", "--dry-run", "--json"]);
    out.assert_code(0);
    let argv: Vec<String> = serde_json::from_value(out.json()).unwrap();
    assert_eq!(argv, expected_interactive_pi(&sb));
    assert!(!sb.hc_log().exists());
    assert!(!agent_log(&sb).exists(), "--dry-run 不应启动 agent");
}

#[test]
fn interactive_rejects_report_to_and_name() {
    let sb = interactive_sandbox();
    for extra in [["--report-to", "t-boss"], ["--name", "fe-x"]] {
        let mut args = vec!["run", "fe-dev"];
        args.extend(extra);
        let out = sb.run(&args);
        out.assert_code(2);
        assert!(out.stderr.contains("提示："), "{}", out.stderr);
        assert!(out.stderr.contains("--task"), "{}", out.stderr);
    }
    assert!(!agent_log(&sb).exists());
    assert!(!sb.hc_log().exists());
}

#[test]
fn interactive_json_requires_dry_run() {
    let sb = interactive_sandbox();
    let out = sb.run(&["run", "fe-dev", "--json"]);
    out.assert_code(2);
    assert!(out.stderr.contains("--dry-run"), "{}", out.stderr);
    assert!(!agent_log(&sb).exists());
}

#[test]
fn interactive_unavailable_staff_refused() {
    let mut sb = Sandbox::new();
    sb.add_staff(
        "fe-dev",
        &format!(
            "name = \"fe-dev\"\nagent = \"pi\"\nscope = \"project\"\nprojects = [{}]\n",
            common::toml_str(common::ELSEWHERE)
        ),
    );
    sb.set_env("CREW_PI", fake_agent());
    sb.set_env("FAKE_AGENT_NO_WAIT", "1");
    let out = sb.run(&["run", "fe-dev"]);
    out.assert_refused_with_hint();
    assert!(out.stderr.contains("不可用"), "{}", out.stderr);
    assert!(!agent_log(&sb).exists());
}

#[test]
fn extra_mcp_pi_extension() {
    let sb = sandbox("pi");
    sb.add_staff(
        "fe-dev",
        "name = \"fe-dev\"\ntitle = \"前端工程师\"\nagent = \"pi\"\nscope = \"global\"\nmcp = [\"kanzo\"]\n",
    );
    sb.write_crew_file(
        "config.toml",
        "[mcp.kanzo]\ncommand = \"/opt/kanzo\"\nargs = [\"mcp\"]\n\n[mcp.unused]\ncommand = \"/opt/unused\"\n",
    );
    sb.write_crew_file(
        "staff/fe-dev/mcp.toml",
        "[mcp.notes]\nurl = \"https://n.example/mcp\"\n",
    );
    let out = crew(&sb, &["--dry-run", "--json"]);
    out.assert_code(0);
    let argv: Vec<String> = serde_json::from_value(out.json()).unwrap();
    let ext = sb
        .crew_home()
        .join("cache")
        .join("pi-extension")
        .join("fe-dev.js");
    let mut expected = vec![common::fake_hc().display().to_string()];
    let mut pi = expected_pi(&sb, "fe-dev-repo");
    // 固定 skill 改为追加式后不再有 --no-skills；`-e` 排在 agent 参数末尾、首条消息之前，
    // 也就是 hc 层 `--` 之后那个 `--`（取最后一个）。
    let at = pi.iter().rposition(|a| a == "--").unwrap();
    pi.splice(at..at, ["-e".to_owned(), ext.display().to_string()]);
    expected.extend(pi);
    assert_eq!(argv, expected);
    // 私有的 notes 自动带上，引用的 kanzo 来自共享池，没引用的 unused 不出现。
    assert_eq!(
        std::fs::read_to_string(&ext).unwrap(),
        "// crew 为员工 fe-dev 生成的额外 MCP 扩展：每次上岗重写，不要手改。\n\
         export default function (pi) {\n  \
         pi.registerMcpServer(\"notes\", {\"url\":\"https://n.example/mcp\"});\n  \
         pi.registerMcpServer(\"kanzo\", {\"command\":\"/opt/kanzo\",\"args\":[\"mcp\"]});\n\
         }\n"
    );
    assert!(!sb.hc_log().exists());
}

#[test]
fn unknown_mcp_refused_no_hc_call() {
    let sb = sandbox("pi");
    sb.add_staff(
        "fe-dev",
        "name = \"fe-dev\"\nagent = \"pi\"\nscope = \"global\"\nmcp = [\"ghost\"]\n",
    );
    let out = crew(&sb, &[]);
    out.assert_refused_with_hint();
    assert!(out.stderr.contains("\"ghost\""), "{}", out.stderr);
    assert!(out.stderr.contains("[mcp.ghost]"), "{}", out.stderr);
    assert!(!sb.hc_log().exists(), "不应调用 hc");
}

#[test]
fn codex_skill_outside_native_roots_refused() {
    // skill 能解析到（config.toml 的 skill_paths），但不在 codex 自己扫描的目录里。
    let sb = sandbox("codex");
    sb.add_staff(
        "fe-dev",
        "name = \"fe-dev\"\nagent = \"codex\"\nscope = \"global\"\nskills = [\"alpha\"]\n",
    );
    let skills = sb.root().join("skills");
    sb.write_crew_file(
        "config.toml",
        &format!("skill_paths = [{}]\n", common::toml_str(skills.display())),
    );
    std::fs::create_dir_all(skills.join("alpha")).unwrap();
    std::fs::write(skills.join("alpha/SKILL.md"), "# alpha\n").unwrap();
    let out = crew(&sb, &[]);
    out.assert_refused_with_hint();
    assert!(out.stderr.contains("alpha"), "{}", out.stderr);
    assert!(out.stderr.contains(".agents/skills"), "{}", out.stderr);
    assert!(!sb.hc_log().exists(), "不应调用 hc");
}
