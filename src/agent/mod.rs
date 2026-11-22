//! 支持的 coding agent 及能力表（DESIGN“启动适配”）。
//!
//! 这里只做能力声明和二进制探测，不启动会话；具体参数拼接在 P3 的适配层。

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// `--version` 只用来展示，不能让一个卡住的二进制拖住 `crew agents`。
const VERSION_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentKind {
    Pi,
    Claude,
    Codex,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Capability {
    pub name: &'static str,
    pub system_prompt: bool,
    pub fixed_skills: bool,
    pub runtime_changes: bool,
    pub memory_tool: &'static str,
    pub note: &'static str,
    pub found: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

impl AgentKind {
    pub const ALL: [AgentKind; 3] = [AgentKind::Pi, AgentKind::Claude, AgentKind::Codex];

    pub fn name(self) -> &'static str {
        match self {
            AgentKind::Pi => "pi",
            AgentKind::Claude => "claude",
            AgentKind::Codex => "codex",
        }
    }

    fn env_override(self) -> &'static str {
        match self {
            AgentKind::Pi => "CREW_PI",
            AgentKind::Claude => "CREW_CLAUDE",
            AgentKind::Codex => "CREW_CODEX",
        }
    }

    pub fn system_prompt(self) -> bool {
        true
    }

    pub fn fixed_skills(self) -> bool {
        match self {
            AgentKind::Pi | AgentKind::Claude => true,
            AgentKind::Codex => false,
        }
    }

    pub fn runtime_changes(self) -> bool {
        matches!(self, AgentKind::Pi)
    }

    pub fn memory_tool(self) -> &'static str {
        match self {
            AgentKind::Pi => "CLI（crew mem）",
            AgentKind::Claude | AgentKind::Codex => "MCP（crew mcp）",
        }
    }

    pub fn note(self) -> &'static str {
        match self {
            AgentKind::Pi => "固定 skill 用 --no-skills + --skill；支持 pi 扩展",
            AgentKind::Claude => "--plugin-dir 只追加 skill，不屏蔽用户级 skill",
            AgentKind::Codex => "不支持固定 skill；系统提示用 -c developer_instructions",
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
            note: self.note(),
            found,
            path: program.map(|path| path.display().to_string()),
            version,
        }
    }
}

/// 运行 `<program> --version`，取第一行非空输出；超时、非 0 退出或没有输出都返回 `None`。
fn probe_version(program: &Path) -> Option<String> {
    let mut child = Command::new(program)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + VERSION_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Ok(None) | Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let output = child.wait_with_output().ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let line = stdout
        .lines()
        .chain(stderr.lines())
        .map(str::trim)
        .find(|line| !line.is_empty())?;
    Some(line.chars().take(120).collect())
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|candidate| is_executable(candidate))
}

fn is_executable(path: &Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_marks_codex_without_fixed_skills() {
        let codex = AgentKind::Codex;
        assert_eq!(codex.name(), "codex");
        assert!(codex.system_prompt());
        assert!(!codex.fixed_skills());
        assert!(!codex.runtime_changes());
    }

    #[test]
    fn missing_override_reports_not_found() {
        // 单元测试不能改进程环境（并行测试会互相影响），只验证解析器本身。
        assert!(!is_executable(Path::new(
            "/definitely/not/a/real/crew-agent"
        )));
        assert_eq!(
            probe_version(Path::new("/definitely/not/a/real/crew-agent")),
            None
        );
    }
}
