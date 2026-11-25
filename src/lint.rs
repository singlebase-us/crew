//! 全量数据目录检查：把能发现的问题都收集起来，由 CLI 一次报完。
//!
//! 检查不修改任何文件；凭据只报文件和行号，不回显原文。

use crate::agent;
use crate::config::Config;
use crate::config::mcp::{self as mcpconf, ServerDef};
use crate::config::skills::{self, Resolver, SKILL_FILE, is_valid_skill_name};
use crate::error::{Error, Result};
use crate::infra::home::{CrewHome, StaffName, StaffPaths};
use crate::infra::secrets;
use crate::memory::{self, MAX_ENTRIES, Memory, TOTAL_MAX_CHARS};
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
    }
    Ok(hints)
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

    let forms: Vec<String> = memory
        .entries
        .iter()
        .map(|entry| normalize(&entry.text))
        .collect();
    for (i, a) in memory.entries.iter().enumerate() {
        for (j, b) in memory.entries.iter().enumerate().skip(i + 1) {
            let (x, y) = (&forms[i], &forms[j]);
            if x.is_empty() || y.is_empty() {
                continue;
            }
            let same = x == y;
            let (x_chars, y_chars) = (x.chars().count(), y.chars().count());
            let (shorter, longer) = if x_chars <= y_chars { (x, y) } else { (y, x) };
            // 包含关系不算重复，除非短的那条也有长的那条一半以上的字数：
            // 更短的多半只是提到同一个词，不是同一件事。
            let overlap = longer.contains(shorter.as_str())
                && shorter.chars().count() * 2 >= longer.chars().count();
            if !same && !overlap {
                continue;
            }
            let message = if same {
                format!(
                    "memory {} and {} have the same text after normalization",
                    a.id, b.id
                )
            } else if x_chars <= y_chars {
                format!("memory {} is contained in memory {}", a.id, b.id)
            } else {
                format!("memory {} is contained in memory {}", b.id, a.id)
            };
            out.push(Hint::new(
                address.clone(),
                message,
                format!("keep one of them and retire the rest with crew mem {staff} retire <id>"),
            ));
        }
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

    let quota = memory.quota();
    if !quota.over() {
        let percent = (quota.entries * 100 / MAX_ENTRIES).max(quota.chars * 100 / TOTAL_MAX_CHARS);
        if percent >= QUOTA_HINT_PERCENT {
            out.push(Hint::new(
                address,
                format!(
                    "memory uses {percent}% of the quota ({}/{} entries, {}/{} characters)",
                    quota.entries, MAX_ENTRIES, quota.chars, TOTAL_MAX_CHARS
                ),
                format!(
                    "retire entries that no longer change what you do; crew mem {staff} list --all shows them all"
                ),
            ));
        }
    }
}

/// 规范化：去掉空白和标点、按 Unicode 小写，用来判断两条记忆是不是在说同一件事。
fn normalize(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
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
            "找不到用户 home 目录，无法解析默认 skill 搜索路径",
            "设置 HOME 或 CREW_HOME 后重试",
        )
    })?;

    let dirs = home.staff_dir_names()?;
    let known: HashSet<String> = dirs.iter().cloned().collect();

    for dir in &dirs {
        let Ok(staff_name) = StaffName::parse(dir) else {
            findings.push(Finding::new(
                relative(home, &home.staff_root().join(dir)),
                format!("员工目录名 {dir:?} 不合法"),
                "目录名须匹配 ^[a-z][a-z0-9_-]{0,15}$，改目录名后同步 profile 的 name",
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
                "缺少 profile.toml",
                "运行 crew hire 新建员工，或手工补上 profile.toml",
            ));
            None
        }
        Err(e) => {
            findings.push(Finding::from_error(
                relative(home, &profile_path),
                &Error::io("读取", &profile_path, e, "检查文件权限"),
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
                format!("name = {:?} 与员工目录名 {dir:?} 不一致", profile.name),
                "把 profile.toml 的 name 改成目录名，或重命名员工目录；staff 命令按目录名定位",
            ));
        }
        if let Some(target) = &profile.reviews_to
            && !known.contains(target)
        {
            findings.push(Finding::new(
                relative(home, &profile_path),
                format!("reviews_to = {target:?} 指向不存在的员工"),
                "改成现有员工名，或删除 reviews_to；用 crew staff 查看现有员工",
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
                        format!("skill 绝对路径的目录名 {shown:?} 不合法"),
                        "目录名须匹配 ^[a-z0-9_][a-z0-9_-]{0,31}$；改目录名后同步 profile.toml 的 skills",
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
                findings.push(Finding::new(
                    relative(home, &profile_path),
                    format!("args 含适配层控制的参数 {name}"),
                    "从 profile.toml 的 args 里删掉它；模型用 model 字段，skill 用 skills 字段",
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
                &Error::io("读取目录", &dir, e, "检查员工 skills/ 的权限"),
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
                    &Error::io("读取目录", &dir, e, "检查员工 skills/ 的权限"),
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
                format!("私有 skill 目录名 {shown:?} 不合法"),
                "目录名须匹配 ^[a-z0-9_][a-z0-9_-]{0,31}$；改目录名后重新运行 crew lint",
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
            &Error::io("读取", path, e, "检查文件权限"),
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
                &Error::io("读取", &path, e, "检查文件权限"),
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
                &Error::io("读取目录", &dir, e, "检查交接目录的权限"),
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
                    &Error::io("读取目录", &dir, e, "检查交接目录的权限"),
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
                    &Error::io("读取", &path, e, "检查交接文件的权限"),
                ));
                continue;
            }
        };
        scan_credentials(home, &path, &text, findings);
        if !has_project_header(&text) {
            findings.push(Finding::new(
                relative(home, &path),
                "交接文件缺少项目路径头部",
                "第一行应为 <!-- crew:project <绝对路径> -->；重新用 crew handoff 写入",
            ));
        }
    }
}

fn scan_credentials(home: &CrewHome, path: &Path, text: &str, findings: &mut Vec<Finding>) {
    for hit in secrets::scan(text) {
        findings.push(Finding::new(
            relative(home, path),
            hit.describe(),
            "删除凭据后再写入；凭据只记录获取方式，不要写进 crew 的数据文件",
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

fn relative(home: &CrewHome, path: &Path) -> String {
    home.relative(path)
}

#[cfg(test)]
mod tests {
    use super::*;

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
