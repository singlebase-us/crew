//! 用户可见文案只写英文（DESIGN 第 21 条，i18n C7）：把 `crew` 的 help、几条成功输出和
//! 典型拒绝都跑一遍，stdout / stderr 里不能出现汉字或全角标点。
//!
//! 面向 agent、保持中文的字面量登记在 `src/arch_tests.rs::AGENT_FACING`；它们不出现在这些命令的
//! 输出里（系统提示与规程由 `crew run` 写进文件，不打印），所以这里不设例外。

mod common;

use common::{RunOutput, Sandbox, write_file};

/// 与 `src/arch_tests.rs::has_han` 同一组区间：汉字、汉字标点、全角标点。
fn has_han(ch: char) -> bool {
    matches!(ch,
        '\u{3000}'..='\u{303f}'
        | '\u{3400}'..='\u{4dbf}'
        | '\u{4e00}'..='\u{9fff}'
        | '\u{f900}'..='\u{faff}'
        | '\u{ff00}'..='\u{ffef}')
}

/// 断言一次运行的 stdout / stderr 都不含汉字；退出码由调用方断言。
///
/// 先抹掉沙箱根路径：它是测试自己造的临时目录，开发机的 `TMPDIR` 带汉字时
/// （`TMPDIR=/tmp/中文临时`）会让 `crew agents`、`crew staff` 打印的路径误报。
fn assert_no_han(sb: &Sandbox, out: &RunOutput, args: &[&str]) {
    let root = sb.root().display().to_string();
    for (stream, text) in [("stdout", &out.stdout), ("stderr", &out.stderr)] {
        let text = text.replace(&root, "<sandbox>");
        if let Some(ch) = text.chars().find(|&c| has_han(c)) {
            panic!(
                "`crew {}` 的 {stream} 里有汉字 {ch:?}：\n{text}",
                args.join(" ")
            );
        }
    }
}

const GLOBAL: &str = r#"
name = "fe-dev"
title = "Frontend engineer"
agent = "pi"
scope = "global"
"#;

/// 假 agent：`crew agents` 不能调用真的 pi / claude / codex（PLAN §5.2）。
fn fake_agent(sb: &Sandbox, name: &str) -> String {
    let dir = sb.root().join("agents");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(common::fake_agent(), &path).unwrap();
    path.display().to_string()
}

fn sandbox() -> Sandbox {
    let mut sb = Sandbox::new();
    for (env, name) in [
        ("CREW_PI", "pi"),
        ("CREW_CLAUDE", "claude"),
        ("CREW_CODEX", "codex"),
    ] {
        let path = fake_agent(&sb, name);
        sb.set_env(env, path);
    }
    sb.set_env("FAKE_AGENT_VERSION", "test-1.0");
    sb.add_staff("fe-dev", GLOBAL);
    sb
}

/// 每个子命令的 `--help`：clap 的 about / 参数说明也是用户可见文案。
#[test]
fn help_texts_have_no_han() {
    let sb = sandbox();
    let helps: &[&[&str]] = &[
        &["--help"],
        &["staff", "--help"],
        &["lint", "--help"],
        &["agents", "--help"],
        &["hire", "--help"],
        &["handoff", "--help"],
        &["mem", "--help"],
        &["mem", "add", "--help"],
        &["mcp", "--help"],
        &["revive", "--help"],
        &["run", "--help"],
        &["serve", "--help"],
    ];
    for args in helps {
        let out = sb.run(args);
        out.assert_code(0);
        assert_no_han(&sb, &out, args);
    }
}

/// 用法错误（exit 2）与成功输出（exit 0）也要是英文。
#[test]
fn usage_and_success_outputs_have_no_han() {
    let sb = sandbox();
    let cases: &[(&[&str], i32)] = &[
        (&[], 2),
        (&["staff", "--no-such-flag"], 2),
        (&["staff"], 0),
        (&["staff", "--json"], 0),
        (&["staff", "fe-dev"], 0),
        (&["staff", "fe-dev", "--json"], 0),
        (&["lint"], 0),
        (&["lint", "--json"], 0),
        (&["agents"], 0),
        (&["agents", "--json"], 0),
        (&["mem", "fe-dev", "list"], 0),
    ];
    for (args, code) in cases {
        let out = sb.run(args);
        out.assert_code(*code);
        assert_no_han(&sb, &out, args);
    }

    // 成功路径：招聘、记一条记忆、写交接，都会打印 staff 名字和文件路径。
    for args in [
        vec!["hire", "fe-dev2", "--agent", "pi", "--title", "Backend"],
        vec![
            "mem",
            "fe-dev",
            "add",
            "--title",
            "run the checks before reporting",
            "run the tests before reporting",
        ],
    ] {
        let out = sb.run(&args);
        out.assert_code(0);
        assert_no_han(&sb, &out, &args);
    }
    let note = sb.repo().join("note.md");
    write_file(&note, "finished the English pass\n");
    let out = sb.run(&["handoff", "fe-dev", "--from", note.to_str().unwrap()]);
    out.assert_code(0);
    assert_no_han(&sb, &out, &["handoff", "fe-dev"]);
}

/// 拒绝路径：exit 1、stderr 有 `\nhint: `，两路输出都是英文。
#[test]
fn refusals_have_no_han() {
    let sb = sandbox();
    for args in [
        vec!["staff", "nosuch"],
        vec!["staff", "nosuch", "--json"],
        vec!["hire", "Bad_Name"],
        vec!["mem", "nosuch", "list"],
        vec!["mem", "fe-dev", "undo", "9999"],
        vec!["run", "nosuch"],
        vec!["handoff", "nosuch", "--from", "-"],
    ] {
        let args: Vec<&str> = args;
        let out = sb.run(&args);
        out.assert_refused_with_hint();
        assert_no_han(&sb, &out, &args);
    }
}
