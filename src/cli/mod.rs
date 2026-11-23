//! 子命令定义与分发。每个子命令一个文件，只做“参数 → 库调用 → 输出”。

mod agents;
mod handoff;
mod hire;
mod lint;
mod mcp;
mod mem;
mod run;
mod serve;
mod staff;

use clap::{Parser, Subcommand};
use std::path::PathBuf;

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
    Agents {
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Create a new staff member, or import one from a directory
    Hire {
        name: Option<String>,
        #[arg(long, value_enum)]
        agent: Option<hire::AgentArg>,
        #[arg(long)]
        title: Option<String>,
        #[arg(long, value_enum)]
        scope: Option<hire::ScopeArg>,
        #[arg(long = "project")]
        projects: Vec<String>,
        #[arg(long)]
        model: Option<String>,
        #[arg(long = "reviews-to")]
        reviews_to: Option<String>,
        #[arg(long = "skill")]
        skills: Vec<String>,
        #[arg(long = "mcp")]
        mcp: Vec<String>,
        #[arg(long = "arg")]
        args: Vec<String>,
        #[arg(long)]
        from: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// Save a handoff note for the current project
    Handoff {
        staff: String,
        #[arg(long)]
        from: String,
        #[arg(long)]
        cwd: Option<PathBuf>,
        #[arg(long)]
        json: bool,
    },
    /// View and edit a staff member's memory (list, add, update, retire, undo, log)
    Mem(mem::MemArgs),
    /// Serve MCP over stdio as one staff member
    Mcp {
        /// Staff identity; defaults to CREW_STAFF
        #[arg(long)]
        staff: Option<String>,
    },
    /// Start a staff member in a new hc terminal
    Run(run::RunArgs),
    /// Serve a read-only web UI on 127.0.0.1 (prints the URL with its token)
    Serve {
        /// Port to listen on; 0 lets the system pick one
        #[arg(long, default_value_t = 7878)]
        port: u16,
        /// Do not try to open a browser
        #[arg(long)]
        no_open: bool,
    },
}

pub fn run(cli: Cli) -> crew::Result<()> {
    match cli.command {
        Command::Staff { name, json } => staff::run(name.as_deref(), json),
        Command::Lint { json } => lint::run(json),
        Command::Agents { json } => agents::run(json),
        Command::Mem(args) => mem::run(args),
        Command::Mcp { staff } => mcp::run(staff.as_deref()),
        Command::Run(args) => run::run(args),
        Command::Serve { port, no_open } => serve::run(port, no_open),
        Command::Hire {
            name,
            agent,
            title,
            scope,
            projects,
            model,
            reviews_to,
            skills,
            mcp,
            args,
            from,
            json,
        } => hire::run(hire::Args {
            name,
            agent,
            title,
            scope,
            projects,
            model,
            reviews_to,
            skills,
            mcp,
            args,
            from,
            json,
        }),
        Command::Handoff {
            staff,
            from,
            cwd,
            json,
        } => handoff::run(&staff, &from, cwd.as_deref(), json),
    }
}
