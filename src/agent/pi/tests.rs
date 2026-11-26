use super::*;
use crate::agent::tests::{ctx, profile, prompt, servers, staff};
use crate::config::skills::ResolvedSkill;
use std::path::{Path, PathBuf};

#[test]
fn session_args() {
    let staff = staff();
    let p = profile("pi", "");
    let id = "0b7c2a4e-3f1d-4c5b-9a8e-1d2c3b4a5f60";
    let program = Path::new("/n/bin/pi");
    let tail = [
        "--append-system-prompt",
        "## 成员规程\n\n你是 fe-dev。",
        "--",
        "任务文件：/w/task.md\n\n做 A。",
    ];
    for (session, head) in [
        (Session::Fresh(id.to_owned()), vec!["--session-id", id]),
        (Session::Resume(id.to_owned()), vec!["--session", id]),
        (Session::ResumeLast, vec!["--continue"]),
    ] {
        let mut c = ctx(&staff, program);
        c.session = Some(&session);
        let l = launch(&p, &prompt(), &c).unwrap();
        let want: Vec<&str> = head.iter().copied().chain(tail).collect();
        assert_eq!(l.args, want, "{session:?}");
    }
}

#[test]
fn argv_exact() {
    let staff = staff();
    let p = profile(
        "pi",
        "model = \"magpie/group/ds-group:high\"\nargs = [\"--thinking\", \"high\"]\n",
    );
    let l = launch(&p, &prompt(), &ctx(&staff, Path::new("/n/bin/pi"))).unwrap();
    assert_eq!(l.program, "/n/bin/pi");
    assert_eq!(
        l.args,
        [
            "--append-system-prompt",
            "## 成员规程\n\n你是 fe-dev。",
            "--model",
            "magpie/group/ds-group:high",
            "--thinking",
            "high",
            "--",
            "任务文件：/w/task.md\n\n做 A。",
        ]
    );
    assert_eq!(
        l.env,
        [
            (
                "PATH".to_owned(),
                "/home/u/.nvm/bin:/usr/bin:/bin".to_owned()
            ),
            ("CREW_HOME".to_owned(), "/home/u/.crew".to_owned()),
            ("CREW_STAFF".to_owned(), "fe-dev".to_owned()),
            ("PI_PROGRAM_STATUS".to_owned(), "1".to_owned()),
        ]
    );
}

#[test]
fn windows_argv_uses_prompt_path() {
    let staff = staff();
    let p = profile("pi", "model = \"m\"\n");
    let mut pr = prompt();
    pr.system_file = Some(PathBuf::from("/t/crew/hc-fe-dev-x-12-1763900000000.md"));
    let l = launch(&p, &pr, &ctx(&staff, Path::new("/n/bin/pi"))).unwrap();
    assert_eq!(
        l.args,
        [
            "--append-system-prompt",
            "/t/crew/hc-fe-dev-x-12-1763900000000.md",
            "--model",
            "m",
            "--",
            "任务文件：/w/task.md\n\n做 A。",
        ]
    );
}

#[test]
fn message_after_double_dash() {
    let staff = staff();
    for message in ["@notes.md 先读这个", "-p 不是参数", "--help"] {
        let mut pr = prompt();
        pr.first_message = Some(message.to_owned());
        let p = profile("pi", "args = [\"--offline\"]\n");
        let l = launch(&p, &pr, &ctx(&staff, Path::new("/n/bin/pi"))).unwrap();
        let n = l.args.len();
        assert_eq!(l.args[n - 2..], ["--", message], "{message}");
        assert_eq!(l.args.iter().filter(|a| *a == "--").count(), 1);
        // profile.args 在 `--` 之前，仍按选项解析。
        assert_eq!(l.args[n - 3], "--offline");
    }
}

