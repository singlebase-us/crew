//! `crew run <staff> [--task <file>]`：参数 → `crew::launch::run` → 输出（或前台 exec）。

use clap::Args;
use crew::hc;
use crew::infra::home::CrewHome;
use crew::launch::exec;
use crew::launch::run::{self, DryRun, Environment, Request, Target};
use serde_json::json;
use std::path::PathBuf;

#[derive(Args)]
pub struct RunArgs {
    /// Staff name
    staff: String,
    /// Task file; its absolute path and full text become the first message.
    /// Without it, the staff member opens an interactive session in this terminal
    #[arg(long)]
    task: Option<PathBuf>,
    /// Working directory, e.g. a worktree (default: current directory)
    #[arg(long)]
    cwd: Option<PathBuf>,
    /// hc address to report back to (default: $HC_TERMINAL_ID; needs --task)
    #[arg(long)]
    report_to: Option<String>,
    /// Instance name (default: <staff>-<repo>, deduplicated against live terminals; needs --task)
    #[arg(long)]
    name: Option<String>,
    /// Print the full argv (hc, or the agent for interactive sessions) instead of starting anything;
    /// on native Windows, the hc connect request (or env and argv for interactive sessions)
    #[arg(long)]
    dry_run: bool,
    /// Print machine-readable JSON
    #[arg(long)]
    json: bool,
}

pub fn run(args: RunArgs) -> crew::Result<()> {
    if args.task.is_none() && args.json && !args.dry_run {
        return Err(crew::Error::usage(
            "an interactive session takes over this terminal, so there is no JSON output",
            "drop --json, or add --dry-run to print the start command",
        ));
    }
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
    let req = Request {
        staff: args.staff,
        task: args.task,
        cwd,
        report_to: args.report_to,
        name: args.name,
        dry_run: args.dry_run,
        resume: None,
    };

    let plan = if args.dry_run {
        run::plan(&home, &req, &env, || Ok(Vec::new()))?
    } else {
        run::plan(&home, &req, &env, hc::live_names)?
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
                    print_json(&json!(argv))?;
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
                    print_json(&json!({
                        "hc": [hc, "connect"],
                        "method": "terminal.run",
                        "params": params,
                    }))?;
                } else {
                    println!("{} connect", windows_quote(&hc));
                    println!("{request_line}");
                }
            }
            DryRun::Foreground { env, argv, cwd } => {
                if args.json {
                    let env: serde_json::Map<String, serde_json::Value> = env
                        .into_iter()
                        .map(|(k, v)| (k, serde_json::Value::String(v)))
                        .collect();
                    print_json(&json!({
                        "argv": argv,
                        "env": env,
                        "cwd": cwd.to_string_lossy(),
                    }))?;
                } else {
                    let line: Vec<String> = env
                        .iter()
                        .map(|(k, v)| windows_quote(&format!("{k}={v}")))
                        .chain(argv.iter().map(|a| windows_quote(a)))
                        .collect();
                    println!("{}", line.join(" "));
                }
            }
        }
        return Ok(());
    }

    if let Target::Foreground(launch) = &plan.target {
        eprintln!(
            "crew: opening an interactive session as staff {} in the foreground (project {}, system prompt {} bytes)",
            plan.staff, plan.project_key, plan.prompt_bytes
        );
        let code = exec::foreground(&plan, launch)?;
        // 只有 Windows 走到这里（unix 上 exec 成功就不会返回）：透传 agent 的退出码。
        std::process::exit(code);
    }
    let outcome = exec::launch(&plan)?;
    if outcome.sent == Some(false) {
        eprintln!(
            "crew: hc reports the first message was not delivered; run hc read {} to see the staff member's screen before resending",
            outcome.address
        );
    }
    if args.json {
        print_json(&json!({
            "staff": outcome.staff,
            "instance": outcome.instance,
            "address": outcome.address,
            "project_key": outcome.project_key,
            "cwd": outcome.cwd.display().to_string(),
            "sent": outcome.sent,
            "prompt_bytes": outcome.prompt_bytes,
            "session": outcome.session,
        }))?;
    } else {
        println!("{}\t{}", outcome.address, outcome.instance);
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

fn print_json(value: &serde_json::Value) -> crew::Result<()> {
    let text = serde_json::to_string_pretty(value).map_err(|e| {
        crew::Error::invalid(
            format!("failed to serialize JSON: {e}"),
            "internal crew error; report it with the command you ran",
        )
    })?;
    println!("{text}");
    Ok(())
}
