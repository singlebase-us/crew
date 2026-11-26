//! `crew brief`：参数 → `crew::brief` → 输出（PLAN §4.20）。

use clap::Args;
use crew::infra::home::CrewHome;

#[derive(Args)]
pub struct BriefArgs {
    /// List every on-duty instance, not only the ones this terminal dispatched
    #[arg(long)]
    all: bool,
    /// Print machine-readable JSON
    #[arg(long)]
    json: bool,
}

pub fn run(args: BriefArgs) -> crew::Result<()> {
    let home = CrewHome::from_env()?;
    let report = crew::brief::collect(&home, args.all)?;
    for note in &report.notes {
        eprintln!("{note}");
    }
    if args.json {
        let text = serde_json::to_string_pretty(&report.brief).map_err(crew::view::json_error)?;
        println!("{text}");
    } else {
        print!("{}", report.brief.render());
    }
    Ok(())
}
