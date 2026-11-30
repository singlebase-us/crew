//! 外壳（CLI、MCP、`crew serve`）对员工数据的写操作都从这里进：记忆的增改删撤销、招聘、
//! PROFILE.md、profile.toml 字段编辑、删除员工（PLAN §4.7、§4.24）。
//!
//! 档案类写操作先持有该员工的 `StaffLock`，再在锁内核对版本号（[`crate::infra::version`]），
//! 最后经 `fsutil` 原子写入；写入内容先过凭据扫描。记忆类写操作的锁和日志在 `crate::memory` 里。
//! 每个入口在写入成功、锁释放之后刷新 Commander 的预渲染提示（PLAN §4.20 第三步）：外壳不直接调
//! 底层写函数，所以不会漏刷（`arch_tests::shells_write_staff_data_through_manage`）。

use crate::agent;
use crate::config::mcp as mcpconf;
use crate::config::skills::Resolver;
use crate::config::{Config, expand_home};
use crate::error::{Error, Result};
use crate::hc;
use crate::infra::fsutil::{self, FileLock, StaffLock};
use crate::infra::home::{CrewHome, StaffName};
use crate::infra::secrets;
use crate::infra::version;
use crate::launch::commander_prompt;
use crate::launch::prompt::PROFILE_MAX_CHARS;
use crate::memory::log::{self as memlog, Actor, Applied};
use crate::memory::{self, AddOutcome, Edit, NewEntry};
use crate::staff::hire::{self, HireSpec, Hired};
use crate::staff::profile::{Profile, Role, Scope};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// 网页可编辑的 profile.toml 字段。`name`、`agent` 不可改：改名等于换员工，换 agent 会让
/// args、skills 的含义全变，都应走招聘新员工。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileEdit {
    pub title: String,
    pub model: Option<String>,
    pub scope: Scope,
    pub projects: Vec<String>,
    pub reviews_to: Option<String>,
    pub skills: Vec<String>,
    pub mcp: Vec<String>,
    pub args: Vec<String>,
}

/// 覆盖写 PROFILE.md。`expected` 是读取时拿到的版本号；返回写入后的新版本号。
pub fn save_profile_md(
    home: &CrewHome,
    staff: &StaffName,
    text: &str,
    expected: &str,
) -> Result<String> {
    let chars = text.chars().count();
    if chars > PROFILE_MAX_CHARS {
        return Err(Error::invalid(
            format!(
                "PROFILE.md has {chars} characters, over the limit of {PROFILE_MAX_CHARS} characters (it would be refused when the staff member starts)"
            ),
            "trim the profile down to the role, boundaries, and working style; put details into project docs",
        ));
    }
    secrets::check(text, "PROFILE.md")?;
    let lock = StaffLock::acquire(home, staff)?;
    let path = home.staff(staff).profile_md();
    version::check(&path, expected, "PROFILE.md")?;
    fsutil::write_atomic(&path, text.as_bytes())?;
    drop(lock);
    refresh(home, staff);
    Ok(version::of_bytes(text.as_bytes()))
}

/// 改写 profile.toml 的可编辑字段，校验规则与 `crew hire` + `crew lint` 一致。
/// 整个文件由 `Profile::to_toml` 重新生成，手写的注释不保留。
pub fn edit_profile(
    home: &CrewHome,
    staff: &StaffName,
    edit: ProfileEdit,
    expected: &str,
) -> Result<Profile> {
    let lock = StaffLock::acquire(home, staff)?;
    let path = home.staff(staff).profile_toml();
    version::check(&path, expected, "profile.toml")?;
    let current = Profile::load(&path)?;
    let edit = normalize(edit)?;
    check_refs(
        home,
        staff,
        Refs {
            reviews_to: edit.reviews_to.as_deref(),
            skills: &edit.skills,
            mcp: &edit.mcp,
            args: &edit.args,
        },
    )?;
    let next = Profile {
        name: current.name,
        agent: current.agent,
        role: current.role,
        title: edit.title,
        model: edit.model,
        reviews_to: edit.reviews_to,
        scope: edit.scope,
        projects: edit.projects,
        skills: edit.skills,
        mcp: edit.mcp,
        args: edit.args,
    };
    next.save(&path)?;
    drop(lock);
    refresh(home, staff);
    Ok(next)
}

