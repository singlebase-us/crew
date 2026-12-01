//! `crew revive`：参数 → `crew::launch::revive` → 输出（PLAN §4.15）。

use clap::Args;
use crew::infra::home::CrewHome;
use crew::launch::revive::{self, Options, Status};
use crew::launch::run::Environment;
use crew::view::table::Table;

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
            && (opts.acts() || matches!(entry.status, Status::NoSession | Status::ProjectChanged))
        {
            eprintln!("crew: {} ({}): {error}", entry.instance, entry.address);
        }
    }
    if args.json {
        super::print_json(&serde_json::json!({ "terminals": report.entries }))?;
    } else if opts.dry_run && opts.acts() {
        for argv in report.entries.iter().filter_map(|e| e.argv.as_ref()) {
            let line: Vec<String> = argv
                .iter()
                .map(|a| super::dispatch::shell_quote(a))
                .collect();
            println!("{}", line.join(" "));
        }
    } else {
        let mut table = Table::new();
        for e in &report.entries {
            table.push([
                e.address.clone(),
                e.instance.clone(),
                e.staff.clone(),
                e.agent.unwrap_or("-").to_owned(),
                status_name(e.status).to_owned(),
                e.cwd.clone(),
            ]);
            if let Some(new) = &e.new_address {
                eprintln!("crew: {} is back on duty: new address {new}", e.instance);
            }
        }
        print!("{}", table.render());
        if report.entries.is_empty() {
            eprintln!("crew: no staff to revive (hc has none stopped by a restart)");
        } else if !opts.acts() {
            eprintln!(
                "crew: this was only a listing; run crew revive --all to revive every ready staff member, or name instances with crew revive <instance>…"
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
        Status::ProjectChanged => "project_changed",
        Status::Started => "started",
        Status::Failed => "failed",
    }
}
