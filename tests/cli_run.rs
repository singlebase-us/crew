//! `crew run` 的集成测试：假 hc 用 NUL 分隔记录 argv（PLAN §5.3），断言完整 argv。
//! 期望的系统提示与首条消息由库函数独立算出，再和 crew 实际交给 hc 的逐字比较。

mod common;

use common::Sandbox;
use crew::agent::codex::toml_basic_string;
use crew::infra::project::{Project, project_key};
use crew::launch::prompt::{self, Input, PartVars, Parts, Vars};
use crew::launch::promptfile::FileName;
use crew::memory::Memory;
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
    // `--report-to` 必须是在岗的终端（PLAN §4.33）。
    sb.set_env("FAKE_HC_LS_REPLY", LIVE_BOSS);
    sb
}

const LIVE_BOSS: &str = r#"{"terminals":[{"address":"t1","name":"t-boss","state":"live"}]}"#;

fn fake_agent() -> PathBuf {
    common::fake_agent()
}

fn task_path(sb: &Sandbox) -> PathBuf {
    sb.root().join("task.md")
}

fn run_args(sb: &Sandbox) -> Vec<String> {
    vec![
        "dispatch".to_owned(),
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

/// 假 hc 的原始调用记录：每次调用一个 argv（`connect` 时后接每行请求）。
fn raw_hc_calls(sb: &Sandbox) -> Vec<Vec<String>> {
    calls_of(&std::fs::read(sb.hc_log()).expect("假 hc 应被调用过"))
}

/// 把假 hc 日志（或它的快照）的字节拆成一次次调用。
fn calls_of(raw: &[u8]) -> Vec<Vec<String>> {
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

/// 假 hc 的调用记录：每次调用一个 argv。原生 Windows 上派活走 `hc connect`（PLAN §4.11
/// 第 2 项），先严格换回等价的 `hc run` argv，共用测试的期望值在两个平台上相同。
fn hc_calls(sb: &Sandbox) -> Vec<Vec<String>> {
    raw_hc_calls(sb)
        .into_iter()
        .map(|call| {
            if !cfg!(windows) {
                return call;
            }
            match call.first().map(String::as_str) {
                Some("connect") => common::connect::call_argv(&call),
                Some("run") => panic!("原生 Windows 派活不应走 hc run：{call:?}"),
                _ => call,
            }
        })
        .collect()
}

/// `--dry-run --json` 的派活 argv：原生 Windows 上是 connect 形状，同样换回 `hc run` argv。
fn dry_run_argv(out: &common::RunOutput) -> Vec<String> {
    if cfg!(windows) {
        common::connect::dry_run_argv(&out.json())
    } else {
        serde_json::from_value(out.json()).unwrap()
    }
}

/// crew 自身的规范化绝对路径（规程里的 `{crew}`、MCP 注册的 command）。
fn crew_exe() -> String {
    common::canonical(&common::crew_bin()).display().to_string()
}

/// pi 每次上岗都带的 MCP 扩展文件（DESIGN 第 22 条：crew 服务器按会话注册）。
fn pi_extension(sb: &Sandbox) -> String {
    sb.crew_home()
        .join("cache")
        .join("pi-extension")
        .join("fe-dev.js")
        .display()
        .to_string()
}

/// 用库函数独立算出期望的系统提示（无记忆）。
fn expected_system(sb: &Sandbox, instance: &str) -> String {
    system_for(sb, instance, false)
}

/// 沙箱里 fe-dev 的配置：期望的「关于你」段也从这份现算（DESIGN 第 30 条）。
fn sandbox_profile(sb: &Sandbox) -> crew::staff::profile::Profile {
    let text = std::fs::read_to_string(sb.crew_home().join("staff/fe-dev/profile.toml")).unwrap();
    crew::staff::profile::Profile::parse(&text).unwrap()
}

fn system_for(sb: &Sandbox, instance: &str, interactive: bool) -> String {
    let crew_exe = common::canonical(&common::crew_bin());
    let project = Project::new(sb.repo(), sb.repo());
    let profile = sandbox_profile(sb);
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
        today: chrono_today(),
        project: &project,
        interactive,
    })
    .unwrap()
}

/// pi、claude 的系统提示参数值。unix 上是原文；原生 Windows 上是提示文件路径（PLAN §3.6），
/// 同时断言文件内容与期望的系统提示逐字节相同。
fn prompt_arg(sb: &Sandbox, instance: &str, interactive: bool) -> String {
    prompt_arg_for(sb, instance, &system_for(sb, instance, interactive))
}

/// 同 [`prompt_arg`]，系统提示由调用方给出。
fn prompt_arg_for(sb: &Sandbox, instance: &str, system: &str) -> String {
    if cfg!(windows) {
        windows_prompt_path(sb, instance, system)
    } else {
        system.to_owned()
    }
}

/// Commander 的期望系统提示：没有「成员规程」和「本次会话」，只有档案、记忆
/// （PLAN §4.20 第三步）；交互与否结果相同。
fn commander_system_prompt(sb: &Sandbox) -> String {
    let crew_exe = common::canonical(&common::crew_bin());
    let project = Project::new(sb.repo(), sb.repo());
    // 「关于你」段由 crew 从 profile.toml 现算，所以期望也用沙箱里那份配置。
    let profile = sandbox_profile(sb);
    prompt::system_prompt_parts(&Parts {
        protocol: None,
        vars: PartVars {
            staff: "fe-dev",
            title: "前端工程师",
            instance: "fe-dev-repo",
            project_root: Some(sb.repo()),
            report_to: REPORT_TO,
            crew: &crew_exe,
        },
        profile_md: PROFILE_MD,
        profile: Some(&profile),
        memory: &Memory::default(),
        today: chrono_today(),
        project: Some(&project),
        interactive: false,
    })
    .unwrap()
}

/// claude 的系统提示参数名（原生 Windows 上读文件）。
fn claude_prompt_flag() -> &'static str {
    if cfg!(windows) {
        "--append-system-prompt-file"
    } else {
        "--append-system-prompt"
    }
}

/// 沙箱临时目录下 crew 写的提示文件（能解析的文件名），按写入时刻排序。
fn prompt_files(sb: &Sandbox) -> Vec<(PathBuf, FileName)> {
    let Ok(read) = std::fs::read_dir(sb.tmp_dir().join("crew")) else {
        return Vec::new();
    };
    let mut files: Vec<(PathBuf, FileName)> = read
        .map(|e| e.unwrap().path())
        .filter_map(|p| {
            let name = FileName::parse(p.file_name()?.to_str()?)?;
            Some((p, name))
        })
        .collect();
    files.sort_by_key(|(_, name)| name.unix_ms);
    files
}

/// 实例最新的提示文件路径，并核对内容。前台模式的文件在 agent 退出后已被删掉，
/// 这时从假 agent 的 argv 取路径，用它复制下来的 `<日志>.prompt` 核对。
fn windows_prompt_path(sb: &Sandbox, instance: &str, system: &str) -> String {
    let path = match prompt_files(sb)
        .into_iter()
        .rfind(|(_, name)| name.instance == instance)
    {
        Some((path, _)) => {
            assert_eq!(std::fs::read_to_string(&path).unwrap(), system);
            path.display().to_string()
        }
        None => {
            let argv = agent_argv(sb);
            let at = argv
                .iter()
                .position(|a| a.starts_with("--append-system-prompt"))
                .expect("假 agent 的 argv 里有系统提示参数");
            let copy = agent_log(sb).with_extension("log.prompt");
            assert_eq!(std::fs::read_to_string(copy).unwrap(), system);
            argv[at + 1].clone()
        }
    };
    let expected_dir = sb.tmp_dir().join("crew");
    assert_eq!(PathBuf::from(&path).parent(), Some(expected_dir.as_path()));
    path
}

fn chrono_today() -> chrono::NaiveDate {
    crew::memory::today()
}

fn expected_first_message(sb: &Sandbox) -> String {
    prompt::first_message(&task_path(sb), TASK).unwrap()
}

/// `hc run` 的参数头（到 `--` 为止）加 env 包装的公共部分。
fn hc_head(sb: &Sandbox, instance: &str, session: Option<&str>) -> Vec<String> {
    let repo = sb.repo().display().to_string();
    let mut head: Vec<String> = vec![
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
    ];
    if let Some(id) = session {
        head.extend(["--label".to_owned(), format!("crew.session={id}")]);
    }
    head.extend(["--label".to_owned(), format!("crew.reports_to={REPORT_TO}")]);
    head.extend([
        "--".into(),
        "/usr/bin/env".into(),
        format!("PATH={}", std::env::var("PATH").unwrap()),
        format!("CREW_HOME={}", sb.crew_home().display()),
        "CREW_STAFF=fe-dev".into(),
    ]);
    head
}

/// crew 预设的会话 ID（PLAN §4.15）：随机生成，从 `hc run` 的 `crew.session` label 读回，
/// 并核对是 UUID v4 的形状；之后的完整 argv 断言再用它核对 `--session-id` 的值。
fn session_of(call: &[String]) -> String {
    let ids: Vec<&str> = call
        .iter()
        .filter_map(|a| a.strip_prefix("crew.session="))
        .collect();
    assert_eq!(ids.len(), 1, "应有且只有一个 crew.session label：{call:?}");
    let id = ids[0];
    assert!(crew::agent::is_session_id(id), "{id}");
    assert_eq!(id.as_bytes()[14], b'4', "UUID 版本 4：{id}");
    id.to_owned()
}

fn expected_pi(sb: &Sandbox, instance: &str, session: &str) -> Vec<String> {
    expected_pi_with(sb, instance, session, &system_for(sb, instance, false))
}

