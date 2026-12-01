use super::*;
use crate::launch::prompt;

const BOSS: &str = "boss";

struct Fixture {
    tmp: tempfile::TempDir,
    home: CrewHome,
    staff: StaffName,
    exe: PathBuf,
}

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 11, 27).unwrap()
}

/// 一个 commander（`profile` 是 `role` 之外的 profile.toml 行）和一个假的 crew 二进制。
fn fixture(profile: &str) -> Fixture {
    let tmp = tempfile::tempdir().unwrap();
    let home = CrewHome::at(tmp.path().join("crew")).unwrap();
    let staff = StaffName::parse(BOSS).unwrap();
    let paths = home.staff(&staff);
    std::fs::create_dir_all(paths.dir()).unwrap();
    std::fs::write(
        paths.profile_toml(),
        format!("name = \"boss\"\ntitle = \"Commander\"\nagent = \"pi\"\nrole = \"commander\"\n{profile}"),
    )
    .unwrap();
    std::fs::write(paths.profile_md(), "# boss\n\nruns the team\n").unwrap();
    let exe = tmp.path().join("crew-bin");
    std::fs::write(&exe, b"v1").unwrap();
    Fixture {
        tmp,
        home,
        staff,
        exe,
    }
}

impl Fixture {
    fn dir(&self, name: &str) -> PathBuf {
        let dir = self.tmp.path().join(name);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn memory(&self, toml: &str) {
        std::fs::write(self.home.staff(&self.staff).memory_toml(), toml).unwrap();
    }

    fn refresh(&self) -> Refreshed {
        refresh_with(&self.home, &self.staff, &self.exe, today())
    }

    fn index(&self) -> Index {
        read_index(&self.home)
            .unwrap()
            .expect("index.json 应已写出")
    }

    fn prompts(&self) -> Vec<PromptEntry> {
        let index = self.index();
        assert_eq!(index.commanders.len(), 1, "{index:?}");
        index.commanders[0].prompts.clone()
    }

    fn roots(&self) -> Vec<Option<PathBuf>> {
        self.prompts().into_iter().map(|p| p.root).collect()
    }
}

fn memory_for(project: &Path, until: Option<&str>) -> String {
    let until = until.map(|d| format!("until = {d}\n")).unwrap_or_default();
    format!(
        "[[entry]]\nid = \"7a01\"\ntitle = \"uses pnpm\"\ntext = \"run pnpm, not npm\"\nproject = {}\ncreated = 2026-11-20\n{until}",
        crate::testutil::toml_str(&project.to_string_lossy())
    )
}

fn canonical(path: &Path) -> PathBuf {
    Project::detect(path).unwrap().root().to_path_buf()
}

#[test]
fn renders_one_file_per_project_and_a_global_one() {
    let f = fixture("scope = \"global\"\n");
    let repo = f.dir("repo");
    f.memory(&memory_for(&repo, None));
    let out = f.refresh();
    assert!(
        out.warnings.is_empty() && out.failures.is_empty(),
        "{out:?}"
    );

    let prompts = f.prompts();
    assert_eq!(f.roots(), vec![None, Some(canonical(&repo))]);
    assert_eq!(prompts[0].file.as_deref(), Some("boss/_.md"));
    let project = Project::detect(&repo).unwrap();
    let project = Project::new(project.root(), project.root());
    assert_eq!(
        prompts[1].file.as_deref(),
        Some(format!("boss/{}.md", project.key()).as_str())
    );
    // 内容与 crew run 同一份拼装。
    for (entry, project) in prompts.iter().zip([None, Some(&project)]) {
        let expected = Sources::load(&f.home, &f.staff, project, today())
            .unwrap()
            .render(&RenderVars {
                instance: "",
                report_to: "",
                crew: &f.exe,
                interactive: false,
            })
            .unwrap();
        let text = std::fs::read_to_string(prompts_dir(&f.home).join(entry.file.as_ref().unwrap()))
            .unwrap();
        assert_eq!(text, expected);
        assert_eq!(entry.chars, Some(expected.chars().count()));
    }
    assert!(
        std::fs::read_to_string(prompts_dir(&f.home).join("boss/_.md"))
            .unwrap()
            .contains("runs the team")
    );
    assert!(pi::commander_dir(&f.home).join("teamup.md").is_file());
    let index = f.index();
    assert_eq!(index.format, INDEX_FORMAT);
    assert_eq!(index.teamup.file, "../teamup.md");
}

#[test]
fn project_set_comes_from_memory_and_projects() {
    // 项目只来自记忆的 project 与 profile 的 projects；glob 命中但没被记忆引用的目录不渲染。
    let f = fixture("");
    let listed = f.dir("listed");
    let globbed = f.tmp.path().join("globbed");
    let by_memory = f.dir("globbed/by-memory");
    f.dir("globbed/unused");
    let missing = f.tmp.path().join("missing");
    let outside = f.dir("outside");
    let glob = format!("{}/*", globbed.display());
    std::fs::write(
        f.home.staff(&f.staff).profile_toml(),
        format!(
            "name = \"boss\"\ntitle = \"Commander\"\nagent = \"pi\"\nrole = \"commander\"\nscope = \"project\"\nprojects = [{}, {}, {}]\n",
            crate::testutil::toml_str(&listed.to_string_lossy()),
            crate::testutil::toml_str(&glob),
            crate::testutil::toml_str(&missing.to_string_lossy()),
        ),
    )
    .unwrap();
    let mut memory = memory_for(&by_memory, None);
    // 不可用的项目（不在 projects 里）与过期条目的项目都不渲染。
    memory.push_str(&memory_for(&outside, None).replace("7a01", "7a02"));
    memory.push_str(&memory_for(&f.dir("expired"), Some("2026-11-01")).replace("7a01", "7a03"));
    f.memory(&memory);

    let out = f.refresh();
    assert!(out.failures.is_empty(), "{out:?}");
    let mut expected = vec![Some(canonical(&by_memory)), Some(canonical(&listed))];
    expected.sort();
    assert_eq!(f.roots(), expected, "scope = project 没有 _.md");
}

#[test]
fn over_limit_project_becomes_an_error_entry() {
    let f = fixture("scope = \"global\"\n");
    let repo = f.dir("repo");
    f.memory(&memory_for(&repo, None));
    assert!(f.refresh().failures.is_empty());
    std::fs::write(
        f.home.staff(&f.staff).profile_md(),
        "字".repeat(prompt::TOTAL_MAX_CHARS + 1),
    )
    .unwrap();

    let out = f.refresh();
    assert_eq!(out.failures.len(), 2, "{out:?}");
    let prompts = f.prompts();
    assert_eq!(f.roots(), vec![None, Some(canonical(&repo))]);
    for entry in &prompts {
        assert_eq!(entry.file, None);
        assert_eq!(entry.chars, None);
        assert_eq!(
            entry.error.as_deref(),
            Some(out.failures[0].message()),
            "error 与渲染的拒绝同文"
        );
    }
    let left: Vec<_> = std::fs::read_dir(prompts_dir(&f.home).join(BOSS))
        .unwrap()
        .collect();
    assert!(left.is_empty(), "旧文件已删：{left:?}");
    let warnings = refresh(&f.home, &f.staff);
    assert!(
        warnings
            .iter()
            .all(|w| w.starts_with("crew: ") && w.contains("\nhint: ")),
        "{warnings:?}"
    );
}

#[test]
fn non_commander_is_removed_from_the_index() {
    let f = fixture("scope = \"global\"\n");
    assert!(f.refresh().failures.is_empty());
    let other = StaffName::parse("aide").unwrap();
    let other_paths = f.home.staff(&other);
    std::fs::create_dir_all(other_paths.dir()).unwrap();
    std::fs::write(
        other_paths.profile_toml(),
        "name = \"aide\"\ntitle = \"Aide\"\nagent = \"pi\"\nrole = \"commander\"\nscope = \"global\"\n",
    )
    .unwrap();
    assert!(
        refresh_with(&f.home, &other, &f.exe, today())
            .failures
            .is_empty()
    );
    assert_eq!(f.index().commanders.len(), 2);

    // 改成普通员工：目录和条目都删。
    let profile = f.home.staff(&f.staff).profile_toml();
    let text = std::fs::read_to_string(&profile).unwrap();
    std::fs::write(&profile, text.replace("role = \"commander\"\n", "")).unwrap();
    let out = f.refresh();
    assert!(out.warnings.is_empty(), "{out:?}");
    let index = f.index();
    assert_eq!(
        index
            .commanders
            .iter()
            .map(|c| c.staff.as_str())
            .collect::<Vec<_>>(),
        ["aide"]
    );
    assert!(!prompts_dir(&f.home).join(BOSS).exists());

    // 删除员工（profile.toml 不在了）同样删。
    std::fs::remove_dir_all(f.home.staff(&other).profile_toml().parent().unwrap()).unwrap();
    let out = refresh_with(&f.home, &other, &f.exe, today());
    assert!(out.warnings.is_empty(), "{out:?}");
    assert!(f.index().commanders.is_empty());
    assert!(!prompts_dir(&f.home).join("aide").exists());

    // 从没当过 commander 的员工：什么都不写。
    let tmp = tempfile::tempdir().unwrap();
    let home = CrewHome::at(tmp.path().join("crew")).unwrap();
    let paths = home.staff(&other);
    std::fs::create_dir_all(paths.dir()).unwrap();
    std::fs::write(
        paths.profile_toml(),
        "name = \"aide\"\ntitle = \"Aide\"\nagent = \"pi\"\nscope = \"global\"\n",
    )
    .unwrap();
    let out = refresh_with(&home, &other, &f.exe, today());
    assert!(out.warnings.is_empty() && out.failures.is_empty());
    assert!(!pi::commander_dir(&home).exists());
}

#[test]
fn stale_when_a_source_changes_or_appears() {
    let f = fixture("scope = \"global\"\n");
    std::fs::remove_file(f.home.staff(&f.staff).memory_toml()).ok();
    assert!(f.refresh().failures.is_empty());
    assert_eq!(stale_with(&f.home, &f.exe, today()), []);
    let entry = &f.prompts()[0];
    let memory_source = entry
        .sources
        .iter()
        .find(|s| s.path == f.home.staff(&f.staff).memory_toml())
        .unwrap();
    assert_eq!((memory_source.size, &memory_source.mtime_ns), (None, &None));

    // 出现：记忆文件从无到有。
    f.memory(&memory_for(&f.dir("repo"), None));
    let stale = stale_with(&f.home, &f.exe, today());
    let memory_path = f.home.staff(&f.staff).memory_toml();
    assert_eq!(
        stale,
        [Stale {
            staff: BOSS.to_owned(),
            root: None,
            reasons: vec![format!("{} appeared", memory_path.display())],
        }]
    );

    // 重渲染后不过期；改 PROFILE.md 又过期。
    assert!(f.refresh().failures.is_empty());
    assert_eq!(stale_with(&f.home, &f.exe, today()), []);
    let profile_md = f.home.staff(&f.staff).profile_md();
    std::fs::write(&profile_md, "# boss\n\nruns the whole team\n").unwrap();
    let stale = stale_with(&f.home, &f.exe, today());
    assert_eq!(stale.len(), 2, "两份文件都过期：{stale:?}");
    assert!(
        stale
            .iter()
            .all(|s| s.reasons == [format!("{} changed", profile_md.display())])
    );
    assert_eq!(
        stale_message(&stale).unwrap(),
        format!(
            "the pre-rendered Commander prompt is stale ({} changed)",
            profile_md.display()
        ),
        "原因去重"
    );
}

#[test]
fn stale_after_valid_until() {
    let f = fixture("scope = \"global\"\n");
    let repo = f.dir("repo");
    f.memory(&memory_for(&repo, Some("2026-12-01")));
    assert!(f.refresh().failures.is_empty());
    let prompts = f.prompts();
    assert_eq!(prompts[0].valid_until, None, "_.md 不注入带 project 的条目");
    assert_eq!(prompts[1].valid_until, NaiveDate::from_ymd_opt(2026, 12, 1));
    let text = std::fs::read_to_string(index_path(&f.home)).unwrap();
    assert!(text.contains("\"valid_until\": \"2026-12-01\""), "{text}");

    let last_valid = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
    assert_eq!(stale_with(&f.home, &f.exe, last_valid), []);
    let stale = stale_with(&f.home, &f.exe, last_valid.succ_opt().unwrap());
    assert_eq!(
        stale,
        [Stale {
            staff: BOSS.to_owned(),
            root: Some(canonical(&repo)),
            reasons: vec!["a memory entry expired after 2026-12-01".to_owned()],
        }]
    );
}

#[test]
fn stale_when_crew_exe_changes() {
    let f = fixture("scope = \"global\"\n");
    assert!(f.refresh().failures.is_empty());
    assert_eq!(stale_with(&f.home, &f.exe, today()), []);
    std::fs::write(&f.exe, b"v2 is longer").unwrap();
    let stale = stale_with(&f.home, &f.exe, today());
    assert_eq!(
        stale,
        [Stale {
            staff: BOSS.to_owned(),
            root: None,
            reasons: vec!["the crew binary changed".to_owned()],
        }]
    );
}

#[test]
fn index_without_known_format_reads_as_missing() {
    let f = fixture("scope = \"global\"\n");
    assert!(f.refresh().failures.is_empty());
    let path = index_path(&f.home);
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, text.replace("\"format\": 1", "\"format\": 99")).unwrap();
    assert_eq!(read_index(&f.home).unwrap(), None);
    assert_eq!(stale_with(&f.home, &f.exe, today()), []);
    // 下一次刷新从头重建。
    assert!(f.refresh().failures.is_empty());
    assert_eq!(f.index().format, INDEX_FORMAT);
}

