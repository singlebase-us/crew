use super::*;
use crate::error::ErrorKind;
use crate::staff::profile::Agent;
use serde_json::json;

struct Fixture {
    _tmp: tempfile::TempDir,
    home: CrewHome,
}

fn fixture() -> Fixture {
    let tmp = tempfile::tempdir().unwrap();
    let home = CrewHome::at(tmp.path().canonicalize().unwrap()).unwrap();
    let f = Fixture { _tmp: tmp, home };
    f.hire("fe-dev", None);
    f
}

impl Fixture {
    fn hire(&self, name: &str, reviews_to: Option<&str>) {
        hire::hire(
            &self.home,
            HireSpec {
                name: StaffName::parse(name).unwrap(),
                agent: Agent::Pi,
                title: "前端".to_owned(),
                scope: Scope::Global,
                projects: Vec::new(),
                model: None,
                effort: None,
                reviews_to: reviews_to.map(str::to_owned),
                skills: Vec::new(),
                mcp: Vec::new(),
                args: Vec::new(),
                template: crate::staff::template::ProfileTemplate::Default,
                lang: crate::staff::template::TemplateLang::Cn,
            },
        )
        .unwrap();
    }

    fn name(&self) -> StaffName {
        StaffName::parse("fe-dev").unwrap()
    }

    fn read(&self, file: &str) -> String {
        std::fs::read_to_string(self.home.staff(&self.name()).dir().join(file)).unwrap()
    }
}

fn edit() -> ProfileEdit {
    ProfileEdit {
        title: " 资深前端 ".to_owned(),
        agent: Agent::Pi,
        model: Some(" ".to_owned()),
        effort: None,
        scope: Scope::Project,
        projects: vec![crate::testutil::native_str("/home/u/app"), " ".to_owned()],
        reviews_to: None,
        skills: Vec::new(),
        mcp: Vec::new(),
        args: vec!["--verbose".to_owned()],
    }
}

#[test]
fn profile_md_save_checks_version_secret_and_length() {
    let f = fixture();
    let path = f.home.staff(&f.name()).profile_md();
    let v0 = version::of_file(&path).unwrap();
    let before = f.read("PROFILE.md");

    let err = save_profile_md(&f.home, &f.name(), "新档案", version::ABSENT).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Conflict);
    let err = save_profile_md(&f.home, &f.name(), "api_key = FAKEFAKEFAKE", &v0).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Refused);
    assert!(!err.render().contains("FAKEFAKEFAKE"), "{}", err.render());
    let long = "字".repeat(PROFILE_MAX_CHARS + 1);
    let err = save_profile_md(&f.home, &f.name(), &long, &v0).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Invalid);
    assert_eq!(f.read("PROFILE.md"), before);

    let v1 = save_profile_md(&f.home, &f.name(), "# 新档案\n", &v0).unwrap();
    assert_eq!(f.read("PROFILE.md"), "# 新档案\n");
    assert_eq!(v1, version::of_file(&path).unwrap());
}

#[test]
fn edit_profile_normalizes_and_keeps_name() {
    let f = fixture();
    let path = f.home.staff(&f.name()).profile_toml();
    let v0 = version::of_file(&path).unwrap();
    let saved = edit_profile(&f.home, &f.name(), edit(), &v0).unwrap();
    assert_eq!(saved.name, "fe-dev");
    assert_eq!(saved.agent, Agent::Pi);
    assert_eq!(saved.title, "资深前端");
    assert_eq!(saved.model, None);
    assert_eq!(
        saved.projects,
        vec![crate::testutil::native_str("/home/u/app")]
    );
    assert_eq!(Profile::load(&path).unwrap(), saved);

    let err = edit_profile(&f.home, &f.name(), edit(), &v0).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Conflict);
}

#[test]
fn edit_profile_applies_lint_rules() {
    let f = fixture();
    let path = f.home.staff(&f.name()).profile_toml();
    let v0 = version::of_file(&path).unwrap();
    let before = f.read("profile.toml");

    let mut bad = edit();
    bad.args = vec!["--model=x".to_owned()];
    let err = edit_profile(&f.home, &f.name(), bad, &v0).unwrap_err();
    assert!(
        err.message().contains("adapter controls"),
        "{}",
        err.message()
    );

    let mut bad = edit();
    bad.reviews_to = Some("nobody".to_owned());
    let err = edit_profile(&f.home, &f.name(), bad, &v0).unwrap_err();
    assert!(err.message().contains("reviews_to"), "{}", err.message());

    let mut bad = edit();
    bad.projects = vec!["relative/app".to_owned()];
    let err = edit_profile(&f.home, &f.name(), bad, &v0).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Invalid);
    assert_eq!(f.read("profile.toml"), before);
}

