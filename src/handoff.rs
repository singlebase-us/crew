//! 按项目的交接文件：提取 `## 交接` 段、识别清除写法、轮转旧版本。
//!
//! 文件第一行写 `<!-- crew:project <绝对路径> -->`。文件名用的是规范化的
//! project-key，不同路径可能撞 key；读取时校验这个头部，路径对不上就拒绝注入（Q1）。

use crate::error::{Error, Result};
use crate::infra::fsutil::{self, StaffLock};
use crate::infra::home::{CrewHome, StaffName, StaffPaths};
use crate::infra::project::Project;
use crate::infra::secrets;
use std::path::{Path, PathBuf};

/// 交接正文的上限（Q3、T1.6）。
pub const MAX_CHARS: usize = 8000;
const HEADER_PREFIX: &str = "<!-- crew:project ";
const HEADER_SUFFIX: &str = " -->";
/// 交接节的标题（`## 交接`）。
pub const SECTION_TITLE: &str = "交接";

/// 已经通过长度与凭据检查、准备写入的交接。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prepared {
    body: String,
    clear: bool,
}

impl Prepared {
    pub fn is_clear(&self) -> bool {
        self.clear
    }

    pub fn body(&self) -> &str {
        &self.body
    }

    pub fn chars(&self) -> usize {
        self.body.chars().count()
    }
}

/// 一次写入的结果，供 CLI 输出与 `--json` 使用。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    /// 新交接路径；清除时为 `None`。
    pub path: Option<PathBuf>,
    /// 轮转出来的上一版路径；没有旧文件（未轮转）时为 `None`。
    pub prev: Option<PathBuf>,
    pub written: bool,
    pub cleared: bool,
    pub rotated: bool,
    pub chars: usize,
}

/// 已读取并校验过项目路径的交接。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handoff {
    pub project_root: PathBuf,
    pub body: String,
}

/// 从来源文本提取交接正文：有 `## 交接` 节时只取该节，完全没有二级标题时取整份文本。
/// 代码围栏里的标题不参与分段。出现任何二级标题却没有 `## 交接` 节时拒绝：
/// 这通常是把整份报告误当成交接，直接取全文会把结论、记忆候选等无关内容写进去。
pub fn extract_section(text: &str) -> Result<String> {
    let lines: Vec<&str> = text.lines().collect();
    let outside = lines_outside_fences(&lines);
    let mut saw_level_two = false;
    let mut start = None;
    for (index, (line, is_outside)) in outside.iter().enumerate() {
        if !*is_outside {
            continue;
        }
        let Some((level, title)) = heading(line) else {
            continue;
        };
        if level != 2 {
            continue;
        }
        saw_level_two = true;
        if title == SECTION_TITLE {
            start = Some(index);
            break;
        }
    }
    let Some(start) = start else {
        if saw_level_two {
            return Err(Error::invalid(
                "source text has ## headings but no handoff section",
                "check the member protocol for the handoff section heading and the clear marker",
            ));
        }
        return Ok(text.trim().to_owned());
    };

    let mut body = Vec::new();
    for (line, is_outside) in &outside[start + 1..] {
        if *is_outside && heading(line).is_some_and(|(level, _)| level <= 2) {
            break;
        }
        body.push(*line);
    }
    Ok(body.join("\n").trim().to_owned())
}

/// 文本里有没有代码围栏之外的 `## 交接` 节。
pub fn has_section(text: &str) -> bool {
    let lines: Vec<&str> = text.lines().collect();
    lines_outside_fences(&lines)
        .iter()
        .any(|(line, outside)| *outside && heading(line) == Some((2, SECTION_TITLE)))
}

/// 交接里提到分支的关键字（解析用）：`分支 \`x\``、`分支：x`、`branch \`x\``、`branch: x`。
const BRANCH_KEYWORD: &str = "分支";

