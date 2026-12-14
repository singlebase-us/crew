use super::binary::{Lookup, is_executable, probe_version, script_refused, windows_lookup};
use super::*;
use crate::config::mcp::{ResolvedServer, ToolExposure};
use crate::infra::home::StaffName;
use crate::staff::profile::Profile;

#[test]
fn from_hc_agent_recognizes_three_agents() {
    assert_eq!(Agent::from_hc_agent("pi"), Some(Agent::Pi));
    assert_eq!(Agent::from_hc_agent("claude"), Some(Agent::Claude));
    assert_eq!(Agent::from_hc_agent("codex"), Some(Agent::Codex));
    // 本机实测：Commander 外壳报 zsh，已结束的 crew 实例报 env。
    for other in ["zsh", "env", "bash", "", "Pi", "node"] {
        assert_eq!(Agent::from_hc_agent(other), None, "{other}");
    }
}

#[test]
fn native_skill_dirs_per_agent() {
    let home = Path::new("/h");
    let dirs = |k: Agent| k.native_skill_dirs(home);
    assert_eq!(
        dirs(Agent::Pi),
        [
            Path::new("/h/.pi/agent/skills"),
            Path::new("/h/.agents/skills")
        ]
    );
    assert_eq!(dirs(Agent::Claude), [Path::new("/h/.claude/skills")]);
    assert_eq!(
        dirs(Agent::Codex),
        [
            Path::new("/h/.agents/skills"),
            Path::new("/h/.codex/skills")
        ]
    );
}

#[test]
fn prompt_file_only_for_pi_claude_on_windows() {
    for os in ["windows", "linux", "macos"] {
        assert_eq!(prompt_via_file(Agent::Pi, os), os == "windows", "{os}");
        assert_eq!(prompt_via_file(Agent::Claude, os), os == "windows", "{os}");
        assert!(!prompt_via_file(Agent::Codex, os), "{os}");
    }
}

#[test]
fn table_marks_codex_without_fixed_skills() {
    let codex = Agent::Codex;
    assert_eq!(codex.name(), "codex");
    assert!(codex.system_prompt());
    assert!(!codex.fixed_skills());
    assert!(!codex.runtime_changes());
}

#[test]
fn missing_override_reports_not_found() {
    // 单元测试不能改进程环境（并行测试会互相影响），只验证解析器本身。
    assert!(!is_executable(Path::new(
        "/definitely/not/a/real/crew-agent"
    )));
    assert_eq!(
        probe_version(Path::new("/definitely/not/a/real/crew-agent")),
        None
    );
}

pub(crate) fn staff() -> StaffName {
    StaffName::parse("fe-dev").unwrap()
}

pub(crate) fn prompt() -> Prompt {
    Prompt {
        system: "## 成员规程\n\n你是 fe-dev。".to_owned(),
        system_file: None,
        first_message: Some("任务文件：/w/task.md\n\n做 A。".to_owned()),
    }
}

pub(crate) fn profile(agent: &str, extra: &str) -> Profile {
    Profile::parse_with_home(
        &format!("name = \"fe-dev\"\nagent = \"{agent}\"\nscope = \"global\"\n{extra}"),
        None,
    )
    .unwrap()
}

pub(crate) fn ctx<'a>(staff: &'a StaffName, program: &'a Path) -> Ctx<'a> {
    Ctx {
        program,
        crew_home: Path::new("/home/u/.crew"),
        staff,
        crew_exe: Path::new("/opt/crew/bin/crew"),
        path_env: "/home/u/.nvm/bin:/usr/bin:/bin",
        skills: &[],
        claude_plugin_dir: None,
        mcp: &[],
        pi_extension: None,
        commander: false,
        session: None,
        agent_args: &[],
    }
}