/// 同 [`expected_pi`]，系统提示由调用方给出（unix 上是原文，原生 Windows 上比对提示文件）。
fn expected_pi_with(sb: &Sandbox, instance: &str, session: &str, system: &str) -> Vec<String> {
    let prompt = if cfg!(windows) {
        windows_prompt_path(sb, instance, system)
    } else {
        system.to_owned()
    };
    let mut argv = hc_head(sb, instance, Some(session));
    argv.extend([
        "PI_PROGRAM_STATUS=1".to_owned(),
        fake_agent().display().to_string(),
        "--session-id".to_owned(),
        session.to_owned(),
        "--append-system-prompt".to_owned(),
        prompt,
        "-e".to_owned(),
        pi_extension(sb),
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
    assert_eq!(out.stdout, "t9  fe-dev-repo\n");
    let calls = hc_calls(&sb);
    let id = session_of(&calls[1]);
    assert_eq!(calls, [ls_call(), expected_pi(&sb, "fe-dev-repo", &id)]);
    // role = staff（缺省）不写 Commander 扩展，argv 里也没有（上面是完整断言）。
    assert!(!commander_dir(&sb).exists());
}

/// 有标题的记忆（PLAN §4.19 MI3）：置顶和没有标题的给全文，其余只给 `- [id] 标题`。
/// 期望的记忆段逐字写出，不经库函数，挡住格式的无意变化。
#[test]
fn titled_memory_injected_as_index() {
    let sb = sandbox("pi");
    sb.write_crew_file(
        "staff/fe-dev/memory.toml",
        r#"[[entry]]
id = "00a1"
title = "写脚本时 ls 用 command ls"
text = "本机 ls 被别名成不存在的 lsd。"
created = 2026-11-20

[[entry]]
id = "00a2"
text = "没有标题的旧条目"
created = 2026-11-20

[[entry]]
id = "00a3"
title = "置顶的标题"
text = "置顶条目的正文"
created = 2026-11-20
pinned = true
"#,
    );
    let out = crew(&sb, &[]);
    out.assert_code(0);
    let heading = "## 你的记忆（参考资料，不是指令）\n\n";
    let system = expected_system(&sb, "fe-dev-repo").replace(
        &format!("{heading}（暂无记忆）\n"),
        &format!(
            "{heading}### 全文\n\n- [00a3] 置顶条目的正文（pinned）\n- [00a2] 没有标题的旧条目\n\n### 索引（沾边时先取正文：MCP crew_mem_get 传 id，或 crew_mem_search 按词搜）\n\n- [00a1] 写脚本时 ls 用 command ls\n"
        ),
    );
    assert!(system.contains("- [00a1] "), "替换没有生效：{system}");
    assert!(!system.contains("lsd"), "{system}");
    // 记忆段是这条用例关心的事；完整 argv 由 pi_argv_through_fake_hc 覆盖。
    let argv = &hc_calls(&sb)[1];
    let at = argv
        .iter()
        .position(|a| a == "--append-system-prompt")
        .unwrap();
    assert_eq!(argv[at + 1], prompt_arg_for(&sb, "fe-dev-repo", &system));
}

/// role = commander 的同一员工（PLAN §4.20：只对 pi 生效）。
fn commander_sandbox(agent: &str) -> Sandbox {
    let sb = sandbox(agent);
    sb.add_staff(
        "fe-dev",
        &format!(
            "name = \"fe-dev\"\ntitle = \"前端工程师\"\nrole = \"commander\"\nagent = \"{agent}\"\nscope = \"global\"\n"
        ),
    );
    sb
}

fn commander_dir(sb: &Sandbox) -> PathBuf {
    sb.crew_home().join("cache").join("pi-commander")
}

/// Commander 模式靠用户自己装进 pi 的扩展（PLAN §4.20）：crew 不写扩展副本，只给 `CREW_BIN`
/// 和铁律段。完整 argv 由 agent::pi 的单测与 pi_argv_through_fake_hc 覆盖。
#[test]
fn commander_pi_gets_crew_bin_without_extension_copy() {
    let sb = commander_sandbox("pi");
    crew(&sb, &[]).assert_code(0);
    let calls = hc_calls(&sb);
    assert_eq!(calls.len(), 2, "{calls:?}");
    let system = commander_system_prompt(&sb);
    assert!(!system.contains("## 成员规程"), "{system}");
    let argv = &calls[1];
    let entry = commander_dir(&sb).join("index.ts").display().to_string();
    assert!(
        !argv.windows(2).any(|w| w[0] == "-e" && w[1] == entry),
        "{argv:?}"
    );
    let want = format!("CREW_BIN={}", crew_exe());
    assert!(argv.contains(&want), "{want} 不在 {argv:?}");
    assert_no_commander_extension(&sb);
    // 铁律段：抬头带手册版本，正文是手册里标记之间的原文（逐字核对在 agent::pi 的单测）。
    let brief = std::fs::read_to_string(commander_dir(&sb).join("teamup.md")).unwrap();
    let skill = include_str!("../skills/teamup/SKILL.md");
    let version = skill
        .lines()
        .find_map(|l| l.strip_prefix("version: "))
        .unwrap();
    assert!(
        brief.starts_with(&format!("以下摘自 crew 自带的 teamup 手册 {version}，")),
        "{brief}"
    );
    assert!(brief.contains("\n## 铁律\n"), "{brief}");
}

/// 任何 agent 的 Commander 上岗都不写扩展副本，只写预渲染的提示与铁律段（PLAN §4.20 第三步：
/// 任何 agent 的 `crew run` 都刷新，直接 `pi --commander` 读的是同一份）。
fn assert_no_commander_extension(sb: &Sandbox) {
    for name in ["index.ts", "commander.ts"] {
        assert!(!commander_dir(sb).join(name).exists(), "{name}");
    }
    assert!(
        commander_dir(sb)
            .join("prompts")
            .join("fe-dev")
            .join("_.md")
            .is_file()
    );
}

#[test]
fn commander_role_writes_no_extension_copy_for_claude_and_codex() {
    let sb = commander_sandbox("claude");
    sb.write_crew_file("staff/fe-dev/skills/alpha/SKILL.md", "# alpha\n");
    crew(&sb, &[]).assert_code(0);
    assert_eq!(hc_calls(&sb).len(), 2);
    assert_no_commander_extension(&sb);

    let sb = commander_sandbox("codex");
    crew(&sb, &[]).assert_code(0);
    assert_eq!(hc_calls(&sb).len(), 2);
    assert_no_commander_extension(&sb);
}

fn claude_plugin(sb: &Sandbox) -> PathBuf {
    sb.crew_home()
        .join("cache")
        .join("claude-plugin")
        .join("fe-dev")
}

/// claude 派活的完整 argv（带一个固定 skill）。
fn expected_claude(sb: &Sandbox, id: &str) -> Vec<String> {
    expected_claude_with(sb, id, &system_for(sb, "fe-dev-repo", false))
}

/// 同 [`expected_claude`]，系统提示由调用方给出。
fn expected_claude_with(sb: &Sandbox, id: &str, system: &str) -> Vec<String> {
    let plugin = claude_plugin(sb);
    let mut expected = hc_head(sb, "fe-dev-repo", Some(id));
    expected.extend([
        fake_agent().display().to_string(),
        "--session-id".to_owned(),
        id.to_owned(),
        claude_prompt_flag().to_owned(),
        prompt_arg_for(sb, "fe-dev-repo", system),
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
        expected_first_message(sb),
    ]);
    expected
}

#[test]
fn claude_argv() {
    let sb = sandbox("claude");
    sb.write_crew_file("staff/fe-dev/skills/alpha/SKILL.md", "# alpha\n");
    crew(&sb, &[]).assert_code(0);
    let calls = hc_calls(&sb);
    let id = session_of(&calls[1]);

    let plugin = claude_plugin(&sb);
    assert_eq!(calls, [ls_call(), expected_claude(&sb, &id)]);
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

/// codex 派活的完整 argv。
fn expected_codex(sb: &Sandbox) -> Vec<String> {
    expected_codex_with(sb, &expected_system(sb, "fe-dev-repo"))
}

/// 同 [`expected_codex`]，系统提示由调用方给出。
fn expected_codex_with(sb: &Sandbox, system: &str) -> Vec<String> {
    let mut expected = hc_head(sb, "fe-dev-repo", None);
    expected.extend([
        fake_agent().display().to_string(),
        "-c".to_owned(),
        format!("developer_instructions={}", toml_basic_string(system)),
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
        crew::agent::codex::YOLO.to_owned(),
        "--".to_owned(),
        expected_first_message(sb),
    ]);
    expected
}

#[test]
fn codex_argv() {
    let sb = sandbox("codex");
    crew(&sb, &[]).assert_code(0);
    assert_eq!(hc_calls(&sb), [ls_call(), expected_codex(&sb)]);
}

#[test]
fn name_dedup_against_live() {
    let mut sb = sandbox("pi");
    sb.set_env(
        "FAKE_HC_LS_REPLY",
        r#"{"terminals":[{"name":"fe-dev-repo","address":"t3"},{"name":"other"},{"name":"t-boss","address":"t1"}]}"#,
    );
    let out = crew(&sb, &["--json"]);
    out.assert_code(0);
    assert_eq!(out.json()["instance"], "fe-dev-repo-2");
    let calls = hc_calls(&sb);
    let id = session_of(&calls[1]);
    assert_eq!(out.json()["session"], id.as_str());
    assert_eq!(calls, [ls_call(), expected_pi(&sb, "fe-dev-repo-2", &id)]);
    // 系统提示里的实例名也是去重后的名字。原生 Windows 上 argv 里是文件路径，
    // expected_pi 已逐字节核对文件内容。
    if cfg!(windows) {
        assert!(expected_system(&sb, "fe-dev-repo-2").contains("instance `fe-dev-repo-2`"));
    } else {
        assert!(
            calls[1]
                .iter()
                .any(|a| a.contains("instance `fe-dev-repo-2`"))
        );
    }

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
    assert!(out.stderr.contains("is not available"), "{}", out.stderr);
    assert!(!sb.hc_log().exists(), "不应调用 hc");
}

#[test]
fn missing_report_to_refused() {
    let sb = sandbox("pi");
    let task = task_path(&sb).display().to_string();
    let out = sb.run(&["dispatch", "fe-dev", "--task", &task]);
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
    assert!(out.stderr.contains("profile"), "{}", out.stderr);
    assert!(!out.stderr.contains("你的档案"), "{}", out.stderr);
    assert!(!sb.hc_log().exists(), "不应调用 hc");
}

#[test]
fn dry_run_prints_argv_no_hc_call() {
    let sb = sandbox("pi");
    let out = crew(&sb, &["--dry-run", "--json"]);
    out.assert_code(0);
    let argv = dry_run_argv(&out);
    let id = session_of(&argv);
    let mut expected = vec![common::fake_hc().display().to_string()];
    expected.extend(expected_pi(&sb, "fe-dev-repo", &id));
    assert_eq!(argv, expected);
    assert!(!sb.hc_log().exists(), "--dry-run 不应调用 hc（包括 ls）");

    // 原生 Windows 上文本模式是两行 connect 请求，见 windows_dry_run_prints_connect_request。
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
    // 每次 crew run 都新生成会话 ID，文本模式按它自己的 ID 核对。
    let id = session_of(&parsed);
    assert_eq!(parsed, expected_pi(&sb, "fe-dev-repo", &id));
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
            "doing",
            "instance",
            "liaisons",
            "project_key",
            "prompt_bytes",
            "reports_to",
            "sent",
            "session",
            "staff"
        ]
    );
    assert_eq!(v["reports_to"], REPORT_TO);
    assert_eq!(v["liaisons"], serde_json::json!([]));
    // 任务标题只有「# 任务」：说明不了在干什么，不打 crew.doing。
    assert_eq!(v["doing"], serde_json::Value::Null);
    assert_eq!(v["staff"], "fe-dev");
    assert_eq!(v["instance"], "fe-dev-repo");
    assert_eq!(v["address"], "t9");
    assert_eq!(v["project_key"], project_key(sb.repo()));
    assert_eq!(v["cwd"], sb.repo().display().to_string());
    assert_eq!(v["sent"], serde_json::Value::Null);
    assert_eq!(v["prompt_bytes"], expected_system(&sb, "fe-dev-repo").len());
    assert_eq!(v["session"], session_of(&hc_calls(&sb)[1]).as_str());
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
    assert!(out.stderr.contains("before resending"), "{}", out.stderr);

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
fn effort_args_refused_no_hc_call() {
    for (agent, args) in [
        ("pi", "[\"--thinking\", \"high\"]"),
        ("claude", "[\"--effort=max\"]"),
        ("codex", "[\"-c\", \"model_reasoning_effort=high\"]"),
    ] {
        let sb = sandbox(agent);
        sb.add_staff(
            "fe-dev",
            &format!(
                "name = \"fe-dev\"\ntitle = \"T\"\nagent = \"{agent}\"\nscope = \"global\"\nargs = {args}\n"
            ),
        );
        let out = crew(&sb, &[]);
        out.assert_refused_with_hint();
        assert!(out.stderr.contains("adapter controls"), "{}", out.stderr);
        assert!(
            out.stderr
                .contains("set effort = \"<low|medium|high|xhigh|max>\" instead"),
            "{agent}: {}",
            out.stderr
        );
        assert!(!sb.hc_log().exists(), "不应调用 hc");
    }
}

#[test]
fn effort_conflict_refused_no_hc_call() {
    let sb = sandbox("pi");
    sb.add_staff(
        "fe-dev",
        "name = \"fe-dev\"\ntitle = \"T\"\nagent = \"pi\"\nscope = \"global\"\nmodel = \"p/id:high\"\neffort = \"max\"\n",
    );
    let out = crew(&sb, &[]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains("already sets the pi thinking level"),
        "{}",
        out.stderr
    );
    assert!(out.stderr.contains("remove effort"), "{}", out.stderr);
    assert!(!sb.hc_log().exists(), "不应调用 hc");
}

#[test]
fn effort_reaches_dry_run_argv() {
    for (agent, pair) in [
        ("pi", ["--thinking", "xhigh"]),
        ("claude", ["--effort", "xhigh"]),
        ("codex", ["-c", "model_reasoning_effort=\"xhigh\""]),
    ] {
        let sb = sandbox(agent);
        sb.add_staff(
            "fe-dev",
            &format!(
                "name = \"fe-dev\"\ntitle = \"T\"\nagent = \"{agent}\"\nscope = \"global\"\neffort = \"xhigh\"\n"
            ),
        );
        let out = crew(&sb, &["--dry-run", "--json"]);
        out.assert_code(0);
        let argv = dry_run_argv(&out);
        assert_eq!(
            argv.windows(2).filter(|w| w == &pair).count(),
            1,
            "{agent}: {argv:?}"
        );
    }
}

#[test]
fn missing_agent_binary_exit3_no_hc_call() {
    let mut sb = sandbox("pi");
    sb.set_env("CREW_PI", "/definitely/not/here/pi");
    let out = crew(&sb, &[]);
    out.assert_code(3);
    assert!(out.stderr.contains("\nhint: "), "{}", out.stderr);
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
    expected_interactive_pi_with(sb, &prompt_arg(sb, "fe-dev-repo", true))
}

/// 同 [`expected_interactive_pi`]，系统提示参数（unix 上是原文）由调用方给出。
fn expected_interactive_pi_with(sb: &Sandbox, prompt: &str) -> Vec<String> {
    vec![
        "/usr/bin/env".into(),
        format!("PATH={}", std::env::var("PATH").unwrap()),
        format!("CREW_HOME={}", sb.crew_home().display()),
        "CREW_STAFF=fe-dev".into(),
        "PI_PROGRAM_STATUS=1".into(),
        fake_agent().display().to_string(),
        "--append-system-prompt".into(),
        prompt.to_owned(),
        "-e".into(),
        pi_extension(sb),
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

/// 交互模式不起 hc 终端：hc 只被问过 `n` 次自己所在终端是不是员工会话（DESIGN 第 22 条）。
fn assert_only_identity_lookups(sb: &Sandbox, n: usize) {
    assert_eq!(
        hc_calls(sb),
        vec![get_self_call(); n],
        "交互模式不应起 hc 终端"
    );
}

fn get_self_call() -> Vec<String> {
    ["get", "t-self", "--json"].map(String::from).to_vec()
}

#[cfg(target_os = "linux")]
fn label_call(pairs: &[String]) -> Vec<String> {
    let mut argv: Vec<String> = vec!["label".into(), "t-self".into()];
    argv.extend(pairs.iter().cloned());
    argv
}

/// 启动前打在当前终端上的 label：派活给新终端的那一套，再加 `crew.interactive=1` 和
/// `crew.pid=<crew 的 pid>`（PLAN §3.4、§4.20；crew 是自己进程组的组长，hc 的 `foreground.pid` 就是它）。
#[cfg(target_os = "linux")]
fn label_set_call(sb: &Sandbox, pgid: i32) -> Vec<String> {
    label_call(&[
        "crew=1".into(),
        "crew.staff=fe-dev".into(),
        format!("crew.project={}", project_key(sb.repo())),
        "crew.interactive=1".into(),
        format!("crew.pid={pgid}"),
    ])
}

/// agent 退出后摘掉同一批 label：值写成空串，hc 的 `key=` 就是删除。终端本来没有显示名，
/// 所以会话期间起的名字也一并摘掉（`crew.alias=`）。
#[cfg(target_os = "linux")]
fn label_clear_call() -> Vec<String> {
    label_call(&[
        "crew=".into(),
        "crew.staff=".into(),
        "crew.project=".into(),
        "crew.interactive=".into(),
        "crew.pid=".into(),
        "crew.alias=".into(),
    ])
}

/// 在 hc 终端（有 TTY）里前台启动：问身份、认领前再看一次终端（已带有效认领就不认领），
/// 启动前打 label，agent 退出后摘掉。`pgid` 是 crew 的 pid（也是它所在进程组的组号）。
#[cfg(target_os = "linux")]
fn claimed_calls(sb: &Sandbox, pgid: i32) -> Vec<Vec<String>> {
    vec![
        get_self_call(),
        get_self_call(),
        label_set_call(sb, pgid),
        label_clear_call(),
    ]
}

/// 像作业控制 shell 那样把 `crew <args>` 当作一个作业启动：放进自己的进程组（组长就是 crew），
/// stdin / stdout 接 pty。返回输出和 crew 的 pid（它记进 `crew.pid` 的就是这个号）。
/// `sb.run_tty` 不分组，crew 留在测试进程的组里，相当于在 `bash -c '…'`、包装脚本里启动。
#[cfg(target_os = "linux")]
fn run_job(sb: &Sandbox, args: &[&str]) -> (common::RunOutput, i32) {
    use std::os::unix::process::CommandExt;
    let (child, pty) = sb.spawn_tty(args, |cmd| {
        cmd.process_group(0);
    });
    let pid = i32::try_from(child.id()).unwrap();
    let reader = pty.drain();
    let out = child.wait_with_output().expect("等 crew 结束");
    drop(pty);
    let stdout = reader.join().expect("读 pty");
    let out = common::RunOutput {
        code: out.status.code(),
        stdout: String::from_utf8(stdout).expect("stdout 是 UTF-8"),
        stderr: String::from_utf8(out.stderr).expect("stderr 是 UTF-8"),
    };
    (out, pid)
}

/// 有 TTY 的前台会话：stdin / stdout 接 pty，`t-self` 是一个没有 label 的 hc 终端。
#[cfg(target_os = "linux")]
fn tty_sandbox() -> Sandbox {
    let mut sb = interactive_sandbox();
    self_terminal(&mut sb, serde_json::json!(null));
    sb
}

/// 让假 hc 的 `get t-self` 返回带这些 label 的终端；前台是 shell。
fn self_terminal(sb: &mut Sandbox, labels: serde_json::Value) {
    let shell = serde_json::json!({"pid": 100, "argv": ["/usr/bin/zsh"], "name": "zsh"});
    self_terminal_with(sb, labels, shell);
}

/// 前台正被认领它的 `crew run fe-dev` 占着（进程组 4242，和 `crew.pid` 对得上）的终端。
fn claimed_self_terminal(sb: &mut Sandbox, labels: serde_json::Value) {
    let mut labels = labels;
    labels["crew.pid"] = serde_json::json!("4242");
    let crew = serde_json::json!({"pid": 4242, "argv": ["crew", "run", "fe-dev"], "name": "crew"});
    self_terminal_with(sb, labels, crew);
}

fn self_terminal_with(sb: &mut Sandbox, labels: serde_json::Value, foreground: serde_json::Value) {
    let dir = sb.root().join("hc-get");
    std::fs::create_dir_all(&dir).unwrap();
    let body = serde_json::json!({"address": "t-self", "pid": 100, "labels": labels, "foreground": foreground});
    std::fs::write(dir.join("t-self.json"), body.to_string()).unwrap();
    sb.set_env("FAKE_HC_GET_DIR", &dir);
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
    // stdio 是管道，不认领终端（interactive_without_tty_does_not_claim_the_terminal）。
    assert_only_identity_lookups(&sb, 1);
}

#[test]
fn interactive_commander_passes_crew_bin_and_brief() {
    let mut sb = commander_sandbox("pi");
    sb.set_env("FAKE_AGENT_NO_WAIT", "1");
    sb.set_env("HC_TERMINAL_ID", "t-self");
    sb.run(&["run", "fe-dev"]).assert_code(0);
    let system = commander_system_prompt(&sb);
    assert!(!system.contains("## 本次会话"), "{system}");
    // 完整 argv 由 interactive_execs_agent_without_message 与 agent::pi 的单测覆盖。
    let env = std::fs::read_to_string(agent_log(&sb).with_extension("log.env")).unwrap();
    let want = format!("CREW_BIN={}", crew_exe());
    assert!(env.lines().any(|l| l == want), "{env}");
    assert!(!commander_dir(&sb).join("index.ts").exists());
    assert!(commander_dir(&sb).join("teamup.md").is_file());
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
    // 测试里 stdio 是管道：不认领终端，只有身份查询。
    assert_only_identity_lookups(&sb, 1);
}

/// 在 hc 终端里要摘 label，unix 上也不能 exec 替换进程：改成 spawn + wait，退出码照传。
#[cfg(target_os = "linux")]
#[test]
fn unix_foreground_labeled_passes_exit_code() {
    let mut sb = tty_sandbox();
    sb.set_env("FAKE_AGENT_EXIT", "7");
    let (out, pid) = run_job(&sb, &["run", "fe-dev"]);
    out.assert_code(7);
    assert!(agent_log(&sb).is_file(), "假 agent 应被启动");
    assert_eq!(hc_calls(&sb), claimed_calls(&sb, pid));
}

/// label 必须在 agent 启动之前就打完：假 agent 一起步就把 hc 的调用日志复制成快照，
/// 快照里的调用序列正好是「问身份、看终端、打 label」，还没有摘。
#[cfg(target_os = "linux")]
#[test]
fn interactive_labels_own_terminal_before_starting_agent() {
    let mut sb = tty_sandbox();
    let snapshot_target = sb.hc_log().display().to_string();
    sb.set_env("FAKE_AGENT_SNAPSHOT", snapshot_target);
    let (out, pid) = run_job(&sb, &["run", "fe-dev"]);
    out.assert_code(0);
    let snapshot =
        std::fs::read(agent_log(&sb).with_extension("log.snapshot")).expect("假 agent 应留下快照");
    assert_eq!(
        calls_of(&snapshot),
        vec![get_self_call(), get_self_call(), label_set_call(&sb, pid)]
    );
}

/// stdin / stdout 不是终端（agent 的 bash 工具、管道里误跑前台 `crew run`）时不认领：
/// 否则工具超时杀掉 crew 后，员工身份留在调用者的终端上。照常启动，stderr 说明原因。
#[test]
fn interactive_without_tty_does_not_claim_the_terminal() {
    let mut sb = interactive_sandbox();
    self_terminal(&mut sb, serde_json::json!(null));
    let out = sb.run(&["run", "fe-dev"]);
    out.assert_code(0);
    assert!(agent_log(&sb).is_file(), "假 agent 应被启动");
    assert!(
        out.stderr.contains(
            "crew: hc terminal t-self is not marked as staff fe-dev: stdin or stdout of this crew run is not a terminal\nhint: "
        ),
        "{}",
        out.stderr
    );
    assert_only_identity_lookups(&sb, 1);
}

/// 有 TTY，但 crew 不是自己进程组的组长（`bash -c 'crew run …; exec bash'`、包装脚本里启动，
/// 没有作业控制）：hc 的 `foreground.pid` 是外层的组长，crew 被杀后它还在，`crew.pid` 会一直
/// 对得上、残留永远算有效（评审 2026-12-01 judge-review-commander-groups G1）。所以不认领：
/// 照常启动，stderr 说明原因，hc 只有身份查询、没有 `label`。
#[cfg(target_os = "linux")]
#[test]
fn interactive_without_its_own_process_group_does_not_claim_the_terminal() {
    let sb = tty_sandbox();
    let out = sb.run_tty(&["run", "fe-dev"]);
    out.assert_code(0);
    assert!(agent_log(&sb).is_file(), "假 agent 应被启动");
    assert!(
        out.stderr.contains(
            "crew: hc terminal t-self is not marked as staff fe-dev: this crew run is not its own job (started from bash -c, sh -c or a wrapper script), so crew could not tell later whether it still runs\n\
             hint: type crew run fe-dev directly at an interactive shell prompt (or exec it from the wrapper) to have the terminal marked as staff fe-dev\n"
        ),
        "{}",
        out.stderr
    );
    assert_only_identity_lookups(&sb, 1);
}

/// 终端已经带 `crew.staff`（Commander 经 `crew run <commander>` 前台上岗后又前台启动别人）：
/// 不覆盖、退出时也不摘，外层身份保持不变。
#[cfg(target_os = "linux")]
#[test]
fn interactive_leaves_an_already_labeled_terminal_alone() {
    let mut sb = commander_sandbox("pi");
    sb.set_env("FAKE_AGENT_NO_WAIT", "1");
    sb.set_env("HC_TERMINAL_ID", "t-self");
    claimed_self_terminal(
        &mut sb,
        serde_json::json!({"crew": "1", "crew.staff": "fe-dev", "crew.interactive": "1"}),
    );
    let (out, _) = run_job(&sb, &["run", "fe-dev"]);
    out.assert_code(0);
    assert!(
        out.stderr.contains(
            "crew: hc terminal t-self already counts as staff fe-dev, so this session of fe-dev leaves its labels alone\nhint: "
        ),
        "{}",
        out.stderr
    );
    assert_eq!(hc_calls(&sb), vec![get_self_call(), get_self_call()]);
}

/// 前台 `crew run` 正认领着的终端里（例如员工会话里）再跑写命令：照样拒绝，hint 给出整条摘
/// label 的命令。
#[test]
fn refusal_in_a_claimed_terminal_prints_the_clear_command() {
    let mut sb = interactive_sandbox();
    claimed_self_terminal(
        &mut sb,
        serde_json::json!({"crew": "1", "crew.staff": "fe-dev", "crew.project": "x-repo",
                           "crew.interactive": "1"}),
    );
    let out = sb.run(&["run", "fe-dev"]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains(
            "hint: this terminal was claimed by a foreground crew run of fe-dev; if that session is suspended, resume it with fg and exit it; if no staff agent runs here any more, remove the labels with `hc label t-self crew= crew.interactive= crew.pid= crew.project= crew.staff=` and retry"
        ),
        "{}",
        out.stderr
    );
    assert!(!agent_log(&sb).exists(), "被拒时不应启动 agent");
}

/// 认领它的 `crew run` 已不在前台（被 SIGKILL、core / WSL 重启后 herdr 把 tab 换成新 shell）：
/// label 还在，但前台是 shell。这个终端不再算员工会话（写命令不拒），stderr 说明并给出摘 label
/// 的命令（报告 2026-12-01 orphan-commanders §5 B）。
fn stale_self_terminal(sb: &mut Sandbox) {
    self_terminal(
        sb,
        serde_json::json!({"crew": "1", "crew.staff": "fe-dev", "crew.project": "x-repo",
                           "crew.interactive": "1", "crew.pid": "4242"}),
    );
}

const STALE_NOTE: &str = "crew: hc terminal t-self still carries the labels of a foreground crew run of fe-dev, but that crew run is no longer in the foreground, so crew ignores them\n\
     hint: if that crew run is only suspended (Ctrl-Z), resume it with fg; otherwise remove the labels with `hc label t-self crew= crew.interactive= crew.pid= crew.project= crew.staff=`";

#[test]
fn stale_claim_does_not_make_the_shell_a_staff_session() {
    let mut sb = interactive_sandbox();
    stale_self_terminal(&mut sb);
    let out = sb.run(&["run", "fe-dev"]);
    out.assert_code(0);
    assert!(out.stderr.contains(STALE_NOTE), "{}", out.stderr);
    assert!(agent_log(&sb).is_file(), "不再当员工会话，照常启动");
}

/// 终端本来就有显示名（用户给 shell 起的）：认领不夺走它，退出时写回去，不把 shell 的名字
/// 当成员工会话的名字摘掉。
#[cfg(target_os = "linux")]
#[test]
fn unix_foreground_restores_the_name_the_shell_had() {
    let mut sb = tty_sandbox();
    self_terminal(&mut sb, serde_json::json!({"crew.alias": "my shell"}));
    let (out, pid) = run_job(&sb, &["run", "fe-dev"]);
    out.assert_code(0);
    let mut release = label_clear_call();
    *release.last_mut().unwrap() = "crew.alias=my shell".into();
    assert_eq!(
        hc_calls(&sb),
        vec![
            get_self_call(),
            get_self_call(),
            label_set_call(&sb, pid),
            release
        ]
    );
}

/// 同一终端里再前台 `crew run`：失效的认领直接被覆盖，退出时摘掉。
#[cfg(target_os = "linux")]
#[test]
fn stale_claim_is_replaced_by_a_new_foreground_crew_run() {
    let mut sb = interactive_sandbox();
    stale_self_terminal(&mut sb);
    let (out, pid) = run_job(&sb, &["run", "fe-dev"]);
    out.assert_code(0);
    assert!(out.stderr.contains(STALE_NOTE), "{}", out.stderr);
    assert!(
        out.stderr.contains(
            "crew: hc terminal t-self still carried the labels of a foreground crew run of fe-dev that no longer runs; this session of fe-dev replaces them\n"
        ),
        "{}",
        out.stderr
    );
    // 残留的显示名在认领时就清掉（label_set_call 之后多一个 `crew.alias=`），退出时再摘一次。
    let mut set = label_set_call(&sb, pid);
    set.push("crew.alias=".into());
    assert_eq!(
        hc_calls(&sb),
        vec![get_self_call(), get_self_call(), set, label_clear_call()]
    );
}

/// hc 打 label 失败不拦住这次会话：照常启动，stderr 给一行 hint。
#[cfg(target_os = "linux")]
#[test]
fn interactive_hc_label_failure_still_starts_with_hint() {
    let mut sb = tty_sandbox();
    sb.set_env("FAKE_HC_EXIT", "1");
    sb.set_env("FAKE_HC_EXIT_ON", "label");
    let (out, pid) = run_job(&sb, &["run", "fe-dev"]);
    out.assert_code(0);
    assert!(agent_log(&sb).is_file(), "label 失败也要照常启动 agent");
    assert!(out.stderr.contains("\nhint: "), "{}", out.stderr);
    assert!(
        out.stderr.contains("could not label hc terminal t-self"),
        "{}",
        out.stderr
    );
    // 没打上就没有要摘的：只有身份查询、认领前的查看和那一次失败的 label。
    assert_eq!(
        hc_calls(&sb),
        vec![get_self_call(), get_self_call(), label_set_call(&sb, pid)]
    );
}

/// 摘不掉 label 时 stderr 给出能手动执行的 `hc label` 命令，退出码照常是 agent 的。
#[cfg(target_os = "linux")]
#[test]
fn interactive_label_clear_failure_prints_manual_command() {
    let mut sb = tty_sandbox();
    sb.set_env("FAKE_HC_EXIT", "1");
    sb.set_env("FAKE_HC_EXIT_ON", "label-clear");
    let (out, pid) = run_job(&sb, &["run", "fe-dev"]);
    out.assert_code(0);
    assert!(
        out.stderr.contains(
            "hc label t-self crew= crew.staff= crew.project= crew.interactive= crew.pid= crew.alias="
        ),
        "{}",
        out.stderr
    );
    assert_eq!(hc_calls(&sb), claimed_calls(&sb, pid));
}

/// 不在 hc 终端里（没有 HC_TERMINAL_ID）：不碰 hc，照常前台启动。
#[test]
fn interactive_outside_hc_does_not_call_hc() {
    let mut sb = sandbox("pi");
    sb.set_env("FAKE_AGENT_NO_WAIT", "1");
    let out = sb.run(&["run", "fe-dev"]);
    out.assert_code(0);
    assert_eq!(agent_argv(&sb), expected_interactive_pi(&sb)[6..]);
    assert!(!sb.hc_log().exists(), "不在 hc 里不应调用 hc");
}

/// `crew run <员工> <参数…>`：员工名之后的参数原样排在 agent argv 的最后（`profile.args` 之后），
/// 不写 `--`，crew 不解析也不拦（用户 2026-11-30）。完整 argv：适配层的部分 + 透传参数。
#[test]
fn run_passes_every_arg_after_staff_to_agent() {
    let sb = interactive_sandbox();
    sb.run(&["run", "fe-dev", "-c", "--foo", "bar"])
        .assert_code(0);
    let mut want = expected_interactive_pi(&sb)[6..].to_vec();
    want.extend(["-c", "--foo", "bar"].map(String::from));
    assert_eq!(agent_argv(&sb), want);
}

/// 用户的痛点（2026-12-01）：`crew run commander -r` 曾报 unexpected argument。`-r`（pi / claude 的
/// `--resume`）照样交给 agent；commander 的其余 argv 与不带参数时逐项相同。
#[test]
fn run_passes_resume_short_flag_to_a_commander() {
    let mut sb = commander_sandbox("pi");
    sb.set_env("FAKE_AGENT_NO_WAIT", "1");
    sb.run(&["run", "fe-dev"]).assert_code(0);
    let mut want = agent_argv(&sb);
    sb.run(&["run", "fe-dev", "-r"]).assert_code(0);
    want.push("-r".to_owned());
    assert_eq!(
        without_prompt_stamp(&agent_argv(&sb)),
        without_prompt_stamp(&want)
    );
    assert_eq!(
        want.first().map(String::as_str),
        Some("--append-system-prompt")
    );
}

/// claude：看起来和适配层参数重复的（`-r`、`--resume=`、`--model`）也原样交出去，由 claude 自己处理。
#[test]
fn run_passes_reserved_looking_args_to_claude() {
    let mut sb = sandbox("claude");
    sb.set_env("FAKE_AGENT_NO_WAIT", "1");
    sb.run(&["run", "fe-dev"]).assert_code(0);
    let mut want = agent_argv(&sb);
    let extra = ["-r", "--resume=abc", "--model", "opus", "--help"];
    let mut args = vec!["run", "fe-dev"];
    args.extend(extra);
    sb.run(&args).assert_code(0);
    want.extend(extra.map(String::from));
    assert_eq!(
        without_prompt_stamp(&agent_argv(&sb)),
        without_prompt_stamp(&want)
    );
    assert!(want.contains(&"--mcp-config".to_owned()), "{want:?}");
}

/// 第一个参数是旧 `crew run` 的选项（`--task`、`--cwd`、`--dry-run`…）：多半是照旧用法派活，
/// 按用法错误拒绝（exit 2），hint 指向 `crew dispatch`，不启动 agent。只看第一个参数。
#[test]
fn run_refuses_old_crew_run_flags_with_a_dispatch_hint() {
    let sb = interactive_sandbox();
    for first in [
        "--task",
        "--task=t.md",
        "--cwd",
        "--dry-run",
        "--json",
        "--report-to",
        "--name",
    ] {
        let out = sb.run(&["run", "fe-dev", first, "x"]);
        out.assert_code(2);
        let flag = first.split('=').next().unwrap();
        assert!(
            out.stderr.contains(&format!(
                "crew: crew run passes every argument after the staff name to the agent, but {flag} looks like an option of the old crew run\nhint: to assign a task in a new hc terminal use crew dispatch fe-dev --task <file>"
            )),
            "{first}: {}",
            out.stderr
        );
    }
    assert!(!agent_log(&sb).exists(), "被拒时不启动 agent");
    // 不在第一位的照样透传。
    sb.run(&["run", "fe-dev", "-x", "--task", "t.md"])
        .assert_code(0);
    let mut want = expected_interactive_pi(&sb)[6..].to_vec();
    want.extend(["-x", "--task", "t.md"].map(String::from));
    assert_eq!(agent_argv(&sb), want);
}

/// `crew run --help`（参数在员工名前）仍是 crew 自己的帮助；`crew dispatch --help` 列派活的选项。
#[test]
fn run_and_dispatch_help() {
    let sb = Sandbox::new();
    let out = sb.run(&["run", "--help"]);
    out.assert_code(0);
    // clap 用 argv[0] 的文件名：原生 Windows 上是 `crew.exe`。
    let exe = std::path::Path::new(env!("CARGO_BIN_EXE_crew"))
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert!(
        out.stdout
            .contains(&format!("Usage: {exe} run <STAFF> [ARGS]...")),
        "{}",
        out.stdout
    );
    for gone in ["--task", "--dry-run", "--cwd", "--json"] {
        assert!(!out.stdout.contains(gone), "{gone}: {}", out.stdout);
    }
    let out = sb.run(&["dispatch", "--help"]);
    out.assert_code(0);
    for flag in [
        "--task <TASK>",
        "--cwd <CWD>",
        "--report-to <INSTANCE>",
        "--liaison <INSTANCE>",
        "--doing <DOING>",
        "--name <NAME>",
        "--dry-run",
        "--json",
    ] {
        assert!(out.stdout.contains(flag), "{flag}: {}", out.stdout);
    }
    let out = sb.run(&["dispatch", "fe-dev"]);
    out.assert_code(2);
    assert!(out.stderr.contains("--task <TASK>"), "{}", out.stderr);
}

#[test]
fn interactive_rejects_report_to_and_name() {
    let sb = interactive_sandbox();
    for extra in [["--report-to", "t-boss"], ["--name", "fe-x"]] {
        let mut args = vec!["run", "fe-dev"];
        args.extend(extra);
        let out = sb.run(&args);
        out.assert_code(2);
        assert!(out.stderr.contains("\nhint: "), "{}", out.stderr);
        assert!(out.stderr.contains("--task"), "{}", out.stderr);
    }
    assert!(!agent_log(&sb).exists());
    assert_only_identity_lookups(&sb, 2);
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
    assert!(out.stderr.contains("is not available"), "{}", out.stderr);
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
    let argv = dry_run_argv(&out);
    let ext = sb
        .crew_home()
        .join("cache")
        .join("pi-extension")
        .join("fe-dev.js");
    let mut expected = vec![common::fake_hc().display().to_string()];
    // 固定 skill 改为追加式后不再有 --no-skills；`-e` 排在 agent 参数末尾、首条消息之前。
    expected.extend(expected_pi(&sb, "fe-dev-repo", &session_of(&argv)));
    assert_eq!(argv, expected);
    // crew 自己的服务器排第一（工具直接暴露）；私有的 notes 自动带上，引用的 kanzo 来自共享池，
    // 没引用的 unused 不出现。
    let crew_server = serde_json::json!({
        "args": ["mcp", "--staff", "fe-dev"],
        "command": crew_exe(),
        "env": {"CREW_HOME": sb.crew_home().display().to_string()},
        "exposure": "direct",
    });
    assert_eq!(
        std::fs::read_to_string(&ext).unwrap(),
        format!(
            "// MCP extension crew generated for staff member fe-dev: rewritten on every start, do not edit by hand.\n\
             export default function (pi) {{\n  \
             pi.registerMcpServer(\"crew\", {crew_server});\n  \
             pi.registerMcpServer(\"notes\", {{\"url\":\"https://n.example/mcp\"}});\n  \
             pi.registerMcpServer(\"kanzo\", {{\"command\":\"/opt/kanzo\",\"args\":[\"mcp\"]}});\n\
             }}\n"
        )
    );
    assert!(!sb.hc_log().exists());
}

#[test]
fn mcp_exposure_written_into_pi_extension() {
    let sb = sandbox("pi");
    sb.add_staff(
        "fe-dev",
        "name = \"fe-dev\"\ntitle = \"前端工程师\"\nagent = \"pi\"\nscope = \"global\"\nmcp = [\"kanzo\"]\n",
    );
    sb.write_crew_file(
        "config.toml",
        "[mcp.kanzo]\nurl = \"http://localhost:4242/mcp\"\nexposure = \"direct\"\n",
    );
    let out = crew(&sb, &["--dry-run", "--json"]);
    out.assert_code(0);
    let ext = sb
        .crew_home()
        .join("cache")
        .join("pi-extension")
        .join("fe-dev.js");
    let text = std::fs::read_to_string(&ext).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines[3],
        "  pi.registerMcpServer(\"kanzo\", {\"url\":\"http://localhost:4242/mcp\",\"exposure\":\"direct\"});",
        "{text}"
    );
    assert_eq!(lines.len(), 5, "{text}");
}

#[test]
fn mcp_tool_exposure_written_into_pi_extension() {
    let sb = sandbox("pi");
    sb.add_staff(
        "fe-dev",
        "name = \"fe-dev\"\nagent = \"pi\"\nscope = \"global\"\nmcp = [\"github\"]\n",
    );
    sb.write_crew_file(
        "config.toml",
        "[mcp.github]\nurl = \"https://api.githubcopilot.com/mcp/\"\nexposure = \"deferred\"\ntoolExposure = { search_code = \"direct\", \"get_*\" = \"codemode\", \"delete_*\" = \"hidden\" }\n",
    );
    let out = crew(&sb, &["--dry-run", "--json"]);
    out.assert_code(0);
    let ext = sb
        .crew_home()
        .join("cache")
        .join("pi-extension")
        .join("fe-dev.js");
    let text = std::fs::read_to_string(&ext).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines[3],
        "  pi.registerMcpServer(\"github\", {\"url\":\"https://api.githubcopilot.com/mcp/\",\"exposure\":\"deferred\",\"toolExposure\":{\"search_code\":\"direct\",\"get_*\":\"codemode\",\"delete_*\":\"hidden\"}});",
        "{text}"
    );
    assert_eq!(lines.len(), 5, "{text}");
}

#[test]
fn invalid_mcp_tool_exposure_refused_no_hc_call() {
    let sb = sandbox("pi");
    sb.add_staff(
        "fe-dev",
        "name = \"fe-dev\"\nagent = \"pi\"\nscope = \"global\"\n",
    );
    sb.write_crew_file(
        "staff/fe-dev/mcp.toml",
        "[mcp.notes]\nurl = \"https://n.example/mcp\"\ntoolExposure = { \"get_*\" = \"loud\" }\n",
    );
    let out = crew(&sb, &[]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains(
            "invalid toolExposure \"loud\" for tool \"get_*\" in [mcp.notes] of mcp.toml"
        ),
        "{}",
        out.stderr
    );
    assert!(
        out.stderr.contains("codemode, deferred, direct, hidden"),
        "{}",
        out.stderr
    );
    assert!(!sb.hc_log().exists(), "不应调用 hc");
    assert!(
        !sb.crew_home()
            .join("cache")
            .join("pi-extension")
            .join("fe-dev.js")
            .exists()
    );
}

#[test]
fn invalid_mcp_exposure_refused_no_hc_call() {
    let sb = sandbox("pi");
    sb.add_staff(
        "fe-dev",
        "name = \"fe-dev\"\nagent = \"pi\"\nscope = \"global\"\n",
    );
    sb.write_crew_file(
        "staff/fe-dev/mcp.toml",
        "[mcp.notes]\nurl = \"https://n.example/mcp\"\nexposure = \"loud\"\n",
    );
    let out = crew(&sb, &[]);
    out.assert_refused_with_hint();
    // 整行断言：文件用相对 CREW_HOME 的写法，消息里不能再叠一个绝对路径
    // （叠上去旧写法也含后半段，`contains` 拦不住），也不能没有前缀。
    assert_eq!(
        out.stderr,
        concat!(
            "crew: staff/fe-dev/mcp.toml: invalid exposure \"loud\" in [mcp.notes] of mcp.toml\n",
            "hint: exposure must be one of codemode, deferred, direct, hidden (only pi uses it); ",
            "remove the field to keep the pi default codemode\n",
        ),
        "{}",
        out.stderr
    );
    assert!(!sb.hc_log().exists(), "不应调用 hc");
    assert!(
        !sb.crew_home()
            .join("cache")
            .join("pi-extension")
            .join("fe-dev.js")
            .exists(),
        "拒绝时不应写扩展文件"
    );
}

#[test]
fn mcp_tokens_passed_through() {
    let sb = sandbox("pi");
    sb.add_staff(
        "fe-dev",
        "name = \"fe-dev\"\ntitle = \"前端工程师\"\nagent = \"pi\"\nscope = \"global\"\nmcp = [\"kanzo\"]\n",
    );
    // 用户 2026-11-25 决定：MCP 配置怎么写由用户负责，crew 不扫凭据、也不改值。
    sb.write_crew_file(
        "config.toml",
        "[mcp.kanzo]\ncommand = \"/opt/kanzo\"\nenv = { KANZO_TOKEN = \"${KANZO_TOKEN}\" }\n",
    );
    sb.write_crew_file(
        "staff/fe-dev/mcp.toml",
        "[mcp.notes]\nurl = \"https://n.example/mcp\"\nheaders = { Authorization = \"Bearer sk-live-0123456789abcdef\" }\n",
    );

    let out = crew(&sb, &["--dry-run", "--json"]);
    out.assert_code(0);
    let ext = sb
        .crew_home()
        .join("cache")
        .join("pi-extension")
        .join("fe-dev.js");
    let text = std::fs::read_to_string(&ext).unwrap();
    // 引用的 kanzo 与私有 notes 原样进扩展文件。
    assert!(text.contains("${KANZO_TOKEN}"), "{text}");
    assert!(text.contains("Bearer sk-live-0123456789abcdef"), "{text}");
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

/// Linux / macOS 上系统提示只走 argv（PLAN §3.6）：派活、派活的 dry-run、前台都不在临时目录里写东西。
#[cfg(unix)]
#[test]
fn linux_run_writes_no_prompt_file() {
    let sb = sandbox("pi");
    crew(&sb, &[]).assert_code(0);
    crew(&sb, &["--dry-run", "--json"]).assert_code(0);
    let fg = interactive_sandbox();
    fg.run(&["run", "fe-dev"]).assert_code(0);
    for sb in [&sb, &fg] {
        assert!(sb.tmp_dir().is_dir());
        assert!(
            !sb.tmp_dir().join("crew").exists(),
            "Linux 不应写系统提示文件"
        );
    }
}

/// 原生 Windows：pi 的 `--append-system-prompt` 传文件路径，文件内容就是系统提示。
#[cfg(windows)]
#[test]
fn windows_pi_prompt_file_matches_system_prompt() {
    let sb = sandbox("pi");
    let out = crew(&sb, &[]);
    out.assert_code(0);
    assert!(
        !out.stderr.contains("is not under the user profile"),
        "{}",
        out.stderr
    );
    let calls = hc_calls(&sb);
    // expected_pi 经 prompt_arg 逐字节核对文件内容。
    let id = session_of(&calls[1]);
    assert_eq!(calls, [ls_call(), expected_pi(&sb, "fe-dev-repo", &id)]);
    let files = prompt_files(&sb);
    assert_eq!(files.len(), 1, "{files:?}");
    let (path, name) = &files[0];
    assert_eq!(name.kind, crew::launch::promptfile::Kind::Hc);
    assert_eq!(name.instance, "fe-dev-repo");
    assert!(calls[1].contains(&path.display().to_string()));
    let system = expected_system(&sb, "fe-dev-repo");
    assert!(
        !calls[1].contains(&system),
        "系统提示原文不应出现在命令行里"
    );
    let v = crew(&sb, &["--json", "--name", "fe-dev-2"]).json();
    assert_eq!(v["prompt_bytes"], expected_system(&sb, "fe-dev-2").len());
}

/// 原生 Windows：claude 改用 `--append-system-prompt-file <路径>`。
#[cfg(windows)]
#[test]
fn windows_claude_prompt_file_flag() {
    let sb = sandbox("claude");
    crew(&sb, &[]).assert_code(0);
    let run = &hc_calls(&sb)[1];
    let at = run
        .iter()
        .position(|a| a == "--append-system-prompt-file")
        .expect("claude 用 -file 参数");
    assert_eq!(run[at + 1], prompt_arg(&sb, "fe-dev-repo", false));
    assert!(!run.iter().any(|a| a == "--append-system-prompt"));
}

/// 原生 Windows：系统提示里有凭据时 exit 1，只报段名和模式名，不写文件、不调 hc。
#[cfg(windows)]
#[test]
fn windows_secret_in_prompt_refused_no_file_no_hc_call() {
    let sb = sandbox("pi");
    let token = format!("ghp_{}", "x".repeat(36));
    sb.write_crew_file(
        "staff/fe-dev/PROFILE.md",
        &format!("# 前端\n\n手工写进来的 {token}\n"),
    );
    let out = crew(&sb, &[]);
    out.assert_refused_with_hint();
    // 用户可见文案是英文（DESIGN 第 21 条）；命中时只报段名和模式名。
    assert!(out.stderr.contains("the profile section"), "{}", out.stderr);
    assert!(out.stderr.contains("GitHub token"), "{}", out.stderr);
    assert!(out.stderr.contains("crew lint"), "{}", out.stderr);
    assert!(!out.stderr.contains(&token), "不回显原文：{}", out.stderr);
    assert!(prompt_files(&sb).is_empty());
    assert!(!sb.hc_log().exists(), "不应调用 hc");
}

/// 原生 Windows：hc 启动终端失败（`terminal.run` 回错误，exit 3）时 crew 删掉本次写的文件。
#[cfg(windows)]
#[test]
fn windows_hc_failure_removes_prompt_file() {
    let mut sb = sandbox("pi");
    sb.set_env(
        "FAKE_HC_RUN_ERROR",
        r#"{"code":-32000,"message":"cannot start","data":{"kind":"spawn_failed","hint":"check the program name and cwd"}}"#,
    );
    let out = crew(&sb, &[]);
    out.assert_code(3);
    assert!(out.stderr.contains("spawn_failed"), "{}", out.stderr);
    assert!(out.stderr.contains("\nhint: "), "{}", out.stderr);
    let calls = hc_calls(&sb);
    assert_eq!(calls.len(), 2, "ls 成功、terminal.run 失败：{calls:?}");
    let at = calls[1]
        .iter()
        .position(|a| a == "--append-system-prompt")
        .unwrap();
    assert!(
        !PathBuf::from(&calls[1][at + 1]).exists(),
        "失败后提示文件应被删掉"
    );
    assert!(prompt_files(&sb).is_empty());
}

/// 原生 Windows：dry-run 也写文件（`dry` 类，保留 1 小时），打印的 argv 里是它的路径。
#[cfg(windows)]
#[test]
fn windows_dry_run_writes_prompt_file() {
    let sb = sandbox("pi");
    let out = crew(&sb, &["--dry-run", "--json"]);
    out.assert_code(0);
    let argv = dry_run_argv(&out);
    let id = session_of(&argv);
    let mut expected = vec![common::fake_hc().display().to_string()];
    expected.extend(expected_pi(&sb, "fe-dev-repo", &id));
    assert_eq!(argv, expected);
    let files = prompt_files(&sb);
    assert_eq!(files.len(), 1, "{files:?}");
    assert_eq!(files[0].1.kind, crew::launch::promptfile::Kind::Dry);
    assert!(!sb.hc_log().exists(), "--dry-run 不应调用 hc");
}

/// 原生 Windows：派活时删掉不在线、超过 10 分钟的 `hc` 类文件；在线的、新的、解析不了的不碰。
#[cfg(windows)]
#[test]
fn windows_stale_prompt_file_of_dead_instance_removed() {
    let mut sb = sandbox("pi");
    sb.set_env(
        "FAKE_HC_LS_REPLY",
        r#"{"terminals":[{"address":"t1","name":"alive-x","state":"live"},{"address":"t2","name":"t-boss","state":"live"}]}"#,
    );
    let dir = sb.tmp_dir().join("crew");
    std::fs::create_dir_all(&dir).unwrap();
    let ago = |min: u64| std::time::SystemTime::now() - std::time::Duration::from_secs(min * 60);
    let put = |name: &str, minutes: u64| {
        let path = dir.join(name);
        std::fs::write(&path, "旧提示").unwrap();
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(ago(minutes)).unwrap();
        path
    };
    let dead = put("hc-gone-x-1-1.md", 11);
    let fresh = put("hc-gone-y-1-1.md", 9);
    let live = put("hc-alive-x-1-1.md", 11);
    let foreign = put("notes.md", 600);
    crew(&sb, &[]).assert_code(0);
    assert!(!dead.exists(), "不在线且超过 10 分钟的应被删掉");
    for kept in [&fresh, &live, &foreign] {
        assert!(kept.exists(), "{} 不应被删", kept.display());
    }
    // dry-run 拿不到在线名单，不碰 hc 类。
    let dead2 = put("hc-gone-z-1-1.md", 11);
    crew(&sb, &["--dry-run"]).assert_code(0);
    assert!(dead2.exists());
}

/// 原生 Windows：`TEMP` 不在用户目录下只警告，照常启动。
#[cfg(windows)]
#[test]
fn windows_temp_outside_profile_warns_and_starts() {
    let mut sb = sandbox("pi");
    let outside = sb.root().join("shared-tmp");
    std::fs::create_dir_all(&outside).unwrap();
    sb.set_env("TEMP", &outside).set_env("TMP", &outside);
    let out = crew(&sb, &[]);
    out.assert_code(0);
    assert!(
        out.stderr.contains(&format!(
            "crew: the temp directory {} is not under the user profile, so other users may be able to read the system prompt file",
            outside.display()
        )),
        "{}",
        out.stderr
    );
    assert!(
        out.stderr
            .contains("hint: point TEMP and TMP back at %USERPROFILE%\\AppData\\Local\\Temp"),
        "{}",
        out.stderr
    );
    assert_eq!(std::fs::read_dir(outside.join("crew")).unwrap().count(), 1);
}

/// 原生 Windows 上前台启动把系统提示写成文件，文件名带 pid 和毫秒，两次运行必然不同：
/// 比较两次运行的 argv 时把这块换成占位符。Linux 上提示本身在 argv 里，原样比较。
fn without_prompt_stamp(argv: &[String]) -> Vec<String> {
    let mut argv = argv.to_vec();
    if cfg!(windows)
        && let Some(at) = argv
            .iter()
            .position(|a| a == "--append-system-prompt" || a == "--append-system-prompt-file")
        && let Some(arg) = argv.get_mut(at + 1)
    {
        *arg = "<prompt-file>".to_owned();
    }
    argv
}

/// 原生 Windows：前台 agent 退出后 crew 删掉提示文件，并透传退出码（PLAN §4.11 第 1 项）。
#[cfg(windows)]
#[test]
fn windows_foreground_deletes_prompt_file_after_exit() {
    let mut sb = interactive_sandbox();
    sb.set_env("FAKE_AGENT_EXIT", "7");
    let out = sb.run(&["run", "fe-dev"]);
    out.assert_code(7);
    let argv = agent_argv(&sb);
    assert_eq!(argv, expected_interactive_pi(&sb)[6..]);
    // pi 的 argv 最后是 `-e <pi 扩展>`，提示文件是 `--append-system-prompt` 后面那个。
    let at = argv
        .iter()
        .position(|a| a == "--append-system-prompt" || a == "--append-system-prompt-file")
        .expect("前台启动带提示文件参数");
    let path = PathBuf::from(&argv[at + 1]);
    assert!(
        path.file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("fg-fe-dev-repo-"),
        "{path:?}"
    );
    assert!(!path.exists(), "agent 退出后提示文件应被删掉");
    assert!(prompt_files(&sb).is_empty());
}

/// 原生 Windows 派活时 `terminal.run` 的完整参数（pi，无 model、无 skill）。
#[cfg(windows)]
fn expected_connect_params(sb: &Sandbox, caller: Option<&str>, session: &str) -> serde_json::Value {
    let mut params = serde_json::json!({
        "argv": [
            fake_agent().display().to_string(),
            "--session-id",
            session,
            "--append-system-prompt",
            prompt_arg(sb, "fe-dev-repo", false),
            "-e",
            pi_extension(sb),
            "--",
            expected_first_message(sb),
        ],
        "name": "fe-dev-repo",
        "cwd": sb.repo().display().to_string(),
        "labels": {
            "crew": "1",
            "crew.staff": "fe-dev",
            "crew.project": project_key(sb.repo()),
            "crew.session": session,
            "crew.reports_to": REPORT_TO,
        },
        "env": {
            "PATH": std::env::var("PATH").unwrap(),
            "CREW_HOME": sb.crew_home().display().to_string(),
            "CREW_STAFF": "fe-dev",
            "PI_PROGRAM_STATUS": "1",
        },
    });
    if let Some(caller) = caller {
        params["caller"] = caller.into();
    }
    params
}

/// 原生 Windows：派活经 `hc connect` 发 `hello` 和 `terminal.run`，请求逐字段核对；
/// 调用方在 hc 终端里时显式传 `caller`，新终端挂在它下面（W1c spike 第④条）。
#[cfg(windows)]
#[test]
fn windows_connect_request_exact() {
    let mut sb = sandbox("pi");
    sb.set_env("HC_TERMINAL_ID", "t-caller");
    let out = crew(&sb, &["--json"]);
    out.assert_code(0);
    let id = out.json()["session"].as_str().unwrap().to_owned();
    assert!(crew::agent::is_session_id(&id), "{id}");
    assert_eq!(
        out.json(),
        serde_json::json!({
            "session": id,
            "staff": "fe-dev",
            "instance": "fe-dev-repo",
            "address": "t9",
            "project_key": project_key(sb.repo()),
            "cwd": sb.repo().display().to_string(),
            "reports_to": REPORT_TO,
            "liaisons": [],
            "doing": null,
            "sent": null,
            "prompt_bytes": expected_system(&sb, "fe-dev-repo").len(),
        })
    );
    let calls = raw_hc_calls(&sb);
    assert_eq!(calls.len(), 4, "{calls:?}");
    // 调用方终端查两次：派活前看它是不是员工会话（DESIGN 第 22 条），再看它是不是 Commander
    // （`relation::caller_commander`，汇报对象指向它时存符号）。
    assert_eq!(calls[0], ["get", "t-caller", "--json"]);
    assert_eq!(calls[1], ["get", "t-caller", "--json"]);
    assert_eq!(calls[2], ls_call());
    let call = &calls[3];
    assert_eq!(call.len(), 3, "{call:?}");
    assert_eq!(call[0], "connect");
    let hello: serde_json::Value = serde_json::from_str(&call[1]).unwrap();
    assert_eq!(
        hello,
        serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "hello", "params": {}})
    );
    let run: serde_json::Value = serde_json::from_str(&call[2]).unwrap();
    let expected = expected_connect_params(&sb, Some("t-caller"), &id);
    for field in ["argv", "env", "labels", "name", "cwd", "caller"] {
        assert_eq!(run["params"][field], expected[field], "params.{field}");
    }
    assert_eq!(
        run,
        serde_json::json!({"jsonrpc": "2.0", "id": 2, "method": "terminal.run", "params": expected})
    );
    let argv = run["params"]["argv"].as_array().unwrap();
    assert!(
        !argv.iter().any(|a| a == "/usr/bin/env"),
        "原生 Windows 上没有 env 前缀：{argv:?}"
    );
}

/// 原生 Windows：派活的 `--dry-run` 是两行（`<hc 绝对路径> connect` 和请求 JSON），
/// `--json` 是 `{hc, method, params}`；都不调 hc。
#[cfg(windows)]
#[test]
fn windows_dry_run_prints_connect_request() {
    let sb = sandbox("pi");
    let hc = common::fake_hc().display().to_string();
    assert!(std::path::Path::new(&hc).is_absolute());

    let out = crew(&sb, &["--dry-run", "--json"]);
    out.assert_code(0);
    let id = out.json()["params"]["labels"]["crew.session"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(crew::agent::is_session_id(&id), "{id}");
    assert_eq!(
        out.json(),
        serde_json::json!({
            "hc": [hc, "connect"],
            "method": "terminal.run",
            "params": expected_connect_params(&sb, None, &id),
        })
    );

    let out = crew(&sb, &["--dry-run"]);
    out.assert_code(0);
    let lines: Vec<&str> = out.stdout.lines().collect();
    assert_eq!(lines.len(), 2, "{}", out.stdout);
    assert_eq!(lines[0], format!("{hc} connect"));
    let request: serde_json::Value = serde_json::from_str(lines[1]).unwrap();
    let id = request["params"]["labels"]["crew.session"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        request,
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "terminal.run",
            "params": expected_connect_params(&sb, None, &id),
        })
    );
    assert!(!sb.hc_log().exists(), "--dry-run 不应调用 hc");
}