/// 网页招聘：`crew hire` 的全部校验，再加 lint 会报的四条（适配层参数、reviews_to、skills、mcp）。
/// 网页没有可参照的当前目录，`projects` 必须是绝对路径（或 `~/…`）。
pub fn hire_checked(home: &CrewHome, spec: HireSpec) -> Result<Hired> {
    let projects = absolute_projects(spec.projects)?;
    let skills = non_empty(spec.skills);
    let mcp = non_empty(spec.mcp);
    let args = non_empty(spec.args);
    let reviews_to = blank_to_none(spec.reviews_to);
    check_refs(
        home,
        &spec.name,
        Refs {
            reviews_to: reviews_to.as_deref(),
            skills: &skills,
            mcp: &mcp,
            args: &args,
        },
    )?;
    hire(
        home,
        HireSpec {
            title: spec.title.trim().to_owned(),
            model: blank_to_none(spec.model),
            projects,
            reviews_to,
            skills,
            mcp,
            args,
            ..spec
        },
    )
}

/// 删除员工（DESIGN 第 26 条，PLAN §4.24）：整个 `staff/<name>/` 删掉，不可恢复；返回删掉的
/// 目录（绝对路径）。`confirm` 必须等于员工名。有在岗实例、hc 查询失败、其他员工的 `reviews_to`
/// 指向它、或它是最后一个 commander 时拒绝，什么都不删。
pub fn delete(home: &CrewHome, staff: &StaffName, confirm: &str) -> Result<PathBuf> {
    let result = delete_with(home, staff, confirm, hc::list_staff_instances);
    // 删到一半失败时员工已不在 staff/ 下，预渲染提示同样要去掉它。
    if result.is_ok() || !home.staff(staff).dir().exists() {
        refresh(home, staff);
    }
    result
}

/// `crew hire`：新建员工（[`hire::hire`]）。
pub fn hire(home: &CrewHome, spec: HireSpec) -> Result<Hired> {
    hired(home, hire::hire(home, spec)?)
}

/// `crew hire --from <dir>`：从已有目录导入（[`hire::hire_from`]）。
pub fn hire_from(
    home: &CrewHome,
    requested_name: Option<&StaffName>,
    source: &Path,
) -> Result<Hired> {
    hired(home, hire::hire_from(home, requested_name, source)?)
}

fn hired(home: &CrewHome, hired: Hired) -> Result<Hired> {
    // 招来的是 commander 时，直接 `pi --commander` 要读的预渲染提示现在就写好。
    if let Ok(name) = StaffName::parse(&hired.profile.name) {
        refresh(home, &name);
    }
    Ok(hired)
}

/// 加一条记忆（[`memory::add`]）；与已有条目相似时什么都没写，也不刷新。
pub fn mem_add(
    home: &CrewHome,
    staff: &StaffName,
    actor: &Actor,
    new: NewEntry,
    not_same_as: &[String],
) -> Result<AddOutcome> {
    let outcome = memory::add(home, staff, actor, new, not_same_as)?;
    if matches!(outcome, AddOutcome::Added(_)) {
        refresh(home, staff);
    }
    Ok(outcome)
}

/// 改一条记忆（[`memory::update_if`]，`edit.base` 为 `None` 时不核对版本）。
pub fn mem_update(
    home: &CrewHome,
    staff: &StaffName,
    actor: &Actor,
    id: &str,
    edit: Edit,
) -> Result<Applied> {
    let applied = memory::update_if(home, staff, actor, id, edit)?;
    refresh(home, staff);
    Ok(applied)
}

/// 退役一条记忆（[`memory::retire_if`]，`base` 为 `None` 时不核对版本）。
pub fn mem_retire(
    home: &CrewHome,
    staff: &StaffName,
    actor: &Actor,
    id: &str,
    base: Option<&str>,
) -> Result<Applied> {
    let applied = memory::retire_if(home, staff, actor, id, base)?;
    refresh(home, staff);
    Ok(applied)
}

