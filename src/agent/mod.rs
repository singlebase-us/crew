//! 支持的 coding agent 及能力表（DESIGN“启动适配”）。
//!
//! 这里做能力声明和二进制解析，不启动会话。各 agent 的参数名只出现在
//! `pi.rs` / `claude.rs` / `codex.rs` 里（PLAN §3.4）；启动交给 `hc.rs`。
//!
//! 参数拼接在 `argv`，会话文件在 `session`，保留参数在 `reserved`，二进制查找在 `binary`。

pub mod claude;
pub mod codex;
pub mod pi;

mod argv;
mod binary;
mod reserved;
mod session;
#[cfg(test)]
pub(crate) mod tests;

pub use argv::{Ctx, ENV_PROGRAM, Launch, Prompt, launch, prompt_via_file};
// 这张表只有 arch_tests（unix 上的测试构建）读。
#[cfg(all(test, unix))]
pub(crate) use reserved::FORBIDDEN_ARGS;
pub use reserved::{ArgPart, arg_parts, forbidden_arg, forbidden_arg_hint, forbidden_arg_text};
pub use session::{Session, is_session_id, session_from_argv};

pub use crate::staff::profile::{Agent, Effort};
use argv::{McpServer, base, mcp_server, utf8};
use binary::{find_in_path, is_executable, probe_version};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Capability {
    pub name: &'static str,
    pub system_prompt: bool,
    pub fixed_skills: bool,
    pub runtime_changes: bool,
    pub memory_tool: &'static str,
    pub note: String,
    pub found: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

impl Agent {
    /// hc 在终端里检测到的前台程序名（`hc ls --json` 的 `agent`）对应哪个 agent；
    /// 不是这三个的（shell、`env` 等）返回 `None`。hc 报的是程序名，不是 argv（PLAN §4.16）。
    pub fn from_hc_agent(agent: &str) -> Option<Agent> {
        Agent::ALL.into_iter().find(|k| k.name() == agent)
    }

    /// 覆盖二进制路径的环境变量名（测试和非标准安装用）。
    pub fn env_override(self) -> &'static str {
        match self {
            Agent::Pi => "CREW_PI",
            Agent::Claude => "CREW_CLAUDE",
            Agent::Codex => "CREW_CODEX",
        }
    }

    pub fn system_prompt(self) -> bool {
        true
    }

    /// agent 自己会扫描的用户级 skill 目录（DESIGN 第 11 条）。这些目录里已有的 skill，
    /// crew 不再传参，免得 agent 读两遍；codex 只能用这里的 skill。
    pub fn native_skill_dirs(self, user_home: &Path) -> Vec<PathBuf> {
        let dirs: &[&str] = match self {
            Agent::Pi => &[".pi/agent/skills", ".agents/skills"],
            Agent::Claude => &[".claude/skills"],
            Agent::Codex => &[".agents/skills", ".codex/skills"],
        };
        dirs.iter()
            .map(|d| crate::infra::home::under_user_home(user_home, d))
            .collect()
    }

    pub fn fixed_skills(self) -> bool {
        match self {
            Agent::Pi | Agent::Claude => true,
            Agent::Codex => false,
        }
    }

    pub fn runtime_changes(self) -> bool {
        matches!(self, Agent::Pi)
    }

    /// 三种 agent 的员工都只经 MCP 写自己的数据（DESIGN 第 22 条）。
    pub fn memory_tool(self) -> &'static str {
        "MCP (crew mcp)"
    }

    /// `crew agents` 的说明列。`os` 是 `std::env::consts::OS` 的取值：原生 Windows 上 codex
    /// 追加命令行预算的说明（PLAN §4.11 第 12 项），其他平台不变。
    pub fn note(self, os: &str) -> String {
        let note = self.base_note();
        if self == Agent::Codex && os == "windows" {
            format!("{note}; {CODEX_WINDOWS_NOTE}")
        } else {
            note.to_owned()
        }
    }

    fn base_note(self) -> &'static str {
        match self {
            Agent::Pi => {
                "fixed skills: only the ones pi cannot discover itself are appended with --skill; pi extensions are supported; crew mcp registers per session through a generated -e extension (pi.registerMcpServer, tools exposed directly)"
            }
            Agent::Claude => {
                "--plugin-dir only appends skills that are not in ~/.claude/skills and does not hide user-level skills; crew mcp registers per session with --mcp-config"
            }
            Agent::Codex => {
                "skills cannot be loaded per session: skills may only reference the ones in the directories codex scans itself (~/.agents/skills, ~/.codex/skills) and crew only checks them; the system prompt goes through -c developer_instructions; crew mcp registers per session with -c mcp_servers.crew and preapproves its tools. Codex bypasses approvals and sandboxing unless profile.args or crew run arguments set an approval or sandbox option"
            }
        }
    }

    /// 解析二进制位置并生成一行能力表。`CREW_PI` / `CREW_CLAUDE` / `CREW_CODEX` 可覆盖路径。
    pub fn capability(self) -> Capability {
        let program = std::env::var_os(self.env_override())
            .map(PathBuf::from)
            .or_else(|| find_in_path(self.name()));
        let found = program.as_deref().is_some_and(is_executable);
        let version = program.as_deref().filter(|_| found).and_then(probe_version);
        Capability {
            name: self.name(),
            system_prompt: self.system_prompt(),
            fixed_skills: self.fixed_skills(),
            runtime_changes: self.runtime_changes(),
            memory_tool: self.memory_tool(),
            note: self.note(std::env::consts::OS),
            found,
            path: program.map(|path| path.display().to_string()),
            version,
        }
    }
}

/// effort 与 profile 其他字段冲突时的文案（message 与 hint）；`None` 表示没有冲突。
/// 现在只有一种：pi 的 `model` 带 `:<thinking>` 后缀，又写了 effort，两处都在定 thinking 档位。
/// 三种 agent 都接受 effort 的全部五档（PLAN §4.25 的核对表），所以不按档位拒绝。
/// `crew lint` 报告它，`crew run` 拒绝启动，网页招聘与改档案拒绝写入。
pub fn effort_conflict(
    agent: Agent,
    model: Option<&str>,
    effort: Option<Effort>,
) -> Option<(String, String)> {
    let effort = effort?;
    let model = model?;
    if agent != Agent::Pi {
        return None;
    }
    let suffix = pi::model_thinking(model)?;
    Some((
        format!(
            "model = {model:?} already sets the pi thinking level with :{suffix}, which conflicts with effort = \"{}\"",
            effort.as_str()
        ),
        format!(
            "keep one in profile.toml: drop the :{suffix} suffix from model, or remove effort (values: {})",
            reserved::EFFORT_VALUES
        ),
    ))
}

/// 原生 Windows 上 codex 的 `crew agents` 说明末尾追加的话。
const CODEX_WINDOWS_NOTE: &str = "on native Windows, crew refuses to start the staff member when the command line exceeds 30000 UTF-16 units and nothing is truncated; WSL2 has no such limit";
