//! 成员报告的首部：结论与未验证项（验收门禁，Kanzo crew-v2#193）。
//!
//! 报告开头（跳过空行和一级标题 `# …` 之后）固定两行，冒号半角、全角都行：
//!
//! ```text
//! 结论: PASS
//! 未验证项: 无
//! ```
//!
//! 未验证项不止一条时冒号后留空，下面紧跟 `- ` 列表，到空行或非列表行为止。
//! 规则：未验证项非空时，结论不算 PASS（[`Report::verdict`] 降为 ISSUES）。
//! 首部只认开头，正文里出现的同名字段不算：程序只读两行，人也一眼能看到。

use crate::error::{Error, Result};

/// 首部第一行的字段名。
pub const CONCLUSION_KEY: &str = "结论";
/// 首部第二行的字段名。
pub const UNVERIFIED_KEY: &str = "未验证项";
/// 没有未验证项时的写法。
pub const NONE_VALUE: &str = "无";

/// 报告的结论。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Conclusion {
    Pass,
    Issues,
    Blocked,
}

impl Conclusion {
    pub fn as_str(self) -> &'static str {
        match self {
            Conclusion::Pass => "PASS",
            Conclusion::Issues => "ISSUES",
            Conclusion::Blocked => "BLOCKED",
        }
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "PASS" => Some(Conclusion::Pass),
            "ISSUES" => Some(Conclusion::Issues),
            "BLOCKED" => Some(Conclusion::Blocked),
            _ => None,
        }
    }
}

/// 解析出的报告首部。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// 报告里写的结论，原样保留。
    pub declared: Conclusion,
    /// 未验证项，每条去掉首尾空白；「无」为空列表。
    pub unverified: Vec<String>,
}

impl Report {
    /// 按门禁规则算出的结论：写了 PASS 但有未验证项时算 ISSUES。
    pub fn verdict(&self) -> Conclusion {
        match self.declared {
            Conclusion::Pass if !self.unverified.is_empty() => Conclusion::Issues,
            other => other,
        }
    }

    /// 能不能当 PASS 验收。
    pub fn is_pass(&self) -> bool {
        self.verdict() == Conclusion::Pass
    }
}

/// 读报告文本，解析开头的首部。格式不对时返回 `invalid`，message 带行号和原文。
pub fn parse(text: &str) -> Result<Report> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let lines: Vec<&str> = text.lines().map(|l| l.trim_end()).collect();
    let mut at = lines
        .iter()
        .position(|l| !l.is_empty() && *l != "#" && !l.starts_with("# "))
        .ok_or_else(|| header_error("the report is empty".to_owned()))?;

    let Some(value) = field(lines[at], CONCLUSION_KEY) else {
        return Err(header_error(format!(
            "line {}: the report must start with `{CONCLUSION_KEY}: …`, found {:?}",
            at + 1,
            lines[at]
        )));
    };
    let declared = Conclusion::parse(value).ok_or_else(|| {
        header_error(format!(
            "line {}: unknown conclusion {value:?}, expected PASS, ISSUES or BLOCKED",
            at + 1
        ))
    })?;

    at += 1;
    while lines.get(at).is_some_and(|l| l.is_empty()) {
        at += 1;
    }
    let line = lines.get(at).copied().unwrap_or("");
    let Some(value) = field(line, UNVERIFIED_KEY) else {
        return Err(header_error(format!(
            "line {}: `{UNVERIFIED_KEY}: …` must follow the conclusion line, found {line:?}",
            at + 1
        )));
    };
    let unverified = unverified_items(&lines, at, value)?;
    Ok(Report {
        declared,
        unverified,
    })
}

/// 未验证项：冒号后的单值，或冒号后留空、紧跟的 `- ` 列表。
fn unverified_items(lines: &[&str], at: usize, value: &str) -> Result<Vec<String>> {
    let mut items = Vec::new();
    for (offset, line) in lines[at + 1..].iter().enumerate() {
        let Some(rest) = list_item(line) else { break };
        let rest = rest.trim();
        let number = at + offset + 2;
        if rest.is_empty() || rest == NONE_VALUE {
            return Err(header_error(format!(
                "line {number}: an unverified item must say what was not verified, found {line:?}"
            )));
        }
        items.push(rest.to_owned());
    }
    match (value, items.is_empty()) {
        ("", true) => Err(header_error(format!(
            "line {}: `{UNVERIFIED_KEY}:` is empty",
            at + 1
        ))),
        ("", false) => Ok(items),
        (v, true) if v == NONE_VALUE => Ok(Vec::new()),
        (_, true) => Ok(vec![value.to_owned()]),
        (_, false) => Err(header_error(format!(
            "line {}: write unverified items either after the colon or as a list below it, not both",
            at + 1
        ))),
    }
}

/// `<key>:` 或 `<key>：` 开头时返回冒号后去掉空白的值。
fn field<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(key)?;
    let rest = rest
        .strip_prefix(':')
        .or_else(|| rest.strip_prefix('\u{ff1a}'))?;
    Some(rest.trim())
}

fn list_item(line: &str) -> Option<&str> {
    let line = line.trim_start();
    line.strip_prefix("- ")
        .or_else(|| line.strip_prefix("* "))
        .or_else(|| (line == "-" || line == "*").then_some(""))
}

fn header_error(message: String) -> Error {
    Error::invalid(
        format!("report header: {message}"),
        format!(
            "start the report with two lines: `{CONCLUSION_KEY}: PASS|ISSUES|BLOCKED` and `{UNVERIFIED_KEY}: {NONE_VALUE}` (or `{UNVERIFIED_KEY}:` followed by a `- ` list); a PASS with unverified items counts as ISSUES"
        ),
    )
}

#[cfg(test)]
mod tests;
