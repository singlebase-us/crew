use super::*;
use crate::launch::exec::launch;

fn sample_launch() -> Launch {
    Launch {
        program: "/usr/bin/pi".to_owned(),
        args: vec![
            "--model".to_owned(),
            "m".to_owned(),
            "--".to_owned(),
            "hi".to_owned(),
        ],
        env: vec![
            ("PATH".to_owned(), "/bin".to_owned()),
            ("CREW_HOME".to_owned(), "/h/.crew".to_owned()),
            ("CREW_STAFF".to_owned(), "fe-dev".to_owned()),
            ("PI_PROGRAM_STATUS".to_owned(), "1".to_owned()),
        ],
    }
}

fn sample_dispatch() -> Dispatch {
    Dispatch {
        name: "fe-dev-repo".to_owned(),
        cwd: PathBuf::from("/w/repo"),
        labels: vec![
            ("crew".to_owned(), "1".to_owned()),
            ("crew.staff".to_owned(), "fe-dev".to_owned()),
            ("crew.project".to_owned(), "w-repo".to_owned()),
        ],
        caller: Some("t-boss".to_owned()),
    }
}

fn sample_plan(os: &'static str, target: Target) -> Plan {
    Plan {
        staff: StaffName::parse("fe-dev").unwrap(),
        instance: "fe-dev-repo".to_owned(),
        project_key: "w-repo".to_owned(),
        cwd: PathBuf::from("/w/repo"),
        target,
        prompt_bytes: 0,
        warnings: Vec::new(),
        prompt_file: None,
        os,
        session: None,
    }
}

#[test]
fn windows_dispatch_uses_connect_without_env_prefix() {
    let target = target("windows", Some(sample_dispatch()), sample_launch()).unwrap();
    let Target::HcConnect(spec) = target.clone() else {
        panic!("原生 Windows 派活应走 hc connect：{target:?}");
    };
    assert_eq!(
        spec.argv,
        vec!["/usr/bin/pi", "--model", "m", "--", "hi"],
        "argv 从 agent 开始，没有 env 前缀"
    );
    assert_eq!(spec.env, sample_launch().env);
    assert_eq!(spec.labels, sample_dispatch().labels);
    assert_eq!(spec.caller.as_deref(), Some("t-boss"));
    assert_eq!(spec.name, "fe-dev-repo");
    assert_eq!(spec.cwd, PathBuf::from("/w/repo"));

    let plan = sample_plan("windows", target);
    let DryRun::Connect {
        hc,
        request_line,
        params,
    } = dry_run(&plan, Path::new(r"C:\hc\hc.exe")).unwrap()
    else {
        panic!("Windows 派活的 dry-run 是 connect 形状");
    };
    assert_eq!(hc, PathBuf::from(r"C:\hc\hc.exe"));
    assert_eq!(request_line, spec.request_line());
    assert_eq!(params, spec.params());
}

#[test]
fn linux_dispatch_argv_unchanged() {
    for os in ["linux", "macos"] {
        let target = target(os, Some(sample_dispatch()), sample_launch()).unwrap();
        assert_eq!(
            target,
            Target::Hc(RunSpec {
                name: "fe-dev-repo".to_owned(),
                cwd: PathBuf::from("/w/repo"),
                labels: vec![
                    "crew=1".to_owned(),
                    "crew.staff=fe-dev".to_owned(),
                    "crew.project=w-repo".to_owned(),
                ],
                argv: [
                    "/usr/bin/env",
                    "PATH=/bin",
                    "CREW_HOME=/h/.crew",
                    "CREW_STAFF=fe-dev",
                    "PI_PROGRAM_STATUS=1",
                    "/usr/bin/pi",
                    "--model",
                    "m",
                    "--",
                    "hi",
                ]
                .map(str::to_owned)
                .to_vec(),
            }),
            "{os}"
        );
        let plan = sample_plan(os, target);
        let DryRun::Argv(argv) = dry_run(&plan, Path::new("hc")).unwrap() else {
            panic!("{os} 的 dry-run 是 argv");
        };
        assert_eq!(&argv[..4], ["hc", "run", "--bg", "--json"]);
        assert_eq!(
            argv[argv.len() - 6..],
            [
                "PI_PROGRAM_STATUS=1",
                "/usr/bin/pi",
                "--model",
                "m",
                "--",
                "hi"
            ]
        );
    }
}

#[test]
fn foreground_dry_run_shape_follows_platform() {
    let launch = sample_launch();
    let unix = sample_plan("linux", target("linux", None, launch.clone()).unwrap());
    assert_eq!(
        dry_run(&unix, Path::new("hc")).unwrap(),
        DryRun::Argv(launch.wrapped_argv().unwrap())
    );
    let windows = sample_plan("windows", target("windows", None, launch.clone()).unwrap());
    assert_eq!(
        dry_run(&windows, Path::new("hc")).unwrap(),
        DryRun::Foreground {
            env: launch.env.clone(),
            argv: ["/usr/bin/pi", "--model", "m", "--", "hi"]
                .map(str::to_owned)
                .to_vec(),
            cwd: PathBuf::from("/w/repo"),
        }
    );
}

#[test]
fn launch_refuses_foreground_plan() {
    let plan = sample_plan("linux", Target::Foreground(sample_launch()));
    assert_eq!(launch(&plan).unwrap_err().exit_code(), 1);
}