/// 撤销一次记忆操作（[`memlog::undo`]）。
pub fn mem_undo(
    home: &CrewHome,
    staff: &StaffName,
    actor: &Actor,
    op: Option<&str>,
) -> Result<Applied> {
    let applied = memlog::undo(home, staff, actor, op)?;
    refresh(home, staff);
    Ok(applied)
}

/// 写入成功后重渲染 Commander 的预渲染提示；只对 commander 做事，从不失败。警告写 stderr，
/// 不改调用方的结果（三个外壳的 stdout 都只放结果或协议消息）。
fn refresh(home: &CrewHome, staff: &StaffName) {
    for warning in commander_prompt::refresh(home, staff) {
        eprintln!("{warning}");
    }
}

fn delete_with(
    home: &CrewHome,
    staff: &StaffName,
    confirm: &str,
    live: impl FnOnce(&StaffName) -> Result<Value>,
) -> Result<PathBuf> {
    if confirm != staff.as_str() {
        return Err(Error::invalid(
            format!(
                "the confirmation name {confirm:?} does not match staff name {staff}, nothing deleted"
            ),
            "type the full staff name as the confirmation and try again",
        ));
    }
    // 员工目录是符号链接（Windows 上含 junction）时，下面的员工锁会把 `.lock` 建进链接目标，
    // 而改名和删除只动链接本身：报「已删除」但档案和记忆还在。所以加锁前就拒绝。
    let link = home.staff(staff).dir().to_path_buf();
    if std::fs::symlink_metadata(&link).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(Error::refused(
            format!(
                "{} is a symbolic link or junction, not a staff directory, nothing deleted",
                link.display()
            ),
            "crew only deletes real staff/<name>/ directories; handle the link and the directory it points to by hand",
        ));
    }
    // 删除一律串行：「至少留一个 commander」要看全体员工，只持各自的员工锁时，两个进程同时删
    // 最后两个 commander 会都看到「还有另一个」。
    let cache = home.cache_dir();
    fsutil::create_dir_all(&cache)?;
    let _serial = FileLock::acquire(&cache.join("delete.lock"), "staff deletion")?;
    // 持员工锁再删，不会和正在进行的记忆写入交错；等锁的写入方拿到锁时目录已不在，写入失败而不是复活。
    let lock = StaffLock::acquire(home, staff)?;
    let instances = live(staff)?;
    let names: Vec<String> = instances
        .get("terminals")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|t| {
            t.get("name")
                .or_else(|| t.get("address"))
                .and_then(Value::as_str)
                .unwrap_or("?")
                .to_owned()
        })
        .collect();
    if !names.is_empty() {
        return Err(Error::refused(
            format!(
                "staff {staff} still has {} running instance(s) ({}), so the staff member cannot be deleted",
                names.len(),
                names.join(", ")
            ),
            format!(
                "stop these instances first (see hc ls --label crew.staff={staff}), then delete again"
            ),
        ));
    }
    // 身份一律按员工目录名：profile 里的 name 可能和目录名不符（lint 会报，但删除不能被它绕过）。
    // 读不出的档案不算：它本来就上不了岗，也挡不住 lint 之外的任何事。
    let profiles: Vec<(String, Profile)> = Profile::load_all(home)?
        .into_iter()
        .filter_map(|(path, profile)| {
            let dir = path.parent()?.file_name()?.to_str()?.to_owned();
            Some((dir, profile.ok()?))
        })
        .collect();
    let referrers: Vec<&str> = profiles
        .iter()
        .filter(|(dir, p)| dir != staff.as_str() && p.reviews_to.as_deref() == Some(staff.as_str()))
        .map(|(dir, _)| dir.as_str())
        .collect();
    if !referrers.is_empty() {
        return Err(Error::refused(
            format!(
                "reviews_to in {} points to {staff}, so crew lint would fail after deleting it",
                referrers.join(", ")
            ),
            "point reviews_to at another staff member or remove it in these profiles, then delete again",
        ));
    }
    let commanders: Vec<&str> = profiles
        .iter()
        .filter(|(_, p)| p.role == Role::Commander)
        .map(|(dir, _)| dir.as_str())
        .collect();
    let is_commander = commanders.contains(&staff.as_str());
    let others = commanders.iter().any(|dir| *dir != staff.as_str());
    if is_commander && !others {
        return Err(Error::refused(
            format!(
                "staff {staff} is the only commander (role = \"commander\"), and at least one must stay"
            ),
            format!(
                "set role = \"commander\" in another staff member's profile.toml first, then delete {staff}"
            ),
        ));
    }

    let dir = inside_staff_root(home, home.staff(staff).dir(), staff)?;
    // 先整体改名出 staff/ 再删：改名是原子的，删到一半失败也不会在 staff/ 下留半个员工。
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let staging = cache
        .join("deleting")
        .join(format!("{staff}-{}-{nanos}", std::process::id()));
    fsutil::create_dir_all(&cache.join("deleting"))?;
    // Windows 不允许改名含已打开文件的目录，锁文件就在员工目录里，只能先放锁再改名。
    // 放锁后若有写入方抢到锁，它打开的文件同样挡住改名：删除报错、什么都不丢，重试即可。
    #[cfg(windows)]
    drop(lock);
    fsutil::rename(&dir, &staging)?;
    #[cfg(not(windows))]
    drop(lock);
    fsutil::remove_dir_all(&staging).map_err(|e| {
        Error::new(
            e.kind(),
            format!(
                "staff {staff} is deleted, but removing the leftover copy failed: {}",
                e.message()
            ),
            format!(
                "delete {} by hand; there is no need to run crew delete again",
                staging.display()
            ),
        )
    })?;
    Ok(dir)
}

