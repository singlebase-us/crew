//! `crew mcp`：解析身份与当前项目，然后把 stdin/stdout 交给 `crew::mcp::serve`。
//!
//! stdout 属于 MCP 协议，任何诊断信息只能写 stderr。

use crew::infra::home::{CrewHome, StaffName};
use crew::infra::project::Project;
use crew::mcp::{self, Context};
use crew::memory::log::Actor;
use std::path::Path;

pub fn run(staff: Option<&str>) -> crew::Result<()> {
    let home = CrewHome::from_env()?;
    let staff = resolve_staff(staff)?;
    super::session::caller(&home)?.check_mcp_staff(&staff)?;
    let paths = home.staff(&staff);
    if !paths.dir().is_dir() {
        return Err(crew::Error::not_found(
            format!("staff {staff} does not exist ({})", paths.dir().display()),
            "run crew staff to list existing staff, or create one with crew hire first",
        ));
    }
    let project = current_project()?;
    let ctx = Context::new(home, staff, project);
    mcp::serve(std::io::stdin().lock(), std::io::stdout().lock(), &ctx)
}

fn resolve_staff(arg: Option<&str>) -> crew::Result<StaffName> {
    if let Some(name) = arg {
        return StaffName::parse(name);
    }
    match Actor::from_env()? {
        Actor::Staff(name) | Actor::Commander(name) => Ok(name),
        Actor::Human => Err(crew::Error::invalid(
            "mcp needs a staff identity",
            "start it with --staff <staff>, or let CREW_STAFF inject it in a run session",
        )),
    }
}

fn current_project() -> crew::Result<Project> {
    let cwd = std::env::current_dir().map_err(|e| {
        crew::Error::io(
            "read the current directory",
            Path::new("."),
            e,
            "switch to a directory that exists and start crew mcp again",
        )
    })?;
    let project = Project::detect(&cwd)?;
    if let Some(warning) = project.warning() {
        eprintln!("{warning}");
    }
    Ok(project)
}
