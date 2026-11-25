//! claude 会话格式（claude 2.1.329，PLAN §4.17）：`type` 区分记录。
//!
//! 只看 `assistant`、`user`、`attachment`（`queued_command`）。`api-request-blob`、`api-request`、
//! `queue-operation` 等是同一条消息的副本，跳过，否则一条消息会算两次。

use super::{Event, Line, Record, file_tool, recv_from, shell_events, str_at, tool_event, ts_ms};
use serde_json::Value;

pub fn parse_line(line: &str) -> Line {
    let Ok(value) = serde_json::from_str::<Value>(line) else {
        return Line::Bad(None);
    };
    let Some(kind) = str_at(&value, "type") else {
        return Line::Bad(Some("type"));
    };
    if !matches!(kind, "assistant" | "user" | "attachment") {
        return Line::Skip;
    }
    let Some(ts) = value.get("timestamp").and_then(ts_ms) else {
        return Line::Bad(Some("timestamp"));
    };
    let version = str_at(&value, "version");
    let mut record = Record {
        ts_ms: Some(ts),
        cwd: str_at(&value, "cwd").map(str::to_owned),
        format: version.map(|v| format!("claude {v}")),
        ..Record::default()
    };
    match kind {
        "assistant" => {
            let Some(message) = value.get("message") else {
                return Line::Bad(Some("message"));
            };
            // `<synthetic>` 是 claude 自己插入的提示消息，不是模型。
            record.model = str_at(message, "model")
                .filter(|m| !m.starts_with('<'))
                .map(str::to_owned);
            let Some(items) = message.get("content").and_then(Value::as_array) else {
                return Line::Bad(Some("message.content"));
            };
            for item in items {
                if str_at(item, "type") != Some("tool_use") {
                    continue;
                }
                let Some(name) = str_at(item, "name") else {
                    return Line::Bad(Some("message.content[].name"));
                };
                match tool_event_of(name, item.get("input")) {
                    Some(events) => record.events.extend(events),
                    None => return Line::Bad(Some("message.content[].input.command")),
                }
            }
        }
        "user" => {
            let Some(message) = value.get("message") else {
                return Line::Bad(Some("message"));
            };
            // 字符串是用户输入；数组是 tool_result（hc wait / hc read 的输出），不算收到的消息。
            if let Some(text) = message.get("content").and_then(Value::as_str) {
                record
                    .events
                    .extend(recv_from(text).map(|from| Event::Recv { from }));
            }
        }
        _ => {
            let Some(attachment) = value.get("attachment") else {
                return Line::Bad(Some("attachment"));
            };
            // agent 忙时进队列的消息只出现在这里。
            if str_at(attachment, "type") == Some("queued_command") {
                let Some(prompt) = attachment.get("prompt") else {
                    return Line::Bad(Some("attachment.prompt"));
                };
                if let Some(text) = prompt.as_str() {
                    record
                        .events
                        .extend(recv_from(text).map(|from| Event::Recv { from }));
                }
            }
        }
    }
    Line::Record(record)
}

/// 一次 `tool_use` 的事件；Bash 缺 `input.command` 时返回 `None`。经 MCP 代理的工具名带
/// `mcp__<server>__` 前缀（本机实测 `mcp__magpie__bash`，参数同 pi：`command`、`path`），按最后一段认。
fn tool_event_of(name: &str, input: Option<&Value>) -> Option<Vec<Event>> {
    let base = name.rsplit("__").next().unwrap_or(name);
    let arg = |key: &str| input.and_then(|i| str_at(i, key));
    Some(match base.to_ascii_lowercase().as_str() {
        "bash" => shell_events(name, arg("command")?),
        "read" | "write" | "edit" | "multiedit" | "notebookedit" => {
            vec![file_tool(
                name,
                arg("file_path")
                    .or_else(|| arg("notebook_path"))
                    .or_else(|| arg("path")),
            )]
        }
        _ => vec![tool_event(name, None)],
    })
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
    fn recv_from_queued_command_attachment() {
        let queued = r#"{"type":"attachment","timestamp":"2026-11-25T02:00:00.000Z","attachment":{"type":"queued_command","prompt":"<hc from=\"t69\">SENTINEL-BODY-1</hc>"}}"#;
        assert_eq!(events(queued), vec![Event::Recv { from: "t69".into() }]);
        let user = r#"{"type":"user","timestamp":"2026-11-25T02:00:00.000Z","cwd":"/p","version":"2.1.329","message":{"role":"user","content":"<hc from=\"t7 demo-agent\">SENTINEL-BODY-2</hc>"}}"#;
        assert_eq!(events(user), vec![Event::Recv { from: "t7".into() }]);
        // tool_result 里的 `<hc from=` 是 hc 输出，不算。
        let result = r#"{"type":"user","timestamp":"2026-11-25T02:00:00.000Z","message":{"role":"user","content":[{"type":"tool_result","content":"<hc from=\"t1\">SENTINEL-BODY-3</hc>"}]}}"#;
        assert_eq!(events(result), vec![]);
        let other = r#"{"type":"attachment","timestamp":"2026-11-25T02:00:00.000Z","attachment":{"type":"date","prompt":"<hc from=\"t1\">x</hc>"}}"#;
        assert_eq!(events(other), vec![]);
    }

    #[test]
    fn ignores_api_request_copies() {
        for kind in ["api-request-blob", "api-request", "queue-operation"] {
            let line = format!(
                r#"{{"type":"{kind}","timestamp":"2026-11-25T02:00:00.000Z","wireToolInputs":[{{"name":"Bash","input":{{"command":"hc send t12j SENTINEL-BODY-1"}}}}],"content":"<hc from=\"t69\">SENTINEL-BODY-2</hc>"}}"#
            );
            assert_eq!(parse_line(&line), Line::Skip, "{kind}");
        }
        let line = r#"{"type":"assistant","timestamp":"2026-11-25T02:00:00.000Z","cwd":"/p","version":"2.1.329","message":{"model":"claude-opus-5-5","content":[{"type":"text","text":"SENTINEL-BODY-1"},{"type":"tool_use","id":"a","name":"Bash","input":{"command":"hc send t12j \"SENTINEL-BODY-2\""}},{"type":"tool_use","id":"b","name":"Read","input":{"file_path":"/p/src/flow.rs"}},{"type":"tool_use","id":"c","name":"mcp__magpie__bash","input":{"command":"cargo test"}}]}}"#;
        let Line::Record(r) = parse_line(line) else {
            panic!()
        };
        assert_eq!(r.model.as_deref(), Some("claude-opus-5-5"));
        assert_eq!(r.cwd.as_deref(), Some("/p"));
        assert_eq!(r.format.as_deref(), Some("claude 2.1.329"));
        assert_eq!(
            r.events,
            vec![
                Event::Send { to: "t12j".into() },
                Event::Tool {
                    name: "Bash".into(),
                    hint: Some("→ t12j".into())
                },
                Event::Tool {
                    name: "Read".into(),
                    hint: Some("flow.rs".into())
                },
                Event::Tool {
                    name: "mcp__magpie__bash".into(),
                    hint: Some("cargo test".into())
                },
            ]
        );
    }
}