/// 要删的目录取绝对路径后，上级必须正是 `<CREW_HOME>/staff/`、文件名必须是员工名；
/// 名字本身已由 [`StaffName::parse`] 挡住 `..` 与分隔符，这里是第二道防线。
fn inside_staff_root(home: &CrewHome, dir: &Path, staff: &StaffName) -> Result<PathBuf> {
    let resolve = |p: &Path| {
        std::path::absolute(p)
            .map_err(|e| Error::io("resolve path", p, e, "use an absolute CREW_HOME and retry"))
    };
    let dir = resolve(dir)?;
    let root = resolve(&home.staff_root())?;
    let name_ok = dir.file_name().and_then(|n| n.to_str()) == Some(staff.as_str());
    if dir.parent() != Some(root.as_path()) || !name_ok {
        return Err(Error::refused(
            format!(
                "{} is not the directory of staff {staff} under {}, nothing deleted",
                dir.display(),
                root.display()
            ),
            "check CREW_HOME and the staff name; only staff/<name>/ can be deleted",
        ));
    }
    Ok(dir)
}

/// 要按 lint 规则核对的引用；已去掉空行。
struct Refs<'a> {
    reviews_to: Option<&'a str>,
    skills: &'a [String],
    mcp: &'a [String],
    args: &'a [String],
}

/// lint 会报、但 `crew hire` 本身不查的四条规则。
fn check_refs(home: &CrewHome, staff: &StaffName, refs: Refs<'_>) -> Result<()> {
    let Refs {
        reviews_to,
        skills,
        mcp,
        args,
    } = refs;
    for arg in args {
        if let Some(name) = agent::forbidden_arg(arg) {
            let (message, hint) = agent::forbidden_arg_text(name);
            return Err(Error::invalid(message, hint));
        }
    }
    if let Some(target) = reviews_to
        && !home.staff_dir_names()?.iter().any(|dir| dir == target)
    {
        return Err(Error::invalid(
            format!("reviews_to = {target:?} points to a staff member that does not exist"),
            "set it to an existing staff name, or leave it empty; the left column lists the existing staff",
        ));
    }
    if !skills.is_empty() {
        let config = Config::load(home)?;
        let user_home = user_home()?;
        let resolver = Resolver::from_config(home.staff(staff).skills_dir(), &config, &user_home);
        for entry in skills {
            // 与 mcp 同理：库里“没有定义”归为 NotFound，但在网页请求里它是请求体写错了
            // 名字，按 400 报，不让前端误以为员工本身不存在（404）。CLI 仍用 NotFound。
            resolver
                .resolve(entry)
                .map_err(|e| Error::invalid(e.message(), e.hint()))?;
        }
    }
    if !mcp.is_empty() {
        mcpconf::validate_refs(mcp)?;
        let private = mcpconf::load_private(&home.staff(staff).mcp_toml())?;
        let config = Config::load(home)?;
        // 库里“没有定义”归为 NotFound；在网页请求里它是请求体写错了名字，按 400 报，
        // 不让前端误以为员工本身不存在（404）。
        mcpconf::resolve(&private, &config.mcp, mcp)
            .map_err(|e| Error::invalid(e.message(), e.hint()))?;
    }
    Ok(())
}

