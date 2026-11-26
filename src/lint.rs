//! 全量数据目录检查：把能发现的问题都收集起来，由 CLI 一次报完。
//!
//! 检查不修改任何文件；凭据只报文件和行号，不回显原文。

use crate::agent;
use crate::config::Config;
use crate::config::mcp::{self as mcpconf, ServerDef};
use crate::config::skills::{self, Resolver, SKILL_FILE, is_valid_skill_name};
use crate::error::{Error, Result};
use crate::handoff;
use crate::hc::{self, TerminalInfo};
use crate::infra::home::{CrewHome, StaffName, StaffPaths};
use crate::infra::project;
use crate::infra::secrets;
use crate::launch::{accept, commander_prompt};
use crate::memory::{self, INJECT_MAX_CHARS, MAX_ENTRIES, Memory, similar};
use crate::staff::profile::Profile;
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Finding {
    /// 相对 `CREW_HOME` 的路径，例如 `staff/fe-dev/profile.toml`。
    pub path: String,
    pub message: String,
    pub hint: String,
}

impl Finding {
    pub fn new(
        path: impl Into<String>,
        message: impl Into<String>,
        hint: impl Into<String>,
    ) -> Self {
        Finding {
            path: path.into(),
            message: message.into(),
            hint: hint.into(),
        }
    }

    fn from_error(path: impl Into<String>, err: &Error) -> Self {
        Finding::new(path, err.message(), err.hint())
    }

    /// 一条问题一行，便于 `reports_all_errors_not_first` 之类的检查。
    pub fn render(&self) -> String {
        format!("{}: {}; hint: {}", self.path, self.message, self.hint)
    }
}

/// 提示级问题（2026-11-26 增补）：值得一看，但不阻断，也不改变 `crew lint` 的退出码。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hint {
    /// 相对 `CREW_HOME` 的路径，与 [`Finding::path`] 同一个写法。
    pub path: String,
    pub message: String,
    pub hint: String,
}

impl Hint {
    fn new(path: impl Into<String>, message: impl Into<String>, hint: impl Into<String>) -> Self {
        Hint {
            path: path.into(),
            message: message.into(),
            hint: hint.into(),
        }
    }

    /// 一行一条，`note: ` 前缀把提示和问题分开。
    pub fn render(&self) -> String {
        format!("note: {}: {}; hint: {}", self.path, self.message, self.hint)
    }
}

/// 额度用到这个百分比就提示（整数，不含小数）。
const QUOTA_HINT_PERCENT: usize = 90;

/// 全部提示级检查。读不了、解析不了的文件由 [`check`] 报，这里跳过。
pub fn hints(home: &CrewHome) -> Result<Vec<Hint>> {
    let mut hints = Vec::new();
    for dir in home.staff_dir_names()? {
        let Ok(staff) = StaffName::parse(&dir) else {
            continue;
        };
        memory_hints(home, &staff, &mut hints);
        branch_hints(home, &staff, &mut hints);
    }
    commander_prompt_hint(home, &mut hints);
    // hc 不可用（没装、core 没起）时跳过：这只是提示，不能让 lint 因为 hc 失败。
    if let Ok(instances) = live_instances(home) {
        acceptance_hints(home, &instances, &mut hints);
    }
    Ok(hints)
}

/// 直接 `pi --commander` 读的预渲染提示过期了（判据只在 [`commander_prompt::stale`] 一处）。
fn commander_prompt_hint(home: &CrewHome, out: &mut Vec<Hint>) {
    if let Some(message) = commander_prompt::stale_message(&commander_prompt::stale(home)) {
        out.push(Hint::new(
            relative(home, &commander_prompt::index_path(home)),
            message,
            commander_prompt::STALE_HINT,
        ));
    }
}

/// 交接里提到的分支已经不在项目仓库里（多半已合并删除），交接可能还指着旧分支。
fn branch_hints(home: &CrewHome, staff: &StaffName, out: &mut Vec<Hint>) {
    let Ok(entries) = std::fs::read_dir(home.staff(staff).handoffs_dir()) else {
        return;
    };
    let mut files: Vec<_> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with(".md") && !n.ends_with(".prev.md"))
        })
        .collect();
    files.sort();
    for path in files {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Some(root) = handoff::header_root(&text) else {
            continue;
        };
        let names = handoff::mentioned_branches(&text);
        if names.is_empty() {
            continue;
        }
        let Ok(Some(existing)) = project::branches(&root) else {
            continue;
        };
        for name in names.iter().filter(|n| !existing.contains(*n)) {
            out.push(Hint::new(
                relative(home, &path),
                format!(
                    "the handoff mentions branch {name}, which no longer exists in {}",
                    root.display()
                ),
                format!(
                    "if the branch was merged or dropped, update the handoff with crew handoff {staff} --cwd {} --from <file>",
                    root.display()
                ),
            ));
        }
    }
}

