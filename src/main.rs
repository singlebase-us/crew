//! `crew` 命令行入口：解析参数 → 调用子命令薄壳 → 把 `crew::Error` 映射成 stderr 与退出码。

mod cli;

use clap::Parser;
use std::process::ExitCode;

fn main() -> ExitCode {
    set_sigpipe(Sigpipe::Default);
    // 光敲 `crew` 且在交互终端里：打开员工选择器（PLAN §4.34）。不是终端时照旧交给 clap，
    // 输出与以前一致（帮助文字、exit 2）。
    if cli::picker::wanted() {
        return finish(cli::picker::run());
    }
    // clap 自己处理 --help / --version，用法错误时以 exit 2 退出。
    let args = cli::Cli::parse();
    if args.is_serve() {
        // crew serve 一直开着、往 `hc connect` 子进程的 stdin 写帧：子进程意外退出时，
        // 默认处置会让 SIGPIPE 杀掉整个 serve、断掉所有网页连接。忽略它，写断管道得到 EPIPE，
        // 只结束那一条终端连接。serve 起线程之前设好。
        set_sigpipe(Sigpipe::Ignore);
    }
    finish(cli::run(args))
}

fn finish(result: crew::Result<()>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{}", err.render());
            ExitCode::from(err.exit_code())
        }
    }
}

/// SIGPIPE 的处置方式。
#[derive(Clone, Copy)]
enum Sigpipe {
    /// Rust 运行时启动时把 SIGPIPE 设为忽略，于是写已关闭的管道得到 EPIPE，`println!` 随即 panic
    /// （例如 `crew mem x log | head`）。命令行工具的惯例是被 SIGPIPE 安静地终止，
    /// 所以在做任何输出之前恢复默认处置；这样所有子命令统一生效，不必逐个处理写错误。
    Default,
    /// 只给 `crew serve`：见 `main`。
    Ignore,
}

#[cfg(unix)]
fn set_sigpipe(how: Sigpipe) {
    unsafe extern "C" {
        fn signal(signum: i32, handler: usize) -> usize;
    }
    // Linux 与 macOS 上 SIGPIPE 都是 13，SIG_DFL 都是 0，SIG_IGN 都是 1。
    const SIGPIPE: i32 = 13;
    let handler: usize = match how {
        Sigpipe::Default => 0,
        Sigpipe::Ignore => 1,
    };
    // SAFETY: 只在 main 里、启动任何线程之前调用，只修改 SIGPIPE 的处置方式；
    // signal(2) 的 handler 参数是函数指针大小的整数，SIG_DFL 为 0、SIG_IGN 为 1。
    unsafe {
        signal(SIGPIPE, handler);
    }
}

#[cfg(not(unix))]
fn set_sigpipe(_how: Sigpipe) {}
