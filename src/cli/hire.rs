use clap::ValueEnum;
use crew::infra::home::{CrewHome, StaffName};
use crew::staff::hire::{HireSpec, Hired};
use crew::staff::profile::{Agent, Scope};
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

pub(super) struct Args {
    pub name: Option<String>,
    pub agent: Option<AgentArg>,
    pub title: Option<String>,
    pub scope: Option<ScopeArg>,
    pub projects: Vec<String>,
    pub model: Option<String>,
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
                || args.reviews_to.is_some()
                || !args.skills.is_empty()
                || !args.mcp.is_empty()
                || !args.args.is_empty()
            {
                return Err(crew::Error::usage(
                    "--from cannot be combined with --agent/--title/--scope/--project/--model/--reviews-to/--skill/--mcp/--arg",
                    "with --from DIR, pass only DIR (and an optional <name> to check the name)",
                ));
            }
            crew::staff::hire::hire_from(&home, requested.as_ref(), source)?
        }
        None => {
            let Some(requested) = requested else {
                return Err(crew::Error::usage(
                    "crew hire needs <name>, or import with --from DIR",
                    "for example: crew hire fe-dev --agent pi --title frontend --scope global",
                ));
            };
            let Some(agent) = args.agent else {
                return Err(crew::Error::usage(
                    "crew hire needs --agent <pi|claude|codex>",
                    "for example: crew hire fe-dev --agent pi --title frontend --scope global",
                ));
            };
            let Some(title) = args.title.as_deref() else {
                return Err(crew::Error::usage(
                    "crew hire needs --title",
                    "for example: crew hire fe-dev --agent pi --title frontend --scope global",
                ));
            };
            crew::staff::hire::hire(
                &home,
                HireSpec {
                    name: requested,
                    agent: agent.into(),
                    title: title.to_owned(),
                    scope: args.scope.unwrap_or(ScopeArg::Global).into(),
                    projects: args.projects,
                    model: args.model,
                    reviews_to: args.reviews_to,
                    skills: args.skills,
                    mcp: args.mcp,
                    args: args.args,
                },
            )?
        }
    };
    emit(&hired, args.json)
}

fn emit(hired: &Hired, json: bool) -> crew::Result<()> {
    if json {
        let value = crew::view::hired_json(hired);
        let text = serde_json::to_string_pretty(&value).map_err(|e| {
            crew::Error::invalid(
                format!("failed to serialize JSON: {e}"),
                "internal crew error; report it with the command you ran",
            )
        })?;
        println!("{text}");
    } else {
        let title = if hired.profile.title.is_empty() {
            String::new()
        } else {
            format!("{}, ", hired.profile.title)
        };
        println!(
            "hired {} ({}agent={}, scope={})",
            hired.profile.name,
            title,
            agent_name(hired.profile.agent),
            scope_name(hired.profile.scope)
        );
        for path in &hired.files {
            println!("  {}", path.display());
        }
    }
    Ok(())
}

fn agent_name(agent: Agent) -> &'static str {
    match agent {
        Agent::Pi => "pi",
        Agent::Claude => "claude",
        Agent::Codex => "codex",
    }
}

fn scope_name(scope: Scope) -> &'static str {
    match scope {
        Scope::Global => "global",
        Scope::Project => "project",
    }
}