/// 本机在岗、属于这个数据目录（[`TerminalInfo::belongs_to`]）的 crew 实例及其 label
/// （`hc ls` 不带 label，逐个 `hc get`）。
fn live_instances(home: &CrewHome) -> Result<Vec<TerminalInfo>> {
    let list = hc::list_crew_instances()?;
    let terminals = list
        .get("terminals")
        .and_then(serde_json::Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    Ok(terminals
        .iter()
        .filter_map(|t| t.get("address").and_then(serde_json::Value::as_str))
        .filter(|a| !hc::is_remote_address(a))
        .filter_map(|a| hc::get_terminal(a).ok())
        .filter(|info| info.belongs_to(home))
        .collect())
}

/// 在岗实例有 `crew.accepted_at`，但对应项目的交接文件不存在或早于这个时间：验收时没存下交接
/// （手工打的 label、交接之后被删或被旧内容覆盖）。验收报告的交接本来就是 `- 无` 时不算。
fn acceptance_hints(home: &CrewHome, instances: &[TerminalInfo], out: &mut Vec<Hint>) {
    for info in instances {
        let (Some(staff), Some(key), Some(at)) = (
            info.label(accept::STAFF_LABEL),
            info.label(accept::PROJECT_LABEL),
            info.label(accept::ACCEPTED_AT_LABEL),
        ) else {
            continue;
        };
        let Ok(staff) = StaffName::parse(staff) else {
            continue;
        };
        let Some(accepted) = accept::parse_accepted_at(at) else {
            continue;
        };
        let Ok(path) = home.staff(&staff).handoff(key) else {
            continue;
        };
        let report = info.label(accept::REPORT_LABEL).filter(|r| !r.is_empty());
        let saved = std::fs::metadata(&path)
            .and_then(|m| m.modified())
            .map(|modified| chrono::DateTime::<chrono::Utc>::from(modified) >= accepted);
        let cleared_on_purpose = || {
            report
                .and_then(|r| std::fs::read_to_string(r).ok())
                .and_then(|text| handoff::prepare(&text).ok())
                .is_some_and(|prepared| prepared.is_clear())
        };
        match saved {
            Ok(true) => continue,
            Err(_) if cleared_on_purpose() => continue,
            _ => {}
        }
        let address = &info.address;
        let redo = match report {
            Some(report) => format!("crew accept {address} --report {report}"),
            None => format!("crew accept {address} --report <report>"),
        };
        out.push(Hint::new(
            relative(home, &path),
            format!(
                "instance {address} of staff {staff} was accepted at {at}, but no handoff was saved for project {key} since then"
            ),
            format!("save the handoff from the report with {redo} before the instance is killed"),
        ));
    }
}

fn memory_hints(home: &CrewHome, staff: &StaffName, out: &mut Vec<Hint>) {
    let path = home.staff(staff).memory_toml();
    let Ok(text) = std::fs::read_to_string(&path) else {
        return;
    };
    let Ok(memory) = Memory::parse(&text) else {
        return;
    };
    let address = relative(home, &path);
    let today = memory::today();

    let texts: Vec<String> = memory.entries.iter().map(similar::compare_text).collect();
    let docs: Vec<&str> = texts.iter().map(String::as_str).collect();
    for (i, j, score) in similar::near_duplicates(&docs, similar::LINT_THRESHOLD) {
        out.push(Hint::new(
            address.clone(),
            format!(
                "memory {} and {} look like the same thing (similarity {score:.2})",
                memory.entries[i].id, memory.entries[j].id
            ),
            format!("keep one of them and retire the rest with crew mem {staff} retire <id>"),
        ));
    }

    // 没有标题的条目整段注入，占用的额度比一行标题大得多（PLAN §4.19）。
    let untitled = memory
        .entries
        .iter()
        .filter(|entry| entry.title.is_none())
        .count();
    if untitled > 0 {
        out.push(Hint::new(
            address.clone(),
            format!(
                "{untitled} of {} entries have no title yet, so their whole text is injected instead of one line",
                memory.entries.len()
            ),
            format!(
                "give them one-line titles with crew mem {staff} update <id> --title <title>; crew mem {staff} list --all shows the ids"
            ),
        ));
    }

    for entry in &memory.entries {
        let Some(until) = entry.until.filter(|_| entry.expired(today)) else {
            continue;
        };
        out.push(Hint::new(
            address.clone(),
            format!("memory {} expired on {until} but is still in memory.toml", entry.id),
            format!(
                "retire it with crew mem {staff} retire {} if it no longer changes what you do, or drop `until` to keep it",
                entry.id
            ),
        ));
    }

    for entry in &memory.entries {
        let Some(project) = entry.project.as_deref() else {
            continue;
        };
        if !Path::new(project).exists() {
            out.push(Hint::new(
                address.clone(),
                format!(
                    "memory {} has project {project}, which does not exist",
                    entry.id
                ),
                format!(
                    "retire it with crew mem {staff} retire {} if the path is gone for good, or add it again with an existing project path",
                    entry.id
                ),
            ));
            continue;
        }
        let Ok(Some((worktree, root))) = project::linked_worktree(Path::new(project)) else {
            continue;
        };
        out.push(Hint::new(
            address.clone(),
            format!(
                "memory {} has project {project}, which is in the worktree {} of {}",
                entry.id,
                worktree.display(),
                root.display()
            ),
            worktree_hint(staff, &entry.id, &root),
        ));
    }

    let quota = memory.quota();
    if !quota.over() {
        let percent = (quota.entries * 100 / MAX_ENTRIES).max(quota.chars * 100 / INJECT_MAX_CHARS);
        if percent >= QUOTA_HINT_PERCENT {
            out.push(Hint::new(
                address,
                format!(
                    "memory uses {percent}% of the quota ({}/{} entries, {}/{} injected characters)",
                    quota.entries, MAX_ENTRIES, quota.chars, INJECT_MAX_CHARS
                ),
                format!(
                    "retire entries that no longer change what you do; crew mem {staff} list --all shows them all"
                ),
            ));
        }
    }
}

/// 检查整个数据目录。文件级问题放进返回值，只有连目录都读不了时才返回 `Err`。
pub fn check(home: &CrewHome) -> Result<Vec<Finding>> {
    let mut findings = Vec::new();

    let config = match Config::load(home) {
        Ok(config) => config,
        Err(err) => {
            findings.push(Finding::from_error("config.toml", &err));
            Config::default()
        }
    };
    let user_home = std::env::home_dir().ok_or_else(|| {
        Error::invalid(
            "cannot find the user home directory, so default skill search paths cannot be resolved",
            "set HOME and retry",
        )
    })?;

    let dirs = home.staff_dir_names()?;
    let known: HashSet<String> = dirs.iter().cloned().collect();

    for dir in &dirs {
        let Ok(staff_name) = StaffName::parse(dir) else {
            findings.push(Finding::new(
                relative(home, &home.staff_root().join(dir)),
                format!("staff directory name {dir:?} is not valid"),
                "directory names must match ^[a-z][a-z0-9_-]{0,15}$; rename the directory and fix the name in profile.toml",
            ));
            continue;
        };
        let paths = home.staff(&staff_name);
        check_staff(
            home,
            &paths,
            dir,
            &config,
            &user_home,
            &known,
            &mut findings,
        );
    }

    Ok(findings)
}

fn check_staff(
    home: &CrewHome,
    paths: &StaffPaths,
    dir: &str,
    config: &Config,
    user_home: &Path,
    known: &HashSet<String>,
    findings: &mut Vec<Finding>,
) {
    let profile_path = paths.profile_toml();
    let profile_text = match std::fs::read_to_string(&profile_path) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            findings.push(Finding::new(
                relative(home, &profile_path),
                "profile.toml is missing",
                "run crew hire to create a staff member, or add profile.toml by hand",
            ));
            None
        }
        Err(e) => {
            findings.push(Finding::from_error(
                relative(home, &profile_path),
                &Error::io("read", &profile_path, e, "check the file permissions"),
            ));
            None
        }
    };
    if let Some(text) = &profile_text {
        scan_credentials(home, &profile_path, text, findings);
    }

    // MCP 配置（config.toml 的 [mcp.*] 与员工的 mcp.toml）不扫凭据：怎么配由用户负责。
    let mcp_path = paths.mcp_toml();
    let private_mcp: BTreeMap<String, ServerDef> = match mcpconf::load_private(&mcp_path) {
        Ok(servers) => servers,
        Err(err) => {
            findings.push(Finding::from_error(relative(home, &mcp_path), &err));
            BTreeMap::new()
        }
    };

    let profile = match profile_text.as_deref().map(Profile::parse) {
        Some(Ok(profile)) => Some(profile),
        Some(Err(err)) => {
            findings.push(Finding::from_error(relative(home, &profile_path), &err));
            None
        }
        None => None,
    };

    if let Some(profile) = &profile {
        if profile.name != dir {
            findings.push(Finding::new(
                relative(home, &profile_path),
                format!("name = {:?} does not match the staff directory name {dir:?}", profile.name),
                "set name in profile.toml to the directory name, or rename the staff directory; staff commands locate staff by directory name",
            ));
        }
        if let Some(target) = &profile.reviews_to
            && !known.contains(target)
        {
            findings.push(Finding::new(
                relative(home, &profile_path),
                format!("reviews_to = {target:?} points to a staff member that does not exist"),
                "set it to an existing staff name, or remove reviews_to; run crew staff to list staff",
            ));
        }

        let resolver = Resolver::from_config(paths.skills_dir(), config, user_home);
        for entry in &profile.skills {
            if let Err(err) = resolver.resolve(entry) {
                findings.push(Finding::from_error(relative(home, &profile_path), &err));
            }
            let path = Path::new(entry);
            if path.is_absolute() {
                let name = path.file_name().and_then(|name| name.to_str());
                if name.is_none_or(|name| !is_valid_skill_name(name)) {
                    let shown = name.unwrap_or(entry);
                    findings.push(Finding::new(
                        relative(home, &profile_path),
                        format!("skill absolute path directory name {shown:?} is not valid"),
                        "directory names must match ^[a-z0-9_][a-z0-9_-]{0,31}$; rename the directory and fix skills in profile.toml",
                    ));
                }
            }
        }

        for name in &profile.mcp {
            if let Err(err) =
                mcpconf::resolve(&private_mcp, &config.mcp, std::slice::from_ref(name))
            {
                findings.push(Finding::from_error(relative(home, &profile_path), &err));
            }
        }

        // 每个 skill 只读一次（DESIGN 第 11 条）：被 agent 自带同名 skill 覆盖的要报；
        // codex 传不了参数，它自己发现不了的 skill 也要报。私有 skill 也算在内。
        if let Ok(resolved) = resolver.resolve_all(&profile.skills) {
            let kind = agent::AgentKind::from(profile.agent);
            let native_dirs = kind.native_skill_dirs(user_home);
            let split = skills::split_native(&resolved, &native_dirs);
            for (skill, native) in &split.shadowed {
                let (message, hint) = skills::shadowed_message(skill, native);
                findings.push(Finding::new(relative(home, &profile_path), message, hint));
            }
            if !kind.fixed_skills() {
                for skill in &split.pass {
                    let err = skills::unloadable(kind.name(), skill, &native_dirs);
                    findings.push(Finding::from_error(relative(home, &profile_path), &err));
                }
            }
        }

        for arg in &profile.args {
            if let Some(name) = agent::forbidden_arg(arg) {
                let (message, hint) = agent::forbidden_arg_text(name);
                findings.push(Finding::new(
                    relative(home, &profile_path),
                    message,
                    format!("{hint}, then run crew lint"),
                ));
            }
        }
    }

    check_private_skill_names(home, paths, findings);
    check_extra_file(home, &paths.profile_md(), findings);
    check_memory(home, paths, findings);
    check_handoffs(home, paths, findings);
}

