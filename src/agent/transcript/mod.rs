//! agent 会话文件的逐行解析（PLAN §4.17）。
//!
//! 输入一行文本，输出这一行里协作图关心的事件：`hc send`、收到的 `<hc from=…>`、工具调用、
//! 模型。不做 IO，不保留正文：消息、思考、工具输出都不进返回值，工具只留下「提示」
//! （文件名或命令首行的前 48 个字符，过凭据扫描）。各 agent 的字段名只在 `pi.rs` /
//! `claude.rs` / `codex.rs` 里。

pub mod claude;
pub mod codex;
pub mod pi;

use serde_json::Value;

/// 一行解析的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Line {
    /// 认得的记录（可能没有事件，例如 assistant 只说了话）。
    Record(Record),
    /// 不关心的记录类型，不算格式变化。
    Skip,
    /// 认得的记录缺了必要字段（`Some(字段路径)`），或整行不是 JSON（`None`）。
    Bad(Option<&'static str>),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Record {
    pub ts_ms: Option<i64>,
    pub events: Vec<Event>,
    pub model: Option<String>,
    /// 会话的工作目录（pi 的 `session`、codex 的 `session_meta`、claude 的各行）。
    pub cwd: Option<String>,
    /// 格式版本（`pi session v3`、`codex 0.169.0`、`claude 2.1.329`），用于「格式已变化」的说明。
    pub format: Option<String>,
    /// 版本是否在已知列表里；`None` 表示这一行不带版本。
    pub known_format: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// `hc send` 的目标原文（`t7`、终端名或 `machine/t7`）。
    Send {
        to: String,
    },
    /// `<hc from="…">` 引号里的第一个词。
    Recv {
        from: String,
    },
    Tool {
        name: String,
        hint: Option<String>,
    },
}

/// 提示最多保留的字符数。
pub const HINT_CHARS: usize = 48;

/// 收到的 hc 消息以这个前缀开头（hc 粘贴进 agent 的格式）。只认开头：
/// skill 说明、任务原文、贴进来的旧对话里也会出现这个字样，那些不是消息。
const HC_FROM: &str = "<hc from=\"";

/// 用户消息正文里的发送方：正文（去掉开头空白）以 `<hc from="` 开头时，取引号里的第一个词。
pub fn recv_from(text: &str) -> Option<String> {
    let rest = text.trim_start().strip_prefix(HC_FROM)?;
    let quoted = &rest[..rest.find('"')?];
    quoted.split_whitespace().next().map(str::to_owned)
}

/// shell 命令产生的事件：命令里每次 `hc send` 一条 `Send`，再加一条工具事件
/// （提示：有 `hc send` 时是 `→ <第一个目标>`，否则是命令首行的前 48 个字符）。
pub fn shell_events(tool: &str, command: &str) -> Vec<Event> {
    let targets = hc_send_targets(command);
    let hint = match targets.first() {
        Some(to) => Some(format!("→ {to}")),
        None => command
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .map(str::to_owned),
    };
    let mut events: Vec<Event> = targets
        .iter()
        .map(|to| Event::Send { to: to.clone() })
        .collect();
    events.push(tool_event(tool, hint.as_deref()));
    events
}

/// 文件类工具：提示只留文件名。
pub fn file_tool(tool: &str, path: Option<&str>) -> Event {
    let name = path.and_then(|p| p.rsplit(['/', '\\']).find(|s| !s.is_empty()));
    tool_event(tool, name)
}

/// 工具事件；提示截到 48 个字符，命中凭据模式就整条置空（不回显，也不报模式名）。
pub fn tool_event(tool: &str, hint: Option<&str>) -> Event {
    Event::Tool {
        name: tool.to_owned(),
        hint: hint.and_then(clean_hint),
    }
}

fn clean_hint(hint: &str) -> Option<String> {
    let short: String = hint.chars().take(HINT_CHARS).collect();
    // 截断前后都扫：截断可能把凭据切成不再匹配模式的样子，但原文里有就不该留。
    let leaked = !crate::secrets::scan(hint).is_empty() || !crate::secrets::scan(&short).is_empty();
    (!leaked && !short.is_empty()).then_some(short)
}

