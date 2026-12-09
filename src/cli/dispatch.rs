//! `crew dispatch <staff> --task <file>`：把任务交给新 hc 终端里的员工（PLAN §3.4）。
//! 参数、输出、`--dry-run` 与 2026-12-01 之前的 `crew run --task` 完全一致，只换了子命令名；
//! 前台交互见 `crew run`。参数 → `crew::launch::run` → 输出。

use clap::Args;
use crew::hc;
use crew::infra::home::CrewHome;
use crew::launch::exec;
use crew::launch::run::{self, DryRun, Environment, Request, Target};
use serde_json::json;
use std::path::PathBuf;

#[derive(Args)]
pub struct DispatchArgs {
    /// Staff name
    staff: String,
    /// Task file; its absolute path and full text become the first message
    #[arg(long)]
    task: PathBuf,
    /// Working directory, e.g. a worktree (default: current directory)
    #[arg(long)]
    cwd: Option<PathBuf>,
    /// Instance (or hc address) the staff member reports to (default: the terminal running this command, $HC_TERMINAL_ID)
    #[arg(long, value_name = "INSTANCE")]
    report_to: Option<String>,
    /// Instance the staff member may talk to directly for this task; repeat for more
    #[arg(long = "liaison", value_name = "INSTANCE")]
    liaisons: Vec<String>,
    /// A short phrase on what the staff member is doing, in the language of the task, at most 32 columns (default: the task file's title, not cut; skipped with a warning when it looks like a secret, has control characters, or is over 1 KiB)
    #[arg(long)]
    doing: Option<String>,
    /// Instance name (default: <staff>-<repo>, deduplicated against live terminals)
    #[arg(long)]
    name: Option<String>,
    /// Print the full hc argv instead of starting anything; on native Windows, the hc connect request
    #[arg(long)]
    dry_run: bool,
    /// Print machine-readable JSON
    #[arg(long)]
    json: bool,
}

pub fn run(args: DispatchArgs) -> crew::Result<()> {
    let home = CrewHome::from_env()?;
    let env = Environment::from_process()?;
    let cwd = match args.cwd {
        Some(cwd) => cwd,
        None => std::env::current_dir().map_err(|e| {
            crew::Error::io(
                "read the current directory",
                std::path::Path::new("."),
                e,
                "pass the working directory with --cwd",
            )
        })?,
    };
    // 派活人是本项目的 Commander：汇报对象存符号（PLAN §4.33）。dry-run 不碰 hc。
    let commander = if args.dry_run {
        None
    } else {
        crew::launch::relation::caller_commander(&home)
    };
    let req = Request {
        staff: args.staff,
        task: Some(args.task),
        cwd,
        report_to: args.report_to,
        liaisons: args.liaisons,
        doing: args.doing,
        commander,
        name: args.name,
        dry_run: args.dry_run,
        resume: None,
        labels: Vec::new(),
        agent_args: Vec::new(),
    };

    let plan = if args.dry_run {
        run::plan(&home, &req, &env, || Ok(Vec::new()))?
    } else {
        run::plan(&home, &req, &env, hc::live_terminals)?
    };
    for warning in &plan.warnings {
        eprintln!("{warning}");
    }

    if args.dry_run {
        // Linux / macOS 的输出形状不变（hc 按 CREW_HC 或 `hc` 原样打印）；原生 Windows 的 connect
        // 形状要求 hc 绝对路径（PLAN §4.11 第 2 项）。
        let hc_path = if run::via_connect(plan.os) {
            hc::program_path()
        } else {
            hc::program()
        };
        match run::dry_run(&plan, &hc_path)? {
            DryRun::Argv(argv) => {
                if args.json {
                    super::print_json(&json!(argv))?;
                } else {
                    let line: Vec<String> = argv.iter().map(|a| shell_quote(a)).collect();
                    println!("{}", line.join(" "));
                }
            }
            DryRun::Connect {
                hc,
                request_line,
                params,
            } => {
                let hc = hc.to_string_lossy().into_owned();
                if args.json {
                    super::print_json(&json!({
                        "hc": [hc, "connect"],
                        "method": "terminal.run",
                        "params": params,
                    }))?;
                } else {
                    println!("{} connect", windows_quote(&hc));
                    println!("{request_line}");
                }
            }
            DryRun::Foreground { .. } => return Err(not_a_dispatch()),
        }
        return Ok(());
    }

    if matches!(plan.target, Target::Foreground(_)) {
        return Err(not_a_dispatch());
    }
    let outcome = exec::launch(&plan)?;
    if outcome.sent == Some(false) {
        eprintln!(
            "crew: hc reports the first message was not delivered; run hc read {} to see the staff member's screen before resending",
            outcome.address
        );
    }
    if args.json {
        super::print_json(&json!({
            "staff": outcome.staff,
            "instance": outcome.instance,
            "address": outcome.address,
            "project_key": outcome.project_key,
            "cwd": outcome.cwd.display().to_string(),
            "sent": outcome.sent,
            "prompt_bytes": outcome.prompt_bytes,
            "session": outcome.session,
            "reports_to": plan.reports_to,
            "liaisons": plan.liaisons,
            "doing": plan.doing,
        }))?;
    } else {
        let mut table = crew::view::table::Table::new();
        table.push([outcome.address.clone(), outcome.instance.clone()]);
        print!("{}", table.render());
        eprintln!(
            "crew: staff {} started: instance {}, address {}, project {} (system prompt {} bytes)",
            outcome.staff,
            outcome.instance,
            outcome.address,
            outcome.project_key,
            outcome.prompt_bytes
        );
    }
    Ok(())
}

/// 有任务文件时库只会给出派活计划；拿到前台计划就是 crew 的 bug。
fn not_a_dispatch() -> crew::Error {
    crew::Error::invalid(
        "crew dispatch planned an interactive session instead of a new hc terminal",
        crew::view::INTERNAL_HINT,
    )
}

/// POSIX shell 单引号转义，`--dry-run` 的文本输出可以直接复制执行。
pub(super) fn shell_quote(arg: &str) -> String {
    let plain = !arg.is_empty()
        && arg
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_./=:,@%+".contains(&b));
    if plain {
        arg.to_owned()
    } else {
        format!("'{}'", arg.replace('\'', "'\\''"))
    }
}

/// Windows 命令行的引号规则（`CommandLineToArgvW` 的逆过程）：原生 Windows 的 `--dry-run`
/// 文本输出按它转义，只在含空白、引号或为空时加引号。
fn windows_quote(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '\n', '\r', '"']) {
        return arg.to_owned();
    }
    let mut out = String::from("\"");
    let mut backslashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                out.extend(std::iter::repeat_n('\\', backslashes));
                out.push(c);
                backslashes = 0;
            }
        }
    }
    out.extend(std::iter::repeat_n('\\', backslashes * 2));
    out.push('"');
    out
}
