//! 员工档案（L1，PLAN §1）：当前项目可用的员工、profile 模型、招聘。
//! `crew staff` 等命令的 JSON 结构在 `view`。

pub mod hire;
pub mod profile;
pub mod profile_md;
pub mod session;
pub mod template;
pub mod watch;

use crate::error::{Error, Result};
use crate::infra::home::{CrewHome, StaffName, StaffPaths};
use crate::infra::project::Project;
use crate::memory::Memory;
use crate::staff::profile::Profile;

/// 一个在当前项目可用、profile 能正常解析的员工。
#[derive(Debug, Clone)]
pub struct Available {
    pub profile: Profile,
    pub paths: StaffPaths,
    pub memory: Memory,
}

/// 按员工目录名排序，列出在 `project` 可用的员工。profile 解析失败或目录名不合法的
/// 员工直接跳过（由 `crew lint` 报告），memory.toml 读不了则整体报错。
pub fn available(home: &CrewHome, project: &Project) -> Result<Vec<Available>> {
    let mut staff = Vec::new();
    for (profile_path, profile) in Profile::load_all(home)? {
        let Ok(profile) = profile else { continue };
        if !profile.available_in(project) {
            continue;
        }
        let dir_name = profile_path
            .parent()
            .and_then(|dir| dir.file_name())
            .and_then(|dir| dir.to_str())
            .unwrap_or(&profile.name);
        let Ok(staff_name) = StaffName::parse(dir_name) else {
            continue;
        };
        let paths = home.staff(&staff_name);
        let memory = Memory::load(&paths.memory_toml())?;
        staff.push(Available {
            profile,
            paths,
            memory,
        });
    }
    Ok(staff)
}

/// 在可用员工里按名字查找；找不到时的错误与 `crew staff <name>` 一致。
pub fn find<'a>(
    staff: &'a [Available],
    name: &StaffName,
    project: &Project,
) -> Result<&'a Available> {
    staff
        .iter()
        .find(|entry| entry.profile.name == name.as_str())
        .ok_or_else(|| {
            Error::not_found(
                format!("staff {name} is not available in {} (scope = project)", project.cwd().display()),
                "run crew staff to list staff available here, or add this path to projects in profile.toml",
            )
        })
}

/// PROFILE.md 原文；文件不存在返回 `None`。
pub fn profile_md(entry: &Available) -> Result<Option<String>> {
    let path = entry.paths.profile_md();
    match std::fs::read_to_string(&path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(Error::io(
            "read",
            &path,
            e,
            "check PROFILE.md is readable; if needed, regenerate it with crew hire",
        )),
    }
}
