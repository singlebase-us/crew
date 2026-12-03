use clap::ValueEnum;
use crew::infra::home::{CrewHome, StaffName};
use crew::staff::hire::{HireSpec, Hired};
use crew::staff::profile::{Agent, Effort, Scope};
use crew::staff::template::{self, ProfileTemplate};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, ValueEnum)]
pub(super) enum AgentArg {
    Pi,
    Claude,
    Codex,
}

impl From<AgentArg> for Agent {
    fn from(value: AgentArg) -> Self {
        match value {
            AgentArg::Pi => Agent::Pi,
            AgentArg::Claude => Agent::Claude,
            AgentArg::Codex => Agent::Codex,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub(super) enum EffortArg {
    Low,
    Medium,
    High,
    Xhigh,
    Max,
}

impl From<EffortArg> for Effort {
    fn from(value: EffortArg) -> Self {
        match value {
            EffortArg::Low => Effort::Low,
            EffortArg::Medium => Effort::Medium,
            EffortArg::High => Effort::High,
            EffortArg::Xhigh => Effort::Xhigh,
            EffortArg::Max => Effort::Max,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub(super) enum ScopeArg {
    Global,
    Project,
}

impl From<ScopeArg> for Scope {
    fn from(value: ScopeArg) -> Self {
        match value {
            ScopeArg::Global => Scope::Global,
            ScopeArg::Project => Scope::Project,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub(super) enum TemplateArg {
    Default,
    Commander,
}

impl From<TemplateArg> for ProfileTemplate {
    fn from(value: TemplateArg) -> Self {
        match value {
            TemplateArg::Default => ProfileTemplate::Default,
            TemplateArg::Commander => ProfileTemplate::Commander,
        }
    }
}

pub(super) struct Args {
    pub template: Option<TemplateArg>,
    pub name: Option<String>,
    pub agent: Option<AgentArg>,
    pub title: Option<String>,
    pub scope: Option<ScopeArg>,
    pub projects: Vec<String>,
    pub model: Option<String>,
    pub effort: Option<EffortArg>,
    pub reviews_to: Option<String>,
    pub skills: Vec<String>,
    pub mcp: Vec<String>,
    pub args: Vec<String>,
    pub from: Option<PathBuf>,
    pub json: bool,
}

pub(super) fn run(args: Args) -> crew::Result<()> {
    let home = CrewHome::from_env()?;
    let requested = args.name.as_deref().map(StaffName::parse).transpose()?;
    let hired = match &args.from {
        Some(source) => {
            if args.agent.is_some()
                || args.title.is_some()
                || args.scope.is_some()
                || !args.projects.is_empty()
                || args.model.is_some()
                || args.effort.is_some()
                || args.reviews_to.is_some()
                || !args.skills.is_empty()
                || !args.mcp.is_empty()
                || !args.args.is_empty()
                || args.template.is_some()
            {
                return Err(crew::Error::usage(
                    "--from cannot be combined with --agent/--title/--scope/--project/--model/--effort/--reviews-to/--skill/--mcp/--arg/--template",
                    "with --from DIR, pass only DIR (and an optional <name> to check the name)",
                ));
            }
            crew::manage::hire_from(&home, requested.as_ref(), source)?
        }
        None => {
            let Some(requested) = requested else {
                return Err(crew::Error::usage(
                    "hire needs <name>, or import with --from DIR",
                    "for example: crew hire fe-dev --agent pi --title frontend --scope global",
                ));
            };
            let Some(agent) = args.agent else {
                return Err(crew::Error::usage(
                    "hire needs --agent <pi|claude|codex>",
                    "for example: crew hire fe-dev --agent pi --title frontend --scope global",
                ));
            };
            crew::manage::hire(
                &home,
                HireSpec {
                    name: requested,
                    agent: agent.into(),
                    // 没给和给了空串是同一件事：title 必填，由库拒绝（exit 1，DESIGN 第 24 条）。
                    title: args.title.unwrap_or_default(),
                    scope: args.scope.unwrap_or(ScopeArg::Global).into(),
                    projects: args.projects,
                    model: args.model,
                    effort: args.effort.map(Effort::from),
                    reviews_to: args.reviews_to,
                    skills: args.skills,
                    mcp: args.mcp,
                    args: args.args,
                    template: args.template.map(ProfileTemplate::from).unwrap_or_default(),
                    // 命令行没有 app 的界面语言可用：按系统语言（PLAN §4.32）。
                    lang: template::os_lang(),
                },
            )?
        }
    };
    emit(&hired, args.json)
}

fn emit(hired: &Hired, json: bool) -> crew::Result<()> {
    if json {
        super::print_json(&crew::view::hired_json(hired))?;
    } else {
        println!(
            "hired {} ({}, agent={}, scope={})",
            hired.profile.name,
            hired.profile.title,
            hired.profile.agent.name(),
            scope_name(hired.profile.scope)
        );
        for path in &hired.files {
            println!("  {}", path.display());
        }
    }
    Ok(())
}

fn scope_name(scope: Scope) -> &'static str {
    match scope {
        Scope::Global => "global",
        Scope::Project => "project",
    }
}
