//! 新建员工：校验、渲染 PROFILE.md、原子写入三个文件；也支持从目录导入。

use crate::error::{Error, Result};
use crate::infra::fsutil;
use crate::infra::home::{CrewHome, StaffName};
use crate::infra::secrets;
use crate::memory::Memory;
use crate::staff::profile::{Agent, Profile, Scope};
use std::path::{Path, PathBuf};

const PROFILE_TEMPLATE: &str = include_str!("../../prompts/profile.md");

/// `crew hire` 的参数。路径类的 `projects` 在写入前统一转成绝对路径。
#[derive(Debug, Clone)]
pub struct HireSpec {
    pub name: StaffName,
    pub agent: Agent,
    pub title: String,
    pub scope: Scope,
    pub projects: Vec<String>,
    pub model: Option<String>,
    pub reviews_to: Option<String>,
    pub skills: Vec<String>,
    pub mcp: Vec<String>,
    pub args: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hired {
    pub profile: Profile,
    pub files: Vec<PathBuf>,
}

/// 新建员工。先完成全部校验和凭据扫描，再创建目录，避免留下半成品。
pub fn hire(home: &CrewHome, spec: HireSpec) -> Result<Hired> {
    let paths = home.staff(&spec.name);
    if paths.dir().exists() {
        return Err(Error::refused(
            format!("员工 {} 已存在（{}）", spec.name, paths.dir().display()),
            "换一个员工名，或先人工整理旧员工目录；crew 不会覆盖已有员工",
        ));
    }

    let projects = spec
        .projects
        .iter()
        .map(|project| absolute_project(project))
        .collect::<Result<Vec<_>>>()?;
    let profile = Profile {
        name: spec.name.as_str().to_owned(),
        title: spec.title,
        agent: spec.agent,
        model: spec.model,
        reviews_to: spec.reviews_to,
        scope: spec.scope,
        projects,
        skills: spec.skills,
        mcp: spec.mcp,
        args: spec.args,
    };

    let profile_text = profile.to_toml()?;
    let profile_md = render_profile_md(&profile);
    secrets::check(&profile_text, "profile.toml")?;
    secrets::check(&profile_md, "PROFILE.md")?;

    write_new_staff(&paths, &profile, &profile_text, profile_md.as_bytes(), b"")
}

/// 从已有目录导入：profile.toml 与 PROFILE.md 必须存在，memory.toml 可选。
pub fn hire_from(
    home: &CrewHome,
    requested_name: Option<&StaffName>,
    source: &Path,
) -> Result<Hired> {
    let source_profile = source.join("profile.toml");
    let source_md = source.join("PROFILE.md");
    let source_memory = source.join("memory.toml");

    let profile_text = read_text(&source_profile, "导入员工需要 profile.toml")?;
    let profile = Profile::parse(&profile_text).map_err(|e| e.context(source_profile.display()))?;
    let name = StaffName::parse(&profile.name)?;
    if let Some(requested) = requested_name
        && requested != &name
    {
        return Err(Error::usage(
            format!(
                "--from 的 profile.name 是 {}，与命令行给的员工名 {} 不一致",
                name, requested
            ),
            "删掉 <name> 让 crew 用 profile.name，或把源 profile 的 name 改成同一个名字",
        ));
    }
    let paths = home.staff(&name);
    if paths.dir().exists() {
        return Err(Error::refused(
            format!("员工 {name} 已存在（{}）", paths.dir().display()),
            "换一个员工名，或先人工整理旧员工目录；crew 不会覆盖已有员工",
        ));
    }

    let profile_md = read_text(&source_md, "导入员工需要 PROFILE.md")?;
    let memory_bytes = match std::fs::read(&source_memory) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => {
            return Err(Error::io(
                "读取",
                &source_memory,
                e,
                "检查导入目录里 memory.toml 的权限，或删除它",
            ));
        }
    };
    let memory_text = String::from_utf8(memory_bytes.clone()).map_err(|_| {
        Error::invalid(
            format!("{} 不是 UTF-8 文本", source_memory.display()),
            "把 memory.toml 另存为 UTF-8 后再导入",
        )
    })?;
    if !memory_text.trim().is_empty() {
        Memory::parse(&memory_text).map_err(|e| e.context(source_memory.display()))?;
    }

    secrets::check(&profile_text, "profile.toml")?;
    secrets::check(&profile_md, "PROFILE.md")?;
    secrets::check(&memory_text, "memory.toml")?;

    write_new_staff(
        &paths,
        &profile,
        &profile_text,
        profile_md.as_bytes(),
        &memory_bytes,
    )
}

