//! stdio MCP：逐行 JSON-RPC 2.0，只做协议与工具分发。
//!
//! 工具实现都在 [`tools`]，这里不写业务判断。stdout 只写协议消息；诊断信息写 stderr。

pub mod tools;

use crate::error::{Error, Result};
use crate::infra::home::{CrewHome, StaffName};
use crate::infra::project::Project;
use crate::memory::log::Actor;
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::path::Path;

/// 支持的 MCP 协议版本，按新到旧排列；协商失败时用第一个。
pub const PROTOCOL_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];
pub const LATEST_PROTOCOL: &str = PROTOCOL_VERSIONS[0];

/// MCP 服务的运行上下文。身份固定，工具不接受 staff 参数（Q12）。
#[derive(Debug, Clone)]
pub struct Context {
    pub(crate) home: CrewHome,
    pub(crate) staff: StaffName,
    pub(crate) actor: Actor,
    pub(crate) project: Project,
}

impl Context {
    /// 员工身份固定为 `staff`：MCP 只代表这个员工，pinned 等员工限制照常生效（Q7）。
    pub fn new(home: CrewHome, staff: StaffName, project: Project) -> Self {
        let actor = Actor::Staff(staff.clone());
        Context {
            home,
            staff,
            project,
            actor,
        }
    }
}

#[derive(Debug, Deserialize)]
struct Request {
    #[serde(default)]
    jsonrpc: Option<String>,
    #[serde(default)]
    id: Option<Value>,
    #[serde(default)]
    method: Option<String>,
    #[serde(default)]
    params: Option<Value>,
}

/// `tools/call` 的协议层参数。
///
/// MCP 允许客户端在 params 里附带 `_meta`（例如进度令牌），以后也可能增加别的
/// 扩展字段；这里只取 `name` / `arguments`，未知字段一律忽略。工具参数本身由
/// [`tools`] 严格校验，不受这里放宽的影响。
#[derive(Debug, Deserialize)]
struct CallParams {
    name: String,
    #[serde(default)]
    arguments: Option<Value>,
}

/// 逐行服务 MCP。每读到一行请求，就写一行响应（通知除外）。
pub fn serve<R: BufRead, W: Write>(reader: R, mut writer: W, ctx: &Context) -> Result<()> {
    for line in reader.lines() {
        let line = line.map_err(|e| {
            Error::io(
                "read",
                Path::new("stdin"),
                e,
                "check that the MCP client sends JSON-RPC one line at a time and uses UTF-8 line endings",
            )
        })?;
        if line.trim().is_empty() {
            continue;
        }
        if let Some(response) = handle_line(&line, ctx) {
            let text = serde_json::to_string(&response).map_err(|e| {
                Error::invalid(
                    format!("failed to serialize the MCP response: {e}"),
                    crate::view::INTERNAL_HINT,
                )
            })?;
            writer.write_all(text.as_bytes()).map_err(|e| {
                Error::io(
                    "write",
                    Path::new("stdout"),
                    e,
                    "check that the MCP client is still reading stdout",
                )
            })?;
            writer.write_all(b"\n").map_err(|e| {
                Error::io(
                    "write",
                    Path::new("stdout"),
                    e,
                    "check that the MCP client is still reading stdout",
                )
            })?;
            writer.flush().map_err(|e| {
                Error::io(
                    "flush",
                    Path::new("stdout"),
                    e,
                    "check that the MCP client is still reading stdout",
                )
            })?;
        }
    }
    Ok(())
}

fn handle_line(line: &str, ctx: &Context) -> Option<Value> {
    let request: Request = match serde_json::from_str(line) {
        Ok(request) => request,
        Err(_) => return Some(error_response(Value::Null, -32700, "Parse error")),
    };
    let id = request.id.clone();
    if request.jsonrpc.as_deref() != Some("2.0") || request.method.is_none() {
        return Some(error_response(
            id.unwrap_or(Value::Null),
            -32600,
            "Invalid Request",
        ));
    }
    let Some(id) = id else {
        // JSON-RPC 通知不回复；包括 notifications/initialized。
        return None;
    };
    let method = request.method.as_deref().unwrap_or_default();
    match method {
        "initialize" => Some(success_response(id, initialize(request.params.as_ref()))),
        "notifications/initialized" | "ping" => Some(success_response(id, json!({}))),
        "tools/list" => Some(success_response(
            id,
            json!({ "tools": tools::definitions() }),
        )),
        "tools/call" => Some(call_tool(id, request.params.as_ref(), ctx)),
        _ => Some(error_response(id, -32601, "Method not found")),
    }
}

