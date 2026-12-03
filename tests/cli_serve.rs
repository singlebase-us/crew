//! `crew serve` 的命令行：HTTP 模式只给测试和调试（stdout 只有一行地址），`--stdio` 给桌面 app
//! （PLAN §4.31.2），`--no-open` 只为让旧版 app 认出新版 crew、看到说明页而保留。

mod common;

use common::Sandbox;
use std::io::{BufRead, BufReader, Read};
use std::process::Stdio;

/// stdout 只有一行地址；stdin 关闭后（`--exit-on-stdin-close`）正常退出，不再多写。
#[test]
fn serve_prints_one_address_line_and_exits_on_stdin_close() {
    let sb = Sandbox::new();
    let mut child = sb
        .command()
        .args(["serve", "--port", "0", "--exit-on-stdin-close"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("启动 crew serve");
    let mut stdout = BufReader::new(child.stdout.take().expect("stdout 已接管道"));
    let mut line = String::new();
    stdout.read_line(&mut line).expect("读 crew serve 的地址行");
    let url = line.trim_end();
    assert!(
        url.starts_with("http://127.0.0.1:") && url.contains("/?token="),
        "地址格式不对：{url:?}"
    );
    drop(child.stdin.take());
    let status = child.wait().expect("等 crew serve 退出");
    assert_eq!(status.code(), Some(0), "crew serve 应正常退出");
    let mut rest = String::new();
    stdout
        .read_to_string(&mut rest)
        .expect("读 stdout 剩余内容");
    assert!(rest.is_empty(), "stdout 应只有一行地址，多出：{rest:?}");
}

/// `--open` 已经删掉（serve 不再提供页面）：用法错误 exit 2；help 里留着 `--no-open`
/// （旧版 app 靠它认出 crew，`desktop/src/launch.rs` 旧版的 `help_supports_no_open`）。
#[test]
fn open_is_gone_and_no_open_stays_for_old_apps() {
    let sb = Sandbox::new();
    let out = sb.run(&["serve", "--port", "0", "--open"]);
    assert_eq!(out.code, Some(2), "{:?}", out.stderr);
    assert!(out.stdout.is_empty(), "{:?}", out.stdout);
    let help = sb.run(&["serve", "--help"]);
    help.assert_code(0);
    let option_line = |flag: &str| {
        let line = help
            .stdout
            .lines()
            .find(|line| line.trim_start().starts_with(flag))
            .unwrap_or_else(|| panic!("help 里没有 {flag}：\n{}", help.stdout));
        line.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    assert_eq!(
        option_line("--no-open"),
        "--no-open Kept so that an older crew app still recognises this crew and shows the update notice; does nothing"
    );
    assert!(
        !help
            .stdout
            .lines()
            .any(|l| l.trim_start().starts_with("--open")),
        "{}",
        help.stdout
    );
}

/// `--stdio`（PLAN §4.31.2）与 HTTP 的参数互斥：用法错误 exit 2，什么都不启动；help 里列着它
/// （外壳靠它认出够新的 crew）。
#[test]
fn stdio_conflicts_with_port() {
    let sb = Sandbox::new();
    for extra in [&["--port", "0"][..], &["--exit-on-stdin-close"][..]] {
        let mut args = vec!["serve", "--stdio"];
        args.extend_from_slice(extra);
        let out = sb.run(&args);
        assert_eq!(out.code, Some(2), "{args:?}: {:?}", out.stderr);
        assert!(
            out.stderr.contains("cannot be used with"),
            "{:?}",
            out.stderr
        );
        assert!(out.stdout.is_empty(), "{:?}", out.stdout);
    }
    let help = sb.run(&["serve", "--help"]);
    help.assert_code(0);
    assert!(
        help.stdout
            .lines()
            .any(|l| l.trim_start().starts_with("--stdio")),
        "{}",
        help.stdout
    );
}

/// `serve` 不出现在 `crew --help` 的命令列表里（用户 2026-12-03：它由 app 在内部启动），
/// 命令本身照旧可用，`crew serve --help` 照常显示。
#[test]
fn serve_is_hidden_from_the_top_level_help() {
    let sb = Sandbox::new();
    let top = sb.run(&["--help"]);
    top.assert_code(0);
    let commands: Vec<&str> = top
        .stdout
        .lines()
        .skip_while(|l| !l.starts_with("Commands:"))
        .skip(1)
        .take_while(|l| l.starts_with("  "))
        .filter_map(|l| l.split_whitespace().next())
        .collect();
    assert!(!commands.is_empty(), "{}", top.stdout);
    assert!(commands.contains(&"hire"), "{commands:?}");
    assert!(!commands.contains(&"serve"), "{commands:?}");
    let help = sb.run(&["serve", "--help"]);
    help.assert_code(0);
    assert!(help.stdout.contains("--stdio"), "{}", help.stdout);
}
