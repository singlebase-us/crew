//! `crew` 命令行入口：解析参数 → 调用子命令薄壳 → 把 `crew::Error` 映射成 stderr 与退出码。

mod cli;

use clap::Parser;
use std::process::ExitCode;

fn main() -> ExitCode {
    restore_default_sigpipe();
    // clap 自己处理 --help / --version，用法错误时以 exit 2 退出。
    let args = cli::Cli::parse();
    match cli::run(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{}", err.render());
            ExitCode::from(err.exit_code())
        }
    }
}

/// Rust 运行时启动时把 SIGPIPE 设为忽略，于是写已关闭的管道得到 EPIPE，`println!` 随即 panic
/// （例如 `crew mem x log | head`）。命令行工具的惯例是被 SIGPIPE 安静地终止，
/// 所以在做任何输出之前恢复默认处置；这样所有子命令统一生效，不必逐个处理写错误。
#[cfg(unix)]
fn restore_default_sigpipe() {
    unsafe extern "C" {
        fn signal(signum: i32, handler: usize) -> usize;
    }
    // Linux 与 macOS 上 SIGPIPE 都是 13，SIG_DFL 都是 0。
    const SIGPIPE: i32 = 13;
    const SIG_DFL: usize = 0;
    // SAFETY: 在 main 开头、启动任何线程之前调用，只修改 SIGPIPE 的处置方式；
    // signal(2) 的 handler 参数是函数指针大小的整数，SIG_DFL 为 0。
    unsafe {
        signal(SIGPIPE, SIG_DFL);
    }
}

#[cfg(not(unix))]
fn restore_default_sigpipe() {}
