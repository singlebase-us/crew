//! 支持的 coding agent 及能力表（DESIGN“启动适配”）。
//!
//! 这里做能力声明、二进制解析与参数拼接，不启动会话。各 agent 的参数名只出现在
//! `pi.rs` / `claude.rs` / `codex.rs` 里（PLAN §3.4）；启动交给 `hc.rs`。

pub mod claude;
pub mod codex;
pub mod pi;

use crate::error::{Error, Result};
use crate::home::StaffName;
use crate::mcpconf::ResolvedServer;
use crate::profile::{Agent, Profile};
use crate::skills::ResolvedSkill;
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
    pub note: String,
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

    /// 覆盖二进制路径的环境变量名（测试和非标准安装用）。
    pub fn env_override(self) -> &'static str {
        match self {
            AgentKind::Pi => "CREW_PI",
            AgentKind::Claude => "CREW_CLAUDE",
            AgentKind::Codex => "CREW_CODEX",
        }
    }

    pub fn system_prompt(self) -> bool {
        true
    }

    /// agent 自己会扫描的用户级 skill 目录（DESIGN 第 11 条）。这些目录里已有的 skill，
    /// crew 不再传参，免得 agent 读两遍；codex 只能用这里的 skill。
    pub fn native_skill_dirs(self, user_home: &Path) -> Vec<PathBuf> {
        let dirs: &[&str] = match self {
            AgentKind::Pi => &[".pi/agent/skills", ".agents/skills"],
            AgentKind::Claude => &[".claude/skills"],
            AgentKind::Codex => &[".agents/skills", ".codex/skills"],
        };
        dirs.iter()
            .map(|d| crate::home::under_user_home(user_home, d))
            .collect()
    }

    /// crew 安装自带 skill 的目录（DESIGN 第 18 条、PLAN §4.13）。每个 agent 只有一个：pi、codex 都扫描
    /// `~/.agents/skills`，共用它；不写 `~/.pi/agent/skills`、`~/.codex/skills`，否则同一个 agent 会读到两份。
    pub fn skill_install_dir(self, user_home: &Path) -> PathBuf {
        let dir = match self {
            AgentKind::Pi | AgentKind::Codex => ".agents/skills",
            AgentKind::Claude => ".claude/skills",
        };
        crate::home::under_user_home(user_home, dir)
    }

    /// agent 的用户级配置目录。用来判断「装过这个 agent」：外壳经 `wsl.exe --exec` 拉起的
    /// crew 不加载 shell 配置，nvm 装的 agent 往往不在 PATH 上（PLAN §4.13「检测哪些 agent 装了」）。
    pub fn config_dir(self, user_home: &Path) -> PathBuf {
        let dir = match self {
            AgentKind::Pi => ".pi",
            AgentKind::Claude => ".claude",
            AgentKind::Codex => ".codex",
        };
        crate::home::under_user_home(user_home, dir)
    }

    /// 找二进制但不执行它：覆盖变量（`CREW_PI` 等）指向的文件存在，或 `path_env` 里有。
    /// 和 [`AgentKind::capability`] 不同，不跑 `--version`：skill 状态页每次刷新都调用，不该起子进程。
    /// 原生 Windows 上只有 npm 的 `.cmd` 包装也算找到：那说明装了，只是上岗时不能用它启动。
    pub fn locate(self, path_env: Option<&std::ffi::OsStr>) -> Option<PathBuf> {
        locate_with(
            self,
            std::env::var_os(self.env_override()).as_deref(),
            path_env,
        )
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

    /// `crew agents` 的说明列。`os` 是 `std::env::consts::OS` 的取值：原生 Windows 上 codex
    /// 追加命令行预算的说明（PLAN §4.11 第 12 项），其他平台不变。
    pub fn note(self, os: &str) -> String {
        let note = self.base_note();
        if self == AgentKind::Codex && os == "windows" {
            format!("{note}；{CODEX_WINDOWS_NOTE}")
        } else {
            note.to_owned()
        }
    }

    fn base_note(self) -> &'static str {
        match self {
            AgentKind::Pi => {
                "固定 skill：pi 自己发现不了的才用 --skill 追加；支持 pi 扩展；不注册 MCP，记忆用 crew mem 命令（Q11）"
            }
            AgentKind::Claude => {
                "--plugin-dir 只追加 ~/.claude/skills 里没有的 skill，不屏蔽用户级 skill；crew mcp 用 --mcp-config 按会话注册"
            }
            AgentKind::Codex => {
                "不能按会话加载 skill：skills 只能引用 codex 自己会扫描的目录（~/.agents/skills、~/.codex/skills）里的，crew 只校验；系统提示用 -c developer_instructions；crew mcp 用 -c mcp_servers.crew 按会话注册，并只对它放行工具审批"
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

impl From<Agent> for AgentKind {
    fn from(agent: Agent) -> Self {
        match agent {
            Agent::Pi => AgentKind::Pi,
            Agent::Claude => AgentKind::Claude,
            Agent::Codex => AgentKind::Codex,
        }
    }
}

impl AgentKind {
    /// 上岗用的二进制绝对路径：`CREW_PI` 等覆盖变量优先，否则在 `path_env`（调用方的 PATH）里找。
    /// 找不到或不可执行时返回 `External`（exit 3），在调用 hc 之前就拒绝。
    pub fn program(
        self,
        override_value: Option<&std::ffi::OsStr>,
        path_env: Option<&std::ffi::OsStr>,
    ) -> Result<PathBuf> {
        let candidate = match override_value.filter(|v| !v.is_empty()) {
            Some(value) => Some(
                std::path::absolute(value)
                    .map_err(|e| Error::io("解析路径", Path::new(value), e, "改用绝对路径"))?,
            ),
            None => match path_env.map(|path| lookup_in(self.name(), path)) {
                Some(Lookup::Found(program)) => Some(program),
                Some(Lookup::ScriptOnly(script)) => return Err(script_refused(self, &script)),
                Some(Lookup::NotFound) | None => None,
            },
        };
        match candidate {
            Some(program) if is_executable(&program) => Ok(program),
            Some(program) if cfg!(windows) && is_script_wrapper(&program) => {
                Err(script_refused(self, &program))
            }
            Some(program) => Err(Error::external(
                format!(
                    "{} 不是可执行文件（来自 {}）",
                    program.display(),
                    self.env_override()
                ),
                format!(
                    "检查 {} 指向的路径，或 unset 它改用 PATH 上的 {}",
                    self.env_override(),
                    self.name()
                ),
            )),
            None => Err(Error::external(
                format!("在 PATH 上找不到 {}", self.name()),
                format!(
                    "安装 {} 或把它加进 PATH；也可以用 {}=<绝对路径> 指定",
                    self.name(),
                    self.env_override()
                ),
            )),
        }
    }
}

/// 适配层自己控制的参数，不允许出现在 `profile.args` 里（PLAN §3.4）。
/// `lint` 报告它们，`run` 在调用 hc 之前拒绝它们。
const FORBIDDEN_ARGS: [&str; 19] = [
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
    "--no-daemon",
    "developer_instructions",
    // 会话由适配层预设或恢复（PLAN §4.15）。
    "--session-id",
    "--session",
    "--resume",
    "--continue",
    "--no-session",
];

/// 原生 Windows 上 codex 的 `crew agents` 说明末尾追加的话。
const CODEX_WINDOWS_NOTE: &str =
    "原生 Windows 上启动命令行超过 30000 个 UTF-16 码元时拒绝上岗，不截断；在 WSL2 里不受此限";

/// argv 里一个参数属于哪一段：原生 Windows 的命令行预算超了时按段报大小（PLAN §4.11 第 5 项）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArgPart {
    /// 系统提示：codex 的 `-c developer_instructions=…`，pi、claude 的提示参数（原生 Windows 上是文件路径）。
    SystemPrompt,
    /// 末尾的 `--` 和首条消息。
    FirstMessage,
    /// MCP 配置：claude 的 `--mcp-config`、codex 的 `-c mcp_servers.…`、pi 的 MCP 扩展 `-e`。
    Mcp,
    /// 其余参数（模型、skill、profile.args 等）。
    Other,
}

/// 按适配层拼参数的方式给 [`Launch::args`] 的每个参数归段，参数名连同它的值归到同一段。
/// `first_message`：argv 是否以 `-- <首条消息>` 结尾（[`Prompt::first_message`] 为 `Some`）。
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
    /// crew 自身的绝对路径：claude、codex 按会话注册的 `crew mcp` 用它启动，不依赖 PATH。
    pub crew_exe: &'a Path,
    /// 调用方的 PATH：pi、codex 装在 nvm 下，脚本头是 `#!/usr/bin/env node`，需要它。
    pub path_env: &'a str,
    /// 已解析的固定 skill（`skills::Resolver::resolve_all`）。
    pub skills: &'a [ResolvedSkill],
    /// claude 的插件目录（[`claude::write_plugin_dir`] 的结果）；没有 skill 时为 `None`。
    pub claude_plugin_dir: Option<&'a Path>,
    /// 额外 MCP 服务器（PLAN §3.5，`mcpconf::resolve` 的结果）。
    pub mcp: &'a [ResolvedServer],
    /// pi 的额外 MCP 扩展文件（[`pi::write_extension`] 的结果）；没有额外 MCP 时为 `None`。
    pub pi_extension: Option<&'a Path>,
    /// 会话参数（PLAN §4.15）；`None` 时不加（前台交互模式、codex 新上岗）。
    pub session: Option<&'a Session>,
}

/// 上岗时怎么处理 agent 的会话（PLAN §4.15）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Session {
    /// 用 crew 预设的 ID 新开（pi、claude 派活）。
    Fresh(String),
    /// 接回这个 ID 的会话（`crew revive`）。
    Resume(String),
    /// 接回同 cwd 最近的会话：codex 找不到会话文件时的退路。
    ResumeLast,
}