/// 命令里所有 `hc send` 的目标，按出现顺序。按 shell 规则切词（引号、反斜杠），
/// `&&`、`||`、`;`、`|`、`&`、换行、括号分段；每段第一个词的文件名是 `hc`、第二个词是 `send`
/// 才算。选项以 `hc send --help` 为准：`--force`、`--json`、`--wait` 不带值，`--if`、`--timeout`
/// 带一个值（也接受 `--if=idle`）。
pub fn hc_send_targets(command: &str) -> Vec<String> {
    split_segments(command)
        .into_iter()
        .filter_map(|words| send_target(&words))
        .collect()
}

fn send_target(words: &[String]) -> Option<String> {
    // 跳过开头的环境变量赋值（`HC_SESSION=x hc send …`）。
    let start = words.iter().position(|w| !is_assignment(w))?;
    let words = &words[start..];
    let program = words.first()?.rsplit('/').next()?;
    if program != "hc" || words.get(1).map(String::as_str) != Some("send") {
        return None;
    }
    let mut rest = words[2..].iter();
    while let Some(word) = rest.next() {
        match word.as_str() {
            "--if" | "--timeout" => {
                rest.next();
            }
            "--" => return rest.next().cloned(),
            w if w.starts_with('-') && w.len() > 1 => {}
            w => return Some(w.to_owned()),
        }
    }
    None
}

fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty()
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            && !name.starts_with(|c: char| c.is_ascii_digit())
    })
}

/// 切成段，每段是词的列表。只处理协作图需要的那部分 shell 语法。
fn split_segments(command: &str) -> Vec<Vec<String>> {
    let mut segments = Vec::new();
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut in_word = false;
    let mut chars = command.chars().peekable();
    let end_word = |words: &mut Vec<String>, word: &mut String, in_word: &mut bool| {
        if *in_word {
            words.push(std::mem::take(word));
            *in_word = false;
        }
    };
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                in_word = true;
                for q in chars.by_ref() {
                    if q == '\'' {
                        break;
                    }
                    word.push(q);
                }
            }
            '"' => {
                in_word = true;
                while let Some(q) = chars.next() {
                    match q {
                        '"' => break,
                        '\\' => match chars.next() {
                            Some(n @ ('"' | '\\' | '$' | '`')) => word.push(n),
                            Some('\n') => {}
                            Some(n) => {
                                word.push('\\');
                                word.push(n);
                            }
                            None => word.push('\\'),
                        },
                        q => word.push(q),
                    }
                }
            }
            '\\' => match chars.next() {
                Some('\n') => {}
                Some(n) => {
                    in_word = true;
                    word.push(n);
                }
                None => {}
            },
            '#' if !in_word => {
                for n in chars.by_ref() {
                    if n == '\n' {
                        break;
                    }
                }
                end_word(&mut words, &mut word, &mut in_word);
                segments.push(std::mem::take(&mut words));
            }
            ' ' | '\t' | '\r' => end_word(&mut words, &mut word, &mut in_word),
            '\n' | ';' | '&' | '|' | '(' | ')' | '`' => {
                end_word(&mut words, &mut word, &mut in_word);
                segments.push(std::mem::take(&mut words));
            }
            c => {
                in_word = true;
                word.push(c);
            }
        }
    }
    end_word(&mut words, &mut word, &mut in_word);
    segments.push(words);
    segments.retain(|s| !s.is_empty());
    segments
}

/// RFC 3339 时间戳 → 毫秒。
pub fn ts_ms(value: &Value) -> Option<i64> {
    let text = value.as_str()?;
    chrono::DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|t| t.timestamp_millis())
}

