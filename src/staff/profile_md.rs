//! PROFILE.md 里不该重复 profile.toml / config.toml 能编辑的内容（DESIGN 第 30 条，用户 2026-12-02）。
//!
//! 结构化配置（agent、model、effort、title、skills、mcp）只有一个来源 `profile.toml`；
//! PROFILE.md 写的是职责、工作方式和不做什么。档案里再抄一份，改配置时就漏掉档案、留下过期的值
//! （「数据漂移」）。这里只做纯文本判断，由 `crew lint` 与网页保存时的提示使用，不改任何文件。
//!
//! 判定只认三种形状，别的段落不碰——宁可漏报，也不要把正文里顺口提到「模型」的句子当成漂移：
//!
//! 1. 行首的字段标签：`- 头衔：…`、`使用的 agent：…`、`模型：…`、`推理强度：…`、`评审线：…`
//!    （中英文标签都认，冒号可以是 `：`、`:` 或 `=`）。
//! 2. 标题里带 skill / 技能 / mcp 的段落：`## 常用 skill` 之类，名单本身在 profile.toml。
//! 3. 单独列出某个 skill / mcp 名字的条目：`- \`commit\`：…`，而这个名字就在 profile.toml 里。

use super::profile::Profile;

/// `PROFILE.md` 里常用的中文字段标签与分隔符。
///
/// 写成转义而不是字面量：它们是解析用的字符，不是用户或 agent 看到的文案，
/// 但字面量会被 `arch_tests::user_text_has_no_han` 当成中文扫出来（DESIGN 第 21 条）。
/// 注释里给出原文，改的时候对着 `grep` 的到的档案一起改。
const TITLE_ZH: &str = "\u{5934}\u{8854}"; // 头衔
const AGENT_ZH: &str = "\u{4f7f}\u{7528}\u{7684}agent"; // 使用的agent
const AI_ZH: &str = "\u{4f7f}\u{7528}\u{7684}ai"; // 使用的ai
const MODEL_ZH: &str = "\u{6a21}\u{578b}"; // 模型
const EFFORT_ZH: &str = "\u{63a8}\u{7406}\u{5f3a}\u{5ea6}"; // 推理强度
const REVIEWS_ZH: &str = "\u{8bc4}\u{5ba1}"; // 评审
const REVIEWS_LINE_ZH: &str = "\u{8bc4}\u{5ba1}\u{7ebf}"; // 评审线
const SKILL_ZH: &str = "\u{6280}\u{80fd}"; // 技能
/// 中文字段标签用的冒号；`label_line` / `listed_name` 三种都认。
const COLONS: [char; 3] = ['\u{ff1a}', ':', '=']; // ：:=
/// 中文条目的括号与顿号。
const CN_OPEN: [char; 2] = ['\u{ff08}', '(']; // （(
const CN_COMMA: char = '\u{ff0c}'; // ，
/// 条目里名字后面允许的分隔符：空白、顿号、左括号。
const NAME_END: [char; 4] = [' ', CN_COMMA, '\u{ff08}', '(']; // ，（(
/// 值里出现这些标点就说明是一句正文、不是字段值（`- 评审：按文件:行号给出问题与修法，只读不改`）。
const SENTENCE: [char; 4] = ['\u{ff0c}', '\u{3002}', '\u{ff1b}', '\u{3001}']; // ，。；、
/// 字段值最长的字数：再长就是一句话，不是配置（`- 模型：负责把需求拆成可验收的任务`）。
const VALUE_MAX_CHARS: usize = 40;
/// 值里第一个词与后面说明的分隔符。
const WORD_END: [char; 10] = [
    ' ', '`', '\u{ff08}', '(', CN_COMMA, ',', '\u{3001}', '\u{ff09}', ')', '\u{ff1b}',
]; // （(，,、）；

/// 一条漂移：哪一行、为什么、怎么改。`line` 从 1 开始。
#[derive(Debug, Clone, PartialEq, Eq)]

pub struct Drift {
    pub line: usize,
    pub message: String,
    pub hint: String,
}

/// 档案里能对上的配置字段。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Title,
    Agent,
    Model,
    Effort,
    Reviews,
}

