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
    let paths = home.staff(&staff);
    if !paths.dir().is_dir() {
        return Err(crew::Error::not_found(
            format!("员工 {staff} 不存在（{}）", paths.dir().display()),
            "用 crew staff 查看已有员工，或先用 crew hire 新建",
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
        Actor::Staff(name) => Ok(name),
        Actor::Human => Err(crew::Error::invalid(
            "crew mcp 需要员工身份",
            "用 --staff <员工> 启动，或在上岗会话里由 CREW_STAFF 注入",
        )),
    }
}

fn current_project() -> crew::Result<Project> {
    let cwd = std::env::current_dir().map_err(|e| {
        crew::Error::io(
            "读取当前目录",
            Path::new("."),
            e,
            "切换到一个存在的目录后重启 crew mcp",
        )
    })?;
    let project = Project::detect(&cwd)?;
    if let Some(warning) = project.warning() {
        eprintln!("{warning}");
    }
    Ok(project)
}
