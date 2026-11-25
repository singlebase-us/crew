//! 按项目的交接文件：提取 `## 交接` 段、识别清除写法、轮转旧版本。
//!
//! 文件第一行写 `<!-- crew:project <绝对路径> -->`。文件名用的是规范化的
//! project-key，不同路径可能撞 key；读取时校验这个头部，路径对不上就拒绝注入（Q1）。

use crate::error::{Error, Result};
use crate::infra::fsutil::{self, StaffLock};
use crate::infra::home::StaffPaths;
use crate::infra::project::Project;
use crate::infra::secrets;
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
                "来源文本含 ## 标题，但没有「## 交接」节",
                "补一个 ## 交接 节；没有交接内容时写 `## 交接` 加 `- 无` 表示清除",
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
            format!("交接笔记 {chars} 字，超过上限 {MAX_CHARS} 字"),
            "精简后重写；交接只保留接手人立刻需要的信息，细节留在项目文档里",
        ));
    }
    secrets::check(&body, "交接笔记")?;
    Ok(Prepared { body, clear: false })
}

/// 写入交接。必须持有该员工的锁（`lock` 只用来在类型上强制这一点，并核对是同一个员工）。
///
/// 有旧文件时先把它原子复制成 `.prev.md`，再原子替换当前文件：任何一步失败，
/// 当前文件都保持原样（最坏情况只是 `.prev.md` 已经更新成当前内容的副本）。
/// 清除写法只把当前文件改名为 `.prev.md`，rename 本身是原子的。
pub fn save(
    paths: &StaffPaths,
    lock: &StaffLock,
    project: &Project,
    source: &str,
) -> Result<Written> {
    save_with(paths, lock, project, source, fsutil::write_atomic)
}

/// 同 [`save`]，但先在锁内核对当前交接文件的版本号（[`crate::infra::version`]）：与 `expected`
/// 不同就返回 `Conflict`，什么都不写。新建交接时传 [`crate::infra::version::ABSENT`]。
pub fn save_if(
    paths: &StaffPaths,
    lock: &StaffLock,
    project: &Project,
    source: &str,
    expected: &str,
) -> Result<Written> {
    check_lock(paths, lock)?;
    crate::infra::version::check(&paths.handoff(project.key())?, expected, "交接")?;
    save(paths, lock, project, source)
}