fn write_new_staff(
    paths: &crate::infra::home::StaffPaths,
    profile: &Profile,
    profile_text: &str,
    profile_md: &[u8],
    memory: &[u8],
) -> Result<Hired> {
    fsutil::create_dir_all(paths.dir())?;
    let profile_path = paths.profile_toml();
    let md_path = paths.profile_md();
    let memory_path = paths.memory_toml();
    fsutil::write_atomic(&profile_path, profile_text.as_bytes())?;
    fsutil::write_atomic(&md_path, profile_md)?;
    fsutil::write_atomic(&memory_path, memory)?;
    Ok(Hired {
        profile: profile.clone(),
        files: vec![profile_path, md_path, memory_path],
    })
}

fn read_text(path: &Path, hint: &str) -> Result<String> {
    std::fs::read_to_string(path)
        .map_err(|e| Error::io("读取", path, e, format!("{hint}；检查路径是否存在且可读")))
}

fn absolute_project(project: &str) -> Result<String> {
    let path = std::path::absolute(project).map_err(|e| {
        Error::io(
            "解析项目路径",
            Path::new(project),
            e,
            "改用绝对路径，或在一个存在的目录下运行 crew hire",
        )
    })?;
    path.to_str().map(str::to_owned).ok_or_else(|| {
        Error::invalid(
            format!("项目路径 {} 不是 UTF-8", path.display()),
            "项目路径必须是 UTF-8，且写成绝对路径",
        )
    })
}

fn render_profile_md(profile: &Profile) -> String {
    PROFILE_TEMPLATE
        .replace("{agent}", agent_name(profile.agent))
        .replace("{name}", &profile.name)
        // 标题最后替换：它是唯一可以包含任意文本的字段，避免其中的占位符被再次展开。
        .replace("{title}", &profile.title)
}

fn agent_name(agent: Agent) -> &'static str {
    match agent {
        Agent::Pi => "pi",
        Agent::Claude => "claude",
        Agent::Codex => "codex",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(name: &str) -> HireSpec {
        HireSpec {
            name: StaffName::parse(name).unwrap(),
            agent: Agent::Pi,
            title: "前端".to_owned(),
            scope: Scope::Global,
            projects: Vec::new(),
            model: None,
            reviews_to: None,
            skills: Vec::new(),
            mcp: Vec::new(),
            args: Vec::new(),
        }
    }

    #[test]
    fn creates_files_and_renders_template() {
        let tmp = tempfile::tempdir().unwrap();
        let home = CrewHome::at(tmp.path()).unwrap();
        let hired = hire(&home, spec("fe-dev")).unwrap();
        assert_eq!(hired.files.len(), 3);
        for path in &hired.files {
            assert!(path.is_file(), "{}", path.display());
        }
        let name = StaffName::parse(&hired.profile.name).unwrap();
        let md = std::fs::read_to_string(home.staff(&name).profile_md()).unwrap();
        assert!(md.starts_with("# fe-dev\n"), "{md}");
        assert!(md.contains("前端"));
        assert!(!md.contains("{name}"));
    }

    #[test]
    fn existing_staff_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let home = CrewHome::at(tmp.path()).unwrap();
        hire(&home, spec("fe-dev")).unwrap();
        let err = hire(&home, spec("fe-dev")).unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Refused);
        assert!(err.hint().contains("不会覆盖"));
    }

    #[test]
    fn project_paths_become_absolute() {
        let tmp = tempfile::tempdir().unwrap();
        let home = CrewHome::at(tmp.path()).unwrap();
        let mut spec = spec("be-dev");
        spec.scope = Scope::Project;
        spec.projects = vec![".".to_owned()];
        let hired = hire(&home, spec).unwrap();
        assert!(Path::new(&hired.profile.projects[0]).is_absolute());
    }

    #[test]
    fn credential_refused_before_directory_created() {
        let tmp = tempfile::tempdir().unwrap();
        let home = CrewHome::at(tmp.path()).unwrap();
        let mut spec = spec("fe-dev");
        spec.title = "sk-FAKEnotarealsecret0001".to_owned();
        let err = hire(&home, spec).unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Refused);
        assert!(
            !home
                .staff(&StaffName::parse("fe-dev").unwrap())
                .dir()
                .exists()
        );
    }

    #[test]
    fn title_placeholders_are_not_expanded_twice() {
        let tmp = tempfile::tempdir().unwrap();
        let home = CrewHome::at(tmp.path()).unwrap();
        let mut spec = spec("fe-dev");
        spec.title = "负责 {agent} 与 {name}".to_owned();
        let hired = hire(&home, spec).unwrap();
        let name = StaffName::parse(&hired.profile.name).unwrap();
        let md = std::fs::read_to_string(home.staff(&name).profile_md()).unwrap();
        assert!(md.contains("负责 {agent} 与 {name}"), "{md}");
    }
}