/// 交接正文里提到的分支名，按出现顺序去重。只认关键字后紧跟的反引号名字，或冒号之后的名字
/// （中文关键字后空格也行）；`分支已合并`、`branch -d` 这类不算，宁可漏报，不要误报。
pub fn mentioned_branches(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for (keyword, bare_after_space) in [(BRANCH_KEYWORD, true), ("branch", false)] {
        let mut rest = text;
        while let Some(pos) = rest.find(keyword) {
            let before = &rest[..pos];
            rest = &rest[pos + keyword.len()..];
            // 英文关键字要是独立的词：`subbranch`、`branches` 不算。
            if !bare_after_space
                && (before
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_ascii_alphanumeric())
                    || rest.starts_with(|c: char| c.is_ascii_alphanumeric()))
            {
                continue;
            }
            if let Some(name) = branch_after(rest, bare_after_space)
                && !found.contains(&name)
            {
                found.push(name);
            }
        }
    }
    found
}

fn branch_after(rest: &str, bare_after_space: bool) -> Option<String> {
    let trimmed = rest.trim_start_matches([' ', '\t']);
    let spaced = trimmed.len() != rest.len();
    let (after_colon, colon) = match trimmed
        .strip_prefix(':')
        .or_else(|| trimmed.strip_prefix('\u{ff1a}'))
    {
        Some(after) => (after.trim_start_matches([' ', '\t']), true),
        None => (trimmed, false),
    };
    let name = if let Some(quoted) = after_colon.strip_prefix('`') {
        quoted.split('`').next().filter(|_| quoted.contains('`'))?
    } else if colon || (bare_after_space && spaced) {
        let end = after_colon
            .find(|c: char| !is_ref_char(c))
            .unwrap_or(after_colon.len());
        &after_colon[..end]
    } else {
        return None;
    };
    let name = name.trim_end_matches(['.', '/']);
    let ok = !name.is_empty()
        && name.chars().all(is_ref_char)
        && name.chars().any(|c| c.is_ascii_alphabetic())
        && !name.starts_with(['-', '/', '.'])
        && !name.contains("..");
    ok.then(|| name.to_owned())
}

fn is_ref_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/')
}

/// 交接文件头部行里的项目根（`<!-- crew:project <绝对路径> -->`）；没有或不是绝对路径返回 `None`。
pub fn header_root(text: &str) -> Option<PathBuf> {
    let first = text.lines().next()?.trim_end_matches('\r');
    let path = first
        .strip_prefix(HEADER_PREFIX)?
        .strip_suffix(HEADER_SUFFIX)?
        .trim();
    (!path.is_empty() && Path::new(path).is_absolute()).then(|| PathBuf::from(path))
}

/// `- 无`、`- 无。`、`- （无）`、`- none` 等写法表示清除；`无法复现…` 不是。
pub fn is_clear(text: &str) -> bool {
    let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    let Some(line) = lines.next() else {
        return true;
    };
    lines.next().is_none() && is_empty_marker(line)
}

/// 校验来源文本。不写文件，便于 CLI 在拿锁前先做一次快速拒绝。
pub fn prepare(source: &str) -> Result<Prepared> {
    let body = extract_section(source)?;
    if is_clear(&body) {
        return Ok(Prepared {
            body: String::new(),
            clear: true,
        });
    }
    let chars = body.chars().count();
    if chars > MAX_CHARS {
        return Err(Error::invalid(
            format!("handoff notes are {chars} characters, over the limit of {MAX_CHARS}"),
            "rewrite it shorter; keep only what the next staff member needs right away, details belong in project docs",
        ));
    }
    secrets::check(&body, "handoff notes")?;
    Ok(Prepared { body, clear: false })
}

/// 写入交接：先拿该员工的 `StaffLock`，锁内读旧文件、校验、轮转、原子写，返回前释放锁。
/// CLI、MCP、serve 都走这里，外壳里不拿锁（`arch_tests` 检查）。
///
/// 有旧文件时先把它原子复制成 `.prev.md`，再原子替换当前文件：任何一步失败，
/// 当前文件都保持原样（最坏情况只是 `.prev.md` 已经更新成当前内容的副本）。
/// 清除写法只把当前文件改名为 `.prev.md`，rename 本身是原子的。
pub fn save(
    home: &CrewHome,
    staff: &StaffName,
    project: &Project,
    source: &str,
) -> Result<Written> {
    let lock = StaffLock::acquire(home, staff)?;
    save_locked(&home.staff(staff), &lock, project, source)
}

