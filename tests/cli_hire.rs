mod common;

use common::{Sandbox, write_file};

#[test]
fn creates_three_files_and_lint_ok() {
    let sb = Sandbox::new();
    let out = sb.run(&[
        "hire", "fe-dev", "--agent", "pi", "--title", "前端", "--scope", "global",
    ]);
    out.assert_code(0);

    let dir = sb.crew_home().join("staff/fe-dev");
    let profile = std::fs::read_to_string(dir.join("profile.toml")).unwrap();
    assert!(profile.starts_with("name = \"fe-dev\"\n"), "{profile}");
    assert!(profile.contains("title = \"前端\""), "{profile}");
    assert!(profile.contains("agent = \"pi\""), "{profile}");
    assert!(profile.contains("scope = \"global\""), "{profile}");
    assert_eq!(std::fs::read(dir.join("memory.toml")).unwrap(), b"");

    let md = std::fs::read_to_string(dir.join("PROFILE.md")).unwrap();
    assert!(md.starts_with("# fe-dev\n"), "{md}");
    // 头衔、agent 等结构化字段不写进档案（DESIGN 第 30 条），只写职责与工作方式。
    assert!(!md.contains("\n- 头衔："), "{md}");
    assert!(!md.contains("使用的 agent："), "{md}");
    assert!(!md.contains("{name}"), "{md}");
    assert!(!md.contains("{title}"), "{md}");
    assert!(!md.contains("{agent}"), "{md}");

    let lint = sb.run(&["lint"]);
    lint.assert_code(0);
    assert_eq!(lint.stdout, "lint ok\n");
}

#[test]
fn existing_name_refused() {
    let sb = Sandbox::new();
    sb.add_staff(
        "fe-dev",
        "name = \"fe-dev\"\nagent = \"pi\"\nscope = \"global\"\n",
    );
    let out = sb.run(&[
        "hire", "fe-dev", "--agent", "pi", "--title", "前端", "--scope", "global",
    ]);
    out.assert_refused_with_hint();
    assert!(!sb.crew_home().join("staff/fe-dev/PROFILE.md").exists());
}

#[test]
fn codex_with_skill_accepted() {
    // codex 的 skill 是否在它自己扫描的目录里，由 lint / run 按解析出的路径检查。
    let sb = Sandbox::new();
    let out = sb.run(&[
        "hire",
        "fe-dev",
        "--agent",
        "codex",
        "--title",
        "后端",
        "--skill",
        "code-review",
    ]);
    out.assert_code(0);
    let profile =
        std::fs::read_to_string(sb.crew_home().join("staff/fe-dev/profile.toml")).unwrap();
    assert!(profile.contains("skills = [\"code-review\"]"), "{profile}");
}

#[test]
fn project_scope_requires_project() {
    let sb = Sandbox::new();
    let out = sb.run(&[
        "hire", "fe-dev", "--agent", "pi", "--title", "前端", "--scope", "project",
    ]);
    out.assert_refused_with_hint();
    assert!(!sb.crew_home().join("staff/fe-dev").exists());
}

/// title 必填（DESIGN 第 24 条）：没给和给了空白都是校验失败（exit 1），不是用法错误。
#[test]
fn missing_title_exits_1_with_hint() {
    let sb = Sandbox::new();
    for args in [
        &["hire", "fe-dev", "--agent", "pi"][..],
        &["hire", "fe-dev", "--agent", "pi", "--title", ""][..],
        &["hire", "fe-dev", "--agent", "pi", "--title", "  "][..],
    ] {
        let out = sb.run(args);
        out.assert_refused_with_hint();
        assert_eq!(
            out.stderr,
            "crew: title is empty\n\
             hint: give staff fe-dev a title, the name people see for it (any language), for \
             example: crew hire fe-dev --agent pi --title \"Frontend engineer\" --scope global\n",
            "{args:?}"
        );
        assert!(!sb.crew_home().join("staff/fe-dev").exists(), "{args:?}");
    }
}

#[test]
fn from_dir_without_title_exits_1_with_hint() {
    let sb = Sandbox::new();
    let source = sb.root().join("import-untitled");
    write_file(
        &source.join("profile.toml"),
        "name = \"fe-dev\"\nagent = \"pi\"\nscope = \"global\"\n",
    );
    write_file(&source.join("PROFILE.md"), "# fe-dev\n");

    let out = sb.run(&["hire", "--from", source.to_str().unwrap()]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains("profile.toml: title is empty"),
        "{}",
        out.stderr
    );
    assert!(
        out.stderr.contains("\nhint: add title = "),
        "{}",
        out.stderr
    );
    assert!(!sb.crew_home().join("staff/fe-dev").exists());
}