fn normalize(edit: ProfileEdit) -> Result<ProfileEdit> {
    hire::require_title(
        &edit.title,
        "fill in Title: it is the name people see for this staff member and may be written in any language",
    )?;
    Ok(ProfileEdit {
        title: edit.title.trim().to_owned(),
        model: blank_to_none(edit.model),
        scope: edit.scope,
        projects: absolute_projects(edit.projects)?,
        reviews_to: blank_to_none(edit.reviews_to),
        skills: non_empty(edit.skills),
        mcp: non_empty(edit.mcp),
        args: non_empty(edit.args),
    })
}

fn absolute_projects(projects: Vec<String>) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for project in non_empty(projects) {
        let expanded = if project == "~" || project.starts_with("~/") {
            expand_home(&project, &user_home()?)
                .to_string_lossy()
                .into_owned()
        } else {
            project
        };
        if !std::path::Path::new(&expanded).is_absolute() {
            return Err(Error::invalid(
                format!("project path {expanded:?} is not an absolute path"),
                "the web page has no current directory to resolve against, so write absolute paths in projects, e.g. /home/u/app",
            ));
        }
        out.push(expanded);
    }
    Ok(out)
}

fn non_empty(items: Vec<String>) -> Vec<String> {
    items
        .into_iter()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect()
}