#[test]
fn session_from_argv_reads_pi_and_claude() {
    let id = "0b7c2a4e-3f1d-4c5b-9a8e-1d2c3b4a5f60";
    let argv = |agent: &str| -> Vec<String> {
        [
            "/usr/bin/env",
            "CREW_STAFF=fe-dev",
            agent,
            "--session-id",
            id,
            "--append-system-prompt",
            "x",
            "--",
            "msg",
        ]
        .map(str::to_owned)
        .to_vec()
    };
    assert_eq!(session_from_argv(&argv("/n/pi")).as_deref(), Some(id));
    assert_eq!(session_from_argv(&argv("/n/claude")).as_deref(), Some(id));
    for flag in ["--session", "--resume"] {
        let revived: Vec<String> = ["/n/pi", flag, id].map(str::to_owned).to_vec();
        assert_eq!(session_from_argv(&revived).as_deref(), Some(id), "{flag}");
    }
    let codex: Vec<String> = ["/usr/bin/env", "/n/codex", "--no-daemon", "--", "msg"]
        .map(str::to_owned)
        .to_vec();
    assert_eq!(session_from_argv(&codex), None);
    let bad: Vec<String> = ["/n/pi", "--session-id", "../../etc/passwd"]
        .map(str::to_owned)
        .to_vec();
    assert_eq!(session_from_argv(&bad), None, "不是 UUID 形状的不认");
}

#[test]
fn session_file_lookup() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path();
    let id = "0b7c2a4e-3f1d-4c5b-9a8e-1d2c3b4a5f60";
    let other = "1b7c2a4e-3f1d-4c5b-9a8e-1d2c3b4a5f60";
    assert_eq!(Agent::Pi.session_file(home, id), None, "目录不存在");
    let pi_dir = home.join(".pi/agent/sessions/--w-repo--");
    std::fs::create_dir_all(&pi_dir).unwrap();
    let pi_file = pi_dir.join(format!("2026-11-24T09-00-00-000Z_{id}.jsonl"));
    std::fs::write(&pi_file, "{}\n").unwrap();
    std::fs::write(
        pi_dir.join(format!("2026-11-24T09-00-00-000Z_{other}.jsonl")),
        "{}\n",
    )
    .unwrap();
    assert_eq!(Agent::Pi.session_file(home, id), Some(pi_file));
    let claude_dir = home.join(".claude/projects/-w-repo");
    std::fs::create_dir_all(&claude_dir).unwrap();
    let claude_file = claude_dir.join(format!("{id}.jsonl"));
    assert_eq!(Agent::Claude.session_file(home, id), None);
    std::fs::write(&claude_file, "{}\n").unwrap();
    assert_eq!(Agent::Claude.session_file(home, id), Some(claude_file));
    assert_eq!(Agent::Claude.session_file(home, other), None);
    assert_eq!(Agent::Pi.session_file(home, "*"), None);
    assert!(Agent::Pi.presets_session());
    assert!(Agent::Claude.presets_session());
    assert!(!Agent::Codex.presets_session());
}

/// 一个 stdio、一个 HTTP 的额外 MCP 服务器。
pub(crate) fn servers() -> Vec<ResolvedServer> {
    let parsed = crate::config::mcp::parse_private(
            "[mcp.kanzo]\ncommand = \"/opt/kanzo\"\nargs = [\"mcp\"]\nenv = { KANZO_DB = \"/d/k.db\" }\n\n[mcp.jira]\nurl = \"https://j.example/mcp\"\nheaders = { X-Token = \"${JIRA_TOKEN}\" }\n",
        )
        .unwrap();
    ["kanzo", "jira"]
        .iter()
        .map(|n| ResolvedServer {
            name: (*n).to_owned(),
            def: parsed[*n].clone(),
        })
        .collect()
}

