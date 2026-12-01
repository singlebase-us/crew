//! Commander 系统提示的预渲染（PLAN §4.20 第三步）。
//!
//! 直接 `pi --commander` 不经 `crew run`，扩展拿不到 crew 现算的系统提示，所以 crew 在 Commander
//! 的数据变化时把提示渲染到 `<CREW_HOME>/cache/pi-commander/prompts/`：每个项目一份，`scope = global`
//! 的另有一份不带项目的 `_.md`，目录写在 `index.json`。渲染走 [`Sources`]，与 `crew run` 同一份拼装。
//! 过期只在这里判断（[`stale`]），扩展不判断。
//!
//! 同一份 `index.json` 还带着每个 commander 解析好的额外 MCP 服务器（`mcp`）：直接模式没有
//! `crew run` 写的扩展文件，扩展照这份清单 `registerMcpServer`，配置与 `crew run` 的逐字段相同。

use crate::agent::pi;
use crate::config::Config;
use crate::config::mcp::{self as mcpconf, ServerDef};
use crate::error::{Error, Result};
use crate::infra::fsutil::{self, FileLock};
use crate::infra::home::{self, CrewHome, StaffName};
use crate::infra::project::{self, Project};
use crate::launch::run::{RenderVars, Sources};
use crate::memory::{self, Memory};
use crate::staff::profile::{Profile, Role, Scope};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// `index.json` 的格式号；扩展不认识就不注入。
pub const INDEX_FORMAT: u32 = 1;
const INDEX_FILE: &str = "index.json";
const LOCK_FILE: &str = ".lock";
/// 不带项目的那份。
const GLOBAL_FILE: &str = "_.md";
/// 写进 `index.json` 的 `teamup.file`，相对 `prompts/`。
const TEAMUP_FILE: &str = "../teamup.md";

/// `<CREW_HOME>/cache/pi-commander/prompts/`。
pub fn prompts_dir(home: &CrewHome) -> PathBuf {
    pi::commander_dir(home).join("prompts")
}

pub fn index_path(home: &CrewHome) -> PathBuf {
    prompts_dir(home).join(INDEX_FILE)
}

/// 文件指纹：不存在时 `size`、`mtime_ns` 都是 `null`。`mtime_ns` 写成字符串（超出 JS 安全整数）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fingerprint {
    pub path: PathBuf,
    pub size: Option<u64>,
    pub mtime_ns: Option<String>,
}

impl Fingerprint {
    pub fn of(path: &Path) -> Self {
        let meta = std::fs::metadata(path).ok();
        let mtime_ns = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos().to_string());
        Fingerprint {
            path: path.to_path_buf(),
            size: meta.map(|m| m.len()),
            mtime_ns,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Teamup {
    pub file: String,
    pub version: String,
}

/// 一份预渲染的提示。渲染失败（某段超限）时 `file = null`、`error` 是原因。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromptEntry {
    /// 项目根；不带项目的那份是 `null`。
    pub root: Option<PathBuf>,
    /// 相对 `prompts/`，例如 `commander/_.md`。
    pub file: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chars: Option<usize>,
    /// 注入的记忆里最早的 `until`；过了这天就有条目该过期。
    #[serde(default, with = "opt_date")]
    pub valid_until: Option<NaiveDate>,
    /// 渲染时读过的文件。
    #[serde(default)]
    pub sources: Vec<Fingerprint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommanderEntry {
    pub staff: String,
    pub prompts: Vec<PromptEntry>,
    /// 额外 MCP 服务器（不含 `crew` 记忆服务器），顺序与 `crew run` 的扩展文件相同。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mcp: Vec<McpEntry>,
    /// 解析服务器失败（config.toml / mcp.toml 坏了、引用了不存在的服务器）的原因；此时 `mcp` 为空。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_error: Option<String>,
}

/// 一个要注册的服务器：`config` 就是 `crew run` 写进 `registerMcpServer` 的那份（含 `exposure`）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpEntry {
    pub name: String,
    pub config: ServerDef,
}

/// `index.json`：扩展唯一的入口。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Index {
    pub format: u32,
    pub crew_exe: Fingerprint,
    pub teamup: Teamup,
    pub commanders: Vec<CommanderEntry>,
}

/// 一次刷新的结果：`warnings` 给调用方写 stderr；`failures` 是渲染失败的项目（超限），
/// 已写成带 `error` 的条目，`crew prompt --write` 用它决定退出码。
#[derive(Debug, Default)]
pub struct Refreshed {
    pub warnings: Vec<String>,
    pub failures: Vec<Error>,
}