#[test]
fn edit_profile_reports_a_bad_private_mcp_toml_with_its_relative_path() {
    let f = fixture();
    let path = f.home.staff(&f.name()).profile_toml();
    let v0 = version::of_file(&path).unwrap();
    let before = f.read("profile.toml");
    std::fs::write(
        f.home.staff(&f.name()).mcp_toml(),
        "[mcp.notes]\ncommand = \"/opt/notes\"\nexposure = \"Direct\"\n",
    )
    .unwrap();

    let mut bad = edit();
    bad.mcp = vec!["notes".to_owned()];
    let err = edit_profile(&f.home, &f.name(), bad, &v0).unwrap_err();
    // 只报相对 CREW_HOME 的路径：绝对路径既不便于阅读，Windows 上还是反斜杠。
    assert_eq!(
        err.message(),
        "staff/fe-dev/mcp.toml: invalid exposure \"Direct\" in [mcp.notes] of mcp.toml"
    );
    assert_eq!(f.read("profile.toml"), before);
}

#[test]
fn edit_profile_changes_agent_and_effort() {
    let f = fixture();
    let path = f.home.staff(&f.name()).profile_toml();
    let v0 = version::of_file(&path).unwrap();
    let mut good = edit();
    good.agent = Agent::Claude;
    good.effort = Some(Effort::Xhigh);
    let saved = edit_profile(&f.home, &f.name(), good, &v0).unwrap();
    assert_eq!(saved.agent, Agent::Claude);
    assert_eq!(saved.effort, Some(Effort::Xhigh));
    let text = f.read("profile.toml");
    assert!(
        text.contains("agent = \"claude\"\neffort = \"xhigh\"\n"),
        "{text}"
    );
    assert_eq!(Profile::load(&path).unwrap(), saved);

    // 清掉 effort：字段从文件里消失。
    let v1 = version::of_file(&path).unwrap();
    let mut clear = edit();
    clear.agent = Agent::Claude;
    let saved = edit_profile(&f.home, &f.name(), clear, &v1).unwrap();
    assert_eq!(saved.effort, None);
    assert!(!f.read("profile.toml").contains("effort"));
}

#[test]
fn edit_profile_rejects_effort_conflicts() {
    let f = fixture();
    let path = f.home.staff(&f.name()).profile_toml();
    let v0 = version::of_file(&path).unwrap();
    let before = f.read("profile.toml");

    // args 里的同类参数：hint 指向 effort 字段。
    for (agent, args) in [
        (Agent::Pi, vec!["--thinking", "high"]),
        (Agent::Claude, vec!["--effort=max"]),
        (Agent::Codex, vec!["-c", "model_reasoning_effort=high"]),
    ] {
        let mut bad = edit();
        bad.agent = agent;
        bad.args = args.iter().map(|a| (*a).to_owned()).collect();
        let err = edit_profile(&f.home, &f.name(), bad, &v0).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Invalid, "{args:?}");
        assert!(
            err.message().contains("adapter controls"),
            "{}",
            err.message()
        );
        assert!(
            err.hint()
                .contains("set effort = \"<low|medium|high|xhigh|max>\" instead"),
            "{}",
            err.hint()
        );
    }

    // pi 的 model 后缀与 effort 同时出现。
    let mut bad = edit();
    bad.model = Some("magpie/ds:high".to_owned());
    bad.effort = Some(Effort::Max);
    let err = edit_profile(&f.home, &f.name(), bad, &v0).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Invalid);
    assert!(err.message().contains(":high"), "{}", err.message());
    assert!(err.hint().contains("remove effort"), "{}", err.hint());
    assert_eq!(f.read("profile.toml"), before);

    // 只有后缀、或换成 claude（不认后缀）时不冲突。
    let mut ok = edit();
    ok.model = Some("magpie/ds:high".to_owned());
    let v = version::of_file(&path).unwrap();
    edit_profile(&f.home, &f.name(), ok, &v).unwrap();
    let mut ok = edit();
    ok.agent = Agent::Claude;
    ok.model = Some("magpie/ds:high".to_owned());
    ok.effort = Some(Effort::Max);
    let v = version::of_file(&path).unwrap();
    edit_profile(&f.home, &f.name(), ok, &v).unwrap();
}

