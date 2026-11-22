//! 按项目的交接文件：提取 `## 交接` 段、识别清除写法、轮转旧版本。
//!
//! 文件第一行写 `<!-- crew:project <绝对路径> -->`。文件名用的是规范化的
//! project-key，不同路径可能撞 key；读取时校验这个头部，路径对不上就拒绝注入（Q1）。

use crate::error::{Error, Result};
use crate::fsutil;
use crate::home::StaffPaths;
use crate::secrets;
use std::path::{Path, PathBuf};

/// 交接正文的上限（Q3、T1.6）。
pub const MAX_CHARS: usize = 8000;
const HEADER_PREFIX: &str = "<!-- crew:project ";
const HEADER_SUFFIX: &str = " -->";
const SECTION_TITLE: &str = "交接";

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
    /// 轮转出来的上一版路径；没有旧文件且是清除操作时为 `None`。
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

/// 从来源文本提取交接正文：有 `## 交接` 节时只取该节，否则取整份文本。
/// 代码围栏里的标题不参与分段。
pub fn extract_section(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let outside = lines_outside_fences(&lines);
    let Some(start) = outside.iter().position(|(line, is_outside)| {
        *is_outside
            && heading(line).is_some_and(|(level, title)| level == 2 && title == SECTION_TITLE)
    }) else {
        return text.trim().to_owned();
    };

    let mut body = Vec::new();
    for (line, is_outside) in &outside[start + 1..] {
        if *is_outside && heading(line).is_some_and(|(level, _)| level <= 2) {
            break;
        }
        body.push(*line);
    }
    body.join("\n").trim().to_owned()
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
    let body = extract_section(source);
    if is_clear(&body) {
        return Ok(Prepared {
            body: String::new(),
            clear: true,
        });
    }
    let chars = body.chars().count();
    if chars > MAX_CHARS {
        return Err(Error::invalid(
            format!("交接笔记 {chars} 字，超过上限 {MAX_CHARS} 字"),
            "精简后重写；交接只保留接手人立刻需要的信息，细节留在项目文档里",
        ));
    }
    secrets::check(&body, "交接笔记")?;
    Ok(Prepared { body, clear: false })
}

/// 写入交接。调用方必须先持有该员工的 [`crate::fsutil::StaffLock`]。
///
/// 写新内容前把现有文件改名为 `.prev.md`；清除写法则只轮转、不写新文件。
pub fn save(
    paths: &StaffPaths,
    project_key: &str,
    project_root: &Path,
    source: &str,
) -> Result<Written> {
    let prepared = prepare(source)?;
    let current = paths.handoff(project_key)?;
    let prev = paths.handoff_prev(project_key)?;
    ensure_existing_owner(&current, project_root)?;

    if prepared.clear {
        let rotated = current.is_file();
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
    let rotated = current.is_file();
    if rotated {
        fsutil::rename(&current, &prev)?;
    }
    let root = normalize_root(project_root);
    let text = render(&root, &prepared.body);
    fsutil::write_atomic(&current, text.as_bytes())?;
    Ok(Written {
        path: Some(current),
        prev: Some(prev),
        written: true,
        cleared: false,
        rotated,
        chars: prepared.chars(),
    })
}

/// key 撞车时，现有文件可能属于另一个路径。写入前同样校验头部，
/// 避免把别人的交接轮转成 `.prev.md` 后覆盖掉。
fn ensure_existing_owner(path: &Path, project_root: &Path) -> Result<()> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => {
            return Err(Error::io(
                "读取",
                path,
                e,
                "检查交接文件是否存在且可读，或先手工移走它",
            ));
        }
    };
    parse(&text, project_root)
        .map(|_| ())
        .map_err(|e| e.context(path.display()))
}