/// 按员工最新数据重渲染它的 Commander 提示，返回给 stderr 的警告。**从不失败**：调用方的写入
/// 已经成功，这里出错只提示（DESIGN：缓存可以重建）。员工不是 commander 时只读一次 `profile.toml`；
/// 已不是 commander（改了 `role`、被删除）但还留着旧文件时删掉它的目录和条目。
pub fn refresh(home: &CrewHome, staff: &StaffName) -> Vec<String> {
    refresh_detailed(home, staff).into_warnings(staff)
}

impl Refreshed {
    /// 全部写成 stderr 的警告（渲染失败也算警告：调用方的写入已经成功）。
    pub fn into_warnings(mut self, staff: &StaffName) -> Vec<String> {
        self.warnings
            .extend(self.failures.iter().map(|e| failure_warning(staff, e)));
        self.warnings
    }
}

/// 对全部员工跑 [`refresh`]（`crew prompt --write`）：`staff/` 下的目录，加上 `index.json` 里
/// 已不在 `staff/` 下的（被删除的要删掉）。
pub fn refresh_all(home: &CrewHome) -> Refreshed {
    let mut names = match home.staff_dir_names() {
        Ok(names) => names,
        Err(e) => {
            return Refreshed {
                warnings: vec![e.render()],
                failures: Vec::new(),
            };
        }
    };
    if let Ok(Some(index)) = read_index(home) {
        names.extend(index.commanders.into_iter().map(|c| c.staff));
    }
    names.sort();
    names.dedup();
    let mut all = Refreshed::default();
    for name in names {
        let Ok(staff) = StaffName::parse(&name) else {
            continue;
        };
        let one = refresh_detailed(home, &staff);
        all.warnings.extend(one.warnings);
        all.failures.extend(one.failures);
    }
    all
}

/// 与 `run::Environment::crew_exe` 同一种写法（规范化、去掉 Windows 的 `\\?\`）：`crew run` 记下的
/// `crew_exe` 与经软链调用的 `crew brief` 比对时路径一致，不会误报「crew 二进制变了」。
fn current_crew() -> std::io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    Ok(project::native_root(&exe.canonicalize().unwrap_or(exe)))
}

fn refresh_detailed(home: &CrewHome, staff: &StaffName) -> Refreshed {
    let crew_exe = match current_crew() {
        Ok(path) => path,
        Err(e) => {
            return Refreshed {
                warnings: vec![
                    Error::io(
                        "locate",
                        Path::new("crew"),
                        e,
                        "the Commander prompt was not pre-rendered; run crew prompt --write",
                    )
                    .render(),
                ],
                failures: Vec::new(),
            };
        }
    };
    refresh_with(home, staff, &crew_exe, memory::today())
}

/// [`refresh`] 的可测版本：crew 二进制与今天由参数给出。
pub fn refresh_with(
    home: &CrewHome,
    staff: &StaffName,
    crew_exe: &Path,
    today: NaiveDate,
) -> Refreshed {
    let mut out = Refreshed::default();
    let profile_toml = home.staff(staff).profile_toml();
    // 不在了（被删除）：按「已不是 commander」处理。
    let loaded = if profile_toml.is_file() {
        Profile::load(&profile_toml).map(Some)
    } else {
        Ok(None)
    };
    let profile = match loaded {
        Ok(profile) => profile,
        Err(e) => {
            out.warnings.push(prefixed(staff, &e));
            return out;
        }
    };
    let commander = profile.filter(|p| p.role == Role::Commander);
    if commander.is_none() && !prompts_dir(home).join(staff.as_str()).exists() {
        return out;
    }
    if let Err(e) = update(home, staff, commander, crew_exe, today, &mut out) {
        out.warnings.push(prefixed(staff, &e));
    }
    out
}

fn prefixed(staff: &StaffName, e: &Error) -> String {
    format!(
        "crew: could not pre-render the Commander prompt of {staff}: {}\nhint: {}; then run crew prompt --write",
        e.message(),
        e.hint()
    )
}

fn failure_warning(staff: &StaffName, e: &Error) -> String {
    format!(
        "crew: the pre-rendered Commander prompt of {staff} was not written: {}\nhint: {}",
        e.message(),
        e.hint()
    )
}

