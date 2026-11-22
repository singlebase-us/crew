//! `crew run <staff> --task <file>`：参数 → `crew::run` → 输出。

use clap::Args;
use crew::hc;
use crew::home::CrewHome;
use crew::run::{self, Environment, Request};
use serde_json::json;
use std::path::PathBuf;

#[derive(Args)]
pub struct RunArgs {
    /// Staff name
    staff: String,
    /// Task file; its absolute path and full text become the first message
    #[arg(long)]
    task: PathBuf,
    /// Working directory, e.g. a worktree (default: current directory)
    #[arg(long)]
    cwd: Option<PathBuf>,
    /// hc address to report back to (default: $HC_TERMINAL_ID)
    #[arg(long)]
    report_to: Option<String>,
    /// Instance name (default: <staff>-<repo>, deduplicated against live terminals)
    #[arg(long)]
    name: Option<String>,
    /// Print the full hc argv instead of starting anything
    #[arg(long)]
    dry_run: bool,
    /// Print machine-readable JSON
    #[arg(long)]
    json: bool,
}

pub fn run(args: RunArgs) -> crew::Result<()> {
    let home = CrewHome::from_env()?;
    let env = Environment::from_process()?;
    let cwd = match args.cwd {
        Some(cwd) => cwd,
        None => std::env::current_dir().map_err(|e| {
            crew::Error::io(
                "读取当前目录",
                std::path::Path::new("."),
                e,
                "用 --cwd 指定工作目录",
            )
        })?,
    };
    let req = Request {
        staff: args.staff,
        task: args.task,
        cwd,
        report_to: args.report_to,
        name: args.name,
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
        let mut argv = vec![hc::program().to_string_lossy().into_owned()];
        argv.extend(hc::args(&plan.spec));
        if args.json {
            print_json(&json!(argv))?;
        } else {
            let line: Vec<String> = argv.iter().map(|a| shell_quote(a)).collect();
            println!("{}", line.join(" "));
        }
        return Ok(());
    }

    let outcome = run::launch(&plan)?;
    if outcome.sent == Some(false) {
        eprintln!(
            "crew: hc 报告首条消息没有送达；先 hc read {} 看员工的屏幕，不要盲目重发",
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
        }))?;
    } else {
        println!("{}\t{}", outcome.address, outcome.instance);
        eprintln!(
            "crew: 员工 {} 已上岗：实例 {}，地址 {}，项目 {}（系统提示 {} 字节）",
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
fn shell_quote(arg: &str) -> String {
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

fn print_json(value: &serde_json::Value) -> crew::Result<()> {
    let text = serde_json::to_string_pretty(value).map_err(|e| {
        crew::Error::invalid(
            format!("序列化 JSON 失败：{e}"),
            "这是 crew 的内部错误，请带上触发它的命令报告问题",
        )
    })?;
    println!("{text}");
    Ok(())
}
