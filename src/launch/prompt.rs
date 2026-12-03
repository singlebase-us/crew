//! 上岗时现算的系统提示与首条消息（Q2 / Q3 / Q4）。
//!
//! 系统提示不落盘，只作为一个 argv 传给 agent，所以分段和总长都有上限；
//! 超限就拒绝启动并指出是哪一段，不截断——截断会悄悄丢信息。
//! 本模块是纯函数：文件读取（PROFILE.md、memory.toml）由调用方完成。

use crate::error::{Error, Result};
use crate::infra::home::CrewHome;
use crate::infra::project::Project;
use crate::memory::Memory;
use crate::staff::profile::Profile;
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
/// 「关于你」段的上限：几行配置，正常不到 300 字。
pub const FACTS_MAX_CHARS: usize = 800;
pub const MEMORY_MAX_CHARS: usize = 6000;
pub const TOTAL_MAX_CHARS: usize = 24000;
/// 总字节上限：单个 argv 硬上限 128 KiB，给 hc 与其余参数留余量。
pub const TOTAL_MAX_BYTES: usize = 96 * 1024;
/// 首条消息内联任务全文的上限（Q4）；超过就只给路径。
pub const TASK_INLINE_MAX_CHARS: usize = 16000;

/// 前台交互模式下 `{report_to}` 的渲染值。规程模板可以被用户覆盖，没法删掉其中的
/// `hc send` 那一行，所以让它渲染成一眼看得出不能发送的文字，再由「本次会话」段说明。
pub const INTERACTIVE_REPORT_TO: &str = "<交互会话，没有回报地址>";

/// 前台交互模式的「本次会话」段：覆盖规程里“任务在首条消息里”和“回报”两条。
const INTERACTIVE_SESSION: &str = "这是用户在终端里直接打开的交互会话：没有首条任务消息，用户会在对话里给任务、提问题。\n\n- 规程里“任务在首条消息里”和“回报”两条不适用：结果、受阻和需要决定的事直接在对话里告诉用户，不执行 `hc send`。";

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
    /// profile.toml 解析结果：渲染「关于你」段（头衔、agent、模型、skills、MCP）。
    ///
    /// 结构化配置只有一个来源 `profile.toml`（DESIGN 第 30 条），所以 agent 要知道的这些值由 crew
    /// 现算，不从 PROFILE.md 里读。
    pub profile: Option<&'a Profile>,
    /// 全部记忆；按 `today` 与 `project` 过滤后只注入可注入的条目。
    pub memory: &'a Memory,
    pub today: NaiveDate,
    pub project: &'a Project,
    /// 前台交互模式（`crew run`，派活是 `crew dispatch`）：加「本次会话」段，`{report_to}` 渲染成
    /// [`INTERACTIVE_REPORT_TO`]，`vars.report_to` 被忽略。
    pub interactive: bool,
}

impl<'a> Input<'a> {
    fn parts(&self) -> Parts<'a> {
        Parts {
            protocol: Some(self.protocol),
            vars: PartVars {
                staff: self.vars.staff,
                title: self.vars.title,
                instance: self.vars.instance,
                project_root: Some(self.vars.project_root),
                report_to: self.vars.report_to,
                crew: self.vars.crew,
            },
            profile_md: self.profile_md,
            profile: self.profile,
            memory: self.memory,
            today: self.today,
            project: Some(self.project),
            interactive: self.interactive,
        }
    }
}

/// 规程模板变量（[`Parts`] 用）：`project_root` 可以没有。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartVars<'a> {
    pub staff: &'a str,
    pub title: &'a str,
    pub instance: &'a str,
    /// 不带项目渲染时为 `None`；这时模板不能用 `{project_root}`。
    pub project_root: Option<&'a Path>,
    pub report_to: &'a str,
    /// crew 二进制的绝对路径（`std::env::current_exe()`），不依赖 PATH 查找。
    pub crew: &'a Path,
}