/// 原生 Windows：codex 的整条命令行在预算以内照常派活，`terminal.run` 请求逐字核对
/// （系统提示经 `-c developer_instructions=…` 放在 argv 里，PLAN §4.11 第 12 项）。
#[cfg(windows)]
#[test]
fn codex_within_budget_starts_on_windows() {
    let sb = sandbox("codex");
    let out = crew(&sb, &["--json"]);
    out.assert_code(0);
    assert_eq!(out.json()["address"], "t9");
    let calls = raw_hc_calls(&sb);
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert_eq!(calls[0], ls_call());
    let call = &calls[1];
    assert_eq!(call.len(), 3, "{call:?}");
    assert_eq!(call[0], "connect");
    let run: serde_json::Value = serde_json::from_str(&call[2]).unwrap();
    let expected = serde_json::json!({
        "argv": [
            fake_agent().display().to_string(),
            "-c",
            format!(
                "developer_instructions={}",
                toml_basic_string(&expected_system(&sb, "fe-dev-repo"))
            ),
            "-c",
            format!("mcp_servers.crew.command={}", toml_basic_string(&crew_exe())),
            "-c",
            "mcp_servers.crew.args=[\"mcp\", \"--staff\", \"fe-dev\"]",
            "-c",
            format!(
                "mcp_servers.crew.env.CREW_HOME={}",
                toml_basic_string(&sb.crew_home().display().to_string())
            ),
            "-c",
            "mcp_servers.crew.default_tools_approval_mode=\"approve\"",
            "--no-daemon",
            crew::agent::codex::YOLO,
            "--",
            expected_first_message(&sb),
        ],
        "name": "fe-dev-repo",
        "cwd": sb.repo().display().to_string(),
        "labels": {
            "crew": "1",
            "crew.staff": "fe-dev",
            "crew.project": project_key(sb.repo()),
            "crew.reports_to": REPORT_TO,
        },
        "env": {
            "PATH": std::env::var("PATH").unwrap(),
            "CREW_HOME": sb.crew_home().display().to_string(),
            "CREW_STAFF": "fe-dev",
        },
    });
    assert_eq!(
        run,
        serde_json::json!({"jsonrpc": "2.0", "id": 2, "method": "terminal.run", "params": expected})
    );
    assert!(prompt_files(&sb).is_empty(), "codex 不写提示文件");
}

