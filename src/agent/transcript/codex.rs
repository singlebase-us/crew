//! codex 会话格式（codex 0.169.0，PLAN §4.17）：`type` + `payload.type` 区分记录。
//!
//! `event_msg`、`compacted`、`function_call_output` 里有消息的副本，跳过。

use super::{Event, Line, Record, file_tool, recv_from, shell_events, str_at, tool_event, ts_ms};
use serde_json::Value;

/// 已知的 `cli_version` 前缀（本机实测 0.169.0、0.170.0）。
const KNOWN_VERSIONS: [&str; 2] = ["0.169.", "0.170."];

pub fn parse_line(line: &str) -> Line {
    let Ok(value) = serde_json::from_str::<Value>(line) else {
        return Line::Bad(None);
    };
    let Some(kind) = str_at(&value, "type") else {
        return Line::Bad(Some("type"));
    };
    if !matches!(kind, "session_meta" | "turn_context" | "response_item") {
        return Line::Skip;
    }
    let Some(ts) = value.get("timestamp").and_then(ts_ms) else {
        return Line::Bad(Some("timestamp"));
    };
    let Some(payload) = value.get("payload") else {
        return Line::Bad(Some("payload"));
    };
    let mut record = Record {
        ts_ms: Some(ts),
        ..Record::default()
    };
    match kind {
        "session_meta" => {
            let version = str_at(payload, "cli_version");
            record.cwd = str_at(payload, "cwd").map(str::to_owned);
            record.format = Some(match version {
                Some(v) => format!("codex {v}"),
                None => "codex".to_owned(),
            });
            record.known_format =
                Some(version.is_some_and(|v| KNOWN_VERSIONS.iter().any(|k| v.starts_with(k))));
        }
        "turn_context" => match str_at(payload, "model") {
            Some(model) => record.model = Some(model.to_owned()),
            None => return Line::Bad(Some("payload.model")),
        },
        _ => match response_item(payload) {
            Ok(events) => record.events = events,
            Err(missing) => return Line::Bad(Some(missing)),
        },
    }
    Line::Record(record)
}

fn response_item(payload: &Value) -> Result<Vec<Event>, &'static str> {
    let Some(item) = str_at(payload, "type") else {
        return Err("payload.type");
    };
    let name = || str_at(payload, "name").ok_or("payload.name");
    Ok(match item {
        "function_call" => {
            let name = name()?;
            let Some(arguments) = str_at(payload, "arguments") else {
                return Err("payload.arguments");
            };
            if name != "exec_command" {
                return Ok(vec![tool_event(name, None)]);
            }
            // arguments 是 JSON 字符串。模型偶尔给出不合法的 JSON（本机实测约千分之一），
            // 那是这一次调用的问题，不是格式变化：只记工具，不记提示。
            match serde_json::from_str::<Value>(arguments) {
                Ok(args) => match str_at(&args, "cmd") {
                    Some(cmd) => shell_events(name, cmd),
                    None => return Err("payload.arguments.cmd"),
                },
                Err(_) => vec![tool_event(name, None)],
            }
        }
        // apply_patch 的 input 是补丁原文：只取文件头里的文件名，里面的 `hc send` 字样不算。
        "custom_tool_call" => {
            let name = name()?;
            if name != "apply_patch" {
                return Ok(vec![tool_event(name, None)]);
            }
            let Some(input) = str_at(payload, "input") else {
                return Err("payload.input");
            };
            let files: Vec<&str> = input.lines().filter_map(patch_file).collect();
            if files.is_empty() {
                vec![tool_event(name, None)]
            } else {
                files
                    .into_iter()
                    .map(|f| file_tool(name, Some(f)))
                    .collect()
            }
        }
        "message" if str_at(payload, "role") == Some("user") => {
            let Some(items) = payload.get("content").and_then(Value::as_array) else {
                return Err("payload.content");
            };
            items
                .iter()
                .filter(|i| str_at(i, "type") == Some("input_text"))
                .filter_map(|i| str_at(i, "text"))
                .filter_map(recv_from)
                .map(|from| Event::Recv { from })
                .collect()
        }
        _ => Vec::new(),
    })
}

