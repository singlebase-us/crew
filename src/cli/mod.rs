//! 子命令定义与分发。每个子命令一个文件，只做“参数 → 库调用 → 输出”。

mod accept;
mod agents;
mod brief;
mod handoff;
mod hire;
mod lint;
mod mcp;
mod mem;
mod prompt;
mod revive;
mod run;
mod serve;
mod session;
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
    /// List on-duty staff with their task, report and branch (default: only instances this terminal
    /// dispatched; --all lists every instance)
    Brief(brief::BriefArgs),
    /// Supported coding agents and what each one can do
    Agents {
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Create a new staff member, or import one from a directory
    Hire {
        /// Staff name: lowercase letter first, then a-z 0-9 - _, at most 16 chars; with --from, must match profile.name
        name: Option<String>,
        /// Coding agent the staff member runs on
        #[arg(long, value_enum)]
        agent: Option<hire::AgentArg>,
        /// Job title shown in crew staff and the system prompt
        #[arg(long)]
        title: Option<String>,
        /// Where the staff member is available; project needs at least one --project
        #[arg(long, value_enum)]
        scope: Option<hire::ScopeArg>,
        /// Project path or glob for scope = project (repeatable; made absolute)
        #[arg(long = "project")]
        projects: Vec<String>,
        /// Model passed to the agent, e.g. provider/id
        #[arg(long)]
        model: Option<String>,
        /// Staff member who reviews this one's work
        #[arg(long = "reviews-to")]
        reviews_to: Option<String>,
        /// Pinned skill: name or absolute path (repeatable; added on top of the agent's own skills)
        #[arg(long = "skill")]
        skills: Vec<String>,
        /// Extra MCP server by name, defined in the staff's mcp.toml or config.toml [mcp.*] (repeatable; added on top of the agent's own MCP servers)
        #[arg(long = "mcp")]
        mcp: Vec<String>,
        /// Raw argument appended to the agent command line (repeatable)
        #[arg(long = "arg")]
        args: Vec<String>,
        /// Import profile.toml + PROFILE.md (+ memory.toml) from this directory
        #[arg(long)]
        from: Option<PathBuf>,
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Accept an instance's report: save its handoff, label the terminal, and leave the instance running
    Accept {
        /// hc address of the instance's terminal
        address: String,
        /// The report file; it starts with the conclusion and unverified-items lines and has a handoff section
        #[arg(long)]
        report: PathBuf,
        /// Print machine-readable JSON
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
    /// View, search and edit a staff member's memory (list, search, add, update, retire, undo, log)
    Mem(mem::MemArgs),
    /// Serve MCP over stdio as one staff member
    Mcp {
        /// Staff identity; defaults to CREW_STAFF
        #[arg(long)]
        staff: Option<String>,
    },
    /// List the pre-rendered Commander prompts that a direct pi --commander reads (--write renders them again)
    Prompt {
        /// Render the prompts of every staff member with role = "commander" again
        #[arg(long)]
        write: bool,
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// After a machine / WSL restart, list staff whose hc terminals stopped and put them back on their old sessions
    Revive(revive::ReviveArgs),
    /// Start a staff member in a new hc terminal
    Run(run::RunArgs),
    /// Serve a web UI on 127.0.0.1 to view and edit staff, memory, and handoffs; hire and archive (prints the URL with its token)
    Serve {
        /// Port to listen on; 0 lets the system pick one
        #[arg(long, default_value_t = 7878)]
        port: u16,
        /// Do not try to open a browser
        #[arg(long)]
        no_open: bool,
        /// Exit (code 0) when stdin reaches EOF; for a parent that holds a stdin pipe, so crew serve ends even if the parent is killed
        #[arg(long)]
        exit_on_stdin_close: bool,
    },
}

pub fn run(cli: Cli) -> crew::Result<()> {
    match cli.command {
        Command::Staff { name, json } => staff::run(name.as_deref(), json),
        Command::Lint { json } => lint::run(json),
        Command::Agents { json } => agents::run(json),
        Command::Brief(args) => brief::run(args),
        Command::Mem(args) => mem::run(args),
        Command::Mcp { staff } => mcp::run(staff.as_deref()),
        Command::Prompt { write, json } => prompt::run(write, json),
        Command::Revive(args) => {
            session::check_write("revive")?;
            revive::run(args)
        }
        Command::Run(args) => {
            session::check_write("run")?;
            run::run(args)
        }
        Command::Serve {
            port,
            no_open,
            exit_on_stdin_close,
        } => {
            // 网页能以「人」的身份写全部数据，员工会话里不能起。
            session::check_write("serve")?;
            serve::run(port, no_open, exit_on_stdin_close)
        }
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
        } => {
            session::check_write("hire")?;
            hire::run(hire::Args {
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
            })
        }
        Command::Accept {
            address,
            report,
            json,
        } => {
            session::check_write("accept")?;
            accept::run(&address, &report, json)
        }
        Command::Handoff {
            staff,
            from,
            cwd,
            json,
        } => {
            session::check_write("handoff")?;
            handoff::run(&staff, &from, cwd.as_deref(), json)
        }
    }
}