/// 锁内：渲染（或删除）这个员工的文件，再改写 `index.json` 里它的条目。
fn update(
    home: &CrewHome,
    staff: &StaffName,
    commander: Option<Profile>,
    crew_exe: &Path,
    today: NaiveDate,
    out: &mut Refreshed,
) -> Result<()> {
    let dir = prompts_dir(home);
    fsutil::create_dir_all(&dir)?;
    let _lock = FileLock::acquire(&dir.join(LOCK_FILE), "the pre-rendered Commander prompts")?;
    let mut index = match read_index(home) {
        Ok(Some(index)) => index,
        // 读不了或格式不认识：从头建，旧条目会在各员工下一次刷新时补回。
        Ok(None) | Err(_) => Index {
            format: INDEX_FORMAT,
            crew_exe: Fingerprint::of(crew_exe),
            teamup: teamup(),
            commanders: Vec::new(),
        },
    };
    index.commanders.retain(|c| c.staff != staff.as_str());
    let staff_dir = dir.join(staff.as_str());
    match commander {
        Some(profile) => {
            pi::write_teamup_brief(home)?;
            fsutil::create_dir_all(&staff_dir)?;
            let (mcp, mcp_error) = match servers(home, staff, &profile) {
                Ok(servers) => (servers, None),
                Err(e) => {
                    out.warnings.push(mcp_warning(staff, &e));
                    (Vec::new(), Some(e.message().to_owned()))
                }
            };
            let prompts = render_staff(home, staff, profile, crew_exe, today, out)?;
            remove_unlisted(&staff_dir, &prompts)?;
            index.commanders.push(CommanderEntry {
                staff: staff.as_str().to_owned(),
                prompts,
                mcp,
                mcp_error,
            });
            index.commanders.sort_by(|a, b| a.staff.cmp(&b.staff));
        }
        None => {
            if staff_dir.exists() {
                fsutil::remove_dir_all(&staff_dir)?;
            }
        }
    }
    index.format = INDEX_FORMAT;
    index.crew_exe = Fingerprint::of(crew_exe);
    index.teamup = teamup();
    let text = serde_json::to_string_pretty(&index).map_err(|e| {
        Error::invalid(
            format!("failed to serialize index.json: {e}"),
            "this is an internal crew error; report it with the command that triggered it",
        )
    })?;
    fsutil::write_atomic(&dir.join(INDEX_FILE), format!("{text}\n").as_bytes())
}

/// 与 `run::plan` 同一套解析：私有 `mcp.toml` 全部 + 档案 `mcp` 引用的（先私有、再共享池）。
fn servers(home: &CrewHome, staff: &StaffName, profile: &Profile) -> Result<Vec<McpEntry>> {
    let mcp_toml = home.staff(staff).mcp_toml();
    let private =
        mcpconf::load_private(&mcp_toml).map_err(|e| e.context(home.relative(&mcp_toml)))?;
    let pool = if profile.mcp.is_empty() {
        Default::default()
    } else {
        Config::load(home)?.mcp
    };
    Ok(mcpconf::resolve(&private, &pool, &profile.mcp)?
        .into_iter()
        .map(|s| McpEntry {
            name: s.name,
            config: s.def,
        })
        .collect())
}

fn mcp_warning(staff: &StaffName, e: &Error) -> String {
    format!(
        "crew: the MCP servers of {staff} were not pre-rendered, so direct pi --commander will not register them: {}\nhint: {}; then run crew prompt --write",
        e.message(),
        e.hint()
    )
}

fn teamup() -> Teamup {
    Teamup {
        file: TEAMUP_FILE.to_owned(),
        version: pi::teamup_version().unwrap_or_default().to_owned(),
    }
}

/// 渲染一个 commander 的全部文件（逐个原子写），返回它在 `index.json` 里的条目。
fn render_staff(
    home: &CrewHome,
    staff: &StaffName,
    profile: Profile,
    crew_exe: &Path,
    today: NaiveDate,
    out: &mut Refreshed,
) -> Result<Vec<PromptEntry>> {
    let paths = home.staff(staff);
    let memory = Memory::load(&paths.memory_toml())?;
    let mut targets: Vec<Option<Project>> = Vec::new();
    if profile.scope == Scope::Global {
        targets.push(None);
    }
    for project in projects(staff, &profile, &memory, today, out) {
        targets.push(Some(project));
    }
    let dir = prompts_dir(home);
    let mut entries = Vec::new();
    for project in targets {
        // mcp.toml 与（引用了共享池时的）config.toml 决定 `mcp`，也算来源：改了服务器就提示重写。
        let mut files = vec![
            paths.profile_toml(),
            paths.profile_md(),
            paths.memory_toml(),
            paths.mcp_toml(),
        ];
        if !profile.mcp.is_empty() {
            files.push(home.config_toml());
        }
        let fingerprints = files.iter().map(|p| Fingerprint::of(p)).collect();
        let root = project.as_ref().map(|p| p.root().to_path_buf());
        // 读来源失败（例如 memory.toml 坏了）与渲染超限一样，只记成这一份的 `error`。
        let rendered = Sources::with_profile(home, staff, profile.clone(), project.as_ref(), today)
            .and_then(|sources| {
                sources.render(&RenderVars {
                    instance: "",
                    report_to: "",
                    crew: crew_exe,
                    interactive: false,
                })
            });
        match rendered {
            Ok(text) => {
                let staff_dir = dir.join(staff.as_str());
                let file = match &project {
                    Some(project) => home::project_file(&staff_dir, project.key())?,
                    None => staff_dir.join(GLOBAL_FILE),
                };
                let name = file
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                fsutil::write_atomic(&file, text.as_bytes())?;
                entries.push(PromptEntry {
                    root,
                    file: Some(format!("{staff}/{name}")),
                    chars: Some(text.chars().count()),
                    valid_until: valid_until(&memory, project.as_ref(), today),
                    sources: fingerprints,
                    error: None,
                });
            }
            Err(e) => {
                entries.push(PromptEntry {
                    root,
                    file: None,
                    chars: None,
                    valid_until: None,
                    sources: fingerprints,
                    error: Some(e.message().to_owned()),
                });
                out.failures.push(e);
            }
        }
    }
    Ok(entries)
}