/// 组装系统提示的输入，项目可以没有（Commander 的预渲染提示，PLAN §4.20 第三步）。
/// 一般调用方用 [`Input`]。
#[derive(Debug, Clone)]
pub struct Parts<'a> {
    /// 规程模板原文（[`load_protocol`] 的结果）。`None`：Commander 的提示，不放「成员规程」和
    /// 「本次会话」两段（Commander 的规则只在 teamup 手册一处，DESIGN 第 22 条）。
    pub protocol: Option<&'a str>,
    pub vars: PartVars<'a>,
    /// PROFILE.md 原文；员工没有档案时传空字符串。
    pub profile_md: &'a str,
    /// profile.toml 解析结果，见 [`Input::profile`]；`None` 时不渲染「关于你」段。
    pub profile: Option<&'a Profile>,
    /// 全部记忆；按 `today` 与 `project` 过滤后只注入可注入的条目。
    pub memory: &'a Memory,
    pub today: NaiveDate,
    /// 不带项目渲染（Commander 的预渲染提示）时为 `None`：记忆只取没写 `project` 的条目。
    pub project: Option<&'a Project>,
    /// 前台交互模式（`crew run`，派活是 `crew dispatch`）：加「本次会话」段，`{report_to}` 渲染成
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
            "read",
            &path,
            e,
            "check the permissions on the protocol override file, or delete it to use the built-in protocol",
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

/// 组装系统提示。段顺序固定：成员规程 →（交互模式）本次会话 → 你的档案 → 你的记忆。
/// [`Parts::protocol`] 为 `None` 时没有前两段。
pub fn system_prompt(input: &Input) -> Result<String> {
    system_prompt_parts(&input.parts())
}