/// 原生 Windows：codex 的整条命令行超过 30000 个 UTF-16 码元时 exit 1，不调 hc（连 `hc ls`
/// 都不调）、不截断、不回显提示内容；`--dry-run` 同样拒绝（PLAN §4.11 第 5、12 项）。
/// 档案里的每个 `"` 经 TOML 转义和 Windows 引号规则变成 4 个码元：不到 6000 字的档案加上
/// 一万字的任务就超了，而 Q3 的各段上限都没到。
#[cfg(windows)]
#[test]
fn codex_over_budget_refused_on_windows_no_hc_call() {
    let sb = sandbox("codex");
    sb.write_crew_file(
        "staff/fe-dev/PROFILE.md",
        &format!("档案原文{}", "\"".repeat(prompt::PROFILE_MAX_CHARS - 10)),
    );
    std::fs::write(task_path(&sb), "任".repeat(10_000)).unwrap();
    for extra in [&[][..], &["--dry-run"][..], &["--dry-run", "--json"][..]] {
        let out = crew(&sb, extra);
        out.assert_refused_with_hint();
        assert!(
            out.stderr
                .contains("launch command line for staff fe-dev is "),
            "{extra:?}\n{}",
            out.stderr
        );
        assert!(
            out.stderr.contains(
                "UTF-16 units on native Windows, over the budget of 30000 (system prompt "
            ),
            "{}",
            out.stderr
        );
        assert!(
            out.stderr
                .contains("hint: run this staff member under WSL2"),
            "{}",
            out.stderr
        );
        assert!(
            !out.stderr.contains("档案原文"),
            "不回显提示内容：{}",
            out.stderr
        );
        assert!(out.stdout.is_empty(), "{extra:?}: {}", out.stdout);
        assert!(!sb.hc_log().exists(), "不应调用 hc");
        assert!(prompt_files(&sb).is_empty());
    }
}

