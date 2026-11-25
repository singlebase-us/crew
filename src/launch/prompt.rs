//! 上岗时现算的系统提示与首条消息（Q2 / Q3 / Q4）。
//!
//! 系统提示不落盘，只作为一个 argv 传给 agent，所以分段和总长都有上限；
//! 超限就拒绝启动并指出是哪一段，不截断——截断会悄悄丢信息。
//! 本模块是纯函数：文件读取（PROFILE.md、memory.toml、交接）由调用方完成。

use crate::error::{Error, Result};
use crate::handoff::Handoff;
use crate::infra::home::CrewHome;
use crate::infra::project::Project;
use crate::memory::Memory;
use chrono::NaiveDate;
use std::path::Path;

/// 内置成员规程模板；`<CREW_HOME>/protocol.md` 存在时整体替换它（Q2）。
pub const BUILTIN_PROTOCOL: &str = include_str!("../../prompts/protocol.md");

/// 规程模板里允许的占位符。
pub const PLACEHOLDERS: [&str; 6] = [
    "staff",
    "title",
    "instance",
    "project_root",
    "report_to",
    "crew",
];

/// 各段上限（按 Unicode 字符计，Q3）。
pub const PROTOCOL_MAX_CHARS: usize = 2000;
pub const PROFILE_MAX_CHARS: usize = 6000;
pub const MEMORY_MAX_CHARS: usize = 6000;
pub const HANDOFF_MAX_CHARS: usize = 8000;
pub const TOTAL_MAX_CHARS: usize = 24000;
/// 总字节上限：单个 argv 硬上限 128 KiB，给 hc 与其余参数留余量。
pub const TOTAL_MAX_BYTES: usize = 96 * 1024;
/// 首条消息内联任务全文的上限（Q4）；超过就只给路径。
pub const TASK_INLINE_MAX_CHARS: usize = 16000;

/// 前台交互模式下 `{report_to}` 的渲染值。规程模板可以被用户覆盖，没法删掉其中的
/// `hc send` 那一行，所以让它渲染成一眼看得出不能发送的文字，再由「本次会话」段说明。
pub const INTERACTIVE_REPORT_TO: &str = "<交互会话，没有回报地址>";

/// 前台交互模式的「本次会话」段：覆盖规程里“任务在首条消息里”和“回报”两条。
const INTERACTIVE_SESSION: &str = "这是用户在终端里直接打开的交互会话：没有首条任务消息，用户会在对话里给任务、提问题。\n\n- 规程里“任务在首条消息里”和“回报”两条不适用：结果、受阻和需要决定的事直接在对话里告诉用户，不执行 `hc send`。\n- 需要留交接时，按用户要求用 crew 的交接工具（MCP `crew_handoff_write`，或 `crew handoff`）保存。";

/// 规程模板变量。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vars<'a> {
    pub staff: &'a str,
    pub title: &'a str,
    pub instance: &'a str,
    pub project_root: &'a Path,
    pub report_to: &'a str,
    /// crew 二进制的绝对路径（`std::env::current_exe()`），不依赖 PATH 查找。
    pub crew: &'a Path,
}

/// 组装系统提示所需的全部输入。
#[derive(Debug, Clone)]
pub struct Input<'a> {
    /// 规程模板原文（[`load_protocol`] 的结果）。
    pub protocol: &'a str,
    pub vars: Vars<'a>,
    /// PROFILE.md 原文；员工没有档案时传空字符串。
    pub profile_md: &'a str,
    /// 全部记忆；按 `today` 与 `project` 过滤后只注入可注入的条目。
    pub memory: &'a Memory,
    pub today: NaiveDate,
    pub project: &'a Project,
    /// 已按项目校验过的交接（`handoff::load` 的结果）。
    pub handoff: Option<&'a Handoff>,
    /// 前台交互模式（`crew run` 不带 `--task`）：加「本次会话」段，`{report_to}` 渲染成
    /// [`INTERACTIVE_REPORT_TO`]，`vars.report_to` 被忽略。
    pub interactive: bool,
}

