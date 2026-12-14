//! 子命令定义与分发。每个子命令一个文件，只做“参数 → 库调用 → 输出”。

mod accept;
mod agents;
mod alias;
mod brief;
mod delete;
mod dispatch;
mod hire;
mod lint;
mod mcp;
mod mem;
pub mod picker;
mod prompt;
mod relation;
mod rename;
mod revive;
mod run;
mod serve;
mod session;
mod staff;
mod update;

use clap::{Parser, Subcommand};
use std::path::PathBuf;

/// 打印 `--json` 的结果：缩进格式 + stdout 换行。各子命令都只经这里输出 JSON。
fn print_json<T: serde::Serialize>(value: &T) -> crew::Result<()> {
    let text = serde_json::to_string_pretty(value).map_err(crew::view::json_error)?;
    println!("{text}");
    Ok(())
}

/// crew: coding-agent team orchestrator (staff, dispatch, report trees, memory) on herdr terminals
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
        /// Reasoning effort; crew passes it as pi --thinking, claude --effort or codex model_reasoning_effort (default: the agent's own)
        #[arg(long, value_enum)]
        effort: Option<hire::EffortArg>,
        /// Pinned skill: name or absolute path (repeatable; added on top of the agent's own skills)
        #[arg(long = "skill")]
        skills: Vec<String>,
        /// Extra MCP server by name, defined in the staff's mcp.toml or config.toml [mcp.*] (repeatable; added on top of the agent's own MCP servers)
        #[arg(long = "mcp")]
        mcp: Vec<String>,
        /// Raw argument appended to the agent command line (repeatable)
        #[arg(long = "arg")]
        args: Vec<String>,
        /// PROFILE.md template; commander also sets role = "commander" (its language follows the system language, English when unknown)
        #[arg(long, value_enum)]
        template: Option<hire::TemplateArg>,
        /// Import profile.toml + PROFILE.md (+ memory.toml) from this directory
        #[arg(long)]
        from: Option<PathBuf>,
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Accept an instance's report: label the terminal with the verdict and leave the instance running
    Accept {
        /// hc address of the instance's terminal
        address: String,
        /// The report file; it starts with the conclusion and unverified-items lines
        #[arg(long)]
        report: PathBuf,
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Change who an on-duty instance reports to, and tell the instance with hc send
    ReportTo {
        /// Instance name (or hc address) whose report target changes
        instance: String,
        /// Instance name (or hc address) it reports to from now on; must be on duty
        target: String,
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Set the one line saying what an on-duty instance is doing (the work, not a status); empty text removes it
    Doing {
        /// Instance name (or hc address)
        instance: String,
        /// A short phrase, at most 32 columns (a CJK character counts as 2), in the language of the task
        text: String,
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Give an instance a display name: the sidebar, flow graph, tabs and crew brief show it; the instance name and address stay the same
    Alias {
        /// hc address of the instance's terminal
        address: String,
        /// New display name; leave it out with --clear to go back to the instance name
        #[arg(allow_hyphen_values = true)]
        name: Option<String>,
        /// Drop the display name and show the instance name again
        #[arg(long)]
        clear: bool,
        /// Print machine-readable JSON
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
    /// Delete a staff member: removes staff/<name>/ (profile, memory, log) for good
    Delete {
        /// Staff name
        name: String,
        /// Type the staff name again to confirm; nothing is deleted if it differs
        #[arg(long)]
        confirm: String,
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Rename a staff member: moves staff/<old>/ and updates its name and the labels crew revive needs
    Rename {
        /// Current staff name
        old: String,
        /// New staff name: lowercase letter first, then a-z 0-9 - _, at most 16 chars
        new: String,
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// After a machine / WSL restart, list staff whose hc terminals stopped and put them back on their old sessions
    Revive(revive::ReviveArgs),
    /// Open a staff member's agent in this terminal; every argument after the staff name goes to the agent
    Run(run::RunArgs),
    /// Assign a task file to a staff member in a new hc terminal
    Dispatch(dispatch::DispatchArgs),
    /// Update crew to the latest release (or --version), by running that release's install script in the directory crew runs from; never checks on its own
    Update {
        /// Only compare with the latest release and say whether a newer one exists
        #[arg(long, conflicts_with = "version")]
        check: bool,
        /// Install this version (x.y.z, older ones too) instead of the latest
        #[arg(long)]
        version: Option<String>,
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Serve the crew API for the desktop app (--stdio), or on 127.0.0.1 for tests and debugging (prints the address and its token)
    // Hidden from `crew --help` (user 2026-12-03): the crew app starts it; `crew serve --help` still works.
    #[command(hide = true)]
    Serve {
        /// Port to listen on; 0 lets the system pick one
        #[arg(long, default_value_t = 7878)]
        port: u16,
        /// Kept so that an older crew app still recognises this crew and shows the update notice; does nothing
        #[arg(long)]
        no_open: bool,
        /// Exit (code 0) when stdin reaches EOF; for a parent that holds a stdin pipe, so crew serve ends even if the parent is killed
        #[arg(long)]
        exit_on_stdin_close: bool,
        /// Serve the desktop app over stdin/stdout frames instead of HTTP (no port, no token); exits when stdin reaches EOF
        #[arg(long, conflicts_with_all = ["port", "exit_on_stdin_close"])]
        stdio: bool,
    },
}

impl Cli {
    /// 是不是 `crew serve`：它是常驻进程，`main` 要给它换 SIGPIPE 的处置。
    pub fn is_serve(&self) -> bool {
        matches!(self.command, Command::Serve { .. })
    }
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
        Command::Dispatch(args) => {
            session::check_write("dispatch")?;
            dispatch::run(args)
        }
        Command::Update {
            check,
            version,
            json,
        } => {
            // `--check` 只读；替换程序本身只许人做，员工会话里不行。
            if !check {
                session::check_write("update")?;
            }
            update::run(check, json, version.as_deref())
        }
        Command::Serve {
            port,
            no_open: _,
            exit_on_stdin_close,
            stdio,
        } => {
            // 网页能以「人」的身份写全部数据，员工会话里不能起。
            session::check_write("serve")?;
            if stdio {
                serve::run_stdio()
            } else {
                serve::run(port, exit_on_stdin_close)
            }
        }
        Command::Hire {
            name,
            agent,
            title,
            scope,
            projects,
            model,
            effort,
            skills,
            mcp,
            args,
            template,
            from,
            json,
        } => {
            session::check_write("hire")?;
            hire::run(hire::Args {
                template,
                name,
                agent,
                title,
                scope,
                projects,
                model,
                effort,
                skills,
                mcp,
                args,
                from,
                json,
            })
        }
        Command::Delete {
            name,
            confirm,
            json,
        } => {
            session::check_write("delete")?;
            delete::run(&name, &confirm, json)
        }
        Command::Rename { old, new, json } => {
            session::check_write("rename")?;
            rename::run(&old, &new, json)
        }
        Command::ReportTo {
            instance,
            target,
            json,
        } => {
            session::check_write("report-to")?;
            relation::report_to(&instance, &target, json)
        }
        Command::Doing {
            instance,
            text,
            json,
        } => {
            session::check_write("doing")?;
            relation::doing(&instance, &text, json)
        }
        Command::Accept {
            address,
            report,
            json,
        } => {
            session::check_write("accept")?;
            accept::run(&address, &report, json)
        }
        Command::Alias {
            address,
            name,
            clear,
            json,
        } => {
            session::check_write("alias")?;
            alias::run(&address, name.as_deref(), clear, json)
        }
    }
}