fn patch_file(line: &str) -> Option<&str> {
    ["*** Add File: ", "*** Update File: ", "*** Delete File: "]
        .iter()
        .find_map(|p| line.strip_prefix(p))
        .map(str::trim)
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
    fn send_from_exec_command_cmd() {
        let line = r#"{"timestamp":"2026-11-25T02:00:00.000Z","type":"response_item","payload":{"type":"function_call","name":"exec_command","arguments":"{\"cmd\":\"hc send --timeout 5 t12j \\\"SENTINEL-BODY-1\\\"\",\"workdir\":\"/p\"}"}}"#;
        assert_eq!(
            events(line),
            vec![
                Event::Send { to: "t12j".into() },
                Event::Tool {
                    name: "exec_command".into(),
                    hint: Some("→ t12j".into())
                },
            ]
        );
        let recv = r#"{"timestamp":"2026-11-25T02:00:00.000Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"<hc from=\"t4x\">SENTINEL-BODY-2</hc>"}]}}"#;
        assert_eq!(events(recv), vec![Event::Recv { from: "t4x".into() }]);
        // 副本不算。
        for line in [
            r#"{"timestamp":"2026-11-25T02:00:00.000Z","type":"event_msg","payload":{"type":"user_message","message":"<hc from=\"t4x\">x</hc>"}}"#,
            r#"{"timestamp":"2026-11-25T02:00:00.000Z","type":"compacted","payload":{"message":"<hc from=\"t4x\">x</hc>"}}"#,
        ] {
            assert_eq!(parse_line(line), Line::Skip);
        }
        let output = r#"{"timestamp":"2026-11-25T02:00:00.000Z","type":"response_item","payload":{"type":"function_call_output","output":"<hc from=\"t4x\">x</hc>"}}"#;
        assert_eq!(events(output), vec![]);
        let Line::Record(r) = parse_line(
            r#"{"timestamp":"2026-11-25T02:00:00.000Z","type":"turn_context","payload":{"model":"gpt-5.5-codex"}}"#,
        ) else {
            panic!()
        };
        assert_eq!(r.model.as_deref(), Some("gpt-5.5-codex"));
    }

    #[test]
    fn apply_patch_text_not_counted() {
        let line = r#"{"timestamp":"2026-11-25T02:00:00.000Z","type":"response_item","payload":{"type":"custom_tool_call","name":"apply_patch","input":"*** Begin Patch\n*** Update File: /p/src/flow.rs\n@@\n-SENTINEL-BODY-1\n+hc send t12j \"SENTINEL-BODY-2\"\n*** End Patch\n"}}"#;
        assert_eq!(
            events(line),
            vec![Event::Tool {
                name: "apply_patch".into(),
                hint: Some("flow.rs".into())
            }]
        );
    }

    #[test]
    fn session_meta_version() {
        let Line::Record(r) = parse_line(
            r#"{"timestamp":"2026-11-25T02:00:00.000Z","type":"session_meta","payload":{"id":"x","cwd":"/p","cli_version":"0.169.0"}}"#,
        ) else {
            panic!()
        };
        assert_eq!(r.cwd.as_deref(), Some("/p"));
        assert_eq!(r.format.as_deref(), Some("codex 0.169.0"));
        assert_eq!(r.known_format, Some(true));
        assert_eq!(
            parse_line(
                r#"{"timestamp":"2026-11-25T02:00:00.000Z","type":"response_item","payload":{"type":"function_call","name":"exec_command","arguments":"{\"command\":\"x\"}"}}"#
            ),
            Line::Bad(Some("payload.arguments.cmd"))
        );
    }
}