/// 拼装只有一份：`run::plan` 给 agent 的系统提示，就是 `Sources::load` + `render` 的结果。
#[test]
fn sources_render_matches_plan_system_prompt() {
    let tmp = tempfile::tempdir().unwrap();
    let home = CrewHome::at(tmp.path().join("crew")).unwrap();
    let repo = tmp.path().join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    let staff = StaffName::parse("fe-dev").unwrap();
    let paths = home.staff(&staff);
    std::fs::create_dir_all(paths.dir()).unwrap();
    std::fs::write(
        paths.profile_toml(),
        "name = \"fe-dev\"\ntitle = \"FE\"\nagent = \"pi\"\nscope = \"global\"\n",
    )
    .unwrap();
    std::fs::write(paths.profile_md(), "# fe-dev\n\nwrites the web UI\n").unwrap();
    std::fs::write(
        paths.memory_toml(),
        "[[entry]]\nid = \"7a01\"\ntext = \"use pnpm\"\ncreated = 2026-11-20\n",
    )
    .unwrap();
    let project = Project::detect(&repo).unwrap();

    let program = std::env::current_exe().unwrap();
    let env = Environment {
        path: Some("/usr/bin:/bin".into()),
        hc_terminal_id: None,
        user_home: Some(tmp.path().to_path_buf()),
        crew_exe: PathBuf::from("/opt/crew/bin/crew"),
        agent_overrides: HashMap::from([("CREW_PI", program.into_os_string())]),
        today: NaiveDate::from_ymd_opt(2026, 11, 27),
        os: "linux",
        temp_dir: tmp.path().join("tmp"),
    };
    let req = Request {
        staff: "fe-dev".to_owned(),
        task: None,
        cwd: repo.clone(),
        report_to: None,
        name: None,
        dry_run: true,
        resume: None,
        labels: Vec::new(),
    };
    let plan = plan(&home, &req, &env, || Ok(Vec::new())).unwrap();
    let Target::Foreground(launch) = plan.target else {
        panic!("不带 --task 是前台交互");
    };
    let at = launch
        .args
        .iter()
        .position(|a| a == "--append-system-prompt")
        .unwrap();
    let from_plan = &launch.args[at + 1];

    let sources = Sources::load(&home, &staff, Some(&project), env.today.unwrap()).unwrap();
    let rendered = sources
        .render(&RenderVars {
            instance: &plan.instance,
            report_to: "",
            crew: &env.crew_exe,
            interactive: true,
        })
        .unwrap();
    assert_eq!(from_plan, &rendered);
    assert!(rendered.contains("use pnpm"), "{rendered}");
}

/// 预算预查（`PathsOnly`）只算路径：不建目录、不写文件，claude 的插件名检查也不在那里跑。
#[test]
fn side_files_paths_only_writes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let home = CrewHome::at(tmp.path().join("crew")).unwrap();
    let staff = StaffName::parse("fe-dev").unwrap();
    let skills = [ResolvedSkill {
        name: "tidy".to_owned(),
        dir: tmp.path().join("skills/tidy"),
    }];
    let mut planned_any = false;
    for kind in Agent::ALL {
        for skills in [&skills[..], &[][..]] {
            for commander in [false, true] {
                let files = side_files(
                    &home,
                    &staff,
                    kind,
                    skills,
                    commander,
                    SideFilesMode::PathsOnly,
                )
                .unwrap();
                planned_any |= files.claude_plugin_dir.is_some();
                planned_any |= files.pi_extension.is_some();
                planned_any |= files.pi_commander.is_some();
            }
        }
    }
    assert!(planned_any, "至少有一种组合要用附属文件");
    assert!(!home.cache_dir().exists(), "只算路径不能碰磁盘");
}

/// 预查的路径与真正写出来的是同一批（PLAN §4.11 第 5 项：预查超限就一个文件都不写）。
#[test]
fn side_files_written_paths_are_the_planned_ones() {
    let tmp = tempfile::tempdir().unwrap();
    let home = CrewHome::at(tmp.path().join("crew")).unwrap();
    let staff = StaffName::parse("fe-dev").unwrap();
    let skill_dir = tmp.path().join("skills/tidy");
    std::fs::create_dir_all(&skill_dir).unwrap();
    std::fs::write(skill_dir.join("SKILL.md"), "---\nname: tidy\n---\n").unwrap();
    let skills = [ResolvedSkill {
        name: "tidy".to_owned(),
        dir: skill_dir,
    }];
    let crew_exe = Path::new("/opt/crew/bin/crew");
    let servers: [ResolvedServer; 0] = [];
    for kind in Agent::ALL {
        for skills in [&skills[..], &[][..]] {
            for commander in [false, true] {
                let planned = side_files(
                    &home,
                    &staff,
                    kind,
                    skills,
                    commander,
                    SideFilesMode::PathsOnly,
                )
                .unwrap();
                let written = side_files(
                    &home,
                    &staff,
                    kind,
                    skills,
                    commander,
                    SideFilesMode::Write {
                        crew_exe,
                        servers: &servers,
                    },
                )
                .unwrap();
                let case = format!(
                    "{} skills={} commander={commander}",
                    kind.name(),
                    !skills.is_empty()
                );
                assert_eq!(
                    planned.claude_plugin_dir, written.claude_plugin_dir,
                    "{case}"
                );
                assert_eq!(planned.pi_extension, written.pi_extension, "{case}");
                assert_eq!(planned.pi_commander, written.pi_commander, "{case}");
                for path in [
                    &written.claude_plugin_dir,
                    &written.pi_extension,
                    &written.pi_commander,
                ]
                .into_iter()
                .flatten()
                {
                    assert!(path.exists(), "{} 没写出来（{case}）", path.display());
                }
            }
        }
    }
}