impl Session {
    /// 会话 ID；`ResumeLast` 没有。
    pub fn id(&self) -> Option<&str> {
        match self {
            Session::Fresh(id) | Session::Resume(id) => Some(id),
            Session::ResumeLast => None,
        }
    }
}

/// 会话 ID 只接受 UUID 的字符形状（36 个十六进制数字和连字符）：它会拼进文件名去找会话文件，
/// 不能带路径分隔符或通配。pi、claude 用 crew 生成的 v4，codex 自己生成 v7，都是这个形状。
pub fn is_session_id(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

/// 从 hc 记录的 argv 里取会话 ID：pi、claude 上岗时的 `--session-id <id>`，或 revive 过的
/// `--session <id>`（pi）、`--resume <id>`（claude）。label 被删掉时的后备。
pub fn session_from_argv(argv: &[String]) -> Option<String> {
    argv.windows(2)
        .find(|w| matches!(w[0].as_str(), "--session-id" | "--session" | "--resume"))
        .map(|w| w[1].clone())
        .filter(|id| is_session_id(id))
}

impl AgentKind {
    /// 能否在上岗时预设会话 ID：codex 不能（PLAN §4.15）。
    pub fn presets_session(self) -> bool {
        matches!(self, AgentKind::Pi | AgentKind::Claude)
    }

    /// 会话 `id` 在磁盘上的文件；没有时返回 `None`。目录写死在用户 home 下（同 DESIGN 第 11 条），
    /// 不跟随 `PI_CODING_AGENT_SESSION_DIR`、`CLAUDE_CONFIG_DIR`、`CODEX_HOME`。
    pub fn session_file(self, user_home: &Path, id: &str) -> Option<PathBuf> {
        if !is_session_id(id) {
            return None;
        }
        match self {
            // ~/.pi/agent/sessions/<cwd 编码>/<时间>_<id>.jsonl
            AgentKind::Pi => find_file_in_subdirs(
                &crate::home::under_user_home(user_home, ".pi/agent/sessions"),
                |name| name.ends_with(&format!("_{id}.jsonl")),
            ),
            // ~/.claude/projects/<cwd 编码>/<id>.jsonl
            AgentKind::Claude => find_file_in_subdirs(
                &crate::home::under_user_home(user_home, ".claude/projects"),
                |name| name == format!("{id}.jsonl"),
            ),
            AgentKind::Codex => codex::session_file(user_home, id),
        }
    }
}

/// `root` 的直接子目录里第一个名字满足 `matches` 的文件。读不了的目录当作没有。
fn find_file_in_subdirs(root: &Path, matches: impl Fn(&str) -> bool) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(root)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    dirs.into_iter().find_map(|dir| {
        let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
            .ok()?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(&matches))
            .filter(|p| p.is_file())
            .collect();
        files.sort();
        files.into_iter().next()
    })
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
                format!("agent 路径 {} 含 '='，无法经 env 启动", self.program),
                "把 agent 装到不含 '=' 的路径，或用 CREW_PI / CREW_CLAUDE / CREW_CODEX 指向一个软链",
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
fn base(ctx: &Ctx) -> Result<Launch> {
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

/// 按会话注册给 claude、codex 的 MCP 服务器名。
pub const MCP_SERVER_NAME: &str = "crew";

/// `crew mcp` 的启动方式：身份用 `--staff` 显式传入；`CREW_HOME` 也显式写进服务器环境，
/// 因为 MCP 客户端不一定把自己的环境变量原样传给子进程（codex 默认只传少数几个）。
struct McpServer {
    command: String,
    args: Vec<String>,
    crew_home: String,
}

fn mcp_server(ctx: &Ctx) -> Result<McpServer> {
    Ok(McpServer {
        command: utf8(ctx.crew_exe)?.to_owned(),
        args: vec![
            "mcp".to_owned(),
            "--staff".to_owned(),
            ctx.staff.as_str().to_owned(),
        ],
        crew_home: utf8(ctx.crew_home)?.to_owned(),
    })
}

/// argv 与 `--dry-run --json` 都需要文本，非 UTF-8 路径直接拒绝，不做有损转换。
fn utf8(path: &Path) -> Result<&str> {
    path.to_str().ok_or_else(|| {
        Error::invalid(
            format!("路径 {} 不是 UTF-8，无法拼进启动参数", path.display()),
            "把相关文件移到只含 UTF-8 字符的路径下",
        )
    })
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

/// [`AgentKind::locate`] 的实现，覆盖变量由调用方传入，测试不用改进程环境。
pub(crate) fn locate_with(
    kind: AgentKind,
    override_value: Option<&std::ffi::OsStr>,
    path_env: Option<&std::ffi::OsStr>,
) -> Option<PathBuf> {
    if let Some(value) = override_value.filter(|v| !v.is_empty()) {
        let program = std::path::absolute(value).ok()?;
        return program.is_file().then_some(program);
    }
    match lookup_in(kind.name(), path_env?) {
        Lookup::Found(program) | Lookup::ScriptOnly(program) => Some(program),
        Lookup::NotFound => None,
    }
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    match lookup_in(name, &path) {
        Lookup::Found(program) | Lookup::ScriptOnly(program) => Some(program),
        Lookup::NotFound => None,
    }
}

/// 在 PATH 里找 agent 的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
enum Lookup {
    Found(PathBuf),
    /// 原生 Windows 上只找到 npm 生成的 `.cmd` / `.bat` 包装。
    ScriptOnly(PathBuf),
    NotFound,
}

#[cfg(not(windows))]
fn lookup_in(name: &str, path_env: &std::ffi::OsStr) -> Lookup {
    std::env::split_paths(path_env)
        .map(|dir| dir.join(name))
        .find(|c| is_executable(c))
        .map_or(Lookup::NotFound, Lookup::Found)
}

#[cfg(windows)]
fn lookup_in(name: &str, path_env: &std::ffi::OsStr) -> Lookup {
    let pathext = std::env::var("PATHEXT").unwrap_or_default();
    windows_lookup(name, std::env::split_paths(path_env), &pathext, |c| {
        c.is_file()
    })
}

/// Windows 默认的 PATHEXT（变量为空时用）。
const DEFAULT_PATHEXT: &str = ".COM;.EXE;.BAT;.CMD";

/// 原生 Windows 的查找规则：按 PATH 的目录顺序、每个目录里按 PATHEXT 的扩展名顺序找
/// `<name><ext>`，只接受 `.exe`。npm 生成的 `.cmd` 包装要经 cmd.exe 启动，传不了含换行的
/// 首条消息，所以哪怕排在前面也跳过；整个 PATH 都没有 `.exe`、却有 `.cmd` / `.bat` 时
/// 返回 [`Lookup::ScriptOnly`]，让调用方给出明确的提示。纯函数，Linux 上也测。
#[cfg_attr(
    not(any(windows, test)),
    expect(
        dead_code,
        reason = "只在原生 Windows 上查找，Linux 上只跑它的单元测试"
    )
)]
fn windows_lookup(
    name: &str,
    dirs: impl IntoIterator<Item = PathBuf>,
    pathext: &str,
    is_file: impl Fn(&Path) -> bool,
) -> Lookup {
    let pathext = if pathext.trim().is_empty() {
        DEFAULT_PATHEXT
    } else {
        pathext
    };
    let exts: Vec<&str> = pathext
        .split(';')
        .map(str::trim)
        .filter(|e| !e.is_empty())
        .collect();
    let mut script = None;
    for dir in dirs {
        for ext in &exts {
            let candidate = dir.join(format!("{name}{}", ext.to_ascii_lowercase()));
            if !is_file(&candidate) {
                continue;
            }
            if ext.eq_ignore_ascii_case(".exe") {
                return Lookup::Found(candidate);
            }
            if script.is_none() && is_script_wrapper(&candidate) {
                script = Some(candidate);
            }
        }
    }
    script.map_or(Lookup::NotFound, Lookup::ScriptOnly)
}

