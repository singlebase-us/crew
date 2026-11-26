//! 参数拼接：`Prompt`、`Ctx`、`Launch` 和三家适配层共用的基础部分。
//!
//! 会话 ID 的形状在 `session`，程序路径的解析在 `binary`。

use super::{AgentKind, Session, claude, codex, pi};
use crate::config::mcp::ResolvedServer;
use crate::config::skills::ResolvedSkill;
use crate::error::{Error, Result};
use crate::infra::home::StaffName;
use crate::staff::profile::Profile;
use std::path::{Path, PathBuf};

/// 交给 agent 的两段文本：系统提示与首条消息（`prompt` 模块生成）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prompt {
    pub system: String,
    /// 系统提示已写进的文件（原生 Windows，[`prompt_via_file`]）。`Some` 时 pi、claude 在 argv 里
    /// 只传这个路径；codex 没有读文件的参数，忽略它。
    pub system_file: Option<PathBuf>,
    /// `None`：前台交互模式，argv 末尾不带 `--` 和消息，用户在会话里自己输入。
    pub first_message: Option<String>,
}

/// 系统提示是否写成文件、argv 只传路径（PLAN §3.6）：只有 pi、claude 且 `os`
/// （`std::env::consts::OS` 的取值）是原生 Windows 时为真。
pub fn prompt_via_file(kind: AgentKind, os: &str) -> bool {
    os == "windows" && matches!(kind, AgentKind::Pi | AgentKind::Claude)
}

/// 拼参数需要、但不在 profile 里的上下文。全部由调用方（`run`）事先解析好，
/// 适配层因此是纯函数。
#[derive(Debug, Clone)]
pub struct Ctx<'a> {
    /// agent 二进制的绝对路径（[`AgentKind::program`]）。
    pub program: &'a Path,
    /// 数据目录绝对路径，经 env 包装传给员工（`CREW_HOME`）。
    pub crew_home: &'a Path,
    pub staff: &'a StaffName,
    /// crew 自身的绝对路径：三种 agent 按会话注册的 `crew mcp` 都用它启动，不依赖 PATH。
    pub crew_exe: &'a Path,
    /// 调用方的 PATH：pi、codex 装在 nvm 下，脚本头是 `#!/usr/bin/env node`，需要它。
    pub path_env: &'a str,
    /// 已解析的固定 skill（`skills::Resolver::resolve_all`）。
    pub skills: &'a [ResolvedSkill],
    /// claude 的插件目录（[`claude::write_plugin_dir`] 的结果）；没有 skill 时为 `None`。
    pub claude_plugin_dir: Option<&'a Path>,
    /// 额外 MCP 服务器（PLAN §3.5，`mcpconf::resolve` 的结果）。
    pub mcp: &'a [ResolvedServer],
    /// pi 的 MCP 扩展文件（[`pi::write_extension`] 的结果）；pi 上岗时总有，其他 agent 为 `None`。
    pub pi_extension: Option<&'a Path>,
    /// pi 的 Commander 扩展入口（[`pi::write_commander`] 的结果）；只有 role = commander 的 pi 员工有。
    pub pi_commander: Option<&'a Path>,
    /// 会话参数（PLAN §4.15）；`None` 时不加（前台交互模式、codex 新上岗）。
    pub session: Option<&'a Session>,
}

/// 一次上岗的完整启动方式：`env` 包装之前的程序、参数和额外环境变量。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    pub program: String,
    pub args: Vec<String>,
    /// 按顺序写进 `env` 包装的变量。
    pub env: Vec<(String, String)>,
}

/// `env` 用绝对路径，不依赖 hc core 的 PATH 能否找到它。
pub const ENV_PROGRAM: &str = "/usr/bin/env";

impl Launch {
    /// 交给 `hc run --` 的 argv：`/usr/bin/env K=V… <agent> <参数…>`。
    /// hc CLI 不能传环境变量（PLAN §3.4），所以用 env 包装注入 PATH、CREW_HOME、CREW_STAFF。
    pub fn wrapped_argv(&self) -> Result<Vec<String>> {
        // env 把第一个含 `=` 的参数之后的第一个不含 `=` 的参数当作命令；程序路径里有 `=` 会被误当成变量。
        if self.program.contains('=') {
            return Err(Error::invalid(
                format!(
                    "agent path {} contains '=', so env cannot launch it",
                    self.program
                ),
                "install the agent at a path without '='; you can also point CREW_PI / CREW_CLAUDE / CREW_CODEX at a symlink",
            ));
        }
        let mut argv = Vec::with_capacity(self.env.len() + self.args.len() + 2);
        argv.push(ENV_PROGRAM.to_owned());
        argv.extend(self.env.iter().map(|(k, v)| format!("{k}={v}")));
        argv.push(self.program.clone());
        argv.extend(self.args.iter().cloned());
        Ok(argv)
    }
}

/// 按 profile 的 agent 分派到对应适配层。
pub fn launch(profile: &Profile, prompt: &Prompt, ctx: &Ctx) -> Result<Launch> {
    match AgentKind::from(profile.agent) {
        AgentKind::Pi => pi::launch(profile, prompt, ctx),
        AgentKind::Claude => claude::launch(profile, prompt, ctx),
        AgentKind::Codex => codex::launch(profile, prompt, ctx),
    }
}

/// 三家共用的部分：程序路径和基础环境变量。
pub(super) fn base(ctx: &Ctx) -> Result<Launch> {
    Ok(Launch {
        program: utf8(ctx.program)?.to_owned(),
        args: Vec::new(),
        env: vec![
            ("PATH".to_owned(), ctx.path_env.to_owned()),
            ("CREW_HOME".to_owned(), utf8(ctx.crew_home)?.to_owned()),
            ("CREW_STAFF".to_owned(), ctx.staff.as_str().to_owned()),
        ],
    })
}

/// `crew mcp` 的启动方式：身份用 `--staff` 显式传入；`CREW_HOME` 也显式写进服务器环境，
/// 因为 MCP 客户端不一定把自己的环境变量原样传给子进程（codex 默认只传少数几个）。
pub(super) struct McpServer {
    pub(super) command: String,
    pub(super) args: Vec<String>,
    pub(super) crew_home: String,
}

pub(super) fn mcp_server(ctx: &Ctx) -> Result<McpServer> {
    mcp_server_for(ctx.crew_exe, ctx.crew_home, ctx.staff)
}

/// 同 [`mcp_server`]，给还没有 [`Ctx`] 的调用方（pi 的扩展文件在拼 argv 之前写）。
pub(super) fn mcp_server_for(
    crew_exe: &Path,
    crew_home: &Path,
    staff: &StaffName,
) -> Result<McpServer> {
    Ok(McpServer {
        command: utf8(crew_exe)?.to_owned(),
        args: vec![
            "mcp".to_owned(),
            "--staff".to_owned(),
            staff.as_str().to_owned(),
        ],
        crew_home: utf8(crew_home)?.to_owned(),
    })
}

/// argv 与 `--dry-run --json` 都需要文本，非 UTF-8 路径直接拒绝，不做有损转换。
pub(super) fn utf8(path: &Path) -> Result<&str> {
    path.to_str().ok_or_else(|| {
        Error::invalid(
            format!(
                "path {} is not UTF-8, so it cannot go into the launch args",
                path.display()
            ),
            "move the files involved under a path that is all UTF-8",
        )
    })
}