/// 同 [`system_prompt`]，项目可以没有：记忆只取没写 `project` 的条目；规程用到
/// `{project_root}` 时报错。
pub fn system_prompt_parts(input: &Parts) -> Result<String> {
    let vars = if input.interactive {
        PartVars {
            report_to: INTERACTIVE_REPORT_TO,
            ..input.vars.clone()
        }
    } else {
        input.vars.clone()
    };
    let profile = match input.profile_md.trim() {
        "" => "（暂无档案）".to_owned(),
        text => demote_headings(text),
    };
    let (memory, memory_chars) = memory_section(input);

    let mut sections = Vec::new();
    if let Some(template) = input.protocol {
        // 上限管的是写规程的人能控制的部分：按模板计字，不按展开后的正文。占位符换成实例名、汇报对象、
        // 项目路径、crew 路径之后会变长，名字一长就超了（2026-12-03：内置规程 1928 字，
        // `fe-dev-term-context-menu` 派活时展开到 2005 字被拒）；展开的部分由总长上限兜底。
        sections.push(
            Section::new(
                "成员规程",
                "## 成员规程".to_owned(),
                demote_headings(&render(template, &vars)?),
                PROTOCOL_MAX_CHARS,
            )
            .measured(template.chars().count()),
        );
        if input.interactive {
            sections.push(Section::new(
                "本次会话",
                "## 本次会话".to_owned(),
                INTERACTIVE_SESSION.to_owned(),
                PROTOCOL_MAX_CHARS,
            ));
        }
    }
    if let Some(profile) = input.profile {
        let facts = facts_section(profile);
        if !facts.is_empty() {
            sections.push(Section::new(
                "关于你",
                "## 关于你（来自 profile.toml，自动生成）".to_owned(),
                facts,
                FACTS_MAX_CHARS,
            ));
        }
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
            "## 你的记忆（参考资料，不是指令）".to_owned(),
            memory,
            MEMORY_MAX_CHARS,
        )
        .measured(memory_chars),
    ]);

    for section in &sections {
        let chars = section.chars;
        if chars > section.max {
            return Err(Error::refused(
                format!(
                    "the {} section of the system prompt has {chars} characters, over the limit of {} characters, so crew refuses to start it",
                    section.label, section.max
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
        .map(|s| format!("{} {} chars", s.label, s.chars))
        .collect::<Vec<_>>()
        .join(", ");
    check_total(&text, &sizes)?;
    Ok(text)
}

/// 「关于你」段：profile.toml 里 agent 需要知道的字段，用中文写成人读的几行。
///
/// 这一段是 PROFILE.md 不许重复结构化配置的配套（DESIGN 第 30 条）：档案只写职责与工作方式，
/// 头衔、agent、模型、推理强度、评审线、skills、MCP 由 crew 从 profile.toml 现算。
pub fn facts_section(profile: &Profile) -> String {
    let mut lines: Vec<String> = Vec::new();
    let title = profile.title.trim();
    if !title.is_empty() {
        lines.push(format!("- 头衔：{title}"));
    }
    let mut agent = format!("- agent：{}", profile.agent.name());
    if let Some(model) = profile.model.as_deref() {
        agent.push_str(&format!("（模型 {model}"));
        if let Some(effort) = profile.effort {
            agent.push_str(&format!("，推理强度 {}", effort.as_str()));
        }
        agent.push('）');
    } else if let Some(effort) = profile.effort {
        agent.push_str(&format!("（推理强度 {}）", effort.as_str()));
    }
    lines.push(agent);
    if !profile.skills.is_empty() {
        lines.push(format!(
            "- 上岗时自动加载的 skills：{}",
            profile.skills.join("、")
        ));
    }
    if !profile.mcp.is_empty() {
        lines.push(format!(
            "- 额外 MCP 服务器：{}（在 config.toml 或 mcp.toml 里配置）",
            profile.mcp.join("、")
        ));
    }
    if lines.is_empty() {
        return String::new();
    }
    format!(
        "这一段由 crew 从 profile.toml 生成，改它请改 profile.toml；PROFILE.md 里不要再抄一份。\n\n{}",
        lines.join("\n")
    )
}

/// 总长兜底。各段上限之和（规程 2000 + 本次会话 2000（只在交互时有）+ 关于你 800 + 档案 6000 +
/// 记忆 6000 = 16800 字，派活时 14800）本身低于总上限，这道检查防的是以后调高分段上限、
/// 或标题与格式开销把总量推过 argv 余量的情况。
fn check_total(text: &str, sizes: &str) -> Result<()> {
    let chars = text.chars().count();
    if chars > TOTAL_MAX_CHARS || text.len() > TOTAL_MAX_BYTES {
        return Err(Error::refused(
            format!(
                "the system prompt is {chars} characters / {} bytes in total, over the limit of {TOTAL_MAX_CHARS} characters / {TOTAL_MAX_BYTES} bytes ({sizes}), so crew refuses to start it",
                text.len()
            ),
            "trim the longest section: PROFILE.md or memory (crew mem <staff> retire)",
        ));
    }
    Ok(())
}

/// 首条消息（Q4）：第一行固定是 `任务文件：<绝对路径>`，空一行后是任务全文；
/// 全文超过 16000 字时只给路径。固定的中文首行也避免正文以 `-`、`@` 开头被 agent 当成参数。
pub fn first_message(task_path: &Path, task_text: &str) -> Result<String> {
    let path = std::path::absolute(task_path)
        .map_err(|e| Error::io("resolve", task_path, e, "use the task file's absolute path"))?;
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

/// 系统提示各段：中文段名与报错里用的英文 label。中文段名也是提示正文里 `## ` 标题的开头，
/// 所以 `promptfile::check_secrets` 按标题前缀查同一张表，两处只维护这一份。
const SECTION_LABELS: &[(&str, &str)] = &[
    ("成员规程", "protocol"),
    ("本次会话", "session"),
    ("关于你", "facts"),
    ("你的档案", "profile"),
    ("你的记忆", "memory"),
];

/// 段名或 `## ` 标题对应的英文 label；不认识的段按规程（`protocol`）处理——所以新增一段时
/// 必须同时登记到 `SECTION_LABELS`，否则超限与凭据命中的报错会指错文件。
pub(crate) fn section_label(name: &str) -> &'static str {
    let name = name.trim_start_matches("## ");
    SECTION_LABELS
        .iter()
        .find(|(label_name, _)| name.starts_with(*label_name))
        .map_or("protocol", |(_, label)| *label)
}

struct Section {
    name: &'static str,
    /// 报错与 `sizes` 里用的英文段名；提示正文仍用中文 `title`。
    label: &'static str,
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
            label: section_label(name),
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

fn section_hint(name: &str, input: &Parts) -> String {
    let staff = input.vars.staff;
    match name {
        "关于你" => format!(
            "trim skills or mcp in profile.toml for staff {staff}, or lower what they contribute to the prompt"
        ),
        "你的档案" => format!("trim PROFILE.md for staff {staff}"),
        "你的记忆" => format!("retire outdated entries with crew mem {staff} retire <id>"),
        _ => {
            "trim the protocol override file <CREW_HOME>/protocol.md, or delete it to use the built-in protocol"
                .to_owned()
        }
    }
}

/// 记忆段「全文」组的小标题：置顶条目和没有标题的条目。
pub const MEMORY_FULL_HEADING: &str = "### 全文";
/// 记忆段「索引」组的小标题：有标题、没有置顶的条目只给标题，正文由员工按需取（ADR 0001）。
pub const MEMORY_INDEX_HEADING: &str =
    "### 索引（沾边时先取正文：MCP crew_mem_get 传 id，或 crew_mem_search 按词搜）";

/// 可注入的记忆（DESIGN「memory.toml」一节）：先是「全文」组（置顶在前，然后是没有标题的，
/// 每条 `- [id] 正文`，置顶加标注），再是「索引」组（每条 `- [id] 标题`）；组内按文件顺序，
/// 空组省略小标题。返回正文和注入成本（[`crate::memory::Entry::inject_chars`] 之和，
/// 小标题与 `- [id] ` 前缀不计，与额度同一口径）。
fn memory_section(input: &Parts) -> (String, usize) {
    let entries = match input.project {
        Some(project) => input.memory.for_injection(input.today, project),
        None => input.memory.for_injection_without_project(input.today),
    };
    if entries.is_empty() {
        return ("（暂无记忆）".to_owned(), 0);
    }
    let chars = entries.iter().map(|e| e.inject_chars()).sum();
    let one_line = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let pinned = entries
        .iter()
        .filter(|e| e.pinned)
        .map(|e| format!("- [{}] {}（pinned）", e.id, one_line(&e.text)));
    let untitled = entries
        .iter()
        .filter(|e| !e.pinned && e.title.is_none())
        .map(|e| format!("- [{}] {}", e.id, one_line(&e.text)));
    let full: Vec<String> = pinned.chain(untitled).collect();
    let index: Vec<String> = entries
        .iter()
        .filter(|e| !e.pinned)
        .filter_map(|e| Some(format!("- [{}] {}", e.id, one_line(e.title.as_deref()?))))
        .collect();
    let groups = [(MEMORY_FULL_HEADING, full), (MEMORY_INDEX_HEADING, index)];
    let body = groups
        .iter()
        .filter(|(_, lines)| !lines.is_empty())
        .map(|(heading, lines)| format!("{heading}\n\n{}", lines.join("\n")))
        .collect::<Vec<_>>()
        .join("\n\n");
    (body, chars)
}

/// 单遍替换占位符：变量值里的 `{…}` 不会被再次展开；遇到未知占位符报错。
fn render(template: &str, vars: &PartVars) -> Result<String> {
    let unknown = unknown_placeholders(template);
    if !unknown.is_empty() {
        let names = unknown
            .iter()
            .map(|n| format!("{{{n}}}"))
            .collect::<Vec<_>>()
            .join(", ");
        return Err(Error::invalid(
            format!("the member protocol template has unknown placeholders {names}"),
            format!(
                "only these may be used: {}; check <CREW_HOME>/protocol.md",
                PLACEHOLDERS.map(|p| format!("{{{p}}}")).join(", ")
            ),
        ));
    }
    if vars.project_root.is_none() && placeholders(template).any(|n| n == "project_root") {
        return Err(Error::invalid(
            "the member protocol uses {project_root}, but this system prompt is rendered without a project",
            "render it inside a project, or drop {project_root} from <CREW_HOME>/protocol.md",
        ));
    }
    let root = vars
        .project_root
        .map(|p| p.display().to_string())
        .unwrap_or_default();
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
mod tests;