#[test]
fn edit_profile_resolves_mcp_refs() {
    let f = fixture();
    let path = f.home.staff(&f.name()).profile_toml();
    let v0 = version::of_file(&path).unwrap();
    let before = f.read("profile.toml");

    let mut bad = edit();
    bad.mcp = vec!["jira".to_owned()];
    let err = edit_profile(&f.home, &f.name(), bad, &v0).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Invalid);
    assert!(err.message().contains("jira"), "{}", err.message());
    assert!(err.hint().contains("[mcp.jira]"), "{}", err.hint());
    let mut bad = edit();
    bad.mcp = vec!["crew".to_owned()];
    let err = edit_profile(&f.home, &f.name(), bad, &v0).unwrap_err();
    assert!(err.hint().contains("memory tool"), "{}", err.hint());
    assert_eq!(f.read("profile.toml"), before);

    std::fs::write(
        f.home.config_toml(),
        "[mcp.jira]\ncommand = \"/opt/jira\"\n",
    )
    .unwrap();
    std::fs::write(
        f.home.staff(&f.name()).mcp_toml(),
        "[mcp.notes]\nurl = \"https://notes.example/mcp\"\n",
    )
    .unwrap();
    let mut good = edit();
    good.mcp = vec![" notes ".to_owned(), String::new(), "jira".to_owned()];
    let saved = edit_profile(&f.home, &f.name(), good, &v0).unwrap();
    assert_eq!(saved.mcp, vec!["notes".to_owned(), "jira".to_owned()]);
    assert_eq!(Profile::load(&path).unwrap().mcp, saved.mcp);
}

#[test]
fn edit_profile_unknown_skill_is_invalid() {
    let f = fixture();
    let path = f.home.staff(&f.name()).profile_toml();
    let v0 = version::of_file(&path).unwrap();
    let before = f.read("profile.toml");
    // 只搜员工私有 skills/，不落到真实的 home。
    std::fs::write(f.home.config_toml(), "skill_paths = []\n").unwrap();

    let mut bad = edit();
    bad.skills = vec!["ghost".to_owned()];
    let err = edit_profile(&f.home, &f.name(), bad, &v0).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Invalid);
    assert!(err.message().contains("ghost"), "{}", err.message());
    assert!(err.hint().contains("SKILL.md"), "{}", err.hint());
    assert_eq!(f.read("profile.toml"), before);

    let private = f.home.staff(&f.name()).skills_dir().join("alpha");
    std::fs::create_dir_all(&private).unwrap();
    std::fs::write(private.join("SKILL.md"), "# alpha\n").unwrap();
    let mut good = edit();
    good.skills = vec!["alpha".to_owned()];
    let saved = edit_profile(&f.home, &f.name(), good, &v0).unwrap();
    assert_eq!(saved.skills, vec!["alpha".to_owned()]);
}

fn none(_: &StaffName) -> Result<Value> {
    Ok(json!({"terminals": []}))
}

fn make_commander(f: &Fixture, name: &str) {
    let path = f
        .home
        .staff(&StaffName::parse(name).unwrap())
        .profile_toml();
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, format!("role = \"commander\"\n{text}")).unwrap();
}

#[test]
fn delete_refuses_live_instances_referrers_and_wrong_confirmation() {
    let f = fixture();
    let err = delete_with(&f.home, &f.name(), "fe-de", none).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Invalid);

    let live = |_: &StaffName| Ok(json!({"terminals": [{"name": "fe-dev-app"}]}));
    let err = delete_with(&f.home, &f.name(), "fe-dev", live).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Refused);
    assert!(err.message().contains("fe-dev-app"), "{}", err.message());

    let hc_down = |_: &StaffName| Err(Error::external("hc 不在", "启动 hc"));
    let err = delete_with(&f.home, &f.name(), "fe-dev", hc_down).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::External);

    f.hire("lead", Some("fe-dev"));
    let err = delete_with(&f.home, &f.name(), "fe-dev", none).unwrap_err();
    assert!(err.message().contains("lead"), "{}", err.message());
    assert!(f.home.staff(&f.name()).dir().join("profile.toml").is_file());
}

#[test]
fn delete_removes_the_dir_and_keeps_one_commander() {
    let f = fixture();
    make_commander(&f, "fe-dev");
    let err = delete_with(&f.home, &f.name(), "fe-dev", none).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Refused);
    assert!(
        err.message().contains("only commander"),
        "{}",
        err.message()
    );

    f.hire("boss", None);
    make_commander(&f, "boss");
    let dir = delete_with(&f.home, &f.name(), "fe-dev", none).unwrap();
    assert_eq!(dir, f.home.staff(&f.name()).dir());
    assert!(!dir.exists());
    assert_eq!(f.home.staff_dir_names().unwrap(), vec!["boss".to_owned()]);
    let leftovers = std::fs::read_dir(f.home.cache_dir().join("deleting")).unwrap();
    assert_eq!(leftovers.count(), 0);
}

#[test]
fn delete_refuses_a_dir_outside_staff_root() {
    let f = fixture();
    let name = f.name();
    let outside = f.home.root().join("fe-dev");
    let err = inside_staff_root(&f.home, &outside, &name).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Refused);
    let nested = f
        .home
        .staff_root()
        .join("x")
        .join("..")
        .join("..")
        .join("fe-dev");
    assert!(inside_staff_root(&f.home, &nested, &name).is_err());
    let other = f.home.staff_root().join("boss");
    assert!(inside_staff_root(&f.home, &other, &name).is_err());
    let own = f.home.staff(&name).dir().to_path_buf();
    assert_eq!(inside_staff_root(&f.home, &own, &name).unwrap(), own);
}