#[test]
fn credential_in_title_refused_nothing_written() {
    let secret = "sk-FAKEnotarealsecret0001";
    let sb = Sandbox::new();
    let out = sb.run(&[
        "hire", "fe-dev", "--agent", "pi", "--title", secret, "--scope", "global",
    ]);
    out.assert_refused_with_hint();
    assert!(!out.stderr.contains(secret), "{}", out.stderr);
    assert!(!sb.crew_home().join("staff/fe-dev").exists());
}

#[test]
fn from_dir_imports_and_validates() {
    let sb = Sandbox::new();
    let source = sb.root().join("import-fe-dev");
    let profile = source.join("profile.toml");
    let profile_md = source.join("PROFILE.md");
    let memory = source.join("memory.toml");

    write_file(
        &profile,
        "name = \"fe-dev\"\ntitle = \"导入\"\nagent = \"pi\"\nscope = \"global\"\nunknown = 1\n",
    );
    write_file(&profile_md, "# fe-dev\n导入的档案。\n");
    write_file(
        &memory,
        "[[entry]]\nid = \"0001\"\ntext = \"导入的记忆\"\ncreated = 2026-11-20\n",
    );

    let bad = sb.run(&["hire", "--from", source.to_str().unwrap()]);
    bad.assert_refused_with_hint();
    assert!(!sb.crew_home().join("staff/fe-dev").exists());

    write_file(
        &profile,
        "name = \"fe-dev\"\ntitle = \"导入\"\nagent = \"pi\"\nscope = \"global\"\n",
    );
    let out = sb.run(&["hire", "--from", source.to_str().unwrap()]);
    out.assert_code(0);

    let dir = sb.crew_home().join("staff/fe-dev");
    assert_eq!(
        std::fs::read_to_string(dir.join("PROFILE.md")).unwrap(),
        "# fe-dev\n导入的档案。\n"
    );
    assert_eq!(
        std::fs::read(dir.join("memory.toml")).unwrap(),
        std::fs::read(&memory).unwrap()
    );
    assert!(
        std::fs::read_to_string(dir.join("profile.toml"))
            .unwrap()
            .contains("title = \"导入\"")
    );

    sb.run(&["lint"]).assert_code(0);
}

#[test]
fn from_dir_name_mismatch_refused() {
    let sb = Sandbox::new();
    let source = sb.root().join("import-other");
    write_file(
        &source.join("profile.toml"),
        "name = \"other\"\ntitle = \"别人\"\nagent = \"pi\"\nscope = \"global\"\n",
    );
    write_file(&source.join("PROFILE.md"), "# other\n");

    let out = sb.run(&["hire", "fe-dev", "--from", source.to_str().unwrap()]);
    out.assert_code(2);
    assert!(out.stderr.contains("\nhint: "), "{}", out.stderr);
    assert!(!sb.crew_home().join("staff/fe-dev").exists());
    assert!(!sb.crew_home().join("staff/other").exists());
}

#[test]
fn json_shape() {
    let sb = Sandbox::new();
    let out = sb.run(&[
        "hire", "fe-dev", "--agent", "pi", "--title", "前端", "--json",
    ]);
    out.assert_code(0);
    let row = out.json();
    assert_eq!(row["name"], "fe-dev");
    assert_eq!(row["title"], "前端");
    assert_eq!(row["agent"], "pi");
    assert_eq!(row["scope"], "global");
    assert_eq!(row["role"], "staff");
    assert_eq!(row["template"], "default");
    let files = row["files"].as_array().unwrap();
    assert_eq!(files.len(), 3);
    for file in files {
        let path = file.as_str().unwrap();
        assert!(std::path::Path::new(path).is_file(), "{path}");
    }
}

#[test]
fn effort_written_and_shown() {
    let sb = Sandbox::new();
    let out = sb.run(&[
        "hire", "deep", "--agent", "codex", "--title", "深思", "--effort", "max",
    ]);
    out.assert_code(0);
    let profile = std::fs::read_to_string(sb.crew_home().join("staff/deep/profile.toml")).unwrap();
    assert_eq!(
        profile,
        "name = \"deep\"\ntitle = \"深思\"\nagent = \"codex\"\neffort = \"max\"\nscope = \"global\"\n"
    );
    let detail = sb.run(&["staff", "deep", "--json"]);
    detail.assert_code(0);
    assert_eq!(detail.json()["effort"], "max");
    let text = sb.run(&["staff", "deep"]);
    assert!(text.stdout.contains("\neffort: max\n"), "{}", text.stdout);
    sb.run(&["lint"]).assert_code(0);

    // 不认识的档位是用法错误；--from 不能和 --effort 一起用。
    let out = sb.run(&[
        "hire", "x", "--agent", "pi", "--title", "x", "--effort", "ultra",
    ]);
    out.assert_code(2);
    let out = sb.run(&["hire", "--from", "/nowhere", "--effort", "low"]);
    out.assert_code(2);
    assert!(out.stderr.contains("--effort"), "{}", out.stderr);
    assert!(!sb.crew_home().join("staff/x").exists());
}

