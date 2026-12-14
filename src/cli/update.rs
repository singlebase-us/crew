//! `crew update [--check] [--json] [--version <x.y.z>]`（ADR 0012 §3.6）：只做参数 → 库调用 → 输出。
//! 进度（安装脚本的输出）与提示写 stderr，stdout 只有结果。

use crew::update::{self, Context, Prepared};
use std::sync::Arc;

pub fn run(check: bool, json: bool, version: Option<&str>) -> crew::Result<()> {
    let target = version.map(update::parse_target).transpose()?;
    if check {
        let check = update::check()?;
        if json {
            return super::print_json(&check);
        }
        println!("{}", check.render());
        return Ok(());
    }
    let ctx = Context::detect()?;
    let run = match update::prepare(&ctx, target.as_deref(), Arc::new(|| {}))? {
        Prepared::UpToDate(result) => {
            if json {
                return super::print_json(&result);
            }
            println!("crew {} is up to date", result.from);
            return Ok(());
        }
        Prepared::Started(run) => run,
    };
    let result = run.wait(|line| eprintln!("{line}"));
    if json {
        super::print_json(&result)?;
    }
    if let Some(problem) = result.problem {
        return Err(crew::Error::external(problem.error, problem.hint));
    }
    let to = result.to.unwrap_or_default();
    if !json {
        println!("updated crew {} → {to} ({})", result.from, result.exe);
    }
    eprintln!("{}", update::restart_note(ctx.os));
    Ok(())
}
