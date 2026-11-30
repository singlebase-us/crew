//! 适配层自己控制的参数，以及按适配层的拼法给 argv 分段（PLAN §3.4、§4.11）。

/// 适配层自己控制的参数，不允许出现在 `profile.args` 里（PLAN §3.4）。
/// `lint` 报告它们，`run` 在调用 hc 之前拒绝它们。
pub(crate) const FORBIDDEN_ARGS: [&str; 23] = [
    "-p",
    "--print",
    "--append-system-prompt",
    "--system-prompt",
    // 原生 Windows 上适配层改传文件（PLAN §3.6）；和适配层的提示参数冲突，列表不分平台。
    "--append-system-prompt-file",
    "--system-prompt-file",
    "--model",
    "-m",
    "--skill",
    "--no-skills",
    "--plugin-dir",
    "--mcp-config",
    // pi 的记忆工具走 crew 注册的 MCP（DESIGN 第 22 条），关掉 MCP 员工就写不了记忆。
    "--no-mcp",
    "--no-daemon",
    "developer_instructions",
    // 会话由适配层预设或恢复（PLAN §4.15）。
    "--session-id",
    "--session",
    "--resume",
    "--continue",
    "--no-session",
    // 推理强度由 profile 的 effort 字段控制（pi、claude、codex 各自的参数）。
    "--thinking",
    "--effort",
    "model_reasoning_effort",
];

/// 由 effort 字段代替的那几个参数。
const EFFORT_ARGS: [&str; 3] = ["--thinking", "--effort", "model_reasoning_effort"];

/// argv 里一个参数属于哪一段：原生 Windows 的命令行预算超了时按段报大小（PLAN §4.11 第 5 项）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArgPart {
    /// 系统提示的参数：codex 的 `-c developer_instructions=…`，pi、claude 的提示参数（原生 Windows 上是文件路径）。
    SystemPrompt,
    /// 末尾的 `--` 和首条消息。
    FirstMessage,
    /// MCP 配置：claude 的 `--mcp-config`、codex 的 `-c mcp_servers.…`、pi 的 MCP 扩展 `-e`。
    Mcp,
    /// 其余参数（模型、skill、profile.args 等）。
    Other,
}

/// 按适配层拼参数的方式给 [`Launch::args`](super::argv::Launch::args) 的每个参数归段，参数名连同它的值归到同一段。
/// `first_message`：argv 是否以 `-- <首条消息>` 结尾（[`Prompt::first_message`](super::argv::Prompt::first_message) 为 `Some`）。
/// 只用来报告各段大小，总数不依赖它。
pub fn arg_parts(args: &[String], first_message: bool) -> Vec<ArgPart> {
    let mut parts = vec![ArgPart::Other; args.len()];
    for i in 1..args.len() {
        let (flag, value) = (args[i - 1].as_str(), args[i].as_str());
        let part = match flag {
            "--append-system-prompt" | "--append-system-prompt-file" => ArgPart::SystemPrompt,
            "--mcp-config" | "-e" => ArgPart::Mcp,
            "-c" if value.starts_with("developer_instructions=") => ArgPart::SystemPrompt,
            "-c" if value.starts_with("mcp_servers.") => ArgPart::Mcp,
            _ => continue,
        };
        parts[i - 1] = part;
        parts[i] = part;
    }
    if first_message && args.len() >= 2 && args[args.len() - 2] == "--" {
        let n = args.len();
        parts[n - 2] = ArgPart::FirstMessage;
        parts[n - 1] = ArgPart::FirstMessage;
    }
    parts
}

/// `arg`（或 `name=value` 形式的 `name`）是适配层控制的参数时返回它的名字。
pub fn forbidden_arg(arg: &str) -> Option<&'static str> {
    let name = arg.split_once('=').map_or(arg, |(name, _)| name);
    FORBIDDEN_ARGS.iter().find(|item| **item == name).copied()
}

/// `profile.args` 里出现适配层控制的参数时的统一文案（message 与 hint）。
/// `crew hire` 的拒绝与 `crew lint` 的报告共用，lint 版另在 hint 后追加 `, then run crew lint`。
pub fn forbidden_arg_text(name: &str) -> (String, String) {
    (
        format!("args contain {name}, which the adapter controls"),
        forbidden_arg_hint(name),
    )
}

/// 该参数的替代写法；`crew run` 的拒绝也用它。
pub fn forbidden_arg_hint(name: &str) -> String {
    if EFFORT_ARGS.contains(&name) {
        format!(
            "remove {name} and its value from args in profile.toml and set effort = \"<{}>\" instead",
            EFFORT_VALUES
        )
    } else {
        "remove it in profile.toml (use the model field for the model and the skills field for skills)"
            .to_owned()
    }
}

/// effort 的可选值，写进 hint。
pub(super) const EFFORT_VALUES: &str = "low|medium|high|xhigh|max";