impl Field {
    /// 档案里常见的标签（去掉空格与标点、转小写之后比较）。
    fn of(label: &str) -> Option<Field> {
        let label: String = label
            .chars()
            .filter(|ch| !ch.is_whitespace() && !matches!(ch, '*' | '_' | '`'))
            .flat_map(char::to_lowercase)
            .collect();
        let name = label.as_str();
        if name == "title" || name == TITLE_ZH {
            return Some(Field::Title);
        }
        if name == "agent" || name == "ai" || name == AGENT_ZH || name == AI_ZH {
            return Some(Field::Agent);
        }
        if name == "model" || name == MODEL_ZH {
            return Some(Field::Model);
        }
        if name == "effort" || name == "reasoningeffort" || name == EFFORT_ZH {
            return Some(Field::Effort);
        }
        if name == "reviewsto"
            || name == "reviewer"
            || name == REVIEWS_ZH
            || name == REVIEWS_LINE_ZH
        {
            return Some(Field::Reviews);
        }
        None
    }

    fn name(self) -> &'static str {
        match self {
            Field::Title => "title",
            Field::Agent => "agent",
            Field::Model => "model",
            Field::Effort => "effort",
            Field::Reviews => "reviews_to",
        }
    }

    /// profile.toml 里的值；没有这个字段时返回空串（`model`、`effort` 可以缺省）。
    fn expected(self, profile: &Profile) -> String {
        match self {
            Field::Title => profile.title.trim().to_owned(),
            Field::Agent => profile.agent.name().to_owned(),
            Field::Model => profile.model.clone().unwrap_or_default(),
            Field::Effort => profile
                .effort
                .map(|effort| effort.as_str().to_owned())
                .unwrap_or_default(),
            // 汇报关系不写死（DESIGN 第 32 条）：profile.toml 没有这个字段，见 `mismatch` 的专门提示。
            Field::Reviews => String::new(),
        }
    }
}

const HINT: &str = "delete the line from PROFILE.md and set the value in profile.toml (crew staff shows it); profile.toml is the only source, so the two cannot drift apart";

/// 这份档案里重复了 profile.toml 的哪些行。
pub fn drift(profile: &Profile, text: &str) -> Vec<Drift> {
    let mut out = Vec::new();
    let skills: Vec<&str> = profile.skills.iter().map(String::as_str).collect();
    for (index, line) in text.lines().enumerate() {
        let number = index + 1;
        let trimmed = line.trim();
        if let Some(rest) = heading(trimmed) {
            if names_skills(rest) {
                out.push(Drift {
                    line: number,
                    message: "this section lists skills, which profile.toml already loads"
                        .to_owned(),
                    hint: HINT.to_owned(),
                });
            }
            continue;
        }
        if let Some((label, value)) = label_line(trimmed)
            && let Some(field) = Field::of(&label)
        {
            out.push(Drift {
                line: number,
                message: mismatch(profile, field, &value),
                hint: HINT.to_owned(),
            });
            continue;
        }
        if let Some(name) = listed_name(trimmed)
            && (skills.iter().any(|skill| *skill == name) || profile.mcp.contains(&name))
        {
            out.push(Drift {
                line: number,
                message: format!(
                    "`{name}` comes from profile.toml, so PROFILE.md should not list it"
                ),
                hint: HINT.to_owned(),
            });
        }
    }
    out
}

/// 行首的字段标签与值：`- 使用的 agent：`pi``。列表符号（`-`、`*`）和 `**` 加粗都剥掉。
fn label_line(line: &str) -> Option<(String, String)> {
    let body = line
        .trim_start_matches(['-', '*', '+'])
        .trim_start()
        .trim_start_matches("**")
        .trim_start();
    // 标签只认行首一小段，避免把正文里的「…模型：…」当成字段。
    let at = body.find(COLONS)?;
    if body[..at].chars().count() > 24 {
        return None;
    }
    let label = body[..at].trim();
    if label.is_empty() {
        return None;
    }
    let value = body[at..].trim_start_matches(COLONS).trim();
    // 以字段名开头的一句话不是字段行（评审 P3-1：误报比漏报更烦人）。宁可漏报：值里有句读、或者
    // 长到不像一个配置值，就整行不认。
    let bare = outside_parens(value);
    if bare.trim().is_empty() || bare.contains(SENTENCE) || bare.chars().count() > VALUE_MAX_CHARS {
        return None;
    }
    Some((label.to_owned(), value.to_owned()))
}

/// 去掉括号里的说明，只留字段值本身：`\`pi\`（模型 claude-opus-5-5，thinking high）` → `\`pi\``。
/// 括号里可以出现句读（`（这里是「模型」名词，不是字段）`），括号外的句读才说明这是一句正文。
fn outside_parens(text: &str) -> String {
    let mut out = String::new();
    let mut depth = 0usize;
    for ch in text.chars() {
        if CN_OPEN.contains(&ch) {
            depth += 1;
        } else if depth > 0 && (ch == '\u{ff09}' || ch == ')') {
            depth -= 1;
        } else if depth == 0 {
            out.push(ch);
        }
    }
    out
}