/// 注入的记忆里最早的 `until`。
fn valid_until(memory: &Memory, project: Option<&Project>, today: NaiveDate) -> Option<NaiveDate> {
    let entries = match project {
        Some(project) => memory.for_injection(today, project),
        None => memory.for_injection_without_project(today),
    };
    entries.iter().filter_map(|e| e.until).min()
}

/// 要渲染的项目：未过期记忆的 `project` ∪ `scope = project` 时的 `projects`。
/// 带 `*` 的模式与不存在的目录跳过；每个路径过一次 [`Project::detect`]，按项目根去重；
/// 员工在该项目不可用（`available_in`）的也跳过，与 `crew run` 的拒绝一致。
fn projects(
    staff: &StaffName,
    profile: &Profile,
    memory: &Memory,
    today: NaiveDate,
    out: &mut Refreshed,
) -> Vec<Project> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    candidates.extend(
        memory
            .entries
            .iter()
            .filter(|e| !e.expired(today))
            .filter_map(|e| e.project.as_deref())
            .map(PathBuf::from),
    );
    if profile.scope == Scope::Project {
        candidates.extend(profile.projects.iter().map(PathBuf::from));
    }
    let mut found: Vec<Project> = Vec::new();
    for path in candidates {
        if path.components().any(|c| c.as_os_str() == "*") || !path.is_dir() {
            continue;
        }
        let project = match Project::detect(&path) {
            Ok(project) => project,
            Err(e) => {
                out.warnings.push(prefixed(staff, &e));
                continue;
            }
        };
        let project = Project::new(project.root(), project.root());
        if !profile.available_in(&project)
            || found
                .iter()
                .any(|p| project::same_path(p.root(), project.root()))
        {
            continue;
        }
        found.push(project);
    }
    found.sort_by(|a, b| a.root().cmp(b.root()));
    found
}

/// 删掉员工目录里这次没有写出的 `.md`（项目不再相关、或这次渲染失败）。
fn remove_unlisted(staff_dir: &Path, prompts: &[PromptEntry]) -> Result<()> {
    let Ok(entries) = std::fs::read_dir(staff_dir) else {
        return Ok(());
    };
    let keep: Vec<&str> = prompts
        .iter()
        .filter_map(|p| p.file.as_deref())
        .filter_map(|f| f.rsplit('/').next())
        .collect();
    for entry in entries.filter_map(|e| e.ok()) {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if name.ends_with(".md") && !keep.contains(&name) {
            fsutil::remove_file(&entry.path())?;
        }
    }
    Ok(())
}

/// 读 `index.json`：不存在返回 `None`；格式号不认识当成不存在（下次刷新时重建）。
pub fn read_index(home: &CrewHome) -> Result<Option<Index>> {
    let path = index_path(home);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(Error::io(
                "read",
                &path,
                e,
                "check permissions; this is a rebuildable cache, so you can delete it and run crew prompt --write",
            ));
        }
    };
    let index: Index = serde_json::from_str(&text).map_err(|e| {
        Error::invalid(
            format!("{} is not valid: {e}", path.display()),
            "this is a rebuildable cache: run crew prompt --write",
        )
    })?;
    Ok((index.format == INDEX_FORMAT).then_some(index))
}

/// 一份过期的预渲染提示与原因。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Stale {
    pub staff: String,
    pub root: Option<PathBuf>,
    pub reasons: Vec<String>,
}

