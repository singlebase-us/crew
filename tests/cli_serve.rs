//! `crew serve` 的浏览器开关：默认不打开（DESIGN 第 25 条），`--open` 手动打开（调试用），
//! `--no-open` 只为兼容桌面外壳的 `serve --help` 探测而保留、不再起作用。
//!
//! 打开器按平台换成本仓库的 `fake-opener`（复制成 `xdg-open` / `open` / WSL 的 `wslview`
//! 放进 PATH 最前），它把收到的完整 argv 写进 `FAKE_OPEN_LOG`。
//!
//! 这些「假打开器真的会被调用」的测试只在非 Windows 上跑：Windows 上 std 找裸名程序时
//! 先查 `System32` 再查父进程的 PATH（`library/std/src/sys/process/windows.rs` 的
//! `search_paths`），PATH 最前的假 `rundll32.exe` 用不上，真跑会打开用户的浏览器。
//! Windows 的候选程序与参数由 `src/serve/open.rs` 的 `candidates_for` 单元测试覆盖。

mod common;

use common::Sandbox;
#[cfg(not(windows))]
use std::io::{BufRead, BufReader, Read};
#[cfg(not(windows))]
use std::path::{Path, PathBuf};
#[cfg(not(windows))]
use std::process::{Child, ChildStdout, Stdio};
#[cfg(not(windows))]
use std::time::{Duration, Instant};

/// 生产代码 `src/serve/open.rs` 按平台会启动的打开器名字（非 Windows 分支）。
#[cfg(not(windows))]
fn opener_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "open"
    } else if is_wsl() {
        "wslview"
    } else {
        "xdg-open"
    }
}

/// 与 `open::is_wsl` 同一判据：内核版本串里带 `microsoft`。
#[cfg(not(windows))]
fn is_wsl() -> bool {
    std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .is_ok_and(|release| release.to_ascii_lowercase().contains("microsoft"))
}

/// 把 fake-opener 装成当前平台的打开器，PATH 最前面插上它的目录。
#[cfg(not(windows))]
fn sandbox_with_fake_opener() -> (Sandbox, PathBuf) {
    let mut sb = Sandbox::new();
    let bin = sb.root().join("fake-open-bin");
    std::fs::create_dir_all(&bin).expect("建假打开器目录");
    let dest = bin.join(opener_name());
    std::fs::copy(common::fake_opener(), &dest).expect("复制 fake-opener");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755))
            .expect("给假打开器执行权限");
    }

    let inherited = std::env::var_os("PATH").expect("测试进程有 PATH");
    let path = std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(&inherited)))
        .expect("拼 PATH");
    sb.set_env("PATH", path);
    let log = sb.root().join("open.log");
    sb.set_env("FAKE_OPEN_LOG", &log);
    (sb, log)
}