fn check_private_skill_names(home: &CrewHome, paths: &StaffPaths, findings: &mut Vec<Finding>) {
    let dir = paths.skills_dir();
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
        Err(e) => {
            findings.push(Finding::from_error(
                relative(home, &dir),
                &Error::io(
                    "read",
                    &dir,
                    e,
                    "check permissions on the staff skills/ directory",
                ),
            ));
            return;
        }
    };
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(e) => {
                findings.push(Finding::from_error(
                    relative(home, &dir),
                    &Error::io(
                        "read",
                        &dir,
                        e,
                        "check permissions on the staff skills/ directory",
                    ),
                ));
                continue;
            }
        };
        let path = entry.path();
        if !path.is_dir() || !path.join(SKILL_FILE).is_file() {
            continue;
        }
        let name = path.file_name().and_then(|name| name.to_str());
        if name.is_none_or(|name| !is_valid_skill_name(name)) {
            let shown = name
                .map(str::to_owned)
                .unwrap_or_else(|| path.to_string_lossy().into_owned());
            findings.push(Finding::new(
                relative(home, &path),
                format!("private skill directory name {shown:?} is not valid"),
                "directory names must match ^[a-z0-9_][a-z0-9_-]{0,31}$; rename the directory and run crew lint again",
            ));
        }
    }
}