/// 扩展名是 `.cmd` / `.bat`。只在原生 Windows 上据此拒绝，其他平台按普通文件处理。
fn is_script_wrapper(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
}

fn script_refused(kind: AgentKind, script: &Path) -> Error {
    Error::refused(
        format!(
            "{} 是 npm 生成的 .cmd / .bat 包装，原生 Windows 上 crew 不用它启动 {}",
            script.display(),
            kind.name()
        ),
        format!(
            "npm 生成的 .cmd 包装要经 cmd.exe，传不了含换行的首条消息；用 {} 指向原生可执行文件（.exe）",
            kind.env_override()
        ),
    )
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
    #[cfg(windows)]
    {
        path.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
    }
    #[cfg(not(any(unix, windows)))]
    {
        true
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn native_skill_dirs_per_agent() {
        let home = Path::new("/h");
        let dirs = |k: AgentKind| k.native_skill_dirs(home);
        assert_eq!(
            dirs(AgentKind::Pi),
            [
                Path::new("/h/.pi/agent/skills"),
                Path::new("/h/.agents/skills")
            ]
        );
        assert_eq!(dirs(AgentKind::Claude), [Path::new("/h/.claude/skills")]);
        assert_eq!(
            dirs(AgentKind::Codex),
            [
                Path::new("/h/.agents/skills"),
                Path::new("/h/.codex/skills")
            ]
        );
    }

    #[test]
    fn skill_install_dirs_per_agent() {
        for (home, sep) in [("/home/u", "/"), (r"C:\Users\u", r"\")] {
            if sep == r"\" && !cfg!(windows) {
                // unix 上 `\` 不是分隔符：只锁定拼接按组件进行、不混入 `/`。
                let dir = AgentKind::Claude.skill_install_dir(Path::new(home));
                assert_eq!(dir, Path::new(home).join(".claude").join("skills"));
                continue;
            }
            // home 之后的部分按本机分隔符拼：Windows 上 `/home/u` 也会拼成 `/home/u\.agents\skills`。
            let native = std::path::MAIN_SEPARATOR_STR;
            let want = |rel: &str| format!("{home}{native}{}", rel.replace('/', native));
            let got = |k: AgentKind| k.skill_install_dir(Path::new(home)).display().to_string();
            assert_eq!(got(AgentKind::Pi), want(".agents/skills"), "{home}");
            assert_eq!(got(AgentKind::Codex), want(".agents/skills"), "{home}");
            assert_eq!(got(AgentKind::Claude), want(".claude/skills"), "{home}");
            let conf = |k: AgentKind| k.config_dir(Path::new(home)).display().to_string();
            assert_eq!(conf(AgentKind::Pi), want(".pi"));
            assert_eq!(conf(AgentKind::Claude), want(".claude"));
            assert_eq!(conf(AgentKind::Codex), want(".codex"));
        }
        // 安装目录必须是 agent 自己扫描的目录之一，否则装了也读不到。
        let home = Path::new("/h");
        for kind in AgentKind::ALL {
            assert!(
                kind.native_skill_dirs(home)
                    .contains(&kind.skill_install_dir(home)),
                "{}",
                kind.name()
            );
        }
    }

    #[test]
    fn locate_uses_override_then_path_without_running() {
        let tmp = tempfile::tempdir().unwrap();
        let bin = tmp.path().join("bin");
        std::fs::create_dir(&bin).unwrap();
        let name = if cfg!(windows) { "pi.exe" } else { "pi" };
        let program = bin.join(name);
        // 内容不是可执行程序：locate 只看文件，不执行。
        std::fs::write(&program, "not a program").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let path = bin.as_os_str();
        assert_eq!(
            locate_with(AgentKind::Pi, None, Some(path)),
            Some(program.clone())
        );
        assert_eq!(locate_with(AgentKind::Codex, None, Some(path)), None);
        assert_eq!(locate_with(AgentKind::Pi, None, None), None);
        let missing = tmp.path().join("missing");
        assert_eq!(
            locate_with(AgentKind::Pi, Some(missing.as_os_str()), Some(path)),
            None,
            "覆盖变量优先，指向不存在的文件就是没找到"
        );
        assert_eq!(
            locate_with(AgentKind::Codex, Some(program.as_os_str()), None),
            Some(program)
        );
    }

    #[test]
    fn prompt_file_only_for_pi_claude_on_windows() {
        for os in ["windows", "linux", "macos"] {
            assert_eq!(prompt_via_file(AgentKind::Pi, os), os == "windows", "{os}");
            assert_eq!(
                prompt_via_file(AgentKind::Claude, os),
                os == "windows",
                "{os}"
            );
            assert!(!prompt_via_file(AgentKind::Codex, os), "{os}");
        }
    }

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

    pub(crate) fn staff() -> StaffName {
        StaffName::parse("fe-dev").unwrap()
    }

    pub(crate) fn prompt() -> Prompt {
        Prompt {
            system: "## 成员规程\n\n你是 fe-dev。".to_owned(),
            system_file: None,
            first_message: Some("任务文件：/w/task.md\n\n做 A。".to_owned()),
        }
    }

    pub(crate) fn profile(agent: &str, extra: &str) -> Profile {
        Profile::parse_with_home(
            &format!("name = \"fe-dev\"\nagent = \"{agent}\"\nscope = \"global\"\n{extra}"),
            None,
        )
        .unwrap()
    }

    pub(crate) fn ctx<'a>(staff: &'a StaffName, program: &'a Path) -> Ctx<'a> {
        Ctx {
            program,
            crew_home: Path::new("/home/u/.crew"),
            staff,
            crew_exe: Path::new("/opt/crew/bin/crew"),
            path_env: "/home/u/.nvm/bin:/usr/bin:/bin",
            skills: &[],
            claude_plugin_dir: None,
            mcp: &[],
            pi_extension: None,
            session: None,
        }
    }

    #[test]
    fn session_from_argv_reads_pi_and_claude() {
        let id = "0b7c2a4e-3f1d-4c5b-9a8e-1d2c3b4a5f60";
        let argv = |agent: &str| -> Vec<String> {
            [
                "/usr/bin/env",
                "CREW_STAFF=fe-dev",
                agent,
                "--session-id",
                id,
                "--append-system-prompt",
                "x",
                "--",
                "msg",
            ]
            .map(str::to_owned)
            .to_vec()
        };
        assert_eq!(session_from_argv(&argv("/n/pi")).as_deref(), Some(id));
        assert_eq!(session_from_argv(&argv("/n/claude")).as_deref(), Some(id));
        for flag in ["--session", "--resume"] {
            let revived: Vec<String> = ["/n/pi", flag, id].map(str::to_owned).to_vec();
            assert_eq!(session_from_argv(&revived).as_deref(), Some(id), "{flag}");
        }
        let codex: Vec<String> = ["/usr/bin/env", "/n/codex", "--no-daemon", "--", "msg"]
            .map(str::to_owned)
            .to_vec();
        assert_eq!(session_from_argv(&codex), None);
        let bad: Vec<String> = ["/n/pi", "--session-id", "../../etc/passwd"]
            .map(str::to_owned)
            .to_vec();
        assert_eq!(session_from_argv(&bad), None, "不是 UUID 形状的不认");
    }

    #[test]
    fn session_file_lookup() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path();
        let id = "0b7c2a4e-3f1d-4c5b-9a8e-1d2c3b4a5f60";
        let other = "1b7c2a4e-3f1d-4c5b-9a8e-1d2c3b4a5f60";
        assert_eq!(AgentKind::Pi.session_file(home, id), None, "目录不存在");
        let pi_dir = home.join(".pi/agent/sessions/--w-repo--");
        std::fs::create_dir_all(&pi_dir).unwrap();
        let pi_file = pi_dir.join(format!("2026-11-24T09-00-00-000Z_{id}.jsonl"));
        std::fs::write(&pi_file, "{}\n").unwrap();
        std::fs::write(
            pi_dir.join(format!("2026-11-24T09-00-00-000Z_{other}.jsonl")),
            "{}\n",
        )
        .unwrap();
        assert_eq!(AgentKind::Pi.session_file(home, id), Some(pi_file));
        let claude_dir = home.join(".claude/projects/-w-repo");
        std::fs::create_dir_all(&claude_dir).unwrap();
        let claude_file = claude_dir.join(format!("{id}.jsonl"));
        assert_eq!(AgentKind::Claude.session_file(home, id), None);
        std::fs::write(&claude_file, "{}\n").unwrap();
        assert_eq!(AgentKind::Claude.session_file(home, id), Some(claude_file));
        assert_eq!(AgentKind::Claude.session_file(home, other), None);
        assert_eq!(AgentKind::Pi.session_file(home, "*"), None);
        assert!(AgentKind::Pi.presets_session());
        assert!(AgentKind::Claude.presets_session());
        assert!(!AgentKind::Codex.presets_session());
    }

    /// 一个 stdio、一个 HTTP 的额外 MCP 服务器。
    pub(crate) fn servers() -> Vec<ResolvedServer> {
        let parsed = crate::mcpconf::parse_private(
            "[mcp.kanzo]\ncommand = \"/opt/kanzo\"\nargs = [\"mcp\"]\nenv = { KANZO_DB = \"/d/k.db\" }\n\n[mcp.jira]\nurl = \"https://j.example/mcp\"\nheaders = { X-Token = \"${JIRA_TOKEN}\" }\n",
        )
        .unwrap();
        ["kanzo", "jira"]
            .iter()
            .map(|n| ResolvedServer {
                name: (*n).to_owned(),
                def: parsed[*n].clone(),
            })
            .collect()
    }

    #[test]
    fn codex_note_mentions_budget_only_on_windows() {
        let windows = AgentKind::Codex.note("windows");
        assert_eq!(
            windows,
            format!(
                "{}；原生 Windows 上启动命令行超过 30000 个 UTF-16 码元时拒绝上岗，不截断；在 WSL2 里不受此限",
                AgentKind::Codex.base_note()
            )
        );
        for os in ["linux", "macos"] {
            for kind in AgentKind::ALL {
                assert_eq!(kind.note(os), kind.base_note(), "{os} {kind:?}");
            }
        }
        for kind in [AgentKind::Pi, AgentKind::Claude] {
            assert_eq!(kind.note("windows"), kind.base_note());
        }
    }

    #[test]
    fn arg_parts_follow_adapter_flags() {
        let staff = staff();
        let program = PathBuf::from("/usr/bin/codex");
        let mut ctx = ctx(&staff, &program);
        let servers = servers();
        ctx.mcp = &servers;
        let codex = codex::launch(&profile("codex", "model = \"m\"\n"), &prompt(), &ctx).unwrap();
        let parts = arg_parts(&codex.args, true);
        let pick = |want: ArgPart| -> Vec<&str> {
            codex
                .args
                .iter()
                .zip(&parts)
                .filter(|(_, p)| **p == want)
                .map(|(a, _)| a.as_str())
                .collect()
        };
        assert_eq!(pick(ArgPart::SystemPrompt).len(), 2);
        assert!(pick(ArgPart::SystemPrompt)[1].starts_with("developer_instructions="));
        assert_eq!(
            pick(ArgPart::FirstMessage),
            ["--", "任务文件：/w/task.md\n\n做 A。"]
        );
        assert_eq!(
            pick(ArgPart::Mcp).len(),
            2 * 9,
            "crew 4 条 + 额外 5 条，每条带 -c"
        );
        assert_eq!(pick(ArgPart::Other), ["-m", "m", "--no-daemon"]);
        // 没有首条消息（前台交互）时末尾不算消息。
        assert!(!arg_parts(&codex.args, false).contains(&ArgPart::FirstMessage));
    }

    #[test]
    fn env_wrapper_contains_path_home_staff() {
        let staff = staff();
        let program = Path::new("/home/u/.nvm/bin/pi");
        let l = launch(&profile("pi", ""), &prompt(), &ctx(&staff, program)).unwrap();
        let argv = l.wrapped_argv().unwrap();
        assert_eq!(
            argv,
            [
                "/usr/bin/env",
                "PATH=/home/u/.nvm/bin:/usr/bin:/bin",
                "CREW_HOME=/home/u/.crew",
                "CREW_STAFF=fe-dev",
                "PI_PROGRAM_STATUS=1",
                "/home/u/.nvm/bin/pi",
                "--append-system-prompt",
                "## 成员规程\n\n你是 fe-dev。",
                "--",
                "任务文件：/w/task.md\n\n做 A。",
            ]
        );

        // claude / codex 没有 PI_PROGRAM_STATUS，其余三项相同。
        for agent in ["claude", "codex"] {
            let program = Path::new("/usr/local/bin/x");
            let l = launch(&profile(agent, ""), &prompt(), &ctx(&staff, program)).unwrap();
            let argv = l.wrapped_argv().unwrap();
            assert_eq!(
                argv[..5],
                [
                    "/usr/bin/env",
                    "PATH=/home/u/.nvm/bin:/usr/bin:/bin",
                    "CREW_HOME=/home/u/.crew",
                    "CREW_STAFF=fe-dev",
                    "/usr/local/bin/x",
                ],
                "{agent}"
            );
        }

        let bad = Launch {
            program: "/opt/a=b/pi".to_owned(),
            args: Vec::new(),
            env: Vec::new(),
        };
        assert_eq!(
            bad.wrapped_argv().unwrap_err().kind(),
            crate::ErrorKind::Invalid
        );
    }

    #[cfg(unix)]
    #[test]
    fn program_override_then_path_else_external() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let bin = tmp.path().join("bin");
        std::fs::create_dir(&bin).unwrap();
        let pi = bin.join("pi");
        std::fs::write(&pi, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&pi, std::fs::Permissions::from_mode(0o755)).unwrap();
        let path_env = std::env::join_paths([tmp.path().join("empty"), bin.clone()]).unwrap();

        assert_eq!(AgentKind::Pi.program(None, Some(&path_env)).unwrap(), pi);
        assert_eq!(
            AgentKind::Pi.program(Some(pi.as_os_str()), None).unwrap(),
            pi
        );

        let err = AgentKind::Codex.program(None, Some(&path_env)).unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::External);
        assert!(err.hint().contains("CREW_CODEX"), "{}", err.hint());

        let missing = tmp.path().join("nope");
        let err = AgentKind::Pi
            .program(Some(missing.as_os_str()), Some(&path_env))
            .unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::External);
        assert_eq!(err.exit_code(), 3);
    }

    #[test]
    fn windows_lookup_takes_exe_refuses_cmd() {
        let files = [
            "/a/pi.cmd",
            "/a/pi",
            "/b/pi.exe",
            "/b/claude.bat",
            "/c/codex.com",
        ];
        let is_file = |p: &Path| files.iter().any(|f| Path::new(f) == p);
        let dirs = || ["/a", "/b", "/c"].map(PathBuf::from);
        let pathext = ".COM;.EXE;.BAT;.CMD";

        // .cmd 排在前面的目录里也跳过，取后面目录的 .exe；扩展名不分大小写。
        assert_eq!(
            windows_lookup("pi", dirs(), pathext, is_file),
            Lookup::Found(PathBuf::from("/b/pi.exe"))
        );
        // 只有 .bat / .cmd：返回包装路径，由调用方拒绝。
        assert_eq!(
            windows_lookup("claude", dirs(), pathext, is_file),
            Lookup::ScriptOnly(PathBuf::from("/b/claude.bat"))
        );
        // .com 不接受，也不算 npm 包装。
        assert_eq!(
            windows_lookup("codex", dirs(), pathext, is_file),
            Lookup::NotFound
        );
        // PATHEXT 为空时按 Windows 默认值。
        assert_eq!(
            windows_lookup("pi", dirs(), "", is_file),
            Lookup::Found(PathBuf::from("/b/pi.exe"))
        );
        // PATHEXT 里没有 .EXE 时不找 .exe。
        assert_eq!(
            windows_lookup("pi", dirs(), ".CMD", is_file),
            Lookup::ScriptOnly(PathBuf::from("/a/pi.cmd"))
        );

        let err = script_refused(AgentKind::Pi, Path::new("/a/pi.cmd"));
        assert_eq!(err.exit_code(), 1);
        assert!(err.hint().contains("CREW_PI"), "{}", err.hint());
        assert!(err.hint().contains(".cmd"), "{}", err.hint());
    }

    #[test]
    fn forbidden_args_match_exact_and_equals_forms() {
        for arg in [
            "-p",
            "--print",
            "--model=some-model",
            "-m",
            "--no-daemon",
            "developer_instructions=hello",
        ] {
            assert!(forbidden_arg(arg).is_some(), "{arg}");
        }
        for arg in [
            "--thinking",
            "high",
            "--allowed-tools",
            "developer_instructions_x",
        ] {
            assert!(forbidden_arg(arg).is_none(), "{arg}");
        }
    }
}
