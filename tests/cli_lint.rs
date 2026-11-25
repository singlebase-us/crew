mod common;

use common::Sandbox;

const GLOBAL: &str = r#"
name = "fe-dev"
title = "前端"
agent = "pi"
scope = "global"
"#;

fn entry(id: &str, text: &str) -> String {
    format!("[[entry]]\nid = \"{id}\"\ntext = \"{text}\"\ncreated = 2026-11-20\n\n")
}

#[test]
fn clean_home_ok() {
    let sb = Sandbox::new();
    sb.add_staff("fe-dev", GLOBAL);
    sb.write_crew_file("staff/fe-dev/memory.toml", &entry("0001", "一条记忆"));

    let out = sb.run(&["lint"]);
    out.assert_code(0);
    assert_eq!(out.stdout, "lint ok\n");
    assert_eq!(out.stderr, "");
}

#[test]
fn reports_unknown_field() {
    let sb = Sandbox::new();
    sb.add_staff("fe-dev", &format!("{GLOBAL}\ncommands = []\n"));

    let out = sb.run(&["lint"]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains("staff/fe-dev/profile.toml"),
        "{}",
        out.stderr
    );
    assert!(out.stderr.contains("commands"), "{}", out.stderr);
}

#[test]
fn reports_name_dir_mismatch() {
    let sb = Sandbox::new();
    sb.add_staff(
        "fe-dev",
        "name = \"be-dev\"\nagent = \"pi\"\nscope = \"global\"\n",
    );

    let out = sb.run(&["lint"]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains("staff/fe-dev/profile.toml"),
        "{}",
        out.stderr
    );
    assert!(out.stderr.contains("不一致"), "{}", out.stderr);
}

#[test]
fn reports_dangling_reviews_to() {
    let sb = Sandbox::new();
    sb.add_staff(
        "fe-dev",
        "name = \"fe-dev\"\nagent = \"pi\"\nscope = \"global\"\nreviews_to = \"ghost\"\n",
    );

    let out = sb.run(&["lint"]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains("staff/fe-dev/profile.toml"),
        "{}",
        out.stderr
    );
    assert!(out.stderr.contains("ghost"), "{}", out.stderr);
}

#[test]
fn reports_codex_skill_outside_native_roots() {
    let sb = Sandbox::new();
    sb.add_staff(
        "fe-dev",
        "name = \"fe-dev\"\nagent = \"codex\"\nscope = \"global\"\nskills = [\"commit\", \"code-review\"]\n",
    );
    common::write_file(
        &sb.home().join(".agents/skills/commit/SKILL.md"),
        "# commit\n",
    );
    common::write_file(
        &sb.home().join(".pi/agent/skills/code-review/SKILL.md"),
        "# code-review\n",
    );

    let out = sb.run(&["lint"]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains("staff/fe-dev/profile.toml"),
        "{}",
        out.stderr
    );
    assert!(out.stderr.contains("code-review"), "{}", out.stderr);
    assert!(!out.stderr.contains("skill commit"), "{}", out.stderr);
}

#[test]
fn reports_missing_skill() {
    let sb = Sandbox::new();
    sb.add_staff(
        "fe-dev",
        "name = \"fe-dev\"\nagent = \"pi\"\nscope = \"global\"\nskills = [\"ghost\"]\n",
    );

    let out = sb.run(&["lint"]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains("staff/fe-dev/profile.toml"),
        "{}",
        out.stderr
    );
    assert!(out.stderr.contains("ghost"), "{}", out.stderr);
}

#[test]
fn reports_forbidden_args() {
    let sb = Sandbox::new();
    sb.add_staff(
        "fe-dev",
        "name = \"fe-dev\"\nagent = \"pi\"\nscope = \"global\"\nargs = [\"--no-daemon\"]\n",
    );

    let out = sb.run(&["lint"]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains("staff/fe-dev/profile.toml"),
        "{}",
        out.stderr
    );
    assert!(out.stderr.contains("--no-daemon"), "{}", out.stderr);

    // 原生 Windows 上适配层改传提示文件（PLAN §3.6）；这两个参数在所有平台都拒绝。
    for arg in ["--append-system-prompt-file", "--system-prompt-file=/x.md"] {
        sb.add_staff(
            "fe-dev",
            &format!(
                "name = \"fe-dev\"\nagent = \"claude\"\nscope = \"global\"\nargs = [\"{arg}\"]\n"
            ),
        );
        let out = sb.run(&["lint"]);
        out.assert_refused_with_hint();
        let name = arg.split('=').next().unwrap();
        assert!(out.stderr.contains(name), "{arg}: {}", out.stderr);
    }
}