#[test]
fn codex_note_mentions_budget_only_on_windows() {
    let windows = Agent::Codex.note("windows");
    assert_eq!(
        windows,
        format!(
            "{}; on native Windows, crew refuses to start the staff member when the command line exceeds 30000 UTF-16 units and nothing is truncated; WSL2 has no such limit",
            Agent::Codex.base_note()
        )
    );
    for os in ["linux", "macos"] {
        for kind in Agent::ALL {
            assert_eq!(kind.note(os), kind.base_note(), "{os} {kind:?}");
        }
    }
    for kind in [Agent::Pi, Agent::Claude] {
        assert_eq!(kind.note("windows"), kind.base_note());
    }
}

#[test]
fn arg_parts_follow_adapter_flags() {
    let staff = staff();
    let program = PathBuf::from("/usr/bin/codex");
    let mut ctx = ctx(&staff, &program);
    let servers = servers();
    ctx.mcp = &servers;
    let codex = codex::launch(&profile("codex", "model = \"m\"\n"), &prompt(), &ctx).unwrap();
    let parts = arg_parts(&codex.args, true);
    let pick = |want: ArgPart| -> Vec<&str> {
        codex
            .args
            .iter()
            .zip(&parts)
            .filter(|(_, p)| **p == want)
            .map(|(a, _)| a.as_str())
            .collect()
    };
    assert_eq!(pick(ArgPart::SystemPrompt).len(), 2);
    assert!(pick(ArgPart::SystemPrompt)[1].starts_with("developer_instructions="));
    assert_eq!(
        pick(ArgPart::FirstMessage),
        ["--", "任务文件：/w/task.md\n\n做 A。"]
    );
    assert_eq!(
        pick(ArgPart::Mcp).len(),
        2 * 9,
        "crew 4 条 + 额外 5 条，每条带 -c"
    );
    assert_eq!(
        pick(ArgPart::Other),
        ["-m", "m", "--no-daemon", codex::YOLO]
    );
    // 没有首条消息（前台交互）时末尾不算消息。
    assert!(!arg_parts(&codex.args, false).contains(&ArgPart::FirstMessage));
}

#[test]
fn env_wrapper_contains_path_home_staff() {
    let staff = staff();
    let program = Path::new("/home/u/.nvm/bin/pi");
    let l = launch(&profile("pi", ""), &prompt(), &ctx(&staff, program)).unwrap();
    let argv = l.wrapped_argv().unwrap();
    assert_eq!(
        argv,
        [
            "/usr/bin/env",
            "PATH=/home/u/.nvm/bin:/usr/bin:/bin",
            "CREW_HOME=/home/u/.crew",
            "CREW_STAFF=fe-dev",
            "PI_PROGRAM_STATUS=1",
            "/home/u/.nvm/bin/pi",
            "--append-system-prompt",
            "## 成员规程\n\n你是 fe-dev。",
            "--",
            "任务文件：/w/task.md\n\n做 A。",
        ]
    );

    // claude / codex 没有 PI_PROGRAM_STATUS，其余三项相同。
    for agent in ["claude", "codex"] {
        let program = Path::new("/usr/local/bin/x");
        let l = launch(&profile(agent, ""), &prompt(), &ctx(&staff, program)).unwrap();
        let argv = l.wrapped_argv().unwrap();
        assert_eq!(
            argv[..5],
            [
                "/usr/bin/env",
                "PATH=/home/u/.nvm/bin:/usr/bin:/bin",
                "CREW_HOME=/home/u/.crew",
                "CREW_STAFF=fe-dev",
                "/usr/local/bin/x",
            ],
            "{agent}"
        );
    }

    let bad = Launch {
        program: "/opt/a=b/pi".to_owned(),
        args: Vec::new(),
        env: Vec::new(),
    };
    assert_eq!(
        bad.wrapped_argv().unwrap_err().kind(),
        crate::ErrorKind::Invalid
    );
}