#[test]
fn mcp_servers_written_with_the_run_order_and_config() {
    let f = fixture("scope = \"global\"\nmcp = [\"kanzo\"]\n");
    std::fs::write(
        f.home.config_toml(),
        "[mcp.kanzo]\nurl = \"http://localhost:4242/mcp\"\nexposure = \"direct\"\n\n[mcp.unused]\ncommand = \"/opt/unused\"\n",
    )
    .unwrap();
    std::fs::write(
        f.home.staff(&f.staff).mcp_toml(),
        "[mcp.notes]\ncommand = \"/opt/notes\"\nargs = [\"--stdio\"]\nexposure = \"hidden\"\n",
    )
    .unwrap();
    let out = f.refresh();
    assert!(
        out.warnings.is_empty() && out.failures.is_empty(),
        "{out:?}"
    );
    let entry = &f.index().commanders[0];
    assert_eq!(entry.mcp_error, None);
    // 私有的在前、再按引用顺序，与 `crew run` 的扩展文件相同；没引用的池中服务器不带。
    let configs: Vec<(String, String)> = entry
        .mcp
        .iter()
        .map(|s| (s.name.clone(), serde_json::to_string(&s.config).unwrap()))
        .collect();
    assert_eq!(
        configs,
        [
            (
                "notes".to_owned(),
                r#"{"command":"/opt/notes","args":["--stdio"],"exposure":"hidden"}"#.to_owned()
            ),
            (
                "kanzo".to_owned(),
                r#"{"url":"http://localhost:4242/mcp","exposure":"direct"}"#.to_owned()
            ),
        ]
    );
}

