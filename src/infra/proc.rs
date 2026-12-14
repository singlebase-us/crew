//! 子进程的限时输出捕获。调用方负责组装命令。

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// [`run_bounded`] 没拿到输出的原因；调用方按它决定说法（`hc --version` 要分清「没有这个程序」
/// 与「卡住了」，PLAN §4.37.2）。
#[derive(Debug)]
pub(crate) enum Failure {
    Spawn(std::io::Error),
    Deadline,
    Wait(std::io::Error),
}

/// 跑一个程序，最多等 `deadline`。stdout、stderr 各由一条线程读到 EOF（只等进程结束不读管道的话，
/// 输出超过管道缓冲区——`hc ls --all` 终端一多就会——hc 会卡在写上，被当成超时）。stdout 只留前
/// `max_stdout + 1` 个字节，其余照读照丢（不读就会卡住子进程），调用方看长度就知道超没超。
/// 超时就结束子进程；只 `kill`、不在这里等它退出（另起一条线程收尸），不让调用方被一个杀不掉的进程拖住。
pub(crate) fn run_bounded(
    command: &mut Command,
    deadline: Duration,
    max_stdout: u64,
    pipe_grace: Duration,
) -> std::result::Result<std::process::Output, Failure> {
    if deadline.is_zero() {
        return Err(Failure::Deadline);
    }
    let started = Instant::now();
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(Failure::Spawn)?;
    let remaining = || deadline.saturating_sub(started.elapsed());
    let collect = |pipe: Option<Box<dyn std::io::Read + Send>>, max: u64| {
        let (tx, rx) = std::sync::mpsc::channel();
        if let Some(mut pipe) = pipe {
            std::thread::spawn(move || {
                let mut bytes = Vec::new();
                let _ = pipe
                    .by_ref()
                    .take(max.saturating_add(1))
                    .read_to_end(&mut bytes);
                let _ = std::io::copy(&mut pipe, &mut std::io::sink());
                let _ = tx.send(bytes);
            });
        } else {
            let _ = tx.send(Vec::new());
        }
        rx
    };
    let stdout = collect(
        child
            .stdout
            .take()
            .map(|p| Box::new(p) as Box<dyn std::io::Read + Send>),
        max_stdout,
    );
    let stderr = collect(
        child
            .stderr
            .take()
            .map(|p| Box::new(p) as Box<dyn std::io::Read + Send>),
        u64::MAX,
    );
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() >= deadline => {
                abandon(child);
                return Err(Failure::Deadline);
            }
            Ok(None) => std::thread::sleep(remaining().min(Duration::from_millis(5))),
            Err(e) => {
                abandon(child);
                return Err(Failure::Wait(e));
            }
        }
    };
    // hc 给管道读取线程留出最短调度时间。改动视图的请求则沿用总期限，不另加宽限。
    let pipe_timeout = remaining().max(pipe_grace);
    let stdout = stdout
        .recv_timeout(pipe_timeout)
        .map_err(|_| Failure::Deadline)?;
    let stderr_timeout = if pipe_grace.is_zero() {
        remaining()
    } else {
        pipe_timeout
    };
    let stderr = stderr
        .recv_timeout(stderr_timeout)
        .map_err(|_| Failure::Deadline)?;
    Ok(std::process::Output {
        status,
        stdout,
        stderr,
    })
}

/// 跑 `program args` 并限时、限输出（`<crew> --version` 这类短命令；环境原样继承、stdin 接 null）。
pub(crate) fn output_within(
    program: &std::path::Path,
    args: &[&str],
    deadline: Duration,
    max_stdout: u64,
) -> std::result::Result<std::process::Output, Failure> {
    run_bounded(
        Command::new(program).args(args),
        deadline,
        max_stdout,
        Duration::from_millis(100),
    )
}

/// 结束子进程并在后台收尸：调用方不等它（杀不掉也不卡住调用方，stderr 记一行）。
pub(crate) fn abandon(mut child: std::process::Child) {
    if let Err(e) = child.kill() {
        eprintln!(
            "crew: could not end a child process (pid {}) that did not answer: {e}",
            child.id()
        );
    }
    std::thread::spawn(move || {
        let _ = child.wait();
    });
}

/// stderr 的最后一个非空行，写成 `: <行>`；没有时为空。
pub(crate) fn last_line_detail(stderr: &str) -> String {
    stderr
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| format!(": {}", truncate(line, 300)))
        .unwrap_or_default()
}

/// [`last_line_detail`] 先过凭据扫描：命中就只给模式名，不回显原文（同安装日志）。
pub(crate) fn scanned_detail(stderr: &[u8]) -> String {
    let detail = last_line_detail(&String::from_utf8_lossy(stderr));
    match super::secrets::scan(&detail).first() {
        Some(hit) => format!(": [hidden: looks like {}]", hit.pattern),
        None => detail,
    }
}

pub(crate) fn truncate(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{prefix}…")
    } else {
        prefix
    }
}