/// 读取规程模板：`<CREW_HOME>/protocol.md` 存在就用它，否则用内置模板。
pub fn load_protocol(home: &CrewHome) -> Result<String> {
    let path = home.protocol_md();
    match std::fs::read_to_string(&path) {
        Ok(text) => Ok(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BUILTIN_PROTOCOL.to_owned()),
        Err(e) => Err(Error::io(
            "读取",
            &path,
            e,
            "检查规程覆盖文件的权限，或删除它以使用内置规程",
        )),
    }
}

/// 模板里出现的未知占位符（形如 `{name}`，`name` 只含小写字母和下划线），按出现顺序去重。
/// lint 用它检查规程覆盖文件。
pub fn unknown_placeholders(template: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in placeholders(template) {
        if !PLACEHOLDERS.contains(&name) && !out.iter().any(|n| n == name) {
            out.push(name.to_owned());
        }
    }
    out
}

/// 组装系统提示。段顺序固定：成员规程 →（交互模式）本次会话 → 你的档案 → 你的记忆 →
/// 上次交接（没有就省略）。
pub fn system_prompt(input: &Input) -> Result<String> {
    let vars = if input.interactive {
        Vars {
            report_to: INTERACTIVE_REPORT_TO,
            ..input.vars.clone()
        }
    } else {
        input.vars.clone()
    };
    let protocol = demote_headings(&render(input.protocol, &vars)?);
    let profile = match input.profile_md.trim() {
        "" => "（暂无档案）".to_owned(),
        text => demote_headings(text),
    };
    let (memory, memory_chars) = memory_section(input);

    let mut sections = vec![Section::new(
        "成员规程",
        "## 成员规程".to_owned(),
        protocol,
        PROTOCOL_MAX_CHARS,
    )];
    if input.interactive {
        sections.push(Section::new(
            "本次会话",
            "## 本次会话".to_owned(),
            INTERACTIVE_SESSION.to_owned(),
            PROTOCOL_MAX_CHARS,
        ));
    }
    sections.extend([
        Section::new(
            "你的档案",
            "## 你的档案".to_owned(),
            profile,
            PROFILE_MAX_CHARS,
        ),
        Section::new(
            "你的记忆",
            "## 你的记忆".to_owned(),
            memory,
            MEMORY_MAX_CHARS,
        )
        .measured(memory_chars),
    ]);
    if let Some(handoff) = input.handoff {
        sections.push(Section::new(
            "上次交接",
            format!("## 上次交接（{}）", handoff.project_root.display()),
            demote_headings(handoff.body.trim()),
            HANDOFF_MAX_CHARS,
        ));
    }

    for section in &sections {
        let chars = section.chars;
        if chars > section.max {
            return Err(Error::refused(
                format!(
                    "系统提示的「{}」段有 {chars} 字，超过上限 {} 字，拒绝启动",
                    section.name, section.max
                ),
                section_hint(section.name, input),
            ));
        }
    }

    let text = sections
        .iter()
        .map(|s| format!("{}\n\n{}\n", s.title, s.body))
        .collect::<Vec<_>>()
        .join("\n");
    let sizes = sections
        .iter()
        .map(|s| format!("{} {} 字", s.name, s.chars))
        .collect::<Vec<_>>()
        .join("、");
    check_total(&text, &sizes)?;
    Ok(text)
}

/// 总长兜底。各段上限之和（22000 字）本身低于总上限，这道检查防的是以后调高分段上限、
/// 或标题与格式开销把总量推过 argv 余量的情况。
fn check_total(text: &str, sizes: &str) -> Result<()> {
    let chars = text.chars().count();
    if chars > TOTAL_MAX_CHARS || text.len() > TOTAL_MAX_BYTES {
        return Err(Error::refused(
            format!(
                "系统提示共 {chars} 字 / {} 字节，超过上限 {TOTAL_MAX_CHARS} 字 / {TOTAL_MAX_BYTES} 字节（{sizes}），拒绝启动",
                text.len()
            ),
            "精简最长的一段：PROFILE.md、记忆（crew mem <员工> retire）或交接",
        ));
    }
    Ok(())
}

