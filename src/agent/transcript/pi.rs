//! pi 会话格式（session v3，PLAN §4.17）：`type` 区分记录，`message.role` 区分消息。

use super::{Event, Line, Record, file_tool, recv_from, shell_events, str_at, tool_event, ts_ms};
use serde_json::Value;

/// 已知的 `session` 版本。
const KNOWN_VERSIONS: [i64; 1] = [3];

pub fn parse_line(line: &str) -> Line {
    let Ok(value) = serde_json::from_str::<Value>(line) else {
        return Line::Bad(None);
    };
    let Some(kind) = str_at(&value, "type") else {
        return Line::Bad(Some("type"));
    };
    let ts = value.get("timestamp").and_then(ts_ms);
    match kind {
        "session" => {
            let version = value.get("version").and_then(Value::as_i64);
            Line::Record(Record {
                ts_ms: ts,
                cwd: str_at(&value, "cwd").map(str::to_owned),
                format: Some(match version {
                    Some(v) => format!("pi session v{v}"),
                    None => "pi session".to_owned(),
                }),
                known_format: Some(version.is_some_and(|v| KNOWN_VERSIONS.contains(&v))),
                ..Record::default()
            })
        }
        "model_change" => match str_at(&value, "modelId") {
            Some(model) if ts.is_some() => Line::Record(Record {
                ts_ms: ts,
                model: Some(model.to_owned()),
                ..Record::default()
            }),
            Some(_) => Line::Bad(Some("timestamp")),
            None => Line::Bad(Some("modelId")),
        },
        "message" => message(&value, ts),
        _ => Line::Skip,
    }
}

fn message(value: &Value, ts: Option<i64>) -> Line {
    if ts.is_none() {
        return Line::Bad(Some("timestamp"));
    }
    let Some(message) = value.get("message") else {
        return Line::Bad(Some("message"));
    };
    let Some(role) = str_at(message, "role") else {
        return Line::Bad(Some("message.role"));
    };
    let content = message.get("content");
    let mut record = Record {
        ts_ms: ts,
        ..Record::default()
    };
    match role {
        "assistant" => {
            record.model = str_at(message, "model").map(str::to_owned);
            let Some(items) = content.and_then(Value::as_array) else {
                return Line::Bad(Some("message.content"));
            };
            for item in items {
                if str_at(item, "type") != Some("toolCall") {
                    continue;
                }
                let Some(name) = str_at(item, "name") else {
                    return Line::Bad(Some("message.content[].name"));
                };
                let args = item.get("arguments");
                match name {
                    "bash" => {
                        let Some(command) = args.and_then(|a| str_at(a, "command")) else {
                            return Line::Bad(Some("message.content[].arguments.command"));
                        };
                        record.events.extend(shell_events(name, command));
                    }
                    "read" | "write" | "edit" => record
                        .events
                        .push(file_tool(name, args.and_then(|a| str_at(a, "path")))),
                    _ => record.events.push(tool_event(name, None)),
                }
            }
        }
        // 只认用户消息；toolResult 里的 `<hc from=`（hc wait / hc read 的输出）不是收到的消息。
        "user" => {
            let texts: Vec<&str> = match content {
                Some(Value::String(text)) => vec![text],
                Some(Value::Array(items)) => items
                    .iter()
                    .filter(|i| str_at(i, "type") == Some("text"))
                    .filter_map(|i| str_at(i, "text"))
                    .collect(),
                _ => return Line::Bad(Some("message.content")),
            };
            record.events.extend(
                texts
                    .into_iter()
                    .filter_map(recv_from)
                    .map(|from| Event::Recv { from }),
            );
        }
        _ => {}
    }
    Line::Record(record)
}

/// 测试用的 pi 会话行：记录格式的字段名只出现在 `src/agent/` 下（PLAN §4.17 归属检查），
/// `flow` 的读取测试从这里取样本。
#[cfg(test)]
pub(crate) mod sample {
    use serde_json::{Value, json};