fn check_extra_file(home: &CrewHome, path: &Path, findings: &mut Vec<Finding>) {
    match std::fs::read_to_string(path) {
        Ok(text) => scan_credentials(home, path, &text, findings),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => findings.push(Finding::from_error(
            relative(home, path),
            &Error::io("read", path, e, "check the file permissions"),
        )),
    }
}

fn check_memory(home: &CrewHome, paths: &StaffPaths, findings: &mut Vec<Finding>) {
    let path = paths.memory_toml();
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
        Err(e) => {
            findings.push(Finding::from_error(
                relative(home, &path),
                &Error::io("read", &path, e, "check the file permissions"),
            ));
            return;
        }
    };
    scan_credentials(home, &path, &text, findings);
    match Memory::parse(&text) {
        Ok(memory) => {
            for problem in memory.problems() {
                findings.push(Finding::from_error(relative(home, &path), &problem));
            }
        }
        Err(err) => findings.push(Finding::from_error(relative(home, &path), &err)),
    }
}

fn check_handoffs(home: &CrewHome, paths: &StaffPaths, findings: &mut Vec<Finding>) {
    let dir = paths.handoffs_dir();
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
        Err(e) => {
            findings.push(Finding::from_error(
                relative(home, &dir),
                &Error::io(
                    "read",
                    &dir,
                    e,
                    "check permissions on the handoffs directory",
                ),
            ));
            return;
        }
    };

    let mut files = Vec::new();
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(e) => {
                findings.push(Finding::from_error(
                    relative(home, &dir),
                    &Error::io(
                        "read",
                        &dir,
                        e,
                        "check permissions on the handoffs directory",
                    ),
                ));
                continue;
            }
        };
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == "md") && path.is_file() {
            files.push(path);
        }
    }
    files.sort();

    for path in files {
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) => {
                findings.push(Finding::from_error(
                    relative(home, &path),
                    &Error::io("read", &path, e, "check permissions on the handoff file"),
                ));
                continue;
            }
        };
        scan_credentials(home, &path, &text, findings);
        if !has_project_header(&text) {
            findings.push(Finding::new(
                relative(home, &path),
                "handoff file is missing the project path header",
                "the first line should be <!-- crew:project <absolute path> -->; write it again with crew handoff",
            ));
        }
    }
}

