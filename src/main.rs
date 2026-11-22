//! `crew` 命令行入口：解析参数 → 调用子命令薄壳 → 把 `crew::Error` 映射成 stderr 与退出码。

mod cli;

use clap::Parser;
use std::process::ExitCode;

fn main() -> ExitCode {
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