/// 读取并校验交接；文件不存在返回 `None`。路径与头部不一致时拒绝注入（Q1）。
pub fn load(paths: &StaffPaths, project_key: &str, project_root: &Path) -> Result<Option<Handoff>> {
    let path = paths.handoff(project_key)?;
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(Error::io(
                "读取",
                &path,
                e,
                "检查交接文件是否存在且可读，或重新用 crew handoff 写入",
            ));
        }
    };
    parse(&text, project_root)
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
                format!("交接文件缺少项目路径头部（应在第一行写 {HEADER_PREFIX}<绝对路径>{HEADER_SUFFIX}）"),
                "重新用 crew handoff 写入，或手工在第一行补上项目绝对路径",
            )
        })?;
    let stored_root = normalize_root(Path::new(stored.trim()));
    let expected_root = normalize_root(expected_root);
    if stored_root != expected_root {
        return Err(Error::refused(
            format!(
                "交接文件属于项目 {}，与当前项目 {} 的 key 相同；拒绝注入",
                stored_root.display(),
                expected_root.display()
            ),
            "交接文件名按 project-key 生成，撞 key 时先手工改名或删除该文件，再重新写入交接",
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
    std::fs::canonicalize(path)
        .unwrap_or_else(|_| std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()))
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
mod tests {
    use super::*;
    use crate::home::{CrewHome, StaffName};

    #[test]
    fn extracts_section() {
        let text =
            "# 报告\n\n## 结论\n好\n\n## 交接\n做完 A。\n\n### 细节\n- x\n\n## 记忆候选\n- 无\n";
        assert_eq!(extract_section(text), "做完 A。\n\n### 细节\n- x");

        let text = "```md\n## 交接\n假的\n```\n## 交接\n真的\n```md\n## 结论\n# 代码里的标题\n```\n尾部。\n## 记忆候选\n- 无\n";
        assert_eq!(
            extract_section(text),
            "真的\n```md\n## 结论\n# 代码里的标题\n```\n尾部。"
        );

        assert_eq!(extract_section("没有该节\n"), "没有该节");
    }

    #[test]
    fn clear_forms() {
        for marker in [
            "- 无",
            "- 无。",
            "- （无）",
            "- none",
            "- None",
            "无",
            "无。",
            "（无）",
            "none",
            " \n\t",
        ] {
            assert!(is_clear(marker), "{marker:?} 应表示清除");
        }
        for line in [
            "无法复现 bug #12，需要日志。",
            "无交接，但 b.py 尚未测试。",
            "无需额外操作；但 b.py 尚未测试。",
            "无待办事项。",
            "- 暂无",
            "- (无)",
            "- 无\n- 还有一条",
        ] {
            assert!(!is_clear(line), "{line:?} 不应表示清除");
        }
    }

    #[test]
    fn key_collision_refuses() {
        let tmp = tempfile::tempdir().unwrap();
        let home = CrewHome::at(tmp.path()).unwrap();
        let paths = home.staff(&StaffName::parse("fe-dev").unwrap());
        fsutil::create_dir_all(&paths.handoffs_dir()).unwrap();
        let current = paths.handoff("home-u-proj").unwrap();
        let text = render(Path::new("/home/u/other-project"), "旧的交接。");
        fsutil::write_atomic(&current, text.as_bytes()).unwrap();

        let err = load(&paths, "home-u-proj", Path::new("/home/u/proj")).unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Refused);
        assert!(err.hint().contains("撞 key"), "{}", err.hint());
        assert!(err.message().contains("/home/u/other-project"));
        assert!(err.message().contains("/home/u/proj"));

        // 写入也要拒绝，不能把另一个项目的交接轮转后覆盖掉。
        let err = save(
            &paths,
            "home-u-proj",
            Path::new("/home/u/proj"),
            "新的交接。",
        )
        .unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Refused);
        assert_eq!(std::fs::read_to_string(&current).unwrap(), text);
        assert!(!paths.handoff_prev("home-u-proj").unwrap().exists());
    }

    #[test]
    fn save_writes_header_and_rotates_prev() {
        let tmp = tempfile::tempdir().unwrap();
        let home = CrewHome::at(tmp.path()).unwrap();
        let paths = home.staff(&StaffName::parse("fe-dev").unwrap());
        fsutil::create_dir_all(paths.dir()).unwrap();
        let root = tmp.path().join("proj");
        std::fs::create_dir_all(&root).unwrap();
        let root = normalize_root(&root);

        let first = save(&paths, "key", &root, "## 交接\n第一版。\n").unwrap();
        assert!(first.written);
        assert!(!first.rotated);
        let text = std::fs::read_to_string(first.path.as_ref().unwrap()).unwrap();
        assert_eq!(
            text.lines().next().unwrap(),
            format!("<!-- crew:project {} -->", root.display())
        );

        let second = save(&paths, "key", &root, "## 交接\n第二版。\n").unwrap();
        assert!(second.written);
        assert!(second.rotated);
        assert_eq!(
            std::fs::read_to_string(second.prev.as_ref().unwrap()).unwrap(),
            text
        );
        let loaded = load(&paths, "key", &root).unwrap().unwrap();
        assert_eq!(loaded.body, "第二版。");

        let cleared = save(&paths, "key", &root, "## 交接\n- 无\n").unwrap();
        assert!(cleared.cleared && cleared.rotated && !cleared.written);
        assert!(!paths.handoff("key").unwrap().exists());
        assert_eq!(
            std::fs::read_to_string(cleared.prev.as_ref().unwrap()).unwrap(),
            std::fs::read_to_string(paths.handoff_prev("key").unwrap()).unwrap()
        );
        assert!(load(&paths, "key", &root).unwrap().is_none());
    }

    #[test]
    fn over_8000_refused_without_writing() {
        let tmp = tempfile::tempdir().unwrap();
        let home = CrewHome::at(tmp.path()).unwrap();
        let paths = home.staff(&StaffName::parse("fe-dev").unwrap());
        fsutil::create_dir_all(paths.dir()).unwrap();
        let root = tmp.path().join("proj");
        std::fs::create_dir_all(&root).unwrap();

        let body = "字".repeat(MAX_CHARS + 1);
        let err = save(&paths, "key", &root, &body).unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Invalid);
        assert!(err.message().contains("8001"), "{}", err.message());
        assert!(!paths.handoff("key").unwrap().exists());
    }
}