#[test]
fn skills_appended_as_skill_dirs() {
    let staff = staff();
    let skills = [
        ResolvedSkill {
            name: "alpha".to_owned(),
            dir: PathBuf::from("/c/staff/fe-dev/skills/alpha"),
        },
        ResolvedSkill {
            name: "commit".to_owned(),
            dir: PathBuf::from("/home/u/.agents/skills/commit"),
        },
    ];
    let mut c = ctx(&staff, Path::new("/n/bin/pi"));
    c.skills = &skills;
    let l = launch(&profile("pi", ""), &prompt(), &c).unwrap();
    assert_eq!(
        l.args[2..],
        [
            "--skill",
            "/c/staff/fe-dev/skills/alpha",
            "--skill",
            "/home/u/.agents/skills/commit",
            "--",
            "任务文件：/w/task.md\n\n做 A。",
        ]
    );
}

#[test]
fn interactive_argv_exact() {
    let staff = staff();
    let p = profile("pi", "args = [\"--thinking\", \"high\"]\n");
    let mut pr = prompt();
    pr.first_message = None;
    let l = launch(&p, &pr, &ctx(&staff, Path::new("/n/bin/pi"))).unwrap();
    assert_eq!(
        l.args,
        [
            "--append-system-prompt",
            "## 成员规程\n\n你是 fe-dev。",
            "--thinking",
            "high",
        ]
    );
}

#[test]
fn extension_flag_after_skills() {
    let staff = staff();
    let skills = vec![ResolvedSkill {
        name: "alpha".to_owned(),
        dir: PathBuf::from("/s/alpha"),
    }];
    let mut c = ctx(&staff, Path::new("/n/bin/pi"));
    c.skills = &skills;
    c.pi_extension = Some(Path::new("/home/u/.crew/cache/pi-extension/fe-dev.js"));
    let mut pr = prompt();
    pr.first_message = None;
    let l = launch(
        &profile("pi", "args = [\"--thinking\", \"high\"]\n"),
        &pr,
        &c,
    )
    .unwrap();
    assert_eq!(
        l.args,
        [
            "--append-system-prompt",
            "## 成员规程\n\n你是 fe-dev。",
            "--skill",
            "/s/alpha",
            "-e",
            "/home/u/.crew/cache/pi-extension/fe-dev.js",
            "--thinking",
            "high",
        ]
    );
}

fn crew_server() -> McpServer {
    McpServer {
        command: "/opt/crew/bin/crew".to_owned(),
        args: vec!["mcp".to_owned(), "--staff".to_owned(), "fe-dev".to_owned()],
        crew_home: "/home/u/.crew".to_owned(),
    }
}

const CREW_LINE: &str = "  pi.registerMcpServer(\"crew\", {\"args\":[\"mcp\",\"--staff\",\"fe-dev\"],\"command\":\"/opt/crew/bin/crew\",\"env\":{\"CREW_HOME\":\"/home/u/.crew\"},\"exposure\":\"direct\"});\n";

#[test]
fn extension_file_registers_crew_then_extra_servers() {
    let staff = staff();
    let source = extension_source(&staff, &crew_server(), &servers()).unwrap();
    assert_eq!(
        source,
        format!(
            "// MCP extension crew generated for staff member fe-dev: rewritten on every start, do not edit by hand.\n\
             export default function (pi) {{\n\
             {CREW_LINE}  \
             pi.registerMcpServer(\"kanzo\", {{\"command\":\"/opt/kanzo\",\"args\":[\"mcp\"],\"env\":{{\"KANZO_DB\":\"/d/k.db\"}}}});\n  \
             pi.registerMcpServer(\"jira\", {{\"url\":\"https://j.example/mcp\",\"headers\":{{\"X-Token\":\"${{JIRA_TOKEN}}\"}}}});\n\
             }}\n"
        )
    );
}

#[test]
fn extension_file_always_has_crew_server() {
    let staff = staff();
    let dir = tempfile::tempdir().unwrap();
    let home = CrewHome::at(dir.path()).unwrap();
    let exe = Path::new("/opt/crew/bin/crew");
    let path = write_extension(&home, &staff, exe, &servers()).unwrap();
    assert_eq!(path, home.pi_extension_file(&staff));
    // 没有额外 MCP 时仍然写，只注册 crew；CREW_HOME 用数据目录的绝对路径。
    let path = write_extension(&home, &staff, exe, &[]).unwrap();
    let home_json = serde_json::to_string(home.root().to_str().unwrap()).unwrap();
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        format!(
            "// MCP extension crew generated for staff member fe-dev: rewritten on every start, do not edit by hand.\n\
             export default function (pi) {{\n  \
             pi.registerMcpServer(\"crew\", {{\"args\":[\"mcp\",\"--staff\",\"fe-dev\"],\"command\":\"/opt/crew/bin/crew\",\"env\":{{\"CREW_HOME\":{home_json}}},\"exposure\":\"direct\"}});\n\
             }}\n"
        )
    );
}