fn initialize(params: Option<&Value>) -> Value {
    let requested = params
        .and_then(|params| params.get("protocolVersion"))
        .and_then(Value::as_str);
    let version = requested
        .filter(|version| PROTOCOL_VERSIONS.contains(version))
        .unwrap_or(LATEST_PROTOCOL);
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": { "listChanged": false } },
        "serverInfo": {
            "name": "crew",
            "version": env!("CARGO_PKG_VERSION"),
        },
    })
}

fn call_tool(id: Value, params: Option<&Value>, ctx: &Context) -> Value {
    let params = match serde_json::from_value::<CallParams>(params.cloned().unwrap_or(Value::Null))
    {
        Ok(params) => params,
        Err(_) => return error_response(id, -32602, "Invalid params"),
    };
    let arguments = params.arguments.unwrap_or_else(|| json!({}));
    match tools::call(&params.name, arguments, ctx) {
        Ok(text) => success_response(
            id,
            json!({
                "content": [{ "type": "text", "text": text }],
                "isError": false,
            }),
        ),
        Err(err) => success_response(
            id,
            json!({
                "content": [{ "type": "text", "text": err.render() }],
                "isError": true,
            }),
        ),
    }
}

fn success_response(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn error_response(id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": code, "message": message },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn context() -> (tempfile::TempDir, Context) {
        let tmp = tempfile::tempdir().unwrap();
        let home = CrewHome::at(tmp.path()).unwrap();
        let staff = StaffName::parse("fe-dev").unwrap();
        let project = Project::new("/tmp/repo", "/tmp/repo");
        (tmp, Context::new(home, staff, project))
    }

    fn session(ctx: &Context, input: &str) -> Vec<Value> {
        let mut out = Vec::new();
        serve(Cursor::new(input.as_bytes()), &mut out, ctx).unwrap();
        String::from_utf8(out)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn initialize_request(id: u64, version: &str) -> String {
        serde_json::to_string(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "initialize",
            "params": { "protocolVersion": version, "capabilities": {}, "clientInfo": { "name": "t" } },
        }))
        .unwrap()
    }

    #[test]
    fn initialize_negotiates_version() {
        let (_tmp, ctx) = context();
        let out = session(&ctx, &format!("{}\n", initialize_request(1, "2025-03-26")));
        assert_eq!(out.len(), 1);
        assert_eq!(out[0]["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(out[0]["result"]["serverInfo"]["name"], "crew");
    }

    #[test]
    fn initialize_unknown_capabilities_negotiates() {
        let (_tmp, ctx) = context();
        let request = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "capabilities": {
                    "roots": { "listChanged": true },
                    "futureCapability": { "nested": [1, 2, 3] },
                },
                "clientInfo": { "name": "claude", "version": "0", "futureField": true },
                "_meta": { "progressToken": 1 },
            },
        });
        let out = session(
            &ctx,
            &format!("{}\n", serde_json::to_string(&request).unwrap()),
        );
        assert_eq!(out.len(), 1);
        assert_eq!(out[0]["result"]["protocolVersion"], "2025-03-26");
    }

    #[test]
    fn tools_call_params_accept_meta() {
        let (_tmp, ctx) = context();
        let request = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "crew_mem_list",
                "arguments": {},
                "_meta": { "progressToken": 1 },
            },
        });
        let out = session(
            &ctx,
            &format!("{}\n", serde_json::to_string(&request).unwrap()),
        );
        assert_eq!(out.len(), 1);
        assert_eq!(out[0]["id"], 2);
        assert!(out[0].get("error").is_none(), "{}", out[0]);
        assert!(out[0]["result"]["isError"].is_boolean(), "{}", out[0]);
    }

    #[test]
    fn tools_call_still_rejects_unknown_arguments() {
        let (_tmp, ctx) = context();
        let request = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "name": "crew_mem_list",
                "arguments": { "staff": "someone-else" },
                "_meta": { "progressToken": 1 },
            },
        });
        let out = session(
            &ctx,
            &format!("{}\n", serde_json::to_string(&request).unwrap()),
        );
        assert_eq!(out[0]["result"]["isError"], true, "{}", out[0]);
    }

    #[test]
    fn tools_list_has_mem_get() {
        let (_tmp, ctx) = context();
        let out = session(
            &ctx,
            "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/list\"}\n",
        );
        let tools = out[0]["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 10, "工具数量");
        let get = tools
            .iter()
            .find(|tool| tool["name"] == "crew_mem_get")
            .expect("crew_mem_get 必须在工具列表里");
        assert_eq!(get["inputSchema"]["required"], json!(["ids"]));
        let add = tools
            .iter()
            .find(|tool| tool["name"] == "crew_mem_add")
            .unwrap();
        assert_eq!(add["inputSchema"]["required"], json!(["title", "text"]));
        let update = tools
            .iter()
            .find(|tool| tool["name"] == "crew_mem_update")
            .unwrap();
        assert_eq!(
            update["inputSchema"]["required"],
            json!(["id"]),
            "text 改成可选：可以只改标题、项目或期限"
        );
        // 描述里的数字跟着常量走：阈值是「及以上」才要列出，一轮只列这么多个。
        let description = add["inputSchema"]["properties"]["not_same_as"]["description"]
            .as_str()
            .unwrap();
        let threshold = crate::memory::similar::CANDIDATE_THRESHOLD;
        let cap = crate::memory::similar::MAX_CANDIDATES;
        assert!(
            description.contains(&format!("at or above {threshold}")),
            "{description}"
        );
        assert!(
            description.contains(&format!("At most {cap} are shown")),
            "{description}"
        );
    }

    #[test]
    fn mem_get_returns_full_entries_only_for_self() {
        let (tmp, ctx) = context();
        let own = ctx.home.staff(&ctx.staff).memory_toml();
        std::fs::create_dir_all(own.parent().unwrap()).unwrap();
        std::fs::write(
            &own,
            "[[entry]]\nid = \"0001\"\ntitle = \"绕过 lsd\"\ntext = \"脚本里用 command ls\"\nproject = \"/tmp/repo\"\ncreated = 2026-11-20\n\n",
        )
        .unwrap();
        let other = StaffName::parse("be-dev").unwrap();
        let other_path = ctx.home.staff(&other).memory_toml();
        std::fs::create_dir_all(other_path.parent().unwrap()).unwrap();
        std::fs::write(
            &other_path,
            "[[entry]]\nid = \"0002\"\ntitle = \"别人的\"\ntext = \"另一条\"\ncreated = 2026-11-20\n\n",
        )
        .unwrap();

        let call = |id: u64, ids: Value| {
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": "tools/call",
                "params": { "name": "crew_mem_get", "arguments": { "ids": ids } },
            })
        };
        let input = format!(
            "{}\n{}\n",
            serde_json::to_string(&call(1, json!(["0001"]))).unwrap(),
            serde_json::to_string(&call(2, json!(["0002"]))).unwrap()
        );
        let out = session(&ctx, &input);
        assert_eq!(out.len(), 2);

        assert_eq!(out[0]["result"]["isError"], false, "{}", out[0]);
        let text = out[0]["result"]["content"][0]["text"].as_str().unwrap();
        let entries: Value = serde_json::from_str(text).unwrap();
        assert_eq!(entries[0]["id"], "0001");
        assert_eq!(entries[0]["title"], "绕过 lsd");
        assert_eq!(entries[0]["text"], "脚本里用 command ls");
        assert_eq!(entries[0]["project"], "/tmp/repo");
        assert_eq!(entries[0]["injected"], true);

        // 别人的条目对自己不可见。
        assert_eq!(out[1]["result"]["isError"], true, "{}", out[1]);
        let text = out[1]["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("no memory with id 0002"), "{text}");
        assert!(text.contains("\nhint: "), "{text}");
        let _ = tmp;
    }

    #[test]
    fn unknown_version_falls_back() {
        let (_tmp, ctx) = context();
        let out = session(&ctx, &format!("{}\n", initialize_request(1, "2099-01-01")));
        assert_eq!(out[0]["result"]["protocolVersion"], LATEST_PROTOCOL);
    }

    #[test]
    fn unknown_method_32601() {
        let (_tmp, ctx) = context();
        let out = session(
            &ctx,
            "{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"no/such\"}\n",
        );
        assert_eq!(out[0]["id"], 7);
        assert_eq!(out[0]["error"]["code"], -32601);
    }

    #[test]
    fn parse_error_32700() {
        let (_tmp, ctx) = context();
        let out = session(&ctx, "not json\n");
        assert_eq!(out.len(), 1);
        assert_eq!(out[0]["id"], Value::Null);
        assert_eq!(out[0]["error"]["code"], -32700);
    }

    #[test]
    fn notifications_get_no_response() {
        let (_tmp, ctx) = context();
        let out = session(
            &ctx,
            "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n\
             {\"jsonrpc\":\"2.0\",\"method\":\"notifications/other\"}\n\
             {\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}\n",
        );
        assert_eq!(out.len(), 1);
        assert_eq!(out[0]["id"], 2);
        assert_eq!(out[0]["result"], json!({}));
    }

    #[test]
    fn stdout_only_protocol_lines() {
        let (_tmp, ctx) = context();
        let input = format!(
            "{}\n\
             {{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}}\n\
             {{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/list\"}}\n",
            initialize_request(1, "2025-06-18")
        );
        let mut out = Vec::new();
        serve(Cursor::new(input.as_bytes()), &mut out, &ctx).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert_eq!(text.lines().count(), 2);
        for line in text.lines() {
            let value: Value = serde_json::from_str(line).unwrap();
            assert_eq!(value["jsonrpc"], "2.0");
        }
    }
}
