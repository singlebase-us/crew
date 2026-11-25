//! `crew revive`：参数 → `crew::launch::revive` → 输出（PLAN §4.15）。

use clap::Args;
use crew::infra::home::CrewHome;
use crew::launch::revive::{self, Options, Status};
use crew::launch::run::Environment;

#[derive(Args)]
pub struct ReviveArgs {
    /// Instance names or old addresses to revive (default: only list)
    names: Vec<String>,
    /// Revive every listed staff member that is ready
    #[arg(long)]
    all: bool,
    /// hc address to report back to (default: $HC_TERMINAL_ID)
    #[arg(long)]
    report_to: Option<String>,
    /// Print the hc argv for each staff member instead of starting anything
    #[arg(long)]
    dry_run: bool,
    /// Print machine-readable JSON
    #[arg(long)]
    json: bool,
}

pub fn run(args: ReviveArgs) -> crew::Result<()> {
    let home = CrewHome::from_env()?;
    let env = Environment::from_process()?;
    let opts = Options {
        names: args.names,
        all: args.all,
        report_to: args.report_to,
        dry_run: args.dry_run,
    };
    let report = revive::revive(&home, &env, &opts)?;
    for note in &report.notes {
        eprintln!("{note}");
    }
    for entry in &report.entries {
        if let Some(error) = &entry.error
            && (opts.acts() || entry.status == Status::NoSession)
        {
            eprintln!("crew: {}（{}）：{error}", entry.instance, entry.address);
        }
    }
    if args.json {
        let text =
            serde_json::to_string_pretty(&serde_json::json!({ "terminals": report.entries }))
                .map_err(|e| {
                    crew::Error::invalid(
                        format!("序列化 JSON 失败：{e}"),
                        "这是 crew 的内部错误，请带上触发它的命令报告问题",
                    )
                })?;
        println!("{text}");
    } else if opts.dry_run && opts.acts() {
        for argv in report.entries.iter().filter_map(|e| e.argv.as_ref()) {
            let line: Vec<String> = argv.iter().map(|a| super::run::shell_quote(a)).collect();
            println!("{}", line.join(" "));
        }
    } else {
        for e in &report.entries {
            println!(
                "{}\t{}\t{}\t{}\t{}\t{}",
                e.address,
                e.instance,
                e.staff,
                e.agent.unwrap_or("-"),
                status_name(e.status),
                e.cwd
            );
            if let Some(new) = &e.new_address {
                eprintln!("crew: {} 已恢复上岗：新地址 {new}", e.instance);
            }
        }
        if report.entries.is_empty() {
            eprintln!("crew: 没有需要恢复的员工（hc 里没有 stopped_by_restart 的 crew 终端）");
        } else if !opts.acts() {
            eprintln!(
                "crew: 以上只是列出；crew revive --all 恢复全部 ready 的，或 crew revive <实例名>… 指定"
            );
        }
    }
    // 只列出时不算失败：no_session 已经在 stderr 给了提示。
    match report.failure().filter(|_| opts.acts()) {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

fn status_name(status: Status) -> &'static str {
    match status {
        Status::Ready => "ready",
        Status::Live => "live",
        Status::NoSession => "no_session",
        Status::Started => "started",
        Status::Failed => "failed",
    }
}