#[test]
fn reports_memory_over_quota() {
    let sb = Sandbox::new();
    sb.add_staff("fe-dev", GLOBAL);
    let mut memory = String::new();
    for i in 0..41 {
        memory.push_str(&entry(&format!("{i:04x}"), "a"));
    }
    sb.write_crew_file("staff/fe-dev/memory.toml", &memory);

    let out = sb.run(&["lint"]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains("staff/fe-dev/memory.toml"),
        "{}",
        out.stderr
    );
    assert!(
        out.stderr.contains("over the limit of 40"),
        "{}",
        out.stderr
    );
}

#[test]
fn reports_duplicate_id() {
    let sb = Sandbox::new();
    sb.add_staff("fe-dev", GLOBAL);
    sb.write_crew_file(
        "staff/fe-dev/memory.toml",
        &format!("{}{}", entry("0001", "a"), entry("0001", "b")),
    );

    let out = sb.run(&["lint"]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains("staff/fe-dev/memory.toml"),
        "{}",
        out.stderr
    );
    assert!(out.stderr.contains("is used twice"), "{}", out.stderr);
}

#[test]
fn reports_credential_without_echo() {
    let secret = "sk-FAKEnotarealsecret0001";
    let sb = Sandbox::new();
    sb.add_staff(
        "fe-dev",
        &format!("name = \"fe-dev\"\ntitle = \"{secret}\"\nagent = \"pi\"\nscope = \"global\"\n"),
    );

    let out = sb.run(&["lint"]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains("staff/fe-dev/profile.toml"),
        "{}",
        out.stderr
    );
    assert!(out.stderr.contains("OpenAI key"), "{}", out.stderr);
    assert!(!out.stderr.contains(secret), "{}", out.stderr);
}

#[test]
fn reports_credentials_in_profile_md_and_memory_without_echo() {
    let md_secret = "sk-FAKEprofilemdsecret0001";
    let mem_secret = "sk-FAKEmemorysecret00001";
    let sb = Sandbox::new();
    sb.add_staff("fe-dev", GLOBAL);
    sb.write_crew_file(
        "staff/fe-dev/PROFILE.md",
        &format!("职责说明 {md_secret}\n"),
    );
    sb.write_crew_file(
        "staff/fe-dev/memory.toml",
        &entry("0001", &format!("笔记 {mem_secret}")),
    );

    let out = sb.run(&["lint"]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains("staff/fe-dev/PROFILE.md"),
        "{}",
        out.stderr
    );
    assert!(
        out.stderr.contains("staff/fe-dev/memory.toml"),
        "{}",
        out.stderr
    );
    assert!(!out.stderr.contains(md_secret), "{}", out.stderr);
    assert!(!out.stderr.contains(mem_secret), "{}", out.stderr);
}

#[test]
fn reports_handoff_missing_header_and_credential() {
    let secret = "sk-FAKEhandoffsecret00001";
    let sb = Sandbox::new();
    sb.add_staff("fe-dev", GLOBAL);
    let key = crew::infra::project::project_key(sb.repo());
    sb.write_crew_file(
        format!("staff/fe-dev/handoffs/{key}.md"),
        &format!("上次做到这里 {secret}\n"),
    );

    let out = sb.run(&["lint"]);
    out.assert_refused_with_hint();
    let rel = format!("staff/fe-dev/handoffs/{key}.md");
    assert!(out.stderr.contains(&rel), "{}", out.stderr);
    assert!(out.stderr.contains("缺少项目路径头部"), "{}", out.stderr);
    assert!(!out.stderr.contains(secret), "{}", out.stderr);
}

#[test]
fn reports_all_errors_not_first() {
    let sb = Sandbox::new();
    sb.add_staff("alpha", &format!("{GLOBAL}\nunknown = 1\n"));
    sb.add_staff(
        "beta",
        "name = \"not-beta\"\nagent = \"pi\"\nscope = \"global\"\n",
    );
    sb.add_staff(
        "gamma",
        "name = \"gamma\"\nagent = \"pi\"\nscope = \"global\"\nreviews_to = \"ghost\"\n",
    );

    let out = sb.run(&["lint"]);
    out.assert_refused_with_hint();
    for path in [
        "staff/alpha/profile.toml",
        "staff/beta/profile.toml",
        "staff/gamma/profile.toml",
    ] {
        assert!(out.stderr.contains(path), "缺少 {path}：\n{}", out.stderr);
    }
    let finding_lines = out
        .stderr
        .lines()
        .filter(|line| line.contains("staff/"))
        .count();
    assert_eq!(finding_lines, 3, "{}", out.stderr);
}

#[test]
fn lint_json_reports_findings() {
    let sb = Sandbox::new();
    sb.add_staff("fe-dev", &format!("{GLOBAL}\nunknown = 1\n"));

    let out = sb.run(&["lint", "--json"]);
    out.assert_refused_with_hint();
    let findings = out.json();
    let findings = findings.as_array().expect("lint --json 应输出数组");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0]["path"], "staff/fe-dev/profile.toml");
    assert!(findings[0]["message"].as_str().unwrap().contains("unknown"));
}