fn blank_to_none(value: Option<String>) -> Option<String> {
    value.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

fn user_home() -> Result<PathBuf> {
    std::env::home_dir().ok_or_else(|| {
        Error::invalid(
            "cannot find the user home directory, so skill search paths or ~ paths cannot be resolved",
            "set HOME and restart crew serve",
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;
    use crate::staff::profile::Agent;
    use serde_json::json;

    struct Fixture {
        _tmp: tempfile::TempDir,
        home: CrewHome,
    }

    fn fixture() -> Fixture {
        let tmp = tempfile::tempdir().unwrap();
        let home = CrewHome::at(tmp.path().canonicalize().unwrap()).unwrap();
        let f = Fixture { _tmp: tmp, home };
        f.hire("fe-dev", None);
        f
    }

    impl Fixture {
        fn hire(&self, name: &str, reviews_to: Option<&str>) {
            hire::hire(
                &self.home,
                HireSpec {
                    name: StaffName::parse(name).unwrap(),
                    agent: Agent::Pi,
                    title: "前端".to_owned(),
                    scope: Scope::Global,
                    projects: Vec::new(),
                    model: None,
                    reviews_to: reviews_to.map(str::to_owned),
                    skills: Vec::new(),
                    mcp: Vec::new(),
                    args: Vec::new(),
                },
            )
            .unwrap();
        }

        fn name(&self) -> StaffName {
            StaffName::parse("fe-dev").unwrap()
        }

        fn read(&self, file: &str) -> String {
            std::fs::read_to_string(self.home.staff(&self.name()).dir().join(file)).unwrap()
        }
    }

    fn edit() -> ProfileEdit {
        ProfileEdit {
            title: " 资深前端 ".to_owned(),
            model: Some(" ".to_owned()),
            scope: Scope::Project,
            projects: vec![crate::testutil::native_str("/home/u/app"), " ".to_owned()],
            reviews_to: None,
            skills: Vec::new(),
            mcp: Vec::new(),
            args: vec!["--verbose".to_owned()],
        }
    }

    #[test]
    fn profile_md_save_checks_version_secret_and_length() {
        let f = fixture();
        let path = f.home.staff(&f.name()).profile_md();
        let v0 = version::of_file(&path).unwrap();
        let before = f.read("PROFILE.md");

        let err = save_profile_md(&f.home, &f.name(), "新档案", version::ABSENT).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Conflict);
        let err = save_profile_md(&f.home, &f.name(), "api_key = FAKEFAKEFAKE", &v0).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Refused);
        assert!(!err.render().contains("FAKEFAKEFAKE"), "{}", err.render());
        let long = "字".repeat(PROFILE_MAX_CHARS + 1);
        let err = save_profile_md(&f.home, &f.name(), &long, &v0).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Invalid);
        assert_eq!(f.read("PROFILE.md"), before);

        let v1 = save_profile_md(&f.home, &f.name(), "# 新档案\n", &v0).unwrap();
        assert_eq!(f.read("PROFILE.md"), "# 新档案\n");
        assert_eq!(v1, version::of_file(&path).unwrap());
    }

    #[test]
    fn edit_profile_normalizes_and_keeps_name_and_agent() {
        let f = fixture();
        let path = f.home.staff(&f.name()).profile_toml();
        let v0 = version::of_file(&path).unwrap();
        let saved = edit_profile(&f.home, &f.name(), edit(), &v0).unwrap();
        assert_eq!(saved.name, "fe-dev");
        assert_eq!(saved.agent, Agent::Pi);
        assert_eq!(saved.title, "资深前端");
        assert_eq!(saved.model, None);
        assert_eq!(
            saved.projects,
            vec![crate::testutil::native_str("/home/u/app")]
        );
        assert_eq!(Profile::load(&path).unwrap(), saved);

        let err = edit_profile(&f.home, &f.name(), edit(), &v0).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Conflict);
    }

    #[test]
    fn edit_profile_applies_lint_rules() {
        let f = fixture();
        let path = f.home.staff(&f.name()).profile_toml();
        let v0 = version::of_file(&path).unwrap();
        let before = f.read("profile.toml");

        let mut bad = edit();
        bad.args = vec!["--model=x".to_owned()];
        let err = edit_profile(&f.home, &f.name(), bad, &v0).unwrap_err();
        assert!(
            err.message().contains("adapter controls"),
            "{}",
            err.message()
        );

        let mut bad = edit();
        bad.reviews_to = Some("nobody".to_owned());
        let err = edit_profile(&f.home, &f.name(), bad, &v0).unwrap_err();
        assert!(err.message().contains("reviews_to"), "{}", err.message());

        let mut bad = edit();
        bad.projects = vec!["relative/app".to_owned()];
        let err = edit_profile(&f.home, &f.name(), bad, &v0).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Invalid);
        assert_eq!(f.read("profile.toml"), before);
    }

    #[test]
    fn edit_profile_resolves_mcp_refs() {
        let f = fixture();
        let path = f.home.staff(&f.name()).profile_toml();
        let v0 = version::of_file(&path).unwrap();
        let before = f.read("profile.toml");

        let mut bad = edit();
        bad.mcp = vec!["jira".to_owned()];
        let err = edit_profile(&f.home, &f.name(), bad, &v0).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Invalid);
        assert!(err.message().contains("jira"), "{}", err.message());
        assert!(err.hint().contains("[mcp.jira]"), "{}", err.hint());
        let mut bad = edit();
        bad.mcp = vec!["crew".to_owned()];
        let err = edit_profile(&f.home, &f.name(), bad, &v0).unwrap_err();
        assert!(err.hint().contains("memory tool"), "{}", err.hint());
        assert_eq!(f.read("profile.toml"), before);

        std::fs::write(
            f.home.config_toml(),
            "[mcp.jira]\ncommand = \"/opt/jira\"\n",
        )
        .unwrap();
        std::fs::write(
            f.home.staff(&f.name()).mcp_toml(),
            "[mcp.notes]\nurl = \"https://notes.example/mcp\"\n",
        )
        .unwrap();
        let mut good = edit();
        good.mcp = vec![" notes ".to_owned(), String::new(), "jira".to_owned()];
        let saved = edit_profile(&f.home, &f.name(), good, &v0).unwrap();
        assert_eq!(saved.mcp, vec!["notes".to_owned(), "jira".to_owned()]);
        assert_eq!(Profile::load(&path).unwrap().mcp, saved.mcp);
    }

    #[test]
    fn edit_profile_unknown_skill_is_invalid() {
        let f = fixture();
        let path = f.home.staff(&f.name()).profile_toml();
        let v0 = version::of_file(&path).unwrap();
        let before = f.read("profile.toml");
        // 只搜员工私有 skills/，不落到真实的 home。
        std::fs::write(f.home.config_toml(), "skill_paths = []\n").unwrap();

        let mut bad = edit();
        bad.skills = vec!["ghost".to_owned()];
        let err = edit_profile(&f.home, &f.name(), bad, &v0).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Invalid);
        assert!(err.message().contains("ghost"), "{}", err.message());
        assert!(err.hint().contains("SKILL.md"), "{}", err.hint());
        assert_eq!(f.read("profile.toml"), before);

        let private = f.home.staff(&f.name()).skills_dir().join("alpha");
        std::fs::create_dir_all(&private).unwrap();
        std::fs::write(private.join("SKILL.md"), "# alpha\n").unwrap();
        let mut good = edit();
        good.skills = vec!["alpha".to_owned()];
        let saved = edit_profile(&f.home, &f.name(), good, &v0).unwrap();
        assert_eq!(saved.skills, vec!["alpha".to_owned()]);
    }

    fn none(_: &StaffName) -> Result<Value> {
        Ok(json!({"terminals": []}))
    }

    fn make_commander(f: &Fixture, name: &str) {
        let path = f
            .home
            .staff(&StaffName::parse(name).unwrap())
            .profile_toml();
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, format!("role = \"commander\"\n{text}")).unwrap();
    }

    #[test]
    fn delete_refuses_live_instances_referrers_and_wrong_confirmation() {
        let f = fixture();
        let err = delete_with(&f.home, &f.name(), "fe-de", none).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Invalid);

        let live = |_: &StaffName| Ok(json!({"terminals": [{"name": "fe-dev-app"}]}));
        let err = delete_with(&f.home, &f.name(), "fe-dev", live).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Refused);
        assert!(err.message().contains("fe-dev-app"), "{}", err.message());

        let hc_down = |_: &StaffName| Err(Error::external("hc 不在", "启动 hc"));
        let err = delete_with(&f.home, &f.name(), "fe-dev", hc_down).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::External);

        f.hire("lead", Some("fe-dev"));
        let err = delete_with(&f.home, &f.name(), "fe-dev", none).unwrap_err();
        assert!(err.message().contains("lead"), "{}", err.message());
        assert!(f.home.staff(&f.name()).dir().join("profile.toml").is_file());
    }

    #[test]
    fn delete_removes_the_dir_and_keeps_one_commander() {
        let f = fixture();
        make_commander(&f, "fe-dev");
        let err = delete_with(&f.home, &f.name(), "fe-dev", none).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Refused);
        assert!(
            err.message().contains("only commander"),
            "{}",
            err.message()
        );

        f.hire("boss", None);
        make_commander(&f, "boss");
        let dir = delete_with(&f.home, &f.name(), "fe-dev", none).unwrap();
        assert_eq!(dir, f.home.staff(&f.name()).dir());
        assert!(!dir.exists());
        assert_eq!(f.home.staff_dir_names().unwrap(), vec!["boss".to_owned()]);
        let leftovers = std::fs::read_dir(f.home.cache_dir().join("deleting")).unwrap();
        assert_eq!(leftovers.count(), 0);
    }

    #[test]
    fn delete_refuses_a_dir_outside_staff_root() {
        let f = fixture();
        let name = f.name();
        let outside = f.home.root().join("fe-dev");
        let err = inside_staff_root(&f.home, &outside, &name).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::Refused);
        let nested = f
            .home
            .staff_root()
            .join("x")
            .join("..")
            .join("..")
            .join("fe-dev");
        assert!(inside_staff_root(&f.home, &nested, &name).is_err());
        let other = f.home.staff_root().join("boss");
        assert!(inside_staff_root(&f.home, &other, &name).is_err());
        let own = f.home.staff(&name).dir().to_path_buf();
        assert_eq!(inside_staff_root(&f.home, &own, &name).unwrap(), own);
    }
}