/// 等假打开器写下 argv（文件可能先被创建、再写入，所以等非空内容）。
#[cfg(not(windows))]
fn wait_for_argv(log: &Path, timeout: Duration) -> Vec<String> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Ok(text) = std::fs::read_to_string(log)
            && !text.is_empty()
        {
            return text.lines().map(str::to_owned).collect();
        }
        assert!(
            Instant::now() < deadline,
            "等了 {:?} 也没等到假打开器写 {}",
            timeout,
            log.display()
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// 起一个 `crew serve --port 0`，stdin 留在测试手里：只要不关写端，带
/// `--exit-on-stdin-close` 它也会一直开着，够我们把打开器那一线程的事情看清楚。
#[cfg(not(windows))]
fn start_serve(sb: &Sandbox, extra: &[&str]) -> (Child, BufReader<ChildStdout>, String) {
    let mut child = sb
        .command()
        .args(["serve", "--port", "0"])
        .args(extra)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("启动 crew serve");
    let mut stdout = BufReader::new(child.stdout.take().expect("stdout 已接管道"));
    let mut line = String::new();
    stdout.read_line(&mut line).expect("读 crew serve 的地址行");
    let url = line.trim_end().to_owned();
    assert!(
        url.starts_with("http://127.0.0.1:") && url.contains("/?token="),
        "地址格式不对：{url:?}"
    );
    (child, stdout, url)
}

/// 默认不打开浏览器：stdout 照旧一行地址，打开器一次也没被调用。
#[cfg(not(windows))]
#[test]
fn serve_without_flags_does_not_open_a_browser() {
    let (sb, log) = sandbox_with_fake_opener();
    let (mut child, mut stdout, _url) = start_serve(&sb, &["--exit-on-stdin-close"]);
    // 打开器是另一个线程里启动的，留出足够时间；进程还活着（stdin 没关），
    // 真被调用了就一定写得到日志，断言才不会假通过。
    std::thread::sleep(Duration::from_millis(500));
    assert!(
        !log.exists(),
        "默认不该调用打开器，但 {} 被写了：{:?}",
        log.display(),
        std::fs::read_to_string(&log)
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

/// `--open` 时调用打开器，参数是「打开器名 + 完整地址」。
#[cfg(not(windows))]
#[test]
fn serve_open_spawns_the_opener_with_the_url() {
    let (sb, log) = sandbox_with_fake_opener();
    let (mut child, _stdout, url) = start_serve(&sb, &["--open", "--exit-on-stdin-close"]);

    let argv = wait_for_argv(&log, Duration::from_secs(10));
    let program = Path::new(&argv[0])
        .file_name()
        .expect("argv[0] 有文件名")
        .to_string_lossy()
        .into_owned();
    assert_eq!(argv, vec![program, url], "打开器的完整 argv 不符");

    // 关掉 stdin 写端让 serve 走 --exit-on-stdin-close 的正常退出路径。
    drop(child.stdin.take());
    let status = child.wait().expect("等 crew serve 退出");
    assert_eq!(status.code(), Some(0), "crew serve 应正常退出");
}

/// `--open` 与 `--no-open` 一起传是用法错误（exit 2），什么都不启动。
///
/// 参数解析阶段就退出，走不到打开器，所以不用假打开器、所有平台都跑。
#[test]
fn serve_open_with_no_open_is_a_usage_error() {
    let sb = Sandbox::new();
    let out = sb.run(&["serve", "--port", "0", "--open", "--no-open"]);
    assert_eq!(out.code, Some(2), "用法错误应是 exit 2：{:?}", out.stderr);
    assert!(
        out.stderr.contains("cannot be used with"),
        "stderr 应说明两个参数互斥：{:?}",
        out.stderr
    );
    assert!(
        out.stdout.is_empty(),
        "--open --no-open 不该打印地址：{:?}",
        out.stdout
    );
}

/// 桌面外壳靠 `serve --help` 里有没有 `--no-open` 识别 crew（`desktop/src/launch.rs:202`、`:217`），
/// 所以它必须留着；`--open` 同时列出。
#[test]
fn serve_help_lists_open_and_no_open() {
    let sb = Sandbox::new();
    let out = sb.run(&["serve", "--help"]);
    out.assert_code(0);
    let option_line = |flag: &str| {
        let line = out
            .stdout
            .lines()
            .find(|line| line.trim_start().starts_with(flag))
            .unwrap_or_else(|| panic!("help 里没有 {flag}：\n{}", out.stdout));
        line.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    assert_eq!(
        option_line("--open"),
        "--open Open the web UI in the default browser (for debugging; the desktop app is the normal entry point)"
    );
    assert_eq!(
        option_line("--no-open"),
        "--no-open Kept for compatibility; a browser is not opened by default any more"
    );
}

/// `--stdio`（PLAN §4.31.2）与 HTTP 的参数互斥：用法错误 exit 2，什么都不启动；help 里列着它
/// （外壳靠它认出够新的 crew）。
#[test]
fn stdio_conflicts_with_port() {
    let sb = Sandbox::new();
    for extra in [
        &["--port", "0"][..],
        &["--open"][..],
        &["--exit-on-stdin-close"][..],
    ] {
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