/// 首条消息（Q4）：第一行固定是 `任务文件：<绝对路径>`，空一行后是任务全文；
/// 全文超过 16000 字时只给路径。固定的中文首行也避免正文以 `-`、`@` 开头被 agent 当成参数。
pub fn first_message(task_path: &Path, task_text: &str) -> Result<String> {
    let path = std::path::absolute(task_path)
        .map_err(|e| Error::io("解析路径", task_path, e, "改用任务文件的绝对路径"))?;
    let head = format!("任务文件：{}", path.display());
    let body = task_text.trim();
    let chars = body.chars().count();
    if chars > TASK_INLINE_MAX_CHARS {
        Ok(format!(
            "{head}\n\n任务正文有 {chars} 字，超过 {TASK_INLINE_MAX_CHARS} 字，没有内联。请先完整阅读上面的任务文件，再按其中的要求执行。"
        ))
    } else {
        Ok(format!("{head}\n\n{body}"))
    }
}

/// 把块内标题整体平移，使最高一级落在 `###`（嵌进 `##` 段里不破坏层级）；代码围栏内不动。
pub fn demote_headings(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let outside = outside_fences(&lines);
    let Some(min) = lines
        .iter()
        .zip(&outside)
        .filter(|(_, out)| **out)
        .filter_map(|(line, _)| heading_level(line))
        .min()
    else {
        return text.to_owned();
    };
    let shift = 3 - min as isize;
    lines
        .iter()
        .zip(&outside)
        .map(|(line, out)| match heading_level(line).filter(|_| *out) {
            Some(level) => {
                let new = (level as isize + shift).clamp(1, 6) as usize;
                format!("{}{}", "#".repeat(new), &line[level..])
            }
            None => (*line).to_owned(),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

struct Section {
    name: &'static str,
    title: String,
    body: String,
    /// 计入上限的字数；默认是正文字数。
    chars: usize,
    max: usize,
}

impl Section {
    fn new(name: &'static str, title: String, body: String, max: usize) -> Self {
        let chars = body.chars().count();
        Section {
            name,
            title,
            body,
            chars,
            max,
        }
    }

    /// 记忆段按条目正文计字（与 Q5 额度同一口径），不算 `- [id] ` 等格式开销。
    fn measured(mut self, chars: usize) -> Self {
        self.chars = chars;
        self
    }
}

fn section_hint(name: &str, input: &Input) -> String {
    let staff = input.vars.staff;
    match name {
        "成员规程" => {
            "精简规程覆盖文件 <CREW_HOME>/protocol.md，或删除它以使用内置规程".to_owned()
        }
        "你的档案" => format!("精简员工 {staff} 的 PROFILE.md"),
        "你的记忆" => format!("用 crew mem {staff} retire <id> 退役过时的条目"),
        _ => format!("用 crew handoff {staff} 重写一份更短的交接"),
    }
}

/// 可注入的记忆，每条一行：`- [id] 内容`，pinned 条目加标注。返回正文和条目正文的总字数。
fn memory_section(input: &Input) -> (String, usize) {
    let entries = input.memory.for_injection(input.today, input.project);
    if entries.is_empty() {
        return ("（暂无记忆）".to_owned(), 0);
    }
    let chars = entries.iter().map(|e| e.chars()).sum();
    let body = entries
        .iter()
        .map(|e| {
            let text = e.text.split_whitespace().collect::<Vec<_>>().join(" ");
            if e.pinned {
                format!("- [{}] {text}（pinned）", e.id)
            } else {
                format!("- [{}] {text}", e.id)
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    (body, chars)
}

/// 单遍替换占位符：变量值里的 `{…}` 不会被再次展开；遇到未知占位符报错。
fn render(template: &str, vars: &Vars) -> Result<String> {
    let unknown = unknown_placeholders(template);
    if !unknown.is_empty() {
        let names = unknown
            .iter()
            .map(|n| format!("{{{n}}}"))
            .collect::<Vec<_>>()
            .join("、");
        return Err(Error::invalid(
            format!("成员规程模板含未知占位符 {names}"),
            format!(
                "只能使用 {}；检查 <CREW_HOME>/protocol.md",
                PLACEHOLDERS.map(|p| format!("{{{p}}}")).join("、")
            ),
        ));
    }
    let root = vars.project_root.display().to_string();
    let crew = vars.crew.display().to_string();
    let mut out = String::with_capacity(template.len() + 256);
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match placeholder_at(after) {
            Some(name) => {
                out.push_str(match name {
                    "staff" => vars.staff,
                    "title" => vars.title,
                    "instance" => vars.instance,
                    "project_root" => &root,
                    "report_to" => vars.report_to,
                    _ => &crew,
                });
                rest = &after[name.len() + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    Ok(out.trim().to_owned())
}

/// `s` 以 `name}` 开头（`name` 为非空的 `[a-z_]+`）时返回 `name`。
fn placeholder_at(s: &str) -> Option<&str> {
    let end = s.find('}')?;
    let name = &s[..end];
    (!name.is_empty() && name.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')).then_some(name)
}

fn placeholders(template: &str) -> impl Iterator<Item = &str> {
    template
        .match_indices('{')
        .filter_map(|(i, _)| placeholder_at(&template[i + 1..]))
}

/// `#` 到 `######` 后接空白才算标题。
fn heading_level(line: &str) -> Option<usize> {
    let level = line.bytes().take_while(|&b| b == b'#').count();
    let next = line[level..].chars().next();
    ((1..=6).contains(&level) && next.is_some_and(char::is_whitespace)).then_some(level)
}

/// 每行是否在代码围栏之外。围栏行本身算在围栏内（不当作标题处理）。
fn outside_fences(lines: &[&str]) -> Vec<bool> {
    let mut fence: Option<char> = None;
    lines
        .iter()
        .map(|line| {
            let trimmed = line.trim_start();
            let marker = if trimmed.starts_with("```") {
                Some('`')
            } else if trimmed.starts_with("~~~") {
                Some('~')
            } else {
                None
            };
            match (marker, fence) {
                (Some(m), None) => {
                    fence = Some(m);
                    false
                }
                (Some(m), Some(open)) if m == open => {
                    fence = None;
                    false
                }
                _ => fence.is_none(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::Entry;
    use std::path::PathBuf;

    fn date(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn entry(id: &str, text: &str) -> Entry {
        Entry {
            id: id.to_owned(),
            text: text.to_owned(),
            project: None,
            source: None,
            created: date("2026-11-20"),
            until: None,
            pinned: false,
        }
    }

    struct Fixture {
        project: Project,
        memory: Memory,
        handoff: Option<Handoff>,
        profile: String,
        protocol: String,
        crew: PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            let mut pinned = entry("0002", "pinned 的一条");
            pinned.pinned = true;
            Fixture {
                project: Project::new(
                    crate::testutil::native("/home/u/app-wt/feat"),
                    crate::testutil::native("/home/u/app"),
                ),
                memory: Memory {
                    entries: vec![entry("0001", "用 command ls"), pinned],
                },
                handoff: Some(Handoff {
                    project_root: crate::testutil::native("/home/u/app"),
                    body: "# 进度\n做完 A。\n\n## 剩余\n- B".to_owned(),
                }),
                profile: "# 前端工程师\n\n负责页面。\n\n## 擅长\n- React".to_owned(),
                protocol: BUILTIN_PROTOCOL.to_owned(),
                crew: PathBuf::from("/opt/crew/bin/crew"),
            }
        }

        fn input(&self) -> Input<'_> {
            Input {
                protocol: &self.protocol,
                vars: Vars {
                    staff: "fe-dev",
                    title: "前端工程师",
                    instance: "fe-dev-app",
                    project_root: self.project.root(),
                    report_to: "t67",
                    crew: &self.crew,
                },
                profile_md: &self.profile,
                memory: &self.memory,
                today: date("2026-11-22"),
                project: &self.project,
                handoff: self.handoff.as_ref(),
                interactive: false,
            }
        }
    }

    /// 文本里所有二级标题（代码围栏外）。
    fn h2(text: &str) -> Vec<&str> {
        let lines: Vec<&str> = text.lines().collect();
        let outside = outside_fences(&lines);
        lines
            .iter()
            .zip(outside)
            .filter(|(l, out)| *out && heading_level(l) == Some(2))
            .map(|(l, _)| *l)
            .collect()
    }

    /// 「成员规程」段里所有三级标题的文字（代码围栏外，去掉 `### ` 前缀）。
    fn h3_of_protocol(text: &str) -> Vec<&str> {
        let start = text.find("## 成员规程").unwrap();
        let end = text[start + 1..]
            .find("\n## ")
            .map_or(text.len(), |i| start + 1 + i);
        let section = &text[start..end];
        let lines: Vec<&str> = section.lines().collect();
        let outside = outside_fences(&lines);
        lines
            .iter()
            .zip(outside)
            .filter(|(l, out)| *out && heading_level(l) == Some(3))
            .map(|(l, _)| l.trim_start_matches("### ").trim_end())
            .collect()
    }

    #[test]
    fn section_order_fixed() {
        let f = Fixture::new();
        let text = system_prompt(&f.input()).unwrap();
        assert_eq!(
            h2(&text),
            [
                "## 成员规程",
                "## 你的档案",
                "## 你的记忆",
                &format!(
                    "## 上次交接（{}）",
                    crate::testutil::native_str("/home/u/app")
                )
            ]
        );
        // 块内标题平移到 ### 起，所以全文只有这四个二级标题。
        assert_eq!(
            h3_of_protocol(&text),
            ["完成判据", "边界", "回报", "记忆", "交接", "必须停下回报"]
        );
        assert!(text.contains("\n### 前端工程师\n"), "{text}");
        assert!(text.contains("\n#### 擅长\n"), "{text}");
        assert!(text.contains("\n### 进度\n"), "{text}");
        assert!(text.contains("\n### 边界\n"), "{text}");
        assert!(text.contains("- [0001] 用 command ls\n"), "{text}");
        assert!(text.contains("- [0002] pinned 的一条（pinned）"), "{text}");
        assert!(text.ends_with("- B\n"), "{text:?}");
    }

    #[test]
    fn handoff_section_omitted_when_absent() {
        let mut f = Fixture::new();
        f.handoff = None;
        let text = system_prompt(&f.input()).unwrap();
        assert_eq!(h2(&text), ["## 成员规程", "## 你的档案", "## 你的记忆"]);
        assert!(!text.contains("上次交接"), "{text}");

        f.memory = Memory::default();
        f.profile = String::new();
        let text = system_prompt(&f.input()).unwrap();
        assert!(text.contains("## 你的档案\n\n（暂无档案）\n"), "{text}");
        assert!(text.contains("## 你的记忆\n\n（暂无记忆）\n"), "{text}");
    }

    #[test]
    fn demote_skips_code_fences() {
        let text = "## 标题\n\n```bash\n# 注释不是标题\n## 也不是\n```\n\n~~~\n# 波浪线围栏里\n~~~\n### 小节\n#没有空格不是标题";
        assert_eq!(
            demote_headings(text),
            "### 标题\n\n```bash\n# 注释不是标题\n## 也不是\n```\n\n~~~\n# 波浪线围栏里\n~~~\n#### 小节\n#没有空格不是标题"
        );
        // 最高级别比 ### 低时整体上移；没有标题时原样返回。
        assert_eq!(demote_headings("##### a\n###### b"), "### a\n#### b");
        assert_eq!(demote_headings("# a\n###### b"), "### a\n###### b");
        assert_eq!(demote_headings("纯文本\n- 列表"), "纯文本\n- 列表");
    }

    #[test]
    fn only_injectable_memory() {
        let mut f = Fixture::new();
        let mut expired = entry("00e1", "已过期的条目");
        expired.until = Some(date("2026-11-21"));
        let mut other = entry("00e2", "其他项目的条目");
        other.project = Some(crate::testutil::native_str("/home/u/other"));
        let mut main_repo = entry("00e3", "主仓库路径的条目");
        main_repo.project = Some(crate::testutil::native_str("/home/u/app"));
        f.memory.entries.extend([expired, other, main_repo]);

        let text = system_prompt(&f.input()).unwrap();
        assert!(!text.contains("已过期的条目"), "{text}");
        assert!(!text.contains("其他项目的条目"), "{text}");
        assert!(text.contains("- [00e3] 主仓库路径的条目"), "{text}");
        assert!(text.contains("- [0001] 用 command ls"), "{text}");
    }

    #[test]
    fn over_cap_names_section() {
        let mut f = Fixture::new();
        f.profile = "字".repeat(PROFILE_MAX_CHARS + 1);
        let err = system_prompt(&f.input()).unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Refused);
        assert!(err.message().contains("「你的档案」"), "{}", err.message());
        assert!(err.message().contains("6001"), "{}", err.message());
        assert!(err.hint().contains("PROFILE.md"), "{}", err.hint());

        let mut f = Fixture::new();
        f.handoff.as_mut().unwrap().body = "字".repeat(HANDOFF_MAX_CHARS + 1);
        let err = system_prompt(&f.input()).unwrap_err();
        assert!(err.message().contains("「上次交接」"), "{}", err.message());

        let mut f = Fixture::new();
        f.protocol = "字".repeat(PROTOCOL_MAX_CHARS + 1);
        let err = system_prompt(&f.input()).unwrap_err();
        assert!(err.message().contains("「成员规程」"), "{}", err.message());

        // 记忆段按条目正文计字：写满 Q5 额度（40 条共 6000 字）不算超，格式开销不计。
        let mut f = Fixture::new();
        f.memory = Memory {
            entries: (0..40)
                .map(|i| entry(&format!("{i:04x}"), &"字".repeat(150)))
                .collect(),
        };
        let text = system_prompt(&f.input()).unwrap();
        assert!(text.contains("- [0027] "), "{text}");
        f.memory.entries[0].text.push('字');
        let err = system_prompt(&f.input()).unwrap_err();
        assert!(err.message().contains("「你的记忆」"), "{}", err.message());
        assert!(err.hint().contains("retire"), "{}", err.hint());

        // 每段都在上限内时合计到不了总上限，总长检查是兜底，直接测它。
        assert!(check_total(&"字".repeat(TOTAL_MAX_CHARS), "").is_ok());
        let err = check_total(&"字".repeat(TOTAL_MAX_CHARS + 1), "你的档案 6000 字").unwrap_err();
        assert!(
            err.message().contains("系统提示共 24001 字"),
            "{}",
            err.message()
        );
        assert!(
            err.message().contains("你的档案 6000 字"),
            "{}",
            err.message()
        );
        let err = check_total(&"😀".repeat(TOTAL_MAX_BYTES / 4 + 1), "").unwrap_err();
        assert!(err.message().contains("字节"), "{}", err.message());
    }

    #[test]
    fn first_message_has_task_path_line() {
        let task = crate::testutil::native("/w/task.md");
        let msg = first_message(&task, "- 以短横线开头的任务\n").unwrap();
        assert_eq!(
            msg,
            format!("任务文件：{}\n\n- 以短横线开头的任务", task.display())
        );

        let long = "字".repeat(TASK_INLINE_MAX_CHARS + 1);
        let msg = first_message(&task, &long).unwrap();
        assert_eq!(
            msg.lines().next().unwrap(),
            format!("任务文件：{}", task.display())
        );
        assert!(!msg.contains(&long));
        assert!(msg.contains("16001"), "{msg}");

        let msg = first_message(Path::new("rel/task.md"), "x").unwrap();
        let first = msg.lines().next().unwrap();
        let path = first.strip_prefix("任务文件：").unwrap();
        assert!(Path::new(path).is_absolute(), "{first}");
        assert!(Path::new(path).ends_with("rel/task.md"), "{first}");
    }

    #[test]
    fn interactive_session_section_after_protocol() {
        let f = Fixture::new();
        let text = system_prompt(&Input {
            interactive: true,
            ..f.input()
        })
        .unwrap();
        assert_eq!(
            h2(&text),
            [
                "## 成员规程",
                "## 本次会话",
                "## 你的档案",
                "## 你的记忆",
                &format!(
                    "## 上次交接（{}）",
                    crate::testutil::native_str("/home/u/app")
                )
            ]
        );
        assert!(
            text.contains(&format!("hc send {INTERACTIVE_REPORT_TO} ")),
            "{text}"
        );
        assert!(!text.contains("t67"), "交互模式不应出现回报地址：{text}");
        assert!(text.contains("不执行 `hc send`"), "{text}");
        assert_eq!(placeholders(&text).count(), 0, "{text}");

        let task_mode = system_prompt(&f.input()).unwrap();
        assert!(!task_mode.contains("本次会话"), "{task_mode}");
    }

    #[test]
    fn no_unrendered_placeholders() {
        let f = Fixture::new();
        let text = system_prompt(&f.input()).unwrap();
        assert_eq!(placeholders(&text).count(), 0, "{text}");
        let app = crate::testutil::native_str("/home/u/app");
        // 每行断言都用规程里的完整一行，不用片段。
        for needle in [
            "`fe-dev`（前端工程师）".to_owned(),
            "实例 `fe-dev-app`".to_owned(),
            format!("项目根 `{app}`"),
            "hc send t67 ".to_owned(),
            "/opt/crew/bin/crew mem fe-dev add".to_owned(),
            format!("--project {app}]"),
            "- 完成 = 一项能判通过/失败的检查通过，报告附命令、退出码与输出；没可跑的检查就写明替代证据与理由，没跑过写「未验证」。".to_owned(),
            "- 规则要能失败：能变成测试、lint、hook 的就变成检查，文档留指针，不写形容词。".to_owned(),
            "- 加规则时删或合并一条旧的，写明替换了哪条。".to_owned(),
            "结论只用 PASS / ISSUES / BLOCKED 并给报告绝对路径；格式以任务为准，没验证写进「风险与未验证项」。".to_owned(),
        ] {
            assert!(text.contains(&needle), "缺少 {needle}：\n{text}");
        }
        // 内置模板只用已知占位符，并在约 1.5KB 内。
        assert!(unknown_placeholders(BUILTIN_PROTOCOL).is_empty());
        assert!(
            BUILTIN_PROTOCOL.len() <= 1536,
            "{} 字节",
            BUILTIN_PROTOCOL.len()
        );
    }

    #[test]
    fn values_are_not_re_expanded_and_unknown_placeholders_fail() {
        let mut f = Fixture::new();
        f.protocol = "{staff} / {title} / {不是占位符} / {Upper} / {}".to_owned();
        let mut input = f.input();
        input.vars.title = "{staff}";
        let text = system_prompt(&input).unwrap();
        assert!(
            text.contains("fe-dev / {staff} / {不是占位符} / {Upper} / {}"),
            "{text}"
        );

        f.protocol = "{staff} {report_path} {teamup_home} {report_path}".to_owned();
        assert_eq!(
            unknown_placeholders(&f.protocol),
            ["report_path", "teamup_home"]
        );
        let err = system_prompt(&f.input()).unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::Invalid);
        assert!(err.message().contains("{report_path}"), "{}", err.message());
        assert!(err.hint().contains("{report_to}"), "{}", err.hint());
    }

    #[test]
    fn protocol_override_replaces_builtin() {
        let tmp = tempfile::tempdir().unwrap();
        let home = CrewHome::at(tmp.path()).unwrap();
        assert_eq!(load_protocol(&home).unwrap(), BUILTIN_PROTOCOL);
        std::fs::write(home.protocol_md(), "自定义规程 {staff}").unwrap();
        assert_eq!(load_protocol(&home).unwrap(), "自定义规程 {staff}");
    }
}