#[cfg(unix)]
#[test]
fn program_override_then_path_else_external() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let bin = tmp.path().join("bin");
    std::fs::create_dir(&bin).unwrap();
    let pi = bin.join("pi");
    std::fs::write(&pi, "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(&pi, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path_env = std::env::join_paths([tmp.path().join("empty"), bin.clone()]).unwrap();

    assert_eq!(Agent::Pi.program(None, Some(&path_env)).unwrap(), pi);
    assert_eq!(Agent::Pi.program(Some(pi.as_os_str()), None).unwrap(), pi);

    let err = Agent::Codex.program(None, Some(&path_env)).unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::External);
    assert!(err.hint().contains("CREW_CODEX"), "{}", err.hint());

    let missing = tmp.path().join("nope");
    let err = Agent::Pi
        .program(Some(missing.as_os_str()), Some(&path_env))
        .unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::External);
    assert_eq!(err.exit_code(), 3);
}

#[test]
fn windows_lookup_takes_exe_refuses_cmd() {
    let files = [
        "/a/pi.cmd",
        "/a/pi",
        "/b/pi.exe",
        "/b/claude.bat",
        "/c/codex.com",
    ];
    let is_file = |p: &Path| files.iter().any(|f| Path::new(f) == p);
    let dirs = || ["/a", "/b", "/c"].map(PathBuf::from);
    let pathext = ".COM;.EXE;.BAT;.CMD";

    // .cmd 排在前面的目录里也跳过，取后面目录的 .exe；扩展名不分大小写。
    assert_eq!(
        windows_lookup("pi", dirs(), pathext, is_file),
        Lookup::Found(PathBuf::from("/b/pi.exe"))
    );
    // 只有 .bat / .cmd：返回包装路径，由调用方拒绝。
    assert_eq!(
        windows_lookup("claude", dirs(), pathext, is_file),
        Lookup::ScriptOnly(PathBuf::from("/b/claude.bat"))
    );
    // .com 不接受，也不算 npm 包装。
    assert_eq!(
        windows_lookup("codex", dirs(), pathext, is_file),
        Lookup::NotFound
    );
    // PATHEXT 为空时按 Windows 默认值。
    assert_eq!(
        windows_lookup("pi", dirs(), "", is_file),
        Lookup::Found(PathBuf::from("/b/pi.exe"))
    );
    // PATHEXT 里没有 .EXE 时不找 .exe。
    assert_eq!(
        windows_lookup("pi", dirs(), ".CMD", is_file),
        Lookup::ScriptOnly(PathBuf::from("/a/pi.cmd"))
    );

    let err = script_refused(Agent::Pi, Path::new("/a/pi.cmd"));
    assert_eq!(err.exit_code(), 1);
    assert!(err.hint().contains("CREW_PI"), "{}", err.hint());
    assert!(err.hint().contains(".cmd"), "{}", err.hint());
}

#[test]
fn forbidden_args_match_exact_and_equals_forms() {
    for arg in [
        "-p",
        "--print",
        "--model=some-model",
        "-m",
        "--no-daemon",
        "developer_instructions=hello",
        "--thinking",
        "--effort=max",
        "model_reasoning_effort=high",
    ] {
        assert!(forbidden_arg(arg).is_some(), "{arg}");
    }
    for arg in [
        "high",
        "model_reasoning_summary=auto",
        "--allowed-tools",
        "developer_instructions_x",
    ] {
        assert!(forbidden_arg(arg).is_none(), "{arg}");
    }
}

#[test]
fn claude_and_codex_ignore_exposure() {
    // exposure、toolExposure 只对 pi 有意义；claude、codex 的参数和没写时逐字一致，也不因它拒绝启动。
    let staff = staff();
    let plain = servers();
    let exposed: Vec<ResolvedServer> = plain
        .iter()
        .map(|s| {
            let mut s = s.clone();
            s.def.exposure = Some("direct".to_owned());
            s.def.tool_exposure = ToolExposure::new(vec![
                ("search".to_owned(), "direct".to_owned()),
                ("get_*".to_owned(), "hidden".to_owned()),
            ]);
            s
        })
        .collect();
    for agent in ["claude", "codex"] {
        let mut c = ctx(&staff, Path::new("/c"));
        c.mcp = &plain;
        let want = argv::launch(&profile(agent, ""), &prompt(), &c).unwrap();
        c.mcp = &exposed;
        let got = argv::launch(&profile(agent, ""), &prompt(), &c).unwrap();
        assert_eq!(got.args, want.args, "{agent}");
        assert_eq!(got.env, want.env, "{agent}");
    }
}

