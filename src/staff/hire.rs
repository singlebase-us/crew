//! 新建员工：校验、渲染 PROFILE.md、原子写入三个文件；也支持从目录导入。

use crate::error::{Error, Result};
use crate::infra::fsutil;
use crate::infra::home::{CrewHome, StaffName};
use crate::infra::secrets;
use crate::memory::Memory;
use crate::staff::profile::{Agent, Effort, Profile, Scope};
use crate::staff::template::{ProfileTemplate, TemplateLang};
use std::path::{Path, PathBuf};

/// `crew hire` 的参数。路径类的 `projects` 在写入前统一转成绝对路径。
#[derive(Debug, Clone)]
pub struct HireSpec {
    pub name: StaffName,
    pub agent: Agent,
    pub title: String,
    pub scope: Scope,
    pub projects: Vec<String>,
    pub model: Option<String>,
    pub effort: Option<Effort>,
    pub reviews_to: Option<String>,
    pub skills: Vec<String>,
    pub mcp: Vec<String>,
    pub args: Vec<String>,
    /// PROFILE.md 模板；`Commander` 同时写 `role = "commander"`（PLAN §4.32）。
    pub template: ProfileTemplate,
    /// 模板语言：调用方按系统语言选（[`crate::staff::template::os_lang`]），招聘时没有语言参数。
    pub lang: TemplateLang,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hired {
    pub profile: Profile,
    pub files: Vec<PathBuf>,
    /// 用了哪个模板；`--from` 导入时为 `None`（档案是导入的）。
    pub template: Option<ProfileTemplate>,
}

/// title 必填（DESIGN 第 24 条）：它是给人看的名字，网页、协作图、`crew brief` 都以它为主名。
/// 只有空白也算没填。`hint` 由调用处给，说清在哪里补。
pub fn require_title(title: &str, hint: impl Into<String>) -> Result<()> {
    if title.trim().is_empty() {
        return Err(Error::invalid("title is empty", hint));
    }
    Ok(())
}

/// 新建员工。先完成全部校验和凭据扫描，再创建目录，避免留下半成品。
pub fn hire(home: &CrewHome, spec: HireSpec) -> Result<Hired> {
    require_title(
        &spec.title,
        format!(
            "give staff {} a title, the name people see for it (any language), for example: crew hire {} --agent pi --title \"Frontend engineer\" --scope global",
            spec.name, spec.name
        ),
    )?;
    let paths = home.staff(&spec.name);
    if paths.dir().exists() {
        return Err(Error::refused(
            format!(
                "staff {} already exists ({})",
                spec.name,
                paths.dir().display()
            ),
            "pick another staff name, or clean up the old staff directory by hand; crew never overwrites an existing staff",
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
        role: spec.template.role(),
        agent: spec.agent,
        model: spec.model,
        effort: spec.effort,
        reviews_to: spec.reviews_to,
        scope: spec.scope,
        projects,
        skills: spec.skills,
        mcp: spec.mcp,
        args: spec.args,
    };

    let profile_text = profile.to_toml()?;
    // 模板里只剩 `{name}`：头衔、agent 等结构化字段由上岗提示从 profile.toml 现算（DESIGN 第 30 条），
    // 写进档案就多一份会漂移的副本。
    let profile_md = spec.template.render(spec.lang, &profile.name);
    secrets::check(&profile_text, "profile.toml")?;
    secrets::check(&profile_md, "PROFILE.md")?;

    let mut hired = write_new_staff(&paths, &profile, &profile_text, profile_md.as_bytes(), b"")?;
    hired.template = Some(spec.template);
    Ok(hired)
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

    let profile_text = read_text(
        &source_profile,
        "importing a staff needs profile.toml; check it is readable",
    )?;
    let profile = Profile::parse(&profile_text).map_err(|e| e.context(source_profile.display()))?;
    require_title(
        &profile.title,
        format!(
            "add title = \"...\" to {} (the name people see for this staff, any language) and retry",
            source_profile.display()
        ),
    )
    .map_err(|e| e.context(source_profile.display()))?;
    let name = StaffName::parse(&profile.name)?;
    if let Some(requested) = requested_name
        && requested != &name
    {
        return Err(Error::usage(
            format!(
                "profile.name in --from is {}, which does not match the staff name {} given on the command line",
                name, requested
            ),
            "drop <name> so crew uses profile.name, or change name in the source profile to the same name",
        ));
    }
    let paths = home.staff(&name);
    if paths.dir().exists() {
        return Err(Error::refused(
            format!("staff {name} already exists ({})", paths.dir().display()),
            "pick another staff name, or clean up the old staff directory by hand; crew never overwrites an existing staff",
        ));
    }

    let profile_md = read_text(
        &source_md,
        "importing a staff needs PROFILE.md; check it is readable",
    )?;
    let memory_bytes = match std::fs::read(&source_memory) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => {
            return Err(Error::io(
                "read",
                &source_memory,
                e,
                "check permissions on memory.toml in the import directory, or delete it",
            ));
        }
    };
    let memory_text = String::from_utf8(memory_bytes.clone()).map_err(|_| {
        Error::invalid(
            format!("{} is not UTF-8 text", source_memory.display()),
            "save memory.toml as UTF-8, then import again",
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
        template: None,
    })
}

fn read_text(path: &Path, hint: &str) -> Result<String> {
    std::fs::read_to_string(path).map_err(|e| Error::io("read", path, e, hint))
}

fn absolute_project(project: &str) -> Result<String> {
    let path = std::path::absolute(project).map_err(|e| {
        Error::io(
            "resolve project path",
            Path::new(project),
            e,
            "use an absolute path, or run crew hire inside a directory that exists",
        )
    })?;
    path.to_str().map(str::to_owned).ok_or_else(|| {
        Error::invalid(
            format!("project path {} is not UTF-8", path.display()),
            "project paths must be UTF-8 and absolute",
        )
    })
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
            effort: None,
            reviews_to: None,
            skills: Vec::new(),
            mcp: Vec::new(),
            args: Vec::new(),
            template: ProfileTemplate::Default,
            lang: TemplateLang::Cn,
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
        // 结构化字段不进档案（DESIGN 第 30 条）：头衔与 agent 只在 profile.toml 里。
        assert!(!md.contains("\n- 头衔："), "{md}");
        assert!(!md.contains("使用的 agent："), "{md}");
        assert!(!md.contains("{name}"), "{md}");
    }

    #[test]
    fn existing_staff_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let home = CrewHome::at(tmp.path()).unwrap();
        hire(&home, spec("fe-dev")).unwrap();
        let err = hire(&home, spec("fe-dev")).unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Refused);
        assert!(err.hint().contains("never overwrites"));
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

    /// Commander 模板写 `role = "commander"` 并用 commander.md；语言按 spec。
    #[test]
    fn commander_template_writes_the_role_and_its_profile() {
        let tmp = tempfile::tempdir().unwrap();
        let home = CrewHome::at(tmp.path()).unwrap();
        let mut boss = spec("boss");
        boss.template = ProfileTemplate::Commander;
        boss.lang = TemplateLang::En;
        let hired = hire(&home, boss).unwrap();
        assert_eq!(hired.profile.role, crate::staff::profile::Role::Commander);
        assert_eq!(hired.template, Some(ProfileTemplate::Commander));
        let name = StaffName::parse("boss").unwrap();
        let toml = std::fs::read_to_string(home.staff(&name).profile_toml()).unwrap();
        assert!(toml.contains("role = \"commander\""), "{toml}");
        let md = std::fs::read_to_string(home.staff(&name).profile_md()).unwrap();
        assert_eq!(
            md,
            ProfileTemplate::Commander.render(TemplateLang::En, "boss")
        );
    }
}
