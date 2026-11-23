//! `crew skills [status|install|uninstall]`：crew 自带 skill 的查看、安装、卸载
//! （DESIGN 第 18 条、PLAN §4.13）。业务判断全部在 `crew::skillinstall`，这里只做
//! 参数 → 库调用 → 格式化输出。

use clap::{Args, Subcommand, ValueEnum};
use crew::agent::AgentKind;
use crew::error::{Error, Result};
use crew::skillinstall::{
    self, Action, ActionResult, InstallEnv, Outcome, Report, Status, TargetStatus,
};

#[derive(Args)]
pub struct SkillsArgs {
    #[command(subcommand)]
    action: Option<SkillsAction>,
    /// Print machine-readable JSON
    #[arg(long, global = true)]
    json: bool,
}

#[derive(Subcommand)]
enum SkillsAction {
    /// Show where crew's bundled skills are installed (the default with no subcommand)
    Status,
    /// Install or upgrade crew's bundled skills
    Install {
        /// Install for this agent (repeatable); pi and codex share ~/.agents/skills
        #[arg(long = "agent", value_enum)]
        agents: Vec<AgentArg>,
    },
    /// Remove crew-installed skills
    Uninstall {
        /// Only touch this agent's install dir (repeatable); default: every crew-marked dir
        #[arg(long = "agent", value_enum)]
        agents: Vec<AgentArg>,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum AgentArg {
    Pi,
    Claude,
    Codex,
}

impl From<AgentArg> for AgentKind {
    fn from(value: AgentArg) -> Self {
        match value {
            AgentArg::Pi => AgentKind::Pi,
            AgentArg::Claude => AgentKind::Claude,
            AgentArg::Codex => AgentKind::Codex,
        }
    }
}

pub fn run(args: SkillsArgs) -> Result<()> {
    let env = InstallEnv::from_process()?;
    match args.action.unwrap_or(SkillsAction::Status) {
        SkillsAction::Status => {
            let report = skillinstall::status(&env)?;
            if args.json {
                print_json(&report)?;
            } else {
                print_report(&report);
            }
            Ok(())
        }
        SkillsAction::Install { agents } => {
            let targets = target_kinds(&agents);
            let outcome = skillinstall::install(&env, targets.as_deref())?;
            finish(outcome, args.json)
        }
        SkillsAction::Uninstall { agents } => {
            let targets = target_kinds(&agents);
            let outcome = skillinstall::uninstall(&env, targets.as_deref())?;
            finish(outcome, args.json)
        }
    }
}

/// 重复的 `--agent` 只留第一次；空列表表示「没有显式指定」。
fn target_kinds(agents: &[AgentArg]) -> Option<Vec<AgentKind>> {
    if agents.is_empty() {
        return None;
    }
    let mut kinds: Vec<AgentKind> = Vec::new();
    for &agent in agents {
        let kind = AgentKind::from(agent);
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    Some(kinds)
}

fn print_report(report: &Report) {
    print_host(&report.host);
    for skill in &report.skills {
        println!("{} {}", skill.name, skill.version);
        for target in &skill.targets {
            println!(
                "  {}   {}   {}",
                target.path.display(),
                target.agents.join(" "),
                status_label(target)
            );
            if let Some(hint) = &target.hint {
                println!("    {hint}");
            }
        }
    }
}

/// 被其他来源占用时，状态后面补上是谁占着（PLAN §4.13 的 `occupied_by`）。
fn status_label(target: &TargetStatus) -> String {
    match (target.status, target.occupied_by) {
        (Status::Foreign, Some(by)) => format!("{}（{}）", target.status.label(), by.as_str()),
        _ => target.status.label().to_owned(),
    }
}

fn print_outcome(outcome: &Outcome) {
    print_host(&outcome.host);
    let mut current: Option<&str> = None;
    for result in &outcome.results {
        if current != Some(result.skill) {
            println!("{}", result.skill);
            current = Some(result.skill);
        }
        println!(
            "  {}   {}   {}",
            result.path.display(),
            result.agents.join(" "),
            action_label(result)
        );
    }
}

fn action_label(result: &ActionResult) -> String {
    match result.action {
        Action::Installed => "已安装".to_owned(),
        Action::Upgraded => "已升级".to_owned(),
        Action::Unchanged => "已是最新".to_owned(),
        Action::Skipped => format!("{}（不降级）", Status::Newer.label()),
        Action::Removed => "已卸载".to_owned(),
        Action::Absent => "未装，无需卸载".to_owned(),
        Action::Refused => format!("拒绝（{}）", result.status.label()),
    }
}

fn print_host(host: &crew::host::Host) {
    println!("系统：{}（{}）", host.label, host.home.display());
}

/// 写盘之后：warnings 与每个被拒目标各写 stderr，有拒绝就以 exit 1 结束（PLAN §4.13「退出码」）。
fn finish(outcome: Outcome, json: bool) -> Result<()> {
    for warning in &outcome.warnings {
        eprintln!("{warning}");
    }
    if json {
        print_json(&outcome)?;
    } else {
        print_outcome(&outcome);
    }

    let refused = outcome.results.iter().filter(|r| is_refused(r)).count();
    if refused == 0 {
        return Ok(());
    }
    for result in outcome.results.iter().filter(|r| is_refused(r)) {
        let message = result
            .error
            .clone()
            .unwrap_or_else(|| format!("{} 被拒绝", result.path.display()));
        let hint = result
            .hint
            .clone()
            .unwrap_or_else(|| "用 crew skills status 查看当前状态".to_owned());
        eprintln!("{}", Error::refused(message, hint).render());
    }
    Err(Error::refused(
        format!("{refused} 个目标被拒绝"),
        "按上面的 提示： 处理后重试；用 crew skills status 查看当前状态",
    ))
}

fn is_refused(result: &ActionResult) -> bool {
    result.action == Action::Refused
}

fn print_json<T: serde::Serialize>(value: &T) -> Result<()> {
    let text = serde_json::to_string_pretty(value).map_err(|e| {
        Error::invalid(
            format!("序列化 JSON 失败：{e}"),
            "这是 crew 的内部错误，请带上触发它的命令报告问题",
        )
    })?;
    println!("{text}");
    Ok(())
}