/// 哪些预渲染的提示已过期：`sources` 里任一文件的 `size` / `mtime_ns` 与记录不同（含不存在 ↔ 存在）、
/// 今天晚于 `valid_until`、或 crew 二进制变了。没有 `index.json` 时为空。
pub fn stale(home: &CrewHome) -> Vec<Stale> {
    let Ok(crew_exe) = current_crew() else {
        return Vec::new();
    };
    stale_with(home, &crew_exe, memory::today())
}

/// [`stale`] 的可测版本。
pub fn stale_with(home: &CrewHome, crew_exe: &Path, today: NaiveDate) -> Vec<Stale> {
    let Ok(Some(index)) = read_index(home) else {
        return Vec::new();
    };
    let exe_changed = index.crew_exe != Fingerprint::of(crew_exe);
    let mut out = Vec::new();
    for commander in &index.commanders {
        for prompt in &commander.prompts {
            let reasons = entry_reasons(prompt, exe_changed, today);
            if !reasons.is_empty() {
                out.push(Stale {
                    staff: commander.staff.clone(),
                    root: prompt.root.clone(),
                    reasons,
                });
            }
        }
    }
    out
}

fn entry_reasons(prompt: &PromptEntry, exe_changed: bool, today: NaiveDate) -> Vec<String> {
    let mut reasons = Vec::new();
    for recorded in &prompt.sources {
        let now = Fingerprint::of(&recorded.path);
        if now != *recorded {
            let what = match (recorded.size.is_some(), now.size.is_some()) {
                (false, true) => "appeared",
                (true, false) => "was removed",
                _ => "changed",
            };
            reasons.push(format!("{} {what}", recorded.path.display()));
        }
    }
    if let Some(until) = prompt.valid_until
        && today > until
    {
        reasons.push(format!("a memory entry expired after {until}"));
    }
    if exe_changed {
        reasons.push("the crew binary changed".to_owned());
    }
    reasons
}

/// `crew brief` 的 stderr 一行（加 hint）；没有过期的返回 `None`。原因去重后用 `; ` 连起来。
pub fn stale_note(home: &CrewHome) -> Option<String> {
    stale_message(&stale(home)).map(|message| format!("crew: {message}\nhint: {STALE_HINT}"))
}

/// 过期提示的 hint（brief、lint 同文）。
pub const STALE_HINT: &str = "run crew prompt --write, then /reload in pi";

/// `the pre-rendered Commander prompt is stale (<原因>)`；没有过期的返回 `None`。
pub fn stale_message(stale: &[Stale]) -> Option<String> {
    let mut reasons: Vec<&str> = Vec::new();
    for reason in stale.iter().flat_map(|s| &s.reasons) {
        if !reasons.contains(&reason.as_str()) {
            reasons.push(reason);
        }
    }
    (!reasons.is_empty()).then(|| {
        format!(
            "the pre-rendered Commander prompt is stale ({})",
            reasons.join("; ")
        )
    })
}

/// `crew prompt` 列出的一行。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Listed {
    pub staff: String,
    pub root: Option<PathBuf>,
    pub file: Option<String>,
    pub chars: Option<usize>,
    pub error: Option<String>,
    pub stale: Vec<String>,
}

/// `index.json` 里每份文件及其过期原因；没有 `index.json` 时为空。
pub fn list(home: &CrewHome) -> Result<Vec<Listed>> {
    let Some(index) = read_index(home)? else {
        return Ok(Vec::new());
    };
    let stale = stale(home);
    let mut out = Vec::new();
    for commander in index.commanders {
        for prompt in commander.prompts {
            let reasons = stale
                .iter()
                .find(|s| s.staff == commander.staff && s.root == prompt.root)
                .map(|s| s.reasons.clone())
                .unwrap_or_default();
            out.push(Listed {
                staff: commander.staff.clone(),
                root: prompt.root,
                file: prompt.file,
                chars: prompt.chars,
                error: prompt.error,
                stale: reasons,
            });
        }
    }
    Ok(out)
}

/// `valid_until` 写成 `"YYYY-MM-DD"`（chrono 不带 serde 特性）。
mod opt_date {
    use chrono::NaiveDate;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(date: &Option<NaiveDate>, s: S) -> Result<S::Ok, S::Error> {
        match date {
            Some(date) => s.serialize_str(&date.format("%Y-%m-%d").to_string()),
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<NaiveDate>, D::Error> {
        Option::<String>::deserialize(d)?
            .map(|text| {
                NaiveDate::parse_from_str(&text, "%Y-%m-%d").map_err(serde::de::Error::custom)
            })
            .transpose()
    }
}

#[cfg(test)]
mod tests;