fn scan_credentials(home: &CrewHome, path: &Path, text: &str, findings: &mut Vec<Finding>) {
    for hit in secrets::scan(text) {
        findings.push(Finding::new(
            relative(home, path),
            hit.describe(),
            "remove the secret and write again; record only how to obtain a secret, never put it into crew data files",
        ));
    }
}

fn has_project_header(text: &str) -> bool {
    let first = text.lines().next().unwrap_or("").trim_end_matches('\r');
    first
        .strip_prefix("<!-- crew:project ")
        .and_then(|rest| rest.strip_suffix(" -->"))
        .map(str::trim)
        .is_some_and(|path| !path.is_empty() && Path::new(path).is_absolute())
}

/// worktree 里的条目挪到主仓库根：同一个 id 改 project，不用重新 add。
fn worktree_hint(staff: &StaffName, id: &str, root: &Path) -> String {
    format!(
        "move it to the main repo root with crew mem {staff} update {id} --project {}",
        root.display()
    )
}

fn relative(home: &CrewHome, path: &Path) -> String {
    home.relative(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worktree_hint_suggests_update() {
        let staff = StaffName::parse("fe-dev").unwrap();
        let hint = worktree_hint(&staff, "0001", Path::new("/home/u/app"));
        assert!(
            hint.starts_with(
                "move it to the main repo root with crew mem fe-dev update 0001 --project "
            ),
            "{hint}"
        );
        assert!(
            hint.ends_with(&crate::testutil::native_str("/home/u/app")),
            "{hint}"
        );
        assert!(!hint.contains("add <text>"), "不要再让人重新 add：{hint}");
    }

    #[test]
    fn project_header_requires_absolute_path() {
        let app = crate::testutil::native_str("/home/u/app");
        assert!(has_project_header(&format!(
            "<!-- crew:project {app} -->\n\nbody\n"
        )));
        assert!(!has_project_header("body only\n"));
        assert!(!has_project_header("<!-- crew:project relative/path -->\n"));
        assert!(!has_project_header("<!-- crew:project /home/u/app\n"));
        assert!(has_project_header(&format!("<!-- crew:project {app} -->")));
    }
}