    pub fn header(ts: &str, cwd: &str) -> String {
        let line =
            json!({ "type": "session", "version": 3, "id": "x", "timestamp": ts, "cwd": cwd });
        format!("{line}\n")
    }

    pub fn tool(ts: &str, name: &str, arguments: Value) -> String {
        let call = json!({ "type": "toolCall", "id": "c", "name": name, "arguments": arguments });
        let line = json!({ "type": "message", "timestamp": ts,
            "message": { "role": "assistant", "content": [call] } });
        format!("{line}\n")
    }

    pub fn recv(ts: &str, from: &str) -> String {
        let text = format!("<hc from=\"{from}\">SENTINEL-BODY-1</hc>");
        let line = json!({ "type": "message", "timestamp": ts,
            "message": { "role": "user", "content": [{ "type": "text", "text": text }] } });
        format!("{line}\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn events(line: &str) -> Vec<Event> {
        match parse_line(line) {
            Line::Record(r) => r.events,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn send_target_from_bash_command() {
        let line = r#"{"type":"message","timestamp":"2026-11-25T02:00:00.000Z","message":{"role":"assistant","model":"claude-opus-5-5","content":[{"type":"thinking","thinking":"SENTINEL-BODY-1"},{"type":"toolCall","id":"a","name":"bash","arguments":{"command":"hc send --if idle t12j \"SENTINEL-BODY-2\""}},{"type":"toolCall","id":"b","name":"edit","arguments":{"path":"/p/docs/DESIGN.md","oldText":"SENTINEL-BODY-3"}}]}}"#;
        let Line::Record(r) = parse_line(line) else {
            panic!()
        };
        assert_eq!(r.ts_ms, Some(1_795_572_000_000));
        assert_eq!(r.model.as_deref(), Some("claude-opus-5-5"));
        assert_eq!(
            r.events,
            vec![
                Event::Send { to: "t12j".into() },
                Event::Tool {
                    name: "bash".into(),
                    hint: Some("→ t12j".into())
                },
                Event::Tool {
                    name: "edit".into(),
                    hint: Some("DESIGN.md".into())
                },
            ]
        );
        assert!(!format!("{r:?}").contains("SENTINEL-BODY-"));
    }

    #[test]
    fn recv_only_from_user_role_not_tool_result() {
        let user = r#"{"type":"message","timestamp":"2026-11-25T02:00:00.000Z","message":{"role":"user","content":[{"type":"text","text":"<hc from=\"t12j\">SENTINEL-BODY-1</hc>"}]}}"#;
        assert_eq!(
            events(user),
            vec![Event::Recv {
                from: "t12j".into()
            }]
        );
        let result = r#"{"type":"message","timestamp":"2026-11-25T02:00:00.000Z","message":{"role":"toolResult","toolName":"bash","content":[{"type":"text","text":"<hc from=\"t12j\">SENTINEL-BODY-2</hc>"}]}}"#;
        assert_eq!(events(result), vec![]);
    }

    #[test]
    fn session_header_and_missing_fields() {
        let Line::Record(r) = parse_line(
            r#"{"type":"session","version":3,"id":"x","timestamp":"2026-11-25T02:00:00Z","cwd":"/p"}"#,
        ) else {
            panic!()
        };
        assert_eq!(r.cwd.as_deref(), Some("/p"));
        assert_eq!(r.format.as_deref(), Some("pi session v3"));
        assert_eq!(r.known_format, Some(true));
        assert_eq!(parse_line("not json"), Line::Bad(None));
        assert_eq!(parse_line(r#"{"x":1}"#), Line::Bad(Some("type")));
        assert_eq!(parse_line(r#"{"type":"custom"}"#), Line::Skip);
        assert_eq!(
            parse_line(
                r#"{"type":"message","timestamp":"2026-11-25T02:00:00Z","message":{"role":"assistant","content":[{"type":"toolCall","name":"bash","arguments":{"cmd":"x"}}]}}"#
            ),
            Line::Bad(Some("message.content[].arguments.command"))
        );
    }
}