/// 一级到六级的标题正文。
fn heading(line: &str) -> Option<&str> {
    let rest = line.strip_prefix('#')?;
    let rest = rest.trim_start_matches('#');
    rest.starts_with(char::is_whitespace)
        .then(|| rest.trim().trim_end_matches('#').trim())
}

/// 标题是不是在列 skill / 技能 / MCP。
fn names_skills(heading: &str) -> bool {
    let lower: String = heading.chars().flat_map(char::to_lowercase).collect();
    lower.contains("skill") || lower.contains(SKILL_ZH) || lower.contains("mcp")
}

/// 条目里单独列出的名字：`- \`commit\`：…`、`- commit：…`。
fn listed_name(line: &str) -> Option<String> {
    let body = line.trim_start_matches(['-', '*', '+']).trim_start();
    let (name, rest) = match body.strip_prefix('`') {
        Some(after) => {
            let end = after.find('`')?;
            (&after[..end], &after[end + 1..])
        }
        None => {
            let end = body.find(NAME_END)?;
            (&body[..end], &body[end..])
        }
    };
    let rest = rest.trim_start();
    // 只有「名字 + 说明」的条目才算名单；正文里的反引号不算。
    if !(rest.is_empty()
        || rest.starts_with(COLONS)
        || rest.starts_with(CN_OPEN)
        || rest.starts_with(['—', '-']))
    {
        return None;
    }
    let name = name.trim();
    if name.is_empty() || name.contains(char::is_whitespace) {
        return None;
    }
    Some(name.to_owned())
}

/// 这一行和 profile.toml 说的是不是同一件事。
///
/// 除了字段本身，还认行里顺带写的模型（`- 使用的 agent：\`pi\`（模型 claude-opus-5-5）`）：
/// 那种写法在只改 agent 时最容易留下过期的模型名。
fn mismatch(profile: &Profile, field: Field, value: &str) -> String {
    if field == Field::Reviews {
        let said = unquote(value);
        let shown = said
            .split(WORD_END)
            .find(|part| !part.is_empty())
            .unwrap_or(said.as_str());
        return format!(
            "PROFILE.md names a reviewer ({shown}); who a staff member reports to is set per task with crew dispatch --report-to, not in the profile"
        );
    }
    let expected = field.expected(profile);
    let said = unquote(value);
    let first = said
        .split(WORD_END)
        .find(|part| !part.is_empty())
        .unwrap_or("");
    let same = !expected.is_empty() && first.eq_ignore_ascii_case(&expected);
    let shown = if first.is_empty() {
        said.as_str()
    } else {
        first
    };
    let base = if same {
        format!(
            "PROFILE.md repeats the {} from profile.toml ({expected})",
            field.name()
        )
    } else if expected.is_empty() {
        format!(
            "PROFILE.md names the {} ({shown}), which profile.toml does not set",
            field.name()
        )
    } else {
        format!(
            "PROFILE.md says {} is {shown}, but profile.toml says {expected}",
            field.name()
        )
    };
    let Some(model) = model_mention(&said) else {
        return base;
    };
    let wanted = profile.model.clone().unwrap_or_default();
    if wanted.is_empty() {
        return format!("{base}; it also names the model {model}, which profile.toml does not set");
    }
    if model == wanted {
        return base;
    }
    format!("{base}; it names the model {model} instead of {wanted}")
}

/// 行里「模型 …」/「model …」后面的第一个词。
fn model_mention(text: &str) -> Option<String> {
    let lower: Vec<char> = text.chars().flat_map(char::to_lowercase).collect();
    let lower: String = lower.into_iter().collect();
    let at = match (lower.find(MODEL_ZH), lower.find("model")) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }?;
    let after: &str = &lower[at..];
    let after = after
        .strip_prefix(MODEL_ZH)
        .or_else(|| after.strip_prefix("model"))?;
    // 全角标点写成转义：它们是解析用的字符，不是用户文案，但字面量会被
    // `arch_tests::user_text_has_no_han` 当成中文扫描（DESIGN 第 21 条）。
    let token = after
        .trim_start_matches([' ', '`', '\u{ff1a}', '=', '\u{ff08}', '('])
        .split([
            ' ', '`', '\u{ff09}', ')', '\u{ff0c}', ',', '\u{3001}', ';', '\u{ff1b}',
        ])
        .find(|part| !part.is_empty())?;
    Some(token.to_owned())
}

fn unquote(value: &str) -> String {
    value
        .trim()
        .trim_matches(['`', '*', ' '])
        .trim_end_matches(['\u{3002}', '.'])
        .to_owned()
}

#[cfg(test)]
mod tests;