#[test]
fn effort_maps_to_each_agent_flag() {
    // effort 紧跟 model：pi `--thinking`、claude `--effort`、codex `-c model_reasoning_effort="…"`。
    let staff = staff();
    let c = ctx(&staff, Path::new("/c"));
    let extra = "model = \"m\"\neffort = \"xhigh\"\nargs = [\"--verbose\"]\n";
    let pi = argv::launch(&profile("pi", extra), &prompt(), &c).unwrap();
    assert_eq!(
        pi.args,
        [
            "--append-system-prompt",
            "## 成员规程\n\n你是 fe-dev。",
            "--model",
            "m",
            "--thinking",
            "xhigh",
            "--verbose",
            "--",
            "任务文件：/w/task.md\n\n做 A。",
        ]
    );
    let claude = argv::launch(&profile("claude", extra), &prompt(), &c).unwrap();
    assert_eq!(
        claude.args,
        [
            "--append-system-prompt",
            "## 成员规程\n\n你是 fe-dev。",
            "--model",
            "m",
            "--effort",
            "xhigh",
            "--mcp-config",
            "{\"mcpServers\":{\"crew\":{\"args\":[\"mcp\",\"--staff\",\"fe-dev\"],\"command\":\"/opt/crew/bin/crew\",\"env\":{\"CREW_HOME\":\"/home/u/.crew\"}}}}",
            "--verbose",
            "--",
            "任务文件：/w/task.md\n\n做 A。",
        ]
    );
    let codex = argv::launch(&profile("codex", extra), &prompt(), &c).unwrap();
    assert_eq!(
        codex.args,
        [
            "-c",
            "developer_instructions=\"## 成员规程\\n\\n你是 fe-dev。\"",
            "-c",
            "mcp_servers.crew.command=\"/opt/crew/bin/crew\"",
            "-c",
            "mcp_servers.crew.args=[\"mcp\", \"--staff\", \"fe-dev\"]",
            "-c",
            "mcp_servers.crew.env.CREW_HOME=\"/home/u/.crew\"",
            "-c",
            "mcp_servers.crew.default_tools_approval_mode=\"approve\"",
            "-m",
            "m",
            "-c",
            "model_reasoning_effort=\"xhigh\"",
            "--no-daemon",
            codex::YOLO,
            "--verbose",
            "--",
            "任务文件：/w/task.md\n\n做 A。",
        ]
    );
    // 五档原样传给三种 agent（PLAN §4.25 的核对表：三家都接受 low..max）。
    for effort in Effort::ALL {
        let extra = format!("effort = \"{}\"\n", effort.as_str());
        for (agent, flag, value) in [
            ("pi", "--thinking", effort.as_str().to_owned()),
            ("claude", "--effort", effort.as_str().to_owned()),
            (
                "codex",
                "-c",
                format!("model_reasoning_effort=\"{}\"", effort.as_str()),
            ),
        ] {
            let l = argv::launch(&profile(agent, &extra), &prompt(), &c).unwrap();
            let at = l.args.iter().position(|a| *a == value).unwrap();
            assert_eq!(l.args[at - 1], flag, "{agent} {effort:?}");
        }
    }
}

