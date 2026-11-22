//! 子命令定义与分发。每个子命令一个文件，只做“参数 → 库调用 → 输出”。

mod agents;
mod lint;
mod mem;
mod staff;

use clap::{Parser, Subcommand};

/// crew: self-hosted agent staff manager, the team layer of herdr.
#[derive(Parser)]
#[command(name = "crew", version)]
pub struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// List staff available in the current directory, or show one
    Staff {
        name: Option<String>,
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Check the data directory
    Lint {
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Supported coding agents and what each one can do
    Agents,
    /// View and edit a staff member's memory (list, add, update, retire, undo, log)
    Mem(mem::MemArgs),
}

pub fn run(cli: Cli) -> crew::Result<()> {
    match cli.command {
        Command::Staff { name, json } => staff::run(name.as_deref(), json),
        Command::Lint { json } => lint::run(json),
        Command::Agents => agents::run(),
        Command::Mem(args) => mem::run(args),
    }
}