#[test]
fn reports_invalid_private_skill_name() {
    let sb = Sandbox::new();
    sb.add_staff("fe-dev", GLOBAL);
    sb.write_crew_file("staff/fe-dev/skills/Bad_Name/SKILL.md", "# skill\n");

    let out = sb.run(&["lint"]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains("staff/fe-dev/skills/Bad_Name"),
        "{}",
        out.stderr
    );
    assert!(out.stderr.contains("不合法"), "{}", out.stderr);
}

#[test]
fn reports_invalid_absolute_skill_basename() {
    let sb = Sandbox::new();
    let skill = sb.root().join("skills/BadName");
    common::write_file(&skill.join("SKILL.md"), "# skill\n");
    sb.add_staff(
        "fe-dev",
        &format!(
            "name = \"fe-dev\"\nagent = \"pi\"\nscope = \"global\"\nskills = [{}]\n",
            common::toml_str(skill.display())
        ),
    );

    let out = sb.run(&["lint"]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains("staff/fe-dev/profile.toml"),
        "{}",
        out.stderr
    );
    assert!(out.stderr.contains("BadName"), "{}", out.stderr);
    assert!(out.stderr.contains("不合法"), "{}", out.stderr);
}

#[test]
fn lint_reports_unknown_mcp_and_codex_unloadable_skill_together() {
    let sb = Sandbox::new();
    sb.add_staff(
        "fe-dev",
        "name = \"fe-dev\"\nagent = \"codex\"\nscope = \"global\"\nmcp = [\"ghost\"]\n",
    );
    // codex 不传 skill 参数，私有 skill 又不在 ~/.agents/skills、~/.codex/skills 里。
    sb.write_crew_file("staff/fe-dev/skills/priv/SKILL.md", "# priv\n");

    let out = sb.run(&["lint", "--json"]);
    out.assert_refused_with_hint();
    let findings = out.json();
    let findings = findings.as_array().expect("lint --json 应输出数组");
    assert_eq!(findings.len(), 2, "两条问题都要报：{}", out.stdout);
    for finding in findings {
        assert_eq!(finding["path"], "staff/fe-dev/profile.toml");
        let hint = finding["hint"].as_str().expect("hint 是字符串");
        assert!(!hint.is_empty(), "{} 缺少提示", finding["message"]);
    }
    let messages: Vec<&str> = findings
        .iter()
        .map(|finding| finding["message"].as_str().expect("message 是字符串"))
        .collect();
    assert!(
        messages
            .iter()
            .any(|m| m.contains("MCP server \"ghost\" is not defined")),
        "缺少未定义 mcp 的 finding：{:?}",
        messages
    );
    assert!(
        messages
            .iter()
            .any(|m| m.contains("codex cannot load skill priv")),
        "缺少 codex 加载不到私有 skill 的 finding：{:?}",
        messages
    );
}

#[test]
fn unknown_mcp_reported() {
    let sb = Sandbox::new();
    sb.add_staff(
        "fe-dev",
        "name = \"fe-dev\"\nagent = \"pi\"\nscope = \"global\"\nmcp = [\"kanzo\", \"ghost\"]\n",
    );
    sb.write_crew_file(
        "config.toml",
        "[mcp.kanzo]\ncommand = \"/opt/kanzo\"\nargs = [\"mcp\"]\n",
    );
    sb.write_crew_file("staff/fe-dev/mcp.toml", "[mcp.notes]\nurl = \"\"\n");

    let out = sb.run(&["lint"]);
    out.assert_refused_with_hint();
    assert!(out.stderr.contains("\"ghost\""), "{}", out.stderr);
    assert!(
        !out.stderr.contains("\"kanzo\""),
        "共享池里有的不应报：{}",
        out.stderr
    );
    assert!(
        out.stderr.contains("staff/fe-dev/mcp.toml"),
        "私有 mcp.toml 的错误也要报：{}",
        out.stderr
    );
}

#[test]
fn mcp_configs_with_tokens_not_scanned() {
    let sb = Sandbox::new();
    sb.add_staff(
        "fe-dev",
        "name = \"fe-dev\"\nagent = \"pi\"\nscope = \"global\"\nmcp = [\"kanzo\", \"notes\"]\n",
    );
    // 用户 2026-11-25 决定：MCP 配置怎么写由用户负责，crew 不扫凭据。
    sb.write_crew_file(
        "config.toml",
        "[mcp.kanzo]\ncommand = \"/opt/kanzo\"\nenv = { KANZO_TOKEN = \"${KANZO_TOKEN}\" }\n",
    );
    sb.write_crew_file(
        "staff/fe-dev/mcp.toml",
        "[mcp.notes]\nurl = \"https://n.example/mcp\"\nheaders = { Authorization = \"Bearer sk-live-0123456789abcdef\" }\n",
    );

    let out = sb.run(&["lint"]);
    out.assert_code(0);
    assert_eq!(out.stdout, "lint ok\n");
    assert_eq!(out.stderr, "");
}