#[test]
fn commander_extension_after_mcp_extension_with_crew_bin() {
    let staff = staff();
    let mut c = ctx(&staff, Path::new("/n/bin/pi"));
    c.pi_extension = Some(Path::new("/home/u/.crew/cache/pi-extension/fe-dev.js"));
    c.pi_commander = Some(Path::new("/home/u/.crew/cache/pi-commander/index.ts"));
    let mut pr = prompt();
    pr.first_message = None;
    let l = launch(&profile("pi", "args = [\"-ne\"]\n"), &pr, &c).unwrap();
    assert_eq!(
        l.args,
        [
            "--append-system-prompt",
            "## 成员规程\n\n你是 fe-dev。",
            "-e",
            "builtin:mcp",
            "-e",
            "/home/u/.crew/cache/pi-extension/fe-dev.js",
            "-e",
            "/home/u/.crew/cache/pi-commander/index.ts",
            "-ne",
        ]
    );
    assert_eq!(
        l.env.last().unwrap(),
        &(
            "CREW_BIN".to_owned(),
            c.crew_exe.to_str().unwrap().to_owned()
        )
    );
    // 没有 Commander 扩展时既不加 -e 也不加 CREW_BIN。
    c.pi_commander = None;
    let l = launch(&profile("pi", ""), &pr, &c).unwrap();
    assert!(!l.env.iter().any(|(k, _)| k == "CREW_BIN"), "{:?}", l.env);
    assert_eq!(l.args.iter().filter(|a| *a == "-e").count(), 1);
}

#[test]
fn commander_files_are_the_embedded_sources() {
    let dir = tempfile::tempdir().unwrap();
    let home = CrewHome::at(dir.path()).unwrap();
    let entry = write_commander(&home).unwrap();
    assert_eq!(
        entry,
        home.cache_dir().join("pi-commander").join("index.ts")
    );
    assert_eq!(entry, commander_entry(&home));
    // 再写一次（下一次上岗）照样覆盖成当前二进制里的版本。
    std::fs::write(&entry, "stale").unwrap();
    write_commander(&home).unwrap();
    let read = |name: &str| std::fs::read_to_string(commander_dir(&home).join(name)).unwrap();
    assert_eq!(
        read("index.ts"),
        include_str!("../../../pi-extension/src/index.ts")
    );
    assert_eq!(
        read("commander.ts"),
        include_str!("../../../pi-extension/src/commander.ts")
    );
    // 入口按相对路径引纯函数文件，两者必须在同一目录。
    assert!(read("index.ts").contains("from \"./commander.ts\""));
}

#[test]
fn only_commander_role_wants_the_extension() {
    assert!(!wants_commander(&profile("pi", "")));
    assert!(!wants_commander(&profile("pi", "role = \"staff\"\n")));
    assert!(wants_commander(&profile("pi", "role = \"commander\"\n")));
}

#[test]
fn no_extensions_flag_loads_builtin_mcp_back() {
    let staff = staff();
    for flag in ["-ne", "--no-extensions"] {
        let mut c = ctx(&staff, Path::new("/n/bin/pi"));
        c.pi_extension = Some(Path::new("/c/cache/pi-extension/fe-dev.js"));
        let mut pr = prompt();
        pr.first_message = None;
        let p = profile("pi", &format!("args = [\"{flag}\"]\n"));
        let l = launch(&p, &pr, &c).unwrap();
        assert_eq!(
            l.args,
            [
                "--append-system-prompt",
                "## 成员规程\n\n你是 fe-dev。",
                "-e",
                "builtin:mcp",
                "-e",
                "/c/cache/pi-extension/fe-dev.js",
                flag,
            ],
            "{flag}"
        );
    }
}