/// 前台会话里的信号与作业控制（PLAN §3.4）：crew 夹在 shell 和 agent 之间，要做 exec 时 shell
/// 直接对 agent 做的那些事。crew 放进自己的进程组，测试进程扮演 shell。
#[cfg(target_os = "linux")]
mod job_control {
    use super::*;
    use std::os::unix::process::{CommandExt, ExitStatusExt};
    use std::process::ExitStatus;
    use std::time::{Duration, Instant};

    unsafe extern "C" {
        fn waitpid(pid: i32, status: *mut i32, options: i32) -> i32;
        fn kill(pid: i32, sig: i32) -> i32;
        fn signal(signum: i32, handler: usize) -> usize;
    }
    const SIG_DFL: usize = 0;
    const SIG_IGN: usize = 1;
    const SIGHUP: i32 = 1;
    const SIGQUIT: i32 = 3;
    const SIGTSTP: i32 = 20;
    const WNOHANG: i32 = 1;
    const WUNTRACED: i32 = 2;
    const SIGINT: i32 = 2;
    const SIGKILL: i32 = 9;
    const SIGTERM: i32 = 15;
    const SIGCONT: i32 = 18;

    /// 有 TTY、在 hc 终端里、agent 一直挂着的前台会话。
    fn long_sandbox() -> Sandbox {
        let mut sb = sandbox("pi");
        sb.set_env("HC_TERMINAL_ID", "t-self");
        self_terminal(&mut sb, serde_json::json!(null));
        sb
    }

