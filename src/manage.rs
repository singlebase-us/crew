//! 外壳（CLI、MCP、`crew serve`）对员工数据的写操作都从这里进：记忆的增改删撤销、招聘、
//! PROFILE.md、profile.toml 字段编辑、删除与改名员工（PLAN §4.7、§4.24、§4.28）。
//!
//! 档案类写操作先持有该员工的 `StaffLock`，再在锁内核对版本号（[`crate::infra::version`]），
//! 最后经 `fsutil` 原子写入；写入内容先过凭据扫描。记忆类写操作的锁和日志在 `crate::memory` 里。
//! 每个入口在写入成功、锁释放之后刷新 Commander 的预渲染提示（PLAN §4.20 第三步）：外壳不直接调
//! 底层写函数，所以不会漏刷（`arch_tests::shells_write_staff_data_through_manage`）。

use crate::agent;
use crate::config::mcp as mcpconf;
use crate::config::skills::{self, Resolver};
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
use crate::staff::profile::{Agent, Effort, Profile, Role, Scope};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// 网页可编辑的 profile.toml 字段。`name` 不在这里：改名要连带目录、别人的 `reviews_to` 与 hc label
/// 一起换，走 [`rename`]（PLAN §4.28）。
/// `agent` 可改：换了之后 skills、args、model 与 effort 的组合按新 agent 重新校验（[`check_refs`]），
/// 不成立就拒绝、什么都不写。`role` 只能手改 profile.toml（DESIGN 第 22 条）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileEdit {
    pub title: String,
    pub agent: Agent,
    pub model: Option<String>,
    pub effort: Option<Effort>,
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
            agent: edit.agent,
            model: edit.model.as_deref(),
            effort: edit.effort,
            reviews_to: edit.reviews_to.as_deref(),
            skills: &edit.skills,
            mcp: &edit.mcp,
            args: &edit.args,
        },
    )?;
    let next = Profile {
        name: current.name,
        agent: edit.agent,
        role: current.role,
        title: edit.title,
        model: edit.model,
        effort: edit.effort,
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

/// 网页招聘：`crew hire` 的全部校验，再加 lint 会报的几条（适配层参数、effort 冲突、reviews_to、
/// skills、mcp，见 [`check_refs`]）。
/// 网页没有可参照的当前目录，`projects` 必须是绝对路径（或 `~/…`）。
pub fn hire_checked(home: &CrewHome, spec: HireSpec) -> Result<Hired> {
    // reviews_to 的存在性检查和建目录在同一把全局锁里：改名、删除不会插在中间。
    let _serial = staff_set_lock(home)?;
    let projects = absolute_projects(spec.projects)?;
    let skills = non_empty(spec.skills);
    let mcp = non_empty(spec.mcp);
    let args = non_empty(spec.args);
    let reviews_to = blank_to_none(spec.reviews_to);
    let model = blank_to_none(spec.model);
    check_refs(
        home,
        &spec.name,
        Refs {
            agent: spec.agent,
            model: model.as_deref(),
            effort: spec.effort,
            reviews_to: reviews_to.as_deref(),
            skills: &skills,
            mcp: &mcp,
            args: &args,
        },
    )?;
    let hired_spec = hire::hire(
        home,
        HireSpec {
            title: spec.title.trim().to_owned(),
            model,
            projects,
            reviews_to,
            skills,
            mcp,
            args,
            ..spec
        },
    )?;
    hired(home, hired_spec)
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
    let _serial = staff_set_lock(home)?;
    hired(home, hire::hire(home, spec)?)
}

/// `crew hire --from <dir>`：从已有目录导入（[`hire::hire_from`]）。
pub fn hire_from(
    home: &CrewHome,
    requested_name: Option<&StaffName>,
    source: &Path,
) -> Result<Hired> {
    let _serial = staff_set_lock(home)?;
    hired(home, hire::hire_from(home, requested_name, source)?)
}

/// 招聘、删除、改名共用的全局锁 `<CREW_HOME>/cache/staff-set.lock`（PLAN §4.28）：它们都要看
/// 「有哪些员工」再改，只持各自的员工锁时会互相插进对方的检查与写入之间。
fn staff_set_lock(home: &CrewHome) -> Result<FileLock> {
    let cache = home.cache_dir();
    fsutil::create_dir_all(&cache)?;
    FileLock::acquire(&cache.join("staff-set.lock"), "the staff list")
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
    let _serial = staff_set_lock(home)?;
    let cache = home.cache_dir();
    // 持员工锁再删，不会和正在进行的记忆写入交错；等锁的写入方拿到锁时目录已不在，写入失败而不是复活。
    let lock = StaffLock::acquire(home, staff)?;
    let names = rename::instance_names(&live(staff)?);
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

/// 要删或要改名的目录取绝对路径后，上级必须正是 `<CREW_HOME>/staff/`、文件名必须是员工名；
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
                "{} is not the directory of staff {staff} under {}, nothing changed",
                dir.display(),
                root.display()
            ),
            "check CREW_HOME and the staff name; only staff/<name>/ can be deleted or renamed",
        ));
    }
    Ok(dir)
}

/// 要按 lint 规则核对的引用；已去掉空行。
struct Refs<'a> {
    agent: Agent,
    model: Option<&'a str>,
    effort: Option<Effort>,
    reviews_to: Option<&'a str>,
    skills: &'a [String],
    mcp: &'a [String],
    args: &'a [String],
}

/// lint 会报（`crew run` 也会拒绝）、但 `crew hire` 本身不查的规则。
fn check_refs(home: &CrewHome, staff: &StaffName, refs: Refs<'_>) -> Result<()> {
    let Refs {
        agent: kind,
        model,
        effort,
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
    if let Some((message, hint)) = agent::effort_conflict(kind, model, effort) {
        return Err(Error::invalid(message, hint));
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
        let mut resolved = Vec::with_capacity(skills.len());
        for entry in skills {
            // 与 mcp 同理：库里“没有定义”归为 NotFound，但在网页请求里它是请求体写错了
            // 名字，按 400 报，不让前端误以为员工本身不存在（404）。CLI 仍用 NotFound。
            resolved.push(
                resolver
                    .resolve(entry)
                    .map_err(|e| Error::invalid(e.message(), e.hint()))?,
            );
        }
        // 与 `crew run` 同一条：codex 不能按会话加载 skill，它自己发现不了的 skill 上不了岗
        // （换成 codex 的改档案最容易撞上）。
        if !kind.fixed_skills() {
            let native_dirs = kind.native_skill_dirs(&user_home);
            if let Some(skill) = skills::split_native(&resolved, &native_dirs).pass.first() {
                let err = skills::unloadable(kind.name(), skill, &native_dirs);
                return Err(Error::invalid(err.message(), err.hint()));
            }
        }
    }
    if !mcp.is_empty() {
        mcpconf::validate_refs(mcp)?;
        let mcp_toml = home.staff(staff).mcp_toml();
        let private =
            mcpconf::load_private(&mcp_toml).map_err(|e| e.context(home.relative(&mcp_toml)))?;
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
        agent: edit.agent,
        model: blank_to_none(edit.model),
        effort: edit.effort,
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

mod rename;
pub use rename::{Renamed, rename};

#[cfg(test)]
mod tests;