#[test]
fn no_mcp_keeps_the_index_entry_shape() {
    let f = fixture("scope = \"global\"\n");
    assert!(f.refresh().failures.is_empty());
    let entry = &f.index().commanders[0];
    assert_eq!((entry.mcp.as_slice(), &entry.mcp_error), (&[][..], &None));
    let text = std::fs::read_to_string(index_path(&f.home)).unwrap();
    assert!(!text.contains("\"mcp"), "没有服务器时不写 mcp 字段：{text}");
    // 旧 crew 写的条目（没有 mcp 字段）照样能读。
    let old: CommanderEntry = serde_json::from_str(r#"{"staff":"boss","prompts":[]}"#).unwrap();
    assert_eq!((old.mcp.len(), old.mcp_error), (0, None));
}

#[test]
fn unresolvable_mcp_is_recorded_and_warned_but_prompts_still_written() {
    let f = fixture("scope = \"global\"\nmcp = [\"kanzo\"]\n");
    let out = f.refresh();
    assert!(out.failures.is_empty(), "{out:?}");
    assert_eq!(out.warnings.len(), 1, "{out:?}");
    assert!(
        out.warnings[0].starts_with(
            "crew: the MCP servers of boss were not pre-rendered, so direct pi --commander will not register them: MCP server \"kanzo\" is not defined"
        ),
        "{}",
        out.warnings[0]
    );
    assert!(
        out.warnings[0].contains("\nhint: add [mcp.kanzo] to config.toml"),
        "{}",
        out.warnings[0]
    );
    let entry = &f.index().commanders[0];
    assert!(entry.mcp.is_empty());
    assert!(
        entry
            .mcp_error
            .as_deref()
            .is_some_and(|e| e.starts_with("MCP server \"kanzo\" is not defined")),
        "{entry:?}"
    );
    assert!(entry.prompts[0].file.is_some(), "提示照样写出");
}

#[test]
fn a_bad_private_mcp_toml_is_recorded_with_its_relative_path() {
    let f = fixture("scope = \"global\"\nmcp = [\"notes\"]\n");
    std::fs::write(
        f.home.staff(&f.staff).mcp_toml(),
        "[mcp.notes]\ncommand = \"/opt/notes\"\nexposure = \"Direct\"\n",
    )
    .unwrap();
    let out = f.refresh();
    assert!(out.failures.is_empty(), "{out:?}");
    assert_eq!(out.warnings.len(), 1, "{out:?}");
    let message = "staff/boss/mcp.toml: invalid exposure \"Direct\" in [mcp.notes] of mcp.toml";
    assert!(out.warnings[0].contains(message), "{}", out.warnings[0]);
    assert!(
        !out.warnings[0].contains(&f.home.root().display().to_string()),
        "警告里不应出现绝对路径：{}",
        out.warnings[0]
    );
    let entry = &f.index().commanders[0];
    assert_eq!(entry.mcp_error.as_deref(), Some(message));
    assert!(entry.prompts[0].file.is_some(), "提示照样写出");
}

#[test]
fn stale_when_mcp_sources_change() {
    let f = fixture("scope = \"global\"\nmcp = [\"kanzo\"]\n");
    std::fs::write(
        f.home.config_toml(),
        "[mcp.kanzo]\nurl = \"http://localhost:4242/mcp\"\n",
    )
    .unwrap();
    assert!(f.refresh().warnings.is_empty());
    assert_eq!(stale_with(&f.home, &f.exe, today()), []);

    std::fs::write(
        f.home.config_toml(),
        "[mcp.kanzo]\nurl = \"http://localhost:4242/mcp\"\nexposure = \"direct\"\n",
    )
    .unwrap();
    let config = f.home.config_toml();
    assert_eq!(
        stale_with(&f.home, &f.exe, today())[0].reasons,
        [format!("{} changed", config.display())]
    );

    assert!(f.refresh().warnings.is_empty());
    let mcp_toml = f.home.staff(&f.staff).mcp_toml();
    std::fs::write(&mcp_toml, "[mcp.notes]\ncommand = \"/opt/notes\"\n").unwrap();
    assert_eq!(
        stale_with(&f.home, &f.exe, today())[0].reasons,
        [format!("{} appeared", mcp_toml.display())]
    );
}

#[test]
fn config_toml_is_no_source_without_mcp_refs() {
    let f = fixture("scope = \"global\"\n");
    assert!(f.refresh().failures.is_empty());
    std::fs::write(f.home.config_toml(), "skill_paths = []\n").unwrap();
    assert_eq!(stale_with(&f.home, &f.exe, today()), []);
}