/// 同 [`save`]，但拿锁后先核对当前交接文件的版本号（[`crate::infra::version`]）：与 `expected`
/// 不同就返回 `Conflict`，什么都不写。新建交接时传 [`crate::infra::version::ABSENT`]。
pub fn save_if(
    home: &CrewHome,
    staff: &StaffName,
    project: &Project,
    source: &str,
    expected: &str,
) -> Result<Written> {
    let lock = StaffLock::acquire(home, staff)?;
    save_if_locked(&home.staff(staff), &lock, project, source, expected)
}

/// [`save`] 的锁内部分。`lock` 在类型上强制调用方已持锁，并核对是同一个员工。
fn save_locked(
    paths: &StaffPaths,
    lock: &StaffLock,
    project: &Project,
    source: &str,
) -> Result<Written> {
    save_with(paths, lock, project, source, fsutil::write_atomic)
}

fn save_if_locked(
    paths: &StaffPaths,
    lock: &StaffLock,
    project: &Project,
    source: &str,
    expected: &str,
) -> Result<Written> {
    check_lock(paths, lock)?;
    crate::infra::version::check(&paths.handoff(project.key())?, expected, "handoff")?;
    save_locked(paths, lock, project, source)
}

fn check_lock(paths: &StaffPaths, lock: &StaffLock) -> Result<()> {
    if lock.path() != paths.lock_file() {
        return Err(Error::usage(
            format!(
                "writing the handoff for staff {} while holding a different lock {}",
                paths.name(),
                lock.path().display()
            ),
            "this is an internal crew error: acquire StaffLock for the same staff, then write the handoff",
        ));
    }
    Ok(())
}

/// `write` 是原子写函数；测试注入失败用，生产代码固定传 `fsutil::write_atomic`。
fn save_with(
    paths: &StaffPaths,
    lock: &StaffLock,
    project: &Project,
    source: &str,
    mut write: impl FnMut(&Path, &[u8]) -> Result<()>,
) -> Result<Written> {
    check_lock(paths, lock)?;
    let prepared = prepare(source)?;
    let current = paths.handoff(project.key())?;
    let prev = paths.handoff_prev(project.key())?;
    let old = read_existing(&current, project.root())?;

    if prepared.clear {
        let rotated = old.is_some();
        if rotated {
            fsutil::rename(&current, &prev)?;
        }
        return Ok(Written {
            path: None,
            prev: rotated.then_some(prev),
            written: false,
            cleared: true,
            rotated,
            chars: 0,
        });
    }

    fsutil::create_dir_all(&paths.handoffs_dir())?;
    let rotated = old.is_some();
    if let Some(old) = &old {
        write(&prev, old.as_bytes())?;
    }
    let text = render(&normalize_root(project.root()), &prepared.body);
    write(&current, text.as_bytes())?;
    Ok(Written {
        path: Some(current),
        prev: rotated.then_some(prev),
        written: true,
        cleared: false,
        rotated,
        chars: prepared.chars(),
    })
}

/// 当前项目交接文件的原文（含头部行），供只读展示；不存在返回 `None`。
/// 头部校验与注入相同：key 撞车时文件可能属于另一个项目，不能当成本项目的交接给人看。
pub fn read_raw(paths: &StaffPaths, project: &Project) -> Result<Option<String>> {
    let path = paths.handoff(project.key())?;
    read_existing(&path, project.root())
}