#[test]
fn effort_conflict_only_for_pi_model_suffix() {
    let hit = effort_conflict(Agent::Pi, Some("magpie/ds:high"), Some(Effort::Max)).unwrap();
    assert_eq!(
        hit,
        (
            "model = \"magpie/ds:high\" already sets the pi thinking level with :high, which conflicts with effort = \"max\"".to_owned(),
            "keep one in profile.toml: drop the :high suffix from model, or remove effort (values: low|medium|high|xhigh|max)".to_owned(),
        )
    );
    for suffix in ["off", "minimal", "low", "medium", "xhigh", "max"] {
        let model = format!("p/id:{suffix}");
        assert!(
            effort_conflict(Agent::Pi, Some(&model), Some(Effort::Low)).is_some(),
            "{suffix}"
        );
    }
    // 不是 thinking 档位的冒号（如带端口或版本的模型名）、没写 effort、非 pi 都不算冲突。
    assert_eq!(
        effort_conflict(Agent::Pi, Some("host:8080/m"), Some(Effort::Low)),
        None
    );
    assert_eq!(
        effort_conflict(Agent::Pi, Some("p/id:v2"), Some(Effort::Low)),
        None
    );
    assert_eq!(effort_conflict(Agent::Pi, Some("p/id:high"), None), None);
    assert_eq!(effort_conflict(Agent::Pi, None, Some(Effort::High)), None);
    for agent in [Agent::Claude, Agent::Codex] {
        assert_eq!(
            effort_conflict(agent, Some("p/id:high"), Some(Effort::High)),
            None
        );
    }
}

#[test]
fn effort_args_hint_points_to_effort_field() {
    for name in ["--thinking", "--effort", "model_reasoning_effort"] {
        let (message, hint) = forbidden_arg_text(name);
        assert_eq!(
            message,
            format!("args contain {name}, which the adapter controls")
        );
        assert_eq!(
            hint,
            format!(
                "remove {name} and its value from args in profile.toml and set effort = \"<low|medium|high|xhigh|max>\" instead"
            )
        );
    }
    let (_, hint) = forbidden_arg_text("--model");
    assert!(hint.contains("use the model field"), "{hint}");
}

#[test]
fn codex_respects_profile_and_run_permissions() {
    let staff = staff();
    let mut pr = prompt();
    pr.first_message = None;
    let prefix = [
        "-c",
        "developer_instructions=\"## 成员规程\\n\\n你是 fe-dev。\"",
        "-c",
        "mcp_servers.crew.command=\"/opt/crew/bin/crew\"",
        "-c",
        "mcp_servers.crew.args=[\"mcp\", \"--staff\", \"fe-dev\"]",
        "-c",
        "mcp_servers.crew.env.CREW_HOME=\"/home/u/.crew\"",
        "-c",
        "mcp_servers.crew.default_tools_approval_mode=\"approve\"",
        "--no-daemon",
    ];
    for (args, add_default) in [
        (&["-a", "on-request"][..], false),
        (&["--approve-for-me"], false),
        (&["--yolo"], false),
        (&["-s", "read-only"], false),
        (&["-c", "approval_policy=never"], false),
        (&["--config", "sandbox_mode=\"read-only\""], false),
        (&["--config=approval_policy=on-request"], false),
        (&["-csandbox_mode=read-only"], false),
        (&["-c", "other.approval_policy=never"], true),
        (&["--config=other=sandbox_mode=read-only"], true),
        (&["--profile", "dev"], true),
    ] {
        let mut want = prefix.to_vec();
        if add_default {
            want.push(codex::YOLO);
        }
        want.extend_from_slice(args);
        let mut p = profile("codex", &format!("args = {args:?}\n"));
        let mut c = ctx(&staff, Path::new("/n/bin/codex"));
        assert_eq!(
            argv::launch(&p, &pr, &c).unwrap().args,
            want,
            "profile {args:?}"
        );
        let passthrough = std::mem::take(&mut p.args);
        c.agent_args = &passthrough;
        assert_eq!(
            argv::launch(&p, &pr, &c).unwrap().args,
            want,
            "run {args:?}"
        );
    }
}
