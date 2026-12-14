//! 光敲 `crew` 的员工选择器（PLAN §4.34）：不在终端里时输出不变；`crew run` 记下最近启动的员工。
//! 选择器本身（列表、过滤、按键、画面）由 `picker::tests` 的纯函数单测覆盖。

mod common;

use common::Sandbox;

#[test]
fn bare_crew_without_a_terminal_prints_the_help_as_before() {
    // Sandbox 的 stdin / stdout 是管道：不是交互终端，选择器不打开，clap 照旧要子命令。
    let sb = Sandbox::new();
    let out = sb.run(&[]);
    out.assert_code(2);
    assert_eq!(out.stdout, "");
    let help = sb.run(&["--help"]);
    help.assert_code(0);
    assert_eq!(out.stderr, help.stdout);
    // clap 用 argv[0] 的文件名：原生 Windows 上是 `crew.exe`。
    let usage = format!("\nUsage: crew{} <COMMAND>\n", std::env::consts::EXE_SUFFIX);
    assert!(out.stderr.contains(&usage), "{}", out.stderr);
    assert!(!sb.crew_home().join("recent.json").exists());
}

fn run_sandbox() -> Sandbox {
    let mut sb = Sandbox::new();
    for name in ["fe-dev", "judge"] {
        sb.add_staff(
            name,
            &format!("name = \"{name}\"\ntitle = \"T\"\nagent = \"pi\"\nscope = \"global\"\n"),
        );
    }
    sb.set_env("CREW_PI", common::fake_agent());
    sb.set_env("FAKE_AGENT_NO_WAIT", "1");
    sb
}

fn recent_staff(sb: &Sandbox) -> Vec<String> {
    let text = std::fs::read_to_string(sb.crew_home().join("recent.json")).unwrap();
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value["version"], 1);
    value["runs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|run| {
            assert!(
                run["at"].as_str().is_some_and(|at| at.contains('T')),
                "{run}"
            );
            run["staff"].as_str().unwrap().to_owned()
        })
        .collect()
}

#[test]
fn crew_run_records_the_staff_newest_first() {
    let sb = run_sandbox();
    sb.run(&["run", "fe-dev"]).assert_code(0);
    sb.run(&["run", "judge"]).assert_code(0);
    sb.run(&["run", "fe-dev"]).assert_code(0);
    assert_eq!(recent_staff(&sb), ["fe-dev", "judge"]);
}

#[test]
fn a_refused_crew_run_records_nothing() {
    let sb = run_sandbox();
    sb.run(&["run", "ghost"]).assert_refused_with_hint();
    assert!(!sb.crew_home().join("recent.json").exists());
}