/// 员工名只有小写，但手放的 `Fe-Ops/` 在 Windows / macOS 上与 `fe-ops` 是同一个目录：
/// Linux 上也按不分大小写拒绝，各平台行为一致（PLAN §4.28）。
#[test]
fn rename_refuses_a_name_that_differs_only_in_case() {
    let f = fixture();
    std::fs::create_dir_all(f.home.staff_root().join("Fe-Ops")).unwrap();
    let no_live = |_: &StaffName| -> Result<Value> { Ok(json!({ "terminals": [] })) };
    let no_revivable = |_: &CrewHome, _: &StaffName| -> Result<Vec<String>> { Ok(Vec::new()) };
    let no_get = |a: &str| -> Result<crate::hc::TerminalInfo> {
        Err(Error::not_found(format!("no terminal {a}"), "test"))
    };
    let deps = rename::Hc {
        live: &no_live,
        get: &no_get,
        revivable: &no_revivable,
    };
    let new = StaffName::parse("fe-ops").unwrap();
    let err = rename::rename_with(&f.home, &f.name(), &new, &deps).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::Refused);
    assert!(err.message().contains("already taken"), "{}", err.render());
    assert!(f.home.staff(&f.name()).dir().is_dir());
    assert!(f.read("profile.toml").contains("name = \"fe-dev\""));
}

#[test]
fn rename_retitles_only_the_template_heading() {
    let old = StaffName::parse("dev").unwrap();
    let new = StaffName::parse("ops").unwrap();
    assert_eq!(
        rename::retitle(b"# dev\r\nbody\n", &old, &new).as_deref(),
        Some(&b"# ops\r\nbody\n"[..])
    );
    assert_eq!(
        rename::retitle(b"# dev", &old, &new).as_deref(),
        Some(&b"# ops"[..])
    );
    for text in [&b"# dev-x\n"[..], b"## dev\n", b"intro\n# dev\n", b""] {
        assert_eq!(rename::retitle(text, &old, &new), None);
    }
}

/// 复审 P2：招聘持 `cache/staff-set.lock`——别的进程（这里是测试自己）持着它时，招聘等着，
/// 什么都不建；放锁后才建出来。去掉招聘里的全局锁这条就失败。
#[test]
fn hire_waits_for_the_staff_set_lock() {
    let f = fixture();
    let cache = f.home.cache_dir();
    std::fs::create_dir_all(&cache).unwrap();
    let held = FileLock::acquire(&cache.join("staff-set.lock"), "test").unwrap();
    let home = f.home.clone();
    let worker = std::thread::spawn(move || {
        hire(
            &home,
            HireSpec {
                name: StaffName::parse("late").unwrap(),
                agent: Agent::Pi,
                title: "迟到".to_owned(),
                scope: Scope::Global,
                projects: Vec::new(),
                model: None,
                effort: None,
                reviews_to: None,
                skills: Vec::new(),
                mcp: Vec::new(),
                args: Vec::new(),
                template: crate::staff::template::ProfileTemplate::Default,
                lang: crate::staff::template::TemplateLang::Cn,
            },
        )
    });
    std::thread::sleep(std::time::Duration::from_millis(400));
    let late = f.home.staff(&StaffName::parse("late").unwrap());
    assert!(
        !late.dir().exists(),
        "hire did not wait for the staff-set lock"
    );
    drop(held);
    worker.join().unwrap().unwrap();
    assert!(late.profile_toml().is_file());
}

#[test]
fn set_top_level_string_changes_one_line_only() {
    let set = rename::set_top_level_string;
    assert_eq!(
        set("a = 1\nname = \"dev\"  # c\r\nx = 2\n", "name", None, "ops").as_deref(),
        Some("a = 1\nname = \"ops\"  # c\r\nx = 2\n")
    );
    assert_eq!(
        set("reviews_to='dev'", "reviews_to", Some("dev"), "ops").as_deref(),
        Some("reviews_to=\"ops\"")
    );
    // 值对不上、键只是前缀、只在表里、多行串、带转义：都不改。
    assert_eq!(
        set("reviews_to = \"lead\"\n", "reviews_to", Some("dev"), "ops"),
        None
    );
    assert_eq!(set("names = \"dev\"\n", "name", None, "ops"), None);
    assert_eq!(set("[t]\nname = \"dev\"\n", "name", None, "ops"), None);
    assert_eq!(set("name = \"\"\"dev\"\"\"\n", "name", None, "ops"), None);
    assert_eq!(set("name = \"d\\u0065v\"\n", "name", None, "ops"), None);
}