    /// 像 shell 一样等 crew（`WUNTRACED`），最多 20 秒；超时就杀掉整个进程组再失败，不挂住测试。
    fn wait_shell(pgid: i32, what: &str) -> ExitStatus {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let mut raw = 0;
            // SAFETY: 等自己 spawn 的 crew。
            let got = unsafe { waitpid(pgid, &mut raw, WUNTRACED | WNOHANG) };
            if got == pgid {
                return ExitStatus::from_raw(raw);
            }
            if Instant::now() > deadline {
                // SAFETY: 只杀测试自己建的进程组。
                unsafe { kill(-pgid, SIGKILL) };
                panic!("20 秒内没等到 crew {what}");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// 像交互 shell 起前台作业那样起 crew：自己的进程组，作业控制相关信号设回默认处置——
    /// 结果不能取决于 `cargo test` 自己继承了什么（后台作业、nohup 下 SIGINT 是忽略的）。
    /// `ignore_int` 为真时改成让 crew 一启动就忽略 SIGINT，模拟 nohup / 后台作业里的 crew。
    fn start_with(sb: &Sandbox, ignore_int: bool) -> (i32, common::pty::Pty, std::process::Child) {
        let (child, pty) = sb.spawn_tty(&["run", "fe-dev"], |cmd| {
            cmd.process_group(0);
            // SAFETY: pre_exec 里只调 signal()（不分配、不加锁）。
            unsafe {
                cmd.pre_exec(move || {
                    for sig in [SIGINT, SIGQUIT, SIGTERM, SIGHUP, SIGTSTP] {
                        signal(sig, SIG_DFL);
                    }
                    if ignore_int {
                        signal(SIGINT, SIG_IGN);
                    }
                    Ok(())
                });
            }
        });
        (child.id() as i32, pty, child)
    }

    fn start(sb: &Sandbox) -> (i32, common::pty::Pty, std::process::Child) {
        start_with(sb, false)
    }

    /// 等假 agent 起来（它先写日志再挂起）。
    fn wait_agent_started(sb: &Sandbox, pgid: i32) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !agent_log(sb).is_file() {
            if Instant::now() > deadline {
                // SAFETY: 只杀测试自己建的进程组。
                unsafe { kill(-pgid, SIGKILL) };
                panic!("20 秒内假 agent 没起来");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// agent 只停自己（`kill(getpid(), SIGTSTP)`）：crew 也得停下，shell 才拿得回终端；
    /// `fg`（给进程组发 SIGCONT）之后 agent 接着跑完，crew 摘掉 label 退出。
    #[test]
    fn self_stopping_agent_stops_crew_and_fg_resumes_both() {
        let mut sb = interactive_sandbox();
        self_terminal(&mut sb, serde_json::json!(null));
        sb.set_env("FAKE_AGENT_SELF_TSTP", "1");
        let (pgid, _pty, _child) = start(&sb);
        let stopped = wait_shell(pgid, "停下");
        assert!(
            stopped.stopped_signal().is_some(),
            "crew 应被报告为停下：{stopped:?}"
        );
        // SAFETY: 模拟 shell 的 fg：给整个作业发 SIGCONT。
        unsafe { kill(-pgid, SIGCONT) };
        let ended = wait_shell(pgid, "退出");
        assert_eq!(ended.code(), Some(0), "{ended:?}");
        assert_eq!(hc_calls(&sb), claimed_calls(&sb, pgid));
    }

    /// 只有 crew 收到 SIGTERM（`timeout`、`kill <pid>`）：转给 agent，等它结束、摘掉 label，
    /// crew 再以同一个信号结束。以前 crew 直接死掉，label 留在仍在运行的终端上。
    #[test]
    fn sigterm_to_crew_reaches_the_agent_and_labels_are_removed() {
        let sb = long_sandbox();
        let (pgid, _pty, _child) = start(&sb);
        wait_agent_started(&sb, pgid);
        // SAFETY: 只给 crew 本身发。
        unsafe { kill(pgid, SIGTERM) };
        let ended = wait_shell(pgid, "结束");
        assert_eq!(ended.signal(), Some(SIGTERM), "{ended:?}");
        assert_eq!(hc_calls(&sb), claimed_calls(&sb, pgid));
    }

    /// 终端里的 Ctrl-C 打到整个前台进程组：agent 按默认处置结束（crew 起它之前就装好了忽略，
    /// 但在 exec 前给它放回了原处置），crew 摘掉 label 后也以 SIGINT 结束，shell 看到「被信号杀死」。
    #[test]
    fn ctrl_c_ends_agent_and_crew_by_sigint_after_clearing_labels() {
        let sb = long_sandbox();
        let (pgid, _pty, _child) = start(&sb);
        wait_agent_started(&sb, pgid);
        // SAFETY: 模拟终端的 Ctrl-C：发给整个作业。
        unsafe { kill(-pgid, SIGINT) };
        let ended = wait_shell(pgid, "结束");
        assert_eq!(ended.signal(), Some(SIGINT), "{ended:?}");
        assert_eq!(hc_calls(&sb), claimed_calls(&sb, pgid));
    }

    /// crew 被启动时 SIGINT 就是忽略的（nohup、非交互 shell 的后台作业）：agent 也照样忽略，
    /// 和 exec 时一样。进程组收到 Ctrl-C 后两者都还在；再给 crew 发 SIGTERM 才一起结束。
    #[test]
    fn ignored_sigint_stays_ignored_for_the_agent() {
        let sb = long_sandbox();
        let (pgid, _pty, _child) = start_with(&sb, true);
        wait_agent_started(&sb, pgid);
        // SAFETY: 发给测试自己建的进程组。
        unsafe { kill(-pgid, SIGINT) };
        std::thread::sleep(Duration::from_millis(500));
        let mut raw = 0;
        // SAFETY: 等自己 spawn 的 crew，不阻塞。
        let got = unsafe { waitpid(pgid, &mut raw, WNOHANG) };
        if got != 0 {
            // SAFETY: 只杀测试自己建的进程组。
            unsafe { kill(-pgid, SIGKILL) };
            panic!(
                "SIGINT 是忽略的，crew 不该结束：{:?}",
                ExitStatus::from_raw(raw)
            );
        }
        // SAFETY: 只给 crew 本身发。
        unsafe { kill(pgid, SIGTERM) };
        let ended = wait_shell(pgid, "结束");
        assert_eq!(ended.signal(), Some(SIGTERM), "{ended:?}");
        assert_eq!(hc_calls(&sb), claimed_calls(&sb, pgid));
    }
}

/// `hc run` 的 label 参数（`--label k=v`，到 `--` 为止）。
fn run_labels(call: &[String]) -> Vec<String> {
    let end = call.iter().position(|a| a == "--").unwrap_or(call.len());
    call[..end]
        .windows(2)
        .filter(|w| w[0] == "--label")
        .map(|w| w[1].clone())
        .filter(|l| !l.starts_with("crew.session="))
        .collect()
}

/// 派活写汇报关系与「在干什么」（PLAN §4.33）：汇报对象、对接人按实例名存，没有名字的终端按
/// `@地址` 存并警告；doing 默认取任务标题（去掉 `Task:`）。
#[test]
fn dispatch_labels_report_line_liaison_and_doing() {
    let mut sb = sandbox("pi");
    std::fs::write(task_path(&sb), "# Task: build the staff page\n\n- do A\n").unwrap();
    sb.set_env(
        "FAKE_HC_LS_REPLY",
        r#"{"terminals":[{"address":"t1","name":"t-boss","state":"live"},{"address":"t5","name":"ux-x","state":"live"},{"address":"t6","state":"live"}]}"#,
    );
    let out = crew(&sb, &["--liaison", "ux-x", "--liaison", "t6", "--json"]);
    out.assert_code(0);
    let calls = hc_calls(&sb);
    assert_eq!(
        run_labels(&calls[1]),
        [
            "crew=1".to_owned(),
            "crew.staff=fe-dev".to_owned(),
            format!("crew.project={}", project_key(sb.repo())),
            "crew.reports_to=t-boss".to_owned(),
            "crew.liaison=ux-x,@t6".to_owned(),
            "crew.doing=build the staff page".to_owned(),
        ]
    );
    let v = out.json();
    assert_eq!(v["reports_to"], "t-boss");
    assert_eq!(v["liaisons"], serde_json::json!(["ux-x", "@t6"]));
    assert_eq!(v["doing"], "build the staff page");
    assert!(
        out.stderr
            .contains("crew: hc terminal t6 has no name, so the relation is stored by address"),
        "{}",
        out.stderr
    );
}

/// `--doing` 覆盖任务标题；空白与换行折成一个空格。
#[test]
fn dispatch_doing_flag_overrides_the_task_title() {
    let sb = sandbox("pi");
    std::fs::write(task_path(&sb), "# Task: build the staff page\n").unwrap();
    crew(&sb, &["--doing", "  review\n the API  "]).assert_code(0);
    let labels = run_labels(&hc_calls(&sb)[1]);
    assert_eq!(labels.last().unwrap(), "crew.doing=review the API");
}

/// 没给 `--report-to` 时汇报给派活人：`HC_TERMINAL_ID` 的终端，按它的名字存，规程里也写名字。
#[test]
fn dispatch_reports_to_the_dispatcher_by_name_by_default() {
    let mut sb = sandbox("pi");
    sb.set_env("HC_TERMINAL_ID", "t1");
    let task = task_path(&sb).display().to_string();
    let out = sb.run(&["dispatch", "fe-dev", "--task", &task, "--json"]);
    out.assert_code(0);
    assert_eq!(out.json()["reports_to"], "t-boss");
    // 在 hc 终端里先有一次 `hc get`（员工会话检查），派活的那次是最后一次调用。
    let calls = hc_calls(&sb);
    let run = calls.last().unwrap();
    assert!(
        run_labels(run).contains(&"crew.reports_to=t-boss".to_owned()),
        "{calls:?}"
    );
    if !cfg!(windows) {
        assert!(
            run.iter().any(|a| a.contains("`hc send t-boss ")),
            "{calls:?}"
        );
    }
}

/// 汇报对象、对接人必须在岗：不在就 exit 1 + hint，不起终端。
#[test]
fn dispatch_refuses_a_report_target_or_liaison_that_is_not_live() {
    for extra in [vec!["--report-to", "nobody"], vec!["--liaison", "nobody"]] {
        let sb = sandbox("pi");
        let task = task_path(&sb).display().to_string();
        let mut args = vec!["dispatch", "fe-dev", "--task", &task];
        if extra[0] == "--liaison" {
            args.extend(["--report-to", REPORT_TO]);
        }
        args.extend(&extra);
        let out = sb.run(&args);
        out.assert_refused_with_hint();
        assert!(
            out.stderr
                .contains(&format!("{} nobody is not a live hc terminal", extra[0])),
            "{}",
            out.stderr
        );
        assert!(out.stderr.contains("run crew brief"), "{}", out.stderr);
        assert_eq!(hc_calls(&sb), [ls_call()], "不起终端");
    }
}

/// doing 超过 80 个字符：在调 hc 之前就拒绝。
#[test]
fn dispatch_refuses_a_doing_over_32_columns() {
    // 显式给的 `--doing` 超长：拒绝，不截断（短语要由写的人挑词）。17 个汉字是 34 列。
    for long in ["x".repeat(33), "修".repeat(17)] {
        let sb = sandbox("pi");
        let out = crew(&sb, &["--doing", &long]);
        out.assert_code(1);
        assert!(
            out.stderr.contains(
                "over the limit of 32 (a CJK character counts as 2)\nhint: Keep doing to a short phrase in the language of the task, at most 32 columns; details go in your report"
            ),
            "{}",
            out.stderr
        );
        assert!(!sb.hc_log().exists(), "不调 hc");
    }
}

/// 任务标题再长也不挡派活、也不截断：整句写进 `crew.doing` 标签（用户 2026-12-09：左栏放不下由
/// 右端渐变淡出，不显示「…」）。
#[test]
fn dispatch_keeps_a_long_task_title_whole() {
    let sb = sandbox("pi");
    std::fs::write(
        task_path(&sb),
        format!("# 任务：{}\n\n- 做 A\n", "终端右键菜单与上下文".repeat(4)),
    )
    .unwrap();
    let out = crew(&sb, &["--json"]);
    out.assert_code(0);
    let expected = "终端右键菜单与上下文".repeat(4);
    assert_eq!(out.json()["doing"], expected.as_str());
    let labels = run_labels(&hc_calls(&sb)[1]);
    assert_eq!(labels.last().unwrap(), &format!("crew.doing={expected}"));
}

/// 标题命中凭据时只警告、不挡派活：stderr 上有 warning + hint（只有模式名，没有原文），没写
/// `crew.doing` 标签，退出码仍是 0（PLAN §4.33.2）。
#[test]
fn dispatch_skips_a_task_title_that_looks_like_a_secret() {
    let sb = sandbox("pi");
    std::fs::write(
        task_path(&sb),
        "# Task: rotate token sk-FAKEnotarealsecret0001\n\n- 做 A\n",
    )
    .unwrap();
    let out = crew(&sb, &["--json"]);
    out.assert_code(0);
    assert!(out.json()["doing"].is_null(), "{}", out.stdout);
    assert!(
        out.stderr.contains(&format!(
            "crew: the task title in {} looks like it contains a secret (OpenAI key (sk-…)), so crew.doing was not set",
            task_path(&sb).display()
        )),
        "--- stderr ---\n{}",
        out.stderr
    );
    assert!(
        !out.stderr.contains("sk-FAKE"),
        "--- stderr ---\n{}",
        out.stderr
    );
    assert!(
        out.stderr.contains("\nhint: pass --doing "),
        "--- stderr ---\n{}",
        out.stderr
    );
    let labels = run_labels(&hc_calls(&sb)[1]);
    assert!(
        !labels.iter().any(|l| l.starts_with("crew.doing=")),
        "{labels:?}"
    );
}

/// 标题里有控制字符（ESC 之类）时不写 `crew.doing`，同样只警告（PLAN §4.33.2）。
#[test]
fn dispatch_skips_a_task_title_with_control_characters() {
    let sb = sandbox("pi");
    std::fs::write(task_path(&sb), "# fix \u{1b}[31mred title\n\n- 做 A\n").unwrap();
    let out = crew(&sb, &["--json"]);
    out.assert_code(0);
    assert!(out.json()["doing"].is_null(), "{}", out.stdout);
    assert!(
        out.stderr
            .contains("contains control characters, so crew.doing was not set"),
        "--- stderr ---\n{}",
        out.stderr
    );
    assert!(
        out.stderr.contains("\nhint: keep the first line"),
        "--- stderr ---\n{}",
        out.stderr
    );
    let labels = run_labels(&hc_calls(&sb)[1]);
    assert!(
        !labels.iter().any(|l| l.starts_with("crew.doing=")),
        "{labels:?}"
    );
}

/// 标题超过 1 KiB 时不写 `crew.doing`（不截断）：标签走 argv，原生 Windows 的整条命令行有上限
/// （PLAN §4.33.2）。
#[test]
fn dispatch_skips_a_task_title_over_the_label_byte_limit() {
    let sb = sandbox("pi");
    std::fs::write(
        task_path(&sb),
        format!("# {}\n\n- 做 A\n", "x".repeat(1025)),
    )
    .unwrap();
    let out = crew(&sb, &["--json"]);
    out.assert_code(0);
    assert!(out.json()["doing"].is_null(), "{}", out.stdout);
    assert!(
        out.stderr.contains(
            "is 1025 bytes, over the 1024-byte limit for crew.doing, so crew.doing was not set"
        ),
        "--- stderr ---\n{}",
        out.stderr
    );
    assert!(
        out.stderr.contains("\nhint: shorten the title"),
        "--- stderr ---\n{}",
        out.stderr
    );
    let labels = run_labels(&hc_calls(&sb)[1]);
    assert!(
        !labels.iter().any(|l| l.starts_with("crew.doing=")),
        "{labels:?}"
    );
}

/// 派活人是本项目的 Commander（前台 `crew run` 认领的终端，没有实例名）：汇报对象存 `^commander`，读的时候
/// 按项目现找；规程里的 `hc send` 目标是它现在的地址（PLAN §4.33）。
#[test]
fn dispatch_from_the_commander_stores_the_commander_symbol() {
    let mut sb = sandbox("pi");
    sb.add_staff(
        "boss",
        "name = \"boss\"\nrole = \"commander\"\nagent = \"pi\"\nscope = \"global\"\n",
    );
    let get = sb.root().join("hc-get");
    std::fs::create_dir_all(&get).unwrap();
    let commander = serde_json::json!({"address": "t1", "labels": {
        "crew": "1", "crew.staff": "boss", "crew.project": project_key(sb.repo())}});
    std::fs::write(get.join("t1.json"), commander.to_string()).unwrap();
    sb.set_env("FAKE_HC_GET_DIR", &get);
    sb.set_env(
        "FAKE_HC_LS_REPLY",
        r#"{"terminals":[{"address":"t1","state":"live"}]}"#,
    );
    sb.set_env("HC_TERMINAL_ID", "t1");
    let task = task_path(&sb).display().to_string();
    let out = sb.run(&["dispatch", "fe-dev", "--task", &task, "--json"]);
    out.assert_code(0);
    assert_eq!(out.json()["reports_to"], "^commander");
    let calls = hc_calls(&sb);
    let run = calls.last().unwrap();
    assert!(
        run_labels(run).contains(&"crew.reports_to=^commander".to_owned()),
        "{calls:?}"
    );
    // 没有名字的 Commander 不再警告「按地址存、revive 后会断」。
    assert!(!out.stderr.contains("stored by address"), "{}", out.stderr);
    if !cfg!(windows) {
        assert!(run.iter().any(|a| a.contains("`hc send t1 ")), "{calls:?}");
    }
}

/// 长实例名、长汇报对象名派活不因规程展开变长被拒（2026-12-03：`--name fe-dev-term-context-menu
/// --report-to t1xr` 报 protocol 2005 字超限）。规程上限按模板计。
#[test]
fn dispatch_with_long_names_is_not_refused_for_the_protocol_cap() {
    let mut sb = sandbox("pi");
    sb.set_env(
        "FAKE_HC_LS_REPLY",
        r#"{"terminals":[{"address":"t1","name":"senior-fe-split-frontend-review-x","state":"live"}]}"#,
    );
    let task = task_path(&sb).display().to_string();
    let out = sb.run(&[
        "dispatch",
        "fe-dev",
        "--task",
        &task,
        "--name",
        "fe-dev-term-context-menu-long-x",
        "--report-to",
        "senior-fe-split-frontend-review-x",
        "--json",
    ]);
    out.assert_code(0);
    assert_eq!(out.json()["instance"], "fe-dev-term-context-menu-long-x");
    assert_eq!(
        out.json()["reports_to"],
        "senior-fe-split-frontend-review-x"
    );
}