/// 原生 Windows 上招聘 codex 不受限制：命令行预算只在 `crew run` 时检查（PLAN §4.11 第 12 项）。
#[cfg(windows)]
#[test]
fn codex_hire_allowed_on_windows() {
    let sb = Sandbox::new();
    let out = sb.run(&[
        "hire", "fe-dev", "--agent", "codex", "--title", "后端", "--scope", "global",
    ]);
    out.assert_code(0);
    let profile =
        std::fs::read_to_string(sb.crew_home().join("staff/fe-dev/profile.toml")).unwrap();
    assert!(profile.contains("agent = \"codex\""), "{profile}");
    let lint = sb.run(&["lint"]);
    lint.assert_code(0);
    assert_eq!(lint.stdout, "lint ok\n");
}

/// PLAN §4.32：`--template commander` 写 `role = "commander"`，PROFILE.md 用 Commander 模板；
/// 模板语言按系统语言（LC_ALL > LC_MESSAGES > LANG），判断不出（沙箱默认没有 LANG）用英文；原生 Windows 看系统 UI 语言，不读这些环境变量。
#[test]
fn commander_template_follows_the_system_language() {
    // Native Windows takes the template language from the UI language and ignores LC_ALL / LANG
    // (`template::detect_lang`), so there the default is whatever the machine runs; the env
    // chain below can only be seen on Linux.
    let ui_zh = cfg!(windows)
        && crew::staff::template::os_lang() == crew::staff::template::TemplateLang::Cn;
    let default_marker = if ui_zh {
        "一句话职责：用户的唯一入口"
    } else {
        "One-line role: the user's single point of contact"
    };
    let plain_marker = if ui_zh {
        "一句话职责："
    } else {
        "One-line role:"
    };
    let mut sb = Sandbox::new();
    let out = sb.run(&[
        "hire",
        "boss",
        "--agent",
        "pi",
        "--title",
        "Commander",
        "--template",
        "commander",
        "--json",
    ]);
    out.assert_code(0);
    assert_eq!(out.json()["role"], "commander");
    assert_eq!(out.json()["template"], "commander");
    let toml = std::fs::read_to_string(sb.crew_home().join("staff/boss/profile.toml")).unwrap();
    assert!(toml.contains("role = \"commander\""), "{toml}");
    let md = std::fs::read_to_string(sb.crew_home().join("staff/boss/PROFILE.md")).unwrap();
    assert!(md.starts_with("# boss\n"), "{md}");
    assert!(md.contains(default_marker), "{md}");
    sb.run(&["lint"]).assert_code(0);

    sb.set_env("LANG", "zh_CN.UTF-8");
    sb.run(&[
        "hire",
        "zh-boss",
        "--agent",
        "pi",
        "--title",
        "主管",
        "--template",
        "commander",
    ])
    .assert_code(0);
    let md = std::fs::read_to_string(sb.crew_home().join("staff/zh-boss/PROFILE.md")).unwrap();
    let zh_marker = if cfg!(windows) {
        default_marker
    } else {
        "一句话职责：用户的唯一入口"
    };
    assert!(md.contains(zh_marker), "{md}");

    // LC_ALL 优先于 LANG；C.UTF-8 判断不出语言，回落到英文。
    sb.set_env("LC_ALL", "C.UTF-8");
    sb.run(&["hire", "plain", "--agent", "pi", "--title", "x"])
        .assert_code(0);
    let md = std::fs::read_to_string(sb.crew_home().join("staff/plain/PROFILE.md")).unwrap();
    assert!(md.contains(plain_marker), "{md}");
}

/// 不认识的模板是用法错误（exit 2），什么都不写；`--from` 不能和 `--template` 一起用。
#[test]
fn unknown_template_is_a_usage_error() {
    let sb = Sandbox::new();
    let out = sb.run(&[
        "hire",
        "x",
        "--agent",
        "pi",
        "--title",
        "x",
        "--template",
        "boss",
    ]);
    out.assert_code(2);
    assert!(out.stderr.contains("--template"), "{}", out.stderr);
    let out = sb.run(&["hire", "--from", "/nowhere", "--template", "commander"]);
    out.assert_code(2);
    assert!(out.stderr.contains("--template"), "{}", out.stderr);
    assert!(out.stderr.contains("\nhint: "), "{}", out.stderr);
    assert!(!sb.crew_home().join("staff/x").exists());
}
