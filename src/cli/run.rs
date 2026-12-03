//! `crew run <staff> [agent 参数…]`：在当前终端前台起员工的 agent（PLAN §3.4）。
//!
//! 员工名之后的参数全部原样交给 agent（排在 `profile.args` 之后），不写 `--`，crew 不解析、
//! 不过黑名单（用户 2026-11-30）；只有第一个参数是旧 `crew run` 的选项时按用法错误拒绝
//! （[`run::refuse_old_run_flags`]）。派活见 `crew dispatch`。

use clap::Args;
use crew::infra::home::CrewHome;
use crew::launch::exec;
use crew::launch::run::{self, Environment, Request, Target};

#[derive(Args)]
pub struct RunArgs {
    /// Staff name, then arguments passed to the agent as they are (after args in profile.toml)
    #[arg(
        required = true,
        num_args = 1..,
        trailing_var_arg = true,
        allow_hyphen_values = true,
        value_names = ["STAFF", "ARGS"]
    )]
    argv: Vec<String>,
}

pub fn run(args: RunArgs) -> crew::Result<()> {
    let mut argv = args.argv.into_iter();
    // clap 保证至少一个值（required + num_args = 1..）。
    let staff = argv.next().unwrap_or_default();
    let agent_args: Vec<String> = argv.collect();
    run::refuse_old_run_flags(&staff, &agent_args)?;
    let home = CrewHome::from_env()?;
    let env = Environment::from_process()?;
    let cwd = std::env::current_dir().map_err(|e| {
        crew::Error::io(
            "read the current directory",
            std::path::Path::new("."),
            e,
            "cd into an existing directory and retry",
        )
    })?;
    let req = Request {
        staff,
        task: None,
        cwd,
        report_to: None,
        liaisons: Vec::new(),
        doing: None,
        commander: None,
        name: None,
        dry_run: false,
        resume: None,
        labels: Vec::new(),
        agent_args,
    };
    // 前台交互不起新 hc 终端，用不到在线终端名。
    let plan = run::plan(&home, &req, &env, || Ok(Vec::new()))?;
    for warning in &plan.warnings {
        eprintln!("{warning}");
    }
    let Target::Foreground(launch) = &plan.target else {
        return Err(crew::Error::invalid(
            "crew run planned a new hc terminal instead of an interactive session",
            crew::view::INTERNAL_HINT,
        ));
    };
    eprintln!(
        "crew: opening an interactive session as staff {} in the foreground (project {}, system prompt {} bytes)",
        plan.staff, plan.project_key, plan.prompt_bytes
    );
    let code = exec::foreground(&plan, launch)?;
    // unix 上没认领终端时 exec 成功就不会返回；认领了终端、或原生 Windows 时透传 agent 的退出码。
    std::process::exit(code);
}