/// 读出现有交接的原文；不存在返回 `None`。key 撞车时现有文件可能属于另一个路径，
/// 所以同样校验头部，避免把别人的交接轮转成 `.prev.md` 后覆盖掉。
fn read_existing(path: &Path, project_root: &Path) -> Result<Option<String>> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(Error::io(
                "read",
                path,
                e,
                "check the handoff file exists and is readable, or move it away by hand first",
            ));
        }
    };
    parse(&text, project_root).map_err(|e| e.context(path.display()))?;
    Ok(Some(text))
}

/// 读取并校验交接；文件不存在返回 `None`。路径与头部不一致时拒绝注入（Q1）。
pub fn load(paths: &StaffPaths, project: &Project) -> Result<Option<Handoff>> {
    let path = paths.handoff(project.key())?;
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(Error::io(
                "read",
                &path,
                e,
                "check the handoff file exists and is readable, or write it again with crew handoff",
            ));
        }
    };
    parse(&text, project.root())
        .map(Some)
        .map_err(|e| e.context(path.display()))
}

/// 解析带头部路径的交接文本。
pub fn parse(text: &str, expected_root: &Path) -> Result<Handoff> {
    let (header, rest) = text.split_once('\n').unwrap_or((text, ""));
    let header = header.trim_end_matches('\r');
    let stored = header
        .strip_prefix(HEADER_PREFIX)
        .and_then(|value| value.strip_suffix(HEADER_SUFFIX))
        .ok_or_else(|| {
            Error::refused(
                format!(
                    "handoff file is missing the project path header (write {HEADER_PREFIX}<absolute path>{HEADER_SUFFIX} on the first line)"
                ),
                "write it again with crew handoff, or add the project's absolute path to the first line by hand",
            )
        })?;
    let stored_root = normalize_root(Path::new(stored.trim()));
    let expected_root = normalize_root(expected_root);
    if !crate::infra::project::same_path(&stored_root, &expected_root) {
        return Err(Error::refused(
            format!(
                "handoff file belongs to project {}, which has the same key as the current project {}; refusing to inject",
                stored_root.display(),
                expected_root.display()
            ),
            "handoff file names come from the project key; when keys collide, rename or remove that file by hand, then write the handoff again",
        ));
    }
    Ok(Handoff {
        project_root: stored_root,
        body: rest.trim().to_owned(),
    })
}

fn render(project_root: &Path, body: &str) -> String {
    format!(
        "{HEADER_PREFIX}{}{HEADER_SUFFIX}\n\n{}\n",
        project_root.display(),
        body.trim()
    )
}

fn normalize_root(path: &Path) -> PathBuf {
    let resolved = std::fs::canonicalize(path)
        .unwrap_or_else(|_| std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()));
    crate::infra::project::native_root(&resolved)
}

fn is_empty_marker(line: &str) -> bool {
    matches!(
        line,
        "- 无" | "- 无。" | "- （无）" | "无" | "无。" | "（无）"
    ) || line.eq_ignore_ascii_case("- none")
        || line.eq_ignore_ascii_case("none")
}

fn heading(line: &str) -> Option<(usize, &str)> {
    let trimmed = line.trim_end();
    let level = trimmed.chars().take_while(|c| *c == '#').count();
    if level == 0 {
        return None;
    }
    let rest = &trimmed[level..];
    if !rest.starts_with([' ', '\t']) {
        return None;
    }
    Some((level, rest.trim()))
}

fn lines_outside_fences<'a>(lines: &[&'a str]) -> Vec<(&'a str, bool)> {
    let mut out = Vec::with_capacity(lines.len());
    let mut fence: Option<char> = None;
    for &line in lines {
        if let Some(marker) = fence_marker(line) {
            fence = match fence {
                None => Some(marker),
                Some(open) if open == marker => None,
                other => other,
            };
            out.push((line, false));
            continue;
        }
        out.push((line, fence.is_none()));
    }
    out
}

fn fence_marker(line: &str) -> Option<char> {
    let stripped = line.trim_start();
    if stripped.starts_with("```") {
        Some('`')
    } else if stripped.starts_with("~~~") {
        Some('~')
    } else {
        None
    }
}

#[cfg(test)]
mod tests;
