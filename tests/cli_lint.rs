mod common;

use common::Sandbox;

const GLOBAL: &str = r#"
name = "fe-dev"
title = "前端"
agent = "pi"
scope = "global"
"#;

fn entry(id: &str, text: &str) -> String {
    format!(
        "[[entry]]\nid = \"{id}\"\ntitle = \"标题{id}\"\ntext = \"{text}\"\ncreated = 2026-11-20\n\n"
    )
}

fn untitled(id: &str, text: &str) -> String {
    format!("[[entry]]\nid = \"{id}\"\ntext = \"{text}\"\ncreated = 2026-11-20\n\n")
}

#[test]
fn untitled_entries_hinted_once_per_staff() {
    let sb = Sandbox::new();
    sb.add_staff("fe-dev", GLOBAL);
    sb.add_staff("be-dev", &GLOBAL.replace("fe-dev", "be-dev"));
    sb.write_crew_file(
        "staff/fe-dev/memory.toml",
        &format!("{}{}", untitled("0001", "一条"), untitled("0002", "两条")),
    );
    sb.write_crew_file("staff/be-dev/memory.toml", &untitled("0001", "一条"));

    let out = sb.run(&["lint"]);
    let stderr = assert_hint(&out);
    assert_eq!(
        stderr.matches("entries have no title yet").count(),
        2,
        "每个员工只提示一条（不是每条记忆一条）：{stderr}"
    );
    assert!(
        stderr.contains("staff/fe-dev/memory.toml: 2 of 2 entries have no title yet"),
        "{stderr}"
    );
    assert!(
        stderr.contains("staff/be-dev/memory.toml: 1 of 1 entries have no title yet"),
        "{stderr}"
    );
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

/// 旧档案没有 title 仍然读得出来（不是解析失败），由 lint 报出来（DESIGN 第 24 条）。
#[test]
fn reports_empty_title() {
    let sb = Sandbox::new();
    sb.add_staff(
        "fe-dev",
        "name = \"fe-dev\"\nagent = \"pi\"\nscope = \"global\"\n",
    );
    sb.add_staff(
        "be-dev",
        "name = \"be-dev\"\ntitle = \"  \"\nagent = \"pi\"\nscope = \"global\"\n",
    );
    sb.run(&["staff", "fe-dev"]).assert_code(0);

    let out = sb.run(&["lint"]);
    out.assert_refused_with_hint();
    for dir in ["be-dev", "fe-dev"] {
        assert!(
            out.stderr.contains(&format!(
                "staff/{dir}/profile.toml: title is empty; hint: set title = "
            )),
            "{}",
            out.stderr
        );
    }
}

#[test]
fn reports_name_dir_mismatch() {
    let sb = Sandbox::new();
    sb.add_staff(
        "fe-dev",
        "name = \"be-dev\"\ntitle = \"T\"\nagent = \"pi\"\nscope = \"global\"\n",
    );

    let out = sb.run(&["lint"]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains("staff/fe-dev/profile.toml"),
        "{}",
        out.stderr
    );
    assert!(out.stderr.contains("does not match"), "{}", out.stderr);
}

/// DESIGN 第 32 条：`reviews_to` 已从 profile.toml 删掉，旧档案里还有就报出来，hint 说怎么改。
#[test]
fn reports_reviews_to_as_a_removed_field() {
    let sb = Sandbox::new();
    sb.add_staff(
        "fe-dev",
        "name = \"fe-dev\"\ntitle = \"T\"\nagent = \"pi\"\nscope = \"global\"\nreviews_to = \"ghost\"\n",
    );

    let out = sb.run(&["lint"]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains("staff/fe-dev/profile.toml"),
        "{}",
        out.stderr
    );
    assert!(
        out.stderr
            .contains("reviews_to is no longer a profile.toml field"),
        "{}",
        out.stderr
    );
    assert!(
        out.stderr.contains("crew dispatch --report-to"),
        "{}",
        out.stderr
    );
}

#[test]
fn reports_codex_skill_outside_native_roots() {
    let sb = Sandbox::new();
    sb.add_staff(
        "fe-dev",
        "name = \"fe-dev\"\ntitle = \"T\"\nagent = \"codex\"\nscope = \"global\"\nskills = [\"commit\", \"code-review\"]\n",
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
        "name = \"fe-dev\"\ntitle = \"T\"\nagent = \"pi\"\nscope = \"global\"\nskills = [\"ghost\"]\n",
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
        "name = \"fe-dev\"\ntitle = \"T\"\nagent = \"pi\"\nscope = \"global\"\nargs = [\"--no-daemon\"]\n",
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
                "name = \"fe-dev\"\ntitle = \"T\"\nagent = \"claude\"\nscope = \"global\"\nargs = [\"{arg}\"]\n"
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
    for i in 0..81 {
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
        out.stderr.contains("over the limit of 80"),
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

/// 取消交接（PLAN §4.22）后残留的 `handoffs/`：crew 不读，lint 不报错也不提示。
#[test]
fn residual_handoffs_dir_is_ignored() {
    let sb = Sandbox::new();
    sb.add_staff("fe-dev", GLOBAL);
    sb.write_crew_file(
        "staff/fe-dev/handoffs/x.md",
        "上次做到这里 sk-FAKEhandoffsecret00001\n",
    );

    let out = sb.run(&["lint"]);
    out.assert_code(0);
    assert!(!out.stdout.contains("handoffs"), "{}", out.stdout);
    assert!(!out.stderr.contains("handoffs"), "{}", out.stderr);
}

#[test]
fn reports_all_errors_not_first() {
    let sb = Sandbox::new();
    sb.add_staff("alpha", &format!("{GLOBAL}\nunknown = 1\n"));
    sb.add_staff(
        "beta",
        "name = \"not-beta\"\ntitle = \"T\"\nagent = \"pi\"\nscope = \"global\"\n",
    );
    sb.add_staff(
        "gamma",
        "name = \"gamma\"\ntitle = \"T\"\nagent = \"pi\"\nscope = \"global\"\nreviews_to = \"ghost\"\n",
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
    assert!(out.stderr.contains("is not valid"), "{}", out.stderr);
}

#[test]
fn reports_invalid_absolute_skill_basename() {
    let sb = Sandbox::new();
    let skill = sb.root().join("skills/BadName");
    common::write_file(&skill.join("SKILL.md"), "# skill\n");
    sb.add_staff(
        "fe-dev",
        &format!(
            "name = \"fe-dev\"\ntitle = \"T\"\nagent = \"pi\"\nscope = \"global\"\nskills = [{}]\n",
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
    assert!(out.stderr.contains("is not valid"), "{}", out.stderr);
}

#[test]
fn lint_reports_unknown_mcp_and_codex_unloadable_skill_together() {
    let sb = Sandbox::new();
    sb.add_staff(
        "fe-dev",
        "name = \"fe-dev\"\ntitle = \"T\"\nagent = \"codex\"\nscope = \"global\"\nmcp = [\"ghost\"]\n",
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
fn mcp_exposure_valid_ok_invalid_exit_1_with_hint() {
    let sb = Sandbox::new();
    sb.add_staff(
        "fe-dev",
        "name = \"fe-dev\"\ntitle = \"T\"\nagent = \"claude\"\nscope = \"global\"\nmcp = [\"kanzo\"]\n",
    );
    sb.write_crew_file(
        "config.toml",
        "[mcp.kanzo]\nurl = \"http://localhost:4242/mcp\"\nexposure = \"direct\"\n",
    );
    sb.write_crew_file(
        "staff/fe-dev/mcp.toml",
        "[mcp.notes]\ncommand = \"/opt/notes\"\nexposure = \"deferred\"\n",
    );
    // claude 员工引用带 exposure 的服务器也不报：exposure 只有 pi 用，其余 agent 忽略。
    let out = sb.run(&["lint"]);
    out.assert_code(0);
    assert_eq!(out.stdout, "lint ok\n");
    assert_eq!(out.stderr, "");

    sb.write_crew_file(
        "staff/fe-dev/mcp.toml",
        "[mcp.notes]\ncommand = \"/opt/notes\"\nexposure = \"Direct\"\n",
    );
    let out = sb.run(&["lint"]);
    out.assert_refused_with_hint();
    // 整行断言：路径只出现一次、用相对 CREW_HOME 的写法。
    // 旧写法把绝对路径叠在前面时这一行也含同样的后半段，`contains` 拦不住。
    assert!(
        out.stderr.lines().any(|line| line
            == concat!(
                "staff/fe-dev/mcp.toml: invalid exposure \"Direct\" in [mcp.notes] of mcp.toml; ",
                "hint: exposure must be one of codemode, deferred, direct, hidden (only pi uses it); ",
                "remove the field to keep the pi default codemode",
            )),
        "{}",
        out.stderr
    );
    assert!(
        !out.stderr.contains(&sb.crew_home().display().to_string()),
        "消息里不应出现绝对路径：{}",
        out.stderr
    );

    sb.write_crew_file(
        "staff/fe-dev/mcp.toml",
        "[mcp.notes]\ncommand = \"/opt/notes\"\n",
    );
    sb.write_crew_file(
        "config.toml",
        "[mcp.kanzo]\nurl = \"http://localhost:4242/mcp\"\nexposure = \"always\"\n",
    );
    let out = sb.run(&["lint"]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr
            .contains("invalid exposure \"always\" in [mcp.kanzo] of config.toml"),
        "{}",
        out.stderr
    );
}

#[test]
fn mcp_tool_exposure_valid_ok_invalid_exit_1_with_hint() {
    let sb = Sandbox::new();
    sb.add_staff(
        "fe-dev",
        "name = \"fe-dev\"\ntitle = \"T\"\nagent = \"codex\"\nscope = \"global\"\nmcp = [\"github\"]\n",
    );
    sb.write_crew_file(
        "config.toml",
        "[mcp.github]\nurl = \"https://api.githubcopilot.com/mcp/\"\ntoolExposure = { search_code = \"direct\", \"get_*\" = \"codemode\" }\n",
    );
    // codex 员工引用带 toolExposure 的服务器也不报：只有 pi 用，其余 agent 忽略。
    let out = sb.run(&["lint"]);
    out.assert_code(0);
    assert_eq!(out.stdout, "lint ok\n");
    assert_eq!(out.stderr, "");

    sb.write_crew_file(
        "config.toml",
        "[mcp.github]\nurl = \"https://api.githubcopilot.com/mcp/\"\ntoolExposure = { search_code = \"direct\", \"delete_*\" = \"never\" }\n",
    );
    let out = sb.run(&["lint"]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains(
            "invalid toolExposure \"never\" for tool \"delete_*\" in [mcp.github] of config.toml"
        ),
        "{}",
        out.stderr
    );
    assert!(
        out.stderr.contains("codemode, deferred, direct, hidden"),
        "{}",
        out.stderr
    );

    sb.write_crew_file("config.toml", "");
    sb.write_crew_file(
        "staff/fe-dev/mcp.toml",
        "[mcp.github]\ncommand = \"/opt/gh\"\ntoolExposure = { \"\" = \"direct\" }\n",
    );
    let out = sb.run(&["lint"]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains(
            "staff/fe-dev/mcp.toml: empty tool name in toolExposure in [mcp.github] of mcp.toml"
        ),
        "{}",
        out.stderr
    );
}

#[test]
fn unknown_mcp_reported() {
    let sb = Sandbox::new();
    sb.add_staff(
        "fe-dev",
        "name = \"fe-dev\"\ntitle = \"T\"\nagent = \"pi\"\nscope = \"global\"\nmcp = [\"kanzo\", \"ghost\"]\n",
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
        "name = \"fe-dev\"\ntitle = \"T\"\nagent = \"pi\"\nscope = \"global\"\nmcp = [\"kanzo\", \"notes\"]\n",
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

/// 提示级问题：值得一看，但 `crew lint` 仍然 exit 0，stdout 也不变。
fn assert_hint(out: &common::RunOutput) -> &str {
    out.assert_code(0);
    assert_eq!(out.stdout, "lint ok\n", "提示不该改 stdout\n{}", out.stderr);
    assert!(
        out.stderr.contains("note: staff/fe-dev/memory.toml: "),
        "提示应以 note: 开头并给出路径\n{}",
        out.stderr
    );
    assert!(
        out.stderr.contains("; hint: "),
        "提示也要给下一步\n{}",
        out.stderr
    );
    &out.stderr
}

#[test]
fn hints_near_duplicate_entries() {
    let sb = Sandbox::new();
    sb.add_staff("fe-dev", GLOBAL);
    let mut memory = String::new();
    memory.push_str(&entry("0001", "用 command ls 绕过 lsd 别名"));
    memory.push_str(&entry("0002", "用 command  LS 绕过 lsd 别名。"));
    // 标题和正文都一样，分数才是 1.00；上面那条标题不同，只到 0.78。
    memory.push_str(
        "[[entry]]\nid = \"0003\"\ntitle = \"标题0001\"\ntext = \"用 command ls 绕过 lsd 别名\"\ncreated = 2026-11-20\n\n",
    );
    sb.write_crew_file("staff/fe-dev/memory.toml", &memory);

    let out = sb.run(&["lint"]);
    let stderr = assert_hint(&out);
    assert!(
        stderr.contains("memory 0001 and 0002 look like the same thing"),
        "{stderr}"
    );
    assert!(
        stderr.contains("memory 0001 and 0003 look like the same thing (similarity 1.00)"),
        "{stderr}"
    );
}

#[test]
fn hints_entry_contained_in_another() {
    let sb = Sandbox::new();
    sb.add_staff("fe-dev", GLOBAL);
    let mut memory = String::new();
    memory.push_str(&entry("0001", "zsh 的 ls 别名成不存在的 lsd"));
    memory.push_str(&entry(
        "0002",
        "zsh 的 ls 别名成不存在的 lsd，脚本里用 command ls",
    ));
    sb.write_crew_file("staff/fe-dev/memory.toml", &memory);

    let out = sb.run(&["lint"]);
    let stderr = assert_hint(&out);
    assert!(
        stderr.contains("memory 0001 and 0002 look like the same thing"),
        "{stderr}"
    );
}

#[test]
fn hints_short_entry_mentioned_in_longer_one_is_not_a_duplicate() {
    let sb = Sandbox::new();
    sb.add_staff("fe-dev", GLOBAL);
    let mut memory = String::new();
    memory.push_str(&entry("0001", "ls"));
    memory.push_str(&entry(
        "0002",
        "zsh 的 ls 别名成不存在的 lsd，脚本里一律用 command ls",
    ));
    sb.write_crew_file("staff/fe-dev/memory.toml", &memory);

    let out = sb.run(&["lint"]);
    out.assert_code(0);
    assert_eq!(out.stderr, "", "只是提到同一个词不算重复");
}

#[test]
fn hints_expired_entry() {
    let sb = Sandbox::new();
    sb.add_staff("fe-dev", GLOBAL);
    sb.write_crew_file(
        "staff/fe-dev/memory.toml",
        "[[entry]]\nid = \"0001\"\ntext = \"临时：这次部署用 8080 端口\"\ncreated = 2026-11-20\nuntil = 2026-11-01\n\n",
    );

    let out = sb.run(&["lint"]);
    let stderr = assert_hint(&out);
    assert!(
        stderr.contains("memory 0001 expired on 2026-11-01 but is still in memory.toml"),
        "{stderr}"
    );
    assert!(stderr.contains("crew mem fe-dev retire 0001"), "{stderr}");
}

#[test]
fn hints_quota_at_ninety_percent() {
    let sb = Sandbox::new();
    sb.add_staff("fe-dev", GLOBAL);
    let mut memory = String::new();
    for i in 0..72 {
        memory.push_str(&entry(&format!("{i:04x}"), &format!("经验 {i}")));
    }
    sb.write_crew_file("staff/fe-dev/memory.toml", &memory);

    let out = sb.run(&["lint"]);
    let stderr = assert_hint(&out);
    assert!(stderr.contains("memory uses 90% of the quota"), "{stderr}");
    assert!(stderr.contains("(72/80 entries"), "{stderr}");
}

#[test]
fn hints_stay_out_of_json_stdout() {
    let sb = Sandbox::new();
    sb.add_staff("fe-dev", GLOBAL);
    let mut memory = String::new();
    memory.push_str(&entry("0001", "重复的一条"));
    memory.push_str(&entry("0002", "重复的一条"));
    sb.write_crew_file("staff/fe-dev/memory.toml", &memory);

    let out = sb.run(&["lint", "--json"]);
    out.assert_code(0);
    assert_eq!(out.json(), serde_json::json!([]));
    assert!(out.stderr.contains("note: "), "{}", out.stderr);
}

#[test]
fn hints_memory_project_that_does_not_exist() {
    let sb = Sandbox::new();
    sb.add_staff("fe-dev", GLOBAL);
    let project = common::toml_str(common::ELSEWHERE);
    sb.write_crew_file(
        "staff/fe-dev/memory.toml",
        &format!(
            "[[entry]]\nid = \"0001\"\ntext = \"某项目专用\"\nproject = {project}\ncreated = 2026-11-20\n\n"
        ),
    );

    let out = sb.run(&["lint"]);
    let stderr = assert_hint(&out);
    assert!(
        stderr.contains(&format!(
            "memory 0001 has project {}, which does not exist",
            common::ELSEWHERE
        )),
        "{stderr}"
    );
    assert!(stderr.contains("crew mem fe-dev retire 0001"), "{stderr}");
}

#[test]
fn hints_memory_project_inside_worktree() {
    let sb = Sandbox::new();
    sb.add_staff("fe-dev", GLOBAL);
    sb.commit_all("init");
    let wt = sb.add_worktree("feat");
    let project = common::toml_str(wt.display());
    sb.write_crew_file(
        "staff/fe-dev/memory.toml",
        &format!(
            "[[entry]]\nid = \"0001\"\ntext = \"worktree 专用\"\nproject = {project}\ncreated = 2026-11-20\n\n"
        ),
    );

    let out = sb.run(&["lint"]);
    let stderr = assert_hint(&out);
    let main = common::canonical(sb.repo()).display().to_string();
    assert!(
        stderr.contains(&format!("memory 0001 has project {}", wt.display())),
        "{stderr}"
    );
    assert!(stderr.contains("is in the worktree"), "{stderr}");
    assert!(stderr.contains(&format!("--project {main}")), "{stderr}");
}

#[test]
fn lint_warns_when_commander_prompt_is_stale() {
    let sb = Sandbox::new();
    sb.add_staff(
        "boss",
        "name = \"boss\"\ntitle = \"T\"\nrole = \"commander\"\nagent = \"pi\"\nscope = \"global\"\n",
    );
    sb.run(&["prompt", "--write"]).assert_code(0);
    let out = sb.run(&["lint"]);
    out.assert_code(0);
    assert!(!out.stderr.contains("stale"), "{}", out.stderr);

    let boss = sb.crew_home().join("staff").join("boss");
    let profile_md = sb.write_crew_file(boss.join("PROFILE.md"), "# boss\n");
    let out = sb.run(&["lint"]);
    out.assert_code(0);
    assert_eq!(out.stdout, "lint ok\n");
    assert!(
        out.stderr.contains(&format!(
            "note: cache/pi-commander/prompts/index.json: the pre-rendered Commander prompt is stale ({} appeared); hint: run crew prompt --write, then /reload in pi",
            profile_md.display()
        )),
        "{}",
        out.stderr
    );
}

#[test]
fn reports_effort_args_and_model_suffix_conflict() {
    let sb = Sandbox::new();
    for (agent, extra, needle) in [
        ("pi", "args = [\"--thinking\", \"high\"]\n", "--thinking"),
        ("claude", "args = [\"--effort\", \"max\"]\n", "--effort"),
        (
            "codex",
            "args = [\"-c\", \"model_reasoning_effort=high\"]\n",
            "model_reasoning_effort",
        ),
        (
            "pi",
            "model = \"p/id:high\"\neffort = \"low\"\n",
            "already sets the pi thinking level",
        ),
    ] {
        sb.add_staff(
            "fe-dev",
            &format!(
                "name = \"fe-dev\"\ntitle = \"T\"\nagent = \"{agent}\"\nscope = \"global\"\n{extra}"
            ),
        );
        let out = sb.run(&["lint"]);
        out.assert_refused_with_hint();
        assert!(out.stderr.contains(needle), "{agent}: {}", out.stderr);
        assert!(out.stderr.contains("effort"), "{agent}: {}", out.stderr);
        assert!(out.stderr.contains("then run crew lint"), "{}", out.stderr);
    }

    // 只写 effort（五档任一，三种 agent 都接受）：lint 通过。
    for agent in ["pi", "claude", "codex"] {
        sb.add_staff(
            "fe-dev",
            &format!(
                "name = \"fe-dev\"\ntitle = \"T\"\nagent = \"{agent}\"\nscope = \"global\"\nmodel = \"p/id\"\neffort = \"max\"\n"
            ),
        );
        sb.run(&["lint"]).assert_code(0);
    }
    // 不认识的档位：profile 解析失败，lint 报出来。
    sb.add_staff(
        "fe-dev",
        "name = \"fe-dev\"\ntitle = \"T\"\nagent = \"codex\"\nscope = \"global\"\neffort = \"ultra\"\n",
    );
    let out = sb.run(&["lint"]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains(
            "unknown variant `ultra`, expected one of `low`, `medium`, `high`, `xhigh`, `max`"
        ),
        "{}",
        out.stderr
    );
}

/// PROFILE.md 重复了 profile.toml 的字段（DESIGN 第 30 条）：只提示、不改退出码。
#[test]
fn hints_profile_md_that_repeats_profile_toml() {
    let sb = Sandbox::new();
    sb.add_staff(
        "fe-dev",
        r#"
name = "fe-dev"
title = "前端"
agent = "pi"
scope = "global"
"#,
    );
    sb.write_crew_file(
        "staff/fe-dev/PROFILE.md",
        "# fe-dev\n\n- 头衔：前端\n- 使用的 agent：`claude`\n\n## 常用 skill\n\n- `commit`：提交。\n",
    );
    let out = sb.run(&["lint"]);
    out.assert_code(0);
    assert_eq!(out.stdout, "lint ok\n", "{}", out.stderr);
    let err = &out.stderr;
    assert!(
        err.contains("note: staff/fe-dev/PROFILE.md: line 3: PROFILE.md repeats the title from profile.toml (前端)"),
        "{err}"
    );
    assert!(
        err.contains("line 4: PROFILE.md says agent is claude, but profile.toml says pi"),
        "{err}"
    );
    assert!(
        err.contains("line 6: this section lists skills, which profile.toml already loads"),
        "{err}"
    );
    assert!(
        err.contains("; hint: delete the line from PROFILE.md and set the value in profile.toml"),
        "{err}"
    );
}

/// 正文里顺口提到的词不算漂移：误报比漏报更烦人。
#[test]
fn hints_leave_profile_md_prose_alone() {
    let sb = Sandbox::new();
    sb.add_staff("fe-dev", GLOBAL);
    sb.write_crew_file(
        "staff/fe-dev/PROFILE.md",
        "# fe-dev\n\n## 擅长\n\n- **前端框架**：组件模型、状态管理与打包。\n- 把经验沉淀到自己的记忆或 skill。\n",
    );
    let out = sb.run(&["lint"]);
    out.assert_code(0);
    assert_eq!(out.stderr, "", "{}", out.stderr);
}
