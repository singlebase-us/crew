//! 固定 skill 的“只读一次”（DESIGN 第 11 条）：agent 自己能发现的 skill 不再传参，
//! 被 agent 自带同名 skill 覆盖的要提示，codex 发现不了的要拒绝。

mod common;

use common::Sandbox;
use std::path::{Path, PathBuf};

fn skill(dir: &Path, body: &str) -> PathBuf {
    common::write_file(&dir.join("SKILL.md"), body);
    dir.to_path_buf()
}

fn sandbox(agent: &str, skills: &str) -> Sandbox {
    let mut sb = Sandbox::new();
    sb.add_staff(
        "fe-dev",
        &format!(
            "name = \"fe-dev\"\ntitle = \"T\"\nagent = \"{agent}\"\nscope = \"global\"\nskills = [{skills}]\n"
        ),
    );
    let var = match agent {
        "pi" => "CREW_PI",
        "claude" => "CREW_CLAUDE",
        _ => "CREW_CODEX",
    };
    sb.set_env(var, common::fake_agent());
    std::fs::write(sb.root().join("task.md"), "做 A\n").unwrap();
    sb
}

fn dry_run(sb: &Sandbox) -> (Vec<String>, String) {
    let task = sb.root().join("task.md").display().to_string();
    let out = sb.run(&[
        "dispatch",
        "fe-dev",
        "--task",
        &task,
        "--report-to",
        "t-boss",
        "--dry-run",
        "--json",
    ]);
    out.assert_code(0);
    // 原生 Windows 上派活的 dry-run 是 hc connect 请求（PLAN §4.11 第 2 项），换回等价的 argv。
    let argv = if cfg!(windows) {
        common::connect::dry_run_argv(&out.json())
    } else {
        serde_json::from_value(out.json()).unwrap()
    };
    (argv, out.stderr)
}

/// argv 里 `flag` 后面紧跟的所有值。
fn values_after(argv: &[String], flag: &str) -> Vec<String> {
    argv.windows(2)
        .filter(|w| w[0] == flag)
        .map(|w| w[1].clone())
        .collect()
}

#[test]
fn native_skills_not_passed_again() {
    let sb = sandbox("pi", "\"commit\"");
    skill(&sb.home().join(".agents/skills/commit"), "# commit\n");
    let alpha = skill(
        &sb.crew_home()
            .join("staff")
            .join("fe-dev")
            .join("skills")
            .join("alpha"),
        "# alpha\n",
    );

    let (argv, stderr) = dry_run(&sb);
    // commit 在 pi 自己扫描的 ~/.agents/skills 里，不再传；私有的 alpha 照常追加。
    assert_eq!(
        values_after(&argv, "--skill"),
        [alpha.display().to_string()]
    );
    assert!(!argv.iter().any(|a| a == "--no-skills"), "{argv:?}");
    assert!(
        !stderr.contains("has the same name as a skill bundled with the agent"),
        "{stderr}"
    );
}

#[test]
fn claude_plugin_dir_skipped_when_all_native() {
    let sb = sandbox("claude", "\"commit\"");
    skill(&sb.home().join(".claude/skills/commit"), "# commit\n");

    let (argv, _) = dry_run(&sb);
    assert!(values_after(&argv, "--plugin-dir").is_empty(), "{argv:?}");
    assert!(!sb.crew_home().join("cache/claude-plugin/fe-dev").exists());
}

#[test]
fn shadowed_private_skill_warns_and_lint_reports() {
    let sb = sandbox("pi", "");
    skill(&sb.home().join(".agents/skills/commit"), "# 全局 commit\n");
    skill(
        &sb.crew_home()
            .join("staff")
            .join("fe-dev")
            .join("skills")
            .join("commit"),
        "# 私有 commit\n",
    );

    let (argv, stderr) = dry_run(&sb);
    assert!(values_after(&argv, "--skill").is_empty(), "{argv:?}");
    assert!(
        stderr.contains("has the same name as a skill bundled with the agent"),
        "{stderr}"
    );
    assert!(stderr.contains("\nhint: "), "{stderr}");

    let out = sb.run(&["lint"]);
    out.assert_refused_with_hint();
    assert!(
        out.stderr.contains("staff/fe-dev/profile.toml"),
        "{}",
        out.stderr
    );
    assert!(
        out.stderr
            .contains("has the same name as a skill bundled with the agent"),
        "{}",
        out.stderr
    );
}

#[test]
fn codex_uses_native_skills_without_args() {
    let sb = sandbox("codex", "\"commit\"");
    skill(&sb.home().join(".agents/skills/commit"), "# commit\n");

    let (argv, _) = dry_run(&sb);
    assert!(
        !argv.iter().any(|a| a.contains("skills/commit")),
        "{argv:?}"
    );
    sb.run(&["lint"]).assert_code(0);
}