/// 取字符串字段。
pub fn str_at<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn targets(cmd: &str) -> Vec<String> {
        hc_send_targets(cmd)
    }

    #[test]
    fn hc_send_target_skips_option_values() {
        assert_eq!(targets(r#"hc send --if idle t12j "完成""#), ["t12j"]);
        assert_eq!(targets(r#"hc send --timeout 5 --wait t7 hi"#), ["t7"]);
        assert_eq!(targets(r#"hc send --if=idle fe-dev "x""#), ["fe-dev"]);
        assert_eq!(
            targets(r#"hc send --force --json wsl/t7 'a b'"#),
            ["wsl/t7"]
        );
        assert_eq!(targets(r#"/usr/local/bin/hc send t3 x"#), ["t3"]);
        assert_eq!(targets(r#"HC_SESSION=s hc send t4 x"#), ["t4"]);
        // 不是 hc send 的不算：引号里的字样、别的程序、hc 的其他子命令。
        assert!(targets(r#"echo "hc send t1 x""#).is_empty());
        assert!(targets(r#"grep 'hc send' f; hc read t1"#).is_empty());
        assert!(targets(r#"hc send --help"#).is_empty());
    }

    #[test]
    fn hc_send_in_chain_counts_each() {
        let cmd = "cargo test && hc send t1 \"ok; done\" || hc send t2 'fail && x'\nhc send --if idle t3 y | cat; (hc send t4 z)";
        assert_eq!(targets(cmd), ["t1", "t2", "t3", "t4"]);
        let events = shell_events("bash", cmd);
        assert_eq!(
            events,
            vec![
                Event::Send { to: "t1".into() },
                Event::Send { to: "t2".into() },
                Event::Send { to: "t3".into() },
                Event::Send { to: "t4".into() },
                Event::Tool {
                    name: "bash".into(),
                    hint: Some("→ t1".into())
                },
            ]
        );
        // 反斜杠续行、双引号里的转义引号。
        assert_eq!(targets("hc send \\\n  t9 \"say \\\"hi\\\"\""), ["t9"]);
    }

    #[test]
    fn hint_truncated_to_48_chars() {
        // 不用十六进制字母：41 个以上连续 hex 会命中「长 hex 摘要」模式。
        let cmd = format!("{}\nsecond line", "x".repeat(60));
        assert_eq!(
            shell_events("bash", &cmd),
            vec![Event::Tool {
                name: "bash".into(),
                hint: Some("x".repeat(48))
            }]
        );
        // 按字符截，不切坏多字节字符。
        let zh = "中".repeat(50);
        let Event::Tool { hint, .. } = tool_event("bash", Some(&zh)) else {
            unreachable!()
        };
        assert_eq!(hint.unwrap().chars().count(), 48);
        // 文件类只留文件名。
        assert_eq!(
            file_tool("edit", Some("/home/u/proj/docs/DESIGN.md")),
            Event::Tool {
                name: "edit".into(),
                hint: Some("DESIGN.md".into())
            }
        );
        assert_eq!(
            file_tool("Write", Some(r"C:\Users\u\a.txt")),
            Event::Tool {
                name: "Write".into(),
                hint: Some("a.txt".into())
            }
        );
    }

    #[test]
    fn hint_with_secret_is_dropped() {
        let key = format!(
            "curl -H 'Authorization: Bearer {}'",
            "ghp_".to_owned() + &"A".repeat(36)
        );
        assert_eq!(
            shell_events("bash", &key),
            vec![Event::Tool {
                name: "bash".into(),
                hint: None
            }]
        );
        // 凭据在 48 个字符之后也不留：原文命中就整条置空。
        let late = format!(
            "echo {} {}",
            "x".repeat(50),
            "ghp_".to_owned() + &"B".repeat(36)
        );
        assert_eq!(
            tool_event("bash", Some(&late)),
            Event::Tool {
                name: "bash".into(),
                hint: None
            }
        );
    }

    #[test]
    fn recv_only_at_message_start() {
        assert_eq!(
            recv_from("<hc from=\"t4x\">hi</hc>").as_deref(),
            Some("t4x")
        );
        assert_eq!(
            recv_from("\n <hc from=\"t7 demo-agent\">hi</hc>").as_deref(),
            Some("t7")
        );
        assert_eq!(recv_from("文档里提到 <hc from=\"t1\"> 的格式"), None);
        assert_eq!(recv_from("<hc from=\"t1"), None);
    }
}