fn check_lock(paths: &StaffPaths, lock: &StaffLock) -> Result<()> {
    if lock.path() != paths.lock_file() {
        return Err(Error::usage(
            format!(
                "写员工 {} 的交接时持有的是另一把锁 {}",
                paths.name(),
                lock.path().display()
            ),
            "这是 crew 的内部错误：先对同一个员工 StaffLock::acquire 再写交接",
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
                "读取",
                path,
                e,
                "检查交接文件是否存在且可读，或先手工移走它",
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
                "读取",
                &path,
                e,
                "检查交接文件是否存在且可读，或重新用 crew handoff 写入",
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
                format!("交接文件缺少项目路径头部（应在第一行写 {HEADER_PREFIX}<绝对路径>{HEADER_SUFFIX}）"),
                "重新用 crew handoff 写入，或手工在第一行补上项目绝对路径",
            )
        })?;
    let stored_root = normalize_root(Path::new(stored.trim()));
    let expected_root = normalize_root(expected_root);
    if !crate::infra::project::same_path(&stored_root, &expected_root) {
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
mod tests {
    use super::*;
    use crate::infra::home::{CrewHome, StaffName};

    #[test]
    fn extracts_section() {
        let text =
            "# 报告\n\n## 结论\n好\n\n## 交接\n做完 A。\n\n### 细节\n- x\n\n## 记忆候选\n- 无\n";
        assert_eq!(extract_section(text).unwrap(), "做完 A。\n\n### 细节\n- x");

        let text = "```md\n## 交接\n假的\n```\n## 交接\n真的\n```md\n## 结论\n# 代码里的标题\n```\n尾部。\n## 记忆候选\n- 无\n";
        assert_eq!(
            extract_section(text).unwrap(),
            "真的\n```md\n## 结论\n# 代码里的标题\n```\n尾部。"
        );

        assert_eq!(extract_section("没有该节\n").unwrap(), "没有该节");
    }

    #[test]
    fn headings_without_handoff_section_refused() {
        for text in [
            "# 报告\n\n## 结论\n好\n",
            "## 记忆候选\n- 无\n",
            "## 交接以外的节\n内容\n",
        ] {
            let err = extract_section(text).unwrap_err();
            assert_eq!(err.kind(), crate::ErrorKind::Invalid);
            assert!(err.hint().contains("交接"), "{}", err.hint());
        }
    }

    #[test]
    fn plain_text_without_level_two_headings_is_whole_handoff() {
        assert_eq!(
            extract_section("第一行\n### 只是三级标题\n第二行\n").unwrap(),
            "第一行\n### 只是三级标题\n第二行"
        );
        assert_eq!(
            extract_section("```md\n## 交接\n假的\n```\n纯文本\n").unwrap(),
            "```md\n## 交接\n假的\n```\n纯文本"
        );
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

    /// 临时数据目录 + 已存在的员工目录 + 该员工的锁 + 一个真实存在的项目目录。
    struct Fixture {
        _tmp: tempfile::TempDir,
        home: CrewHome,
        paths: StaffPaths,
        lock: StaffLock,
        project: Project,
    }

    fn fixture() -> Fixture {
        let tmp = tempfile::tempdir().unwrap();
        let home = CrewHome::at(tmp.path().canonicalize().unwrap()).unwrap();
        let staff = StaffName::parse("fe-dev").unwrap();
        let paths = home.staff(&staff);
        fsutil::create_dir_all(paths.dir()).unwrap();
        let lock = StaffLock::acquire(&home, &staff).unwrap();
        let root = home.root().join("proj");
        std::fs::create_dir_all(&root).unwrap();
        let project = Project::new(&root, &root);
        Fixture {
            _tmp: tmp,
            home,
            paths,
            lock,
            project,
        }
    }

    fn dir_entries(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn key_collision_refuses() {
        let f = fixture();
        fsutil::create_dir_all(&f.paths.handoffs_dir()).unwrap();
        let current = f.paths.handoff(f.project.key()).unwrap();
        let other = crate::testutil::native("/home/u/other-project");
        let text = render(&other, "旧的交接。");
        fsutil::write_atomic(&current, text.as_bytes()).unwrap();

        let err = load(&f.paths, &f.project).unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Refused);
        assert!(err.hint().contains("撞 key"), "{}", err.hint());
        assert!(err.message().contains(&other.display().to_string()));
        assert!(
            err.message()
                .contains(&f.project.root().display().to_string())
        );

        // 写入也要拒绝，不能把另一个项目的交接轮转后覆盖掉。
        let err = save(&f.paths, &f.lock, &f.project, "新的交接。").unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Refused);
        assert_eq!(std::fs::read_to_string(&current).unwrap(), text);
        assert!(!f.paths.handoff_prev(f.project.key()).unwrap().exists());
    }

    #[test]
    fn save_writes_header_and_rotates_prev() {
        let f = fixture();
        let key = f.project.key();

        let first = save(&f.paths, &f.lock, &f.project, "## 交接\n第一版。\n").unwrap();
        assert!(first.written && !first.rotated);
        assert_eq!(first.prev, None);
        let text = std::fs::read_to_string(first.path.as_ref().unwrap()).unwrap();
        assert_eq!(
            text,
            format!(
                "<!-- crew:project {} -->\n\n第一版。\n",
                f.project.root().display()
            )
        );

        let second = save(&f.paths, &f.lock, &f.project, "## 交接\n第二版。\n").unwrap();
        assert!(second.written && second.rotated);
        assert_eq!(
            std::fs::read_to_string(second.prev.as_ref().unwrap()).unwrap(),
            text
        );
        let loaded = load(&f.paths, &f.project).unwrap().unwrap();
        assert_eq!(loaded.body, "第二版。");
        let second_text = std::fs::read_to_string(f.paths.handoff(key).unwrap()).unwrap();

        let cleared = save(&f.paths, &f.lock, &f.project, "## 交接\n- 无\n").unwrap();
        assert!(cleared.cleared && cleared.rotated && !cleared.written);
        assert!(!f.paths.handoff(key).unwrap().exists());
        assert_eq!(
            std::fs::read_to_string(cleared.prev.as_ref().unwrap()).unwrap(),
            second_text
        );
        assert!(load(&f.paths, &f.project).unwrap().is_none());
        assert_eq!(
            dir_entries(&f.paths.handoffs_dir()),
            [format!("{key}.prev.md")]
        );
    }

    #[test]
    fn failed_write_keeps_current_handoff() {
        let f = fixture();
        let current = f.paths.handoff(f.project.key()).unwrap();
        let prev = f.paths.handoff_prev(f.project.key()).unwrap();
        save(&f.paths, &f.lock, &f.project, "第一版。").unwrap();
        let original = std::fs::read_to_string(&current).unwrap();

        // 第二步（替换当前文件）失败：旧实现先 rename 当前文件，这时当前文件会消失。
        let err = save_with(
            &f.paths,
            &f.lock,
            &f.project,
            "第二版。",
            |path, bytes| {
                if path == current {
                    Err(Error::io(
                        "替换",
                        path,
                        std::io::Error::from(std::io::ErrorKind::StorageFull),
                        "测试注入",
                    ))
                } else {
                    fsutil::write_atomic(path, bytes)
                }
            },
        )
        .unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Io);
        assert_eq!(std::fs::read_to_string(&current).unwrap(), original);
        assert_eq!(std::fs::read_to_string(&prev).unwrap(), original);
        assert_eq!(
            load(&f.paths, &f.project).unwrap().unwrap().body,
            "第一版。"
        );

        // 第一步（复制 .prev.md）失败：两个文件都不变。
        std::fs::remove_file(&prev).unwrap();
        let err = save_with(&f.paths, &f.lock, &f.project, "第三版。", |path, _| {
            Err(Error::io(
                "写入",
                path,
                std::io::Error::from(std::io::ErrorKind::StorageFull),
                "测试注入",
            ))
        })
        .unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Io);
        assert_eq!(std::fs::read_to_string(&current).unwrap(), original);
        assert!(!prev.exists());
    }

    #[cfg(unix)]
    #[test]
    fn readonly_handoffs_dir_keeps_current_handoff() {
        use std::os::unix::fs::PermissionsExt;
        let f = fixture();
        let current = f.paths.handoff(f.project.key()).unwrap();
        save(&f.paths, &f.lock, &f.project, "第一版。").unwrap();
        let original = std::fs::read_to_string(&current).unwrap();
        let dir = f.paths.handoffs_dir();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();

        // root 不受目录权限约束，构造不出失败场景。
        let probe = dir.join("probe");
        let enforced = std::fs::File::create(&probe).is_err();
        let _ = std::fs::remove_file(&probe);
        let result = save(&f.paths, &f.lock, &f.project, "第二版。");
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();

        assert!(enforced, "当前用户能写只读目录（root？），无法验证失败路径");
        assert_eq!(result.unwrap_err().kind(), crate::ErrorKind::Io);
        assert_eq!(std::fs::read_to_string(&current).unwrap(), original);
        assert_eq!(dir_entries(&dir), [format!("{}.md", f.project.key())]);
    }

    #[test]
    fn save_requires_lock_of_same_staff() {
        let f = fixture();
        let other = StaffName::parse("other").unwrap();
        fsutil::create_dir_all(f.home.staff(&other).dir()).unwrap();
        let other_lock = StaffLock::acquire(&f.home, &other).unwrap();
        let err = save(&f.paths, &other_lock, &f.project, "内容。").unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Usage);
        assert!(!f.paths.handoffs_dir().exists());
    }

    #[test]
    fn over_8000_refused_without_writing() {
        let f = fixture();
        let body = "字".repeat(MAX_CHARS + 1);
        let err = save(&f.paths, &f.lock, &f.project, &body).unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Invalid);
        assert!(err.message().contains("8001"), "{}", err.message());
        assert!(!f.paths.handoff(f.project.key()).unwrap().exists());
    }

    #[test]
    fn save_if_checks_version_under_lock() {
        let f = fixture();
        let current = f.paths.handoff(f.project.key()).unwrap();
        save_if(
            &f.paths,
            &f.lock,
            &f.project,
            "第一版。",
            crate::infra::version::ABSENT,
        )
        .unwrap();
        let first = std::fs::read(&current).unwrap();

        let err = save_if(
            &f.paths,
            &f.lock,
            &f.project,
            "第二版。",
            crate::infra::version::ABSENT,
        )
        .unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Conflict);
        assert_eq!(std::fs::read(&current).unwrap(), first);
        assert!(!f.paths.handoff_prev(f.project.key()).unwrap().exists());

        let v1 = crate::infra::version::of_bytes(&first);
        let written = save_if(&f.paths, &f.lock, &f.project, "第二版。", &v1).unwrap();
        assert!(written.rotated);
    }
}
