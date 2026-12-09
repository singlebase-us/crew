//! `crew run` 的编排（PLAN §3.4）：校验 → 组装系统提示与首条消息 → 适配层拼 argv →
//! 交给 hc（派活模式），或在当前终端前台 exec（不带 `--task` 的交互模式）。
//! 派活在 Linux / macOS 上是 `hc run … -- /usr/bin/env K=V… <agent>`，原生 Windows 上是
//! `hc connect` 的 `terminal.run`（环境变量放在请求的 `env` 里，PLAN §4.11 第 2 项）。
//!
//! 所有能拒绝的情况都在调用 hc 之前拒绝：员工在 cwd 不可用、profile.args 含适配层参数、
//! skill 或额外 MCP 找不到、系统提示超限、agent 二进制找不到、没有回报地址。只有全部通过后才
//! 查询在线终端名（实例名去重），最后才 `hc run`。交互模式不碰 hc。
//! 原生 Windows 上另有命令行预算（[`check_cmdline_budget`]）：要用最终的实例名拼 argv，
//! 所以在查询在线终端名之后、写提示文件和调 hc 之前。

use super::cmdline::check_cmdline_budget;
use super::exec::{remove_prompt_file, write_prompt_file};
use super::naming::{check_name, dedupe, default_instance};
use crate::agent::{self, Agent, Ctx, Launch, Prompt, Session, claude, pi};
use crate::config::Config;
use crate::config::mcp::{self as mcpconf, ResolvedServer};
use crate::config::skills::{self, ResolvedSkill, Resolver};
use crate::error::{Error, Result};
use crate::hc::report::{self, Live};
use crate::hc::{self, ConnectSpec, RunSpec};
use crate::infra::home::{CrewHome, StaffName};
use crate::infra::project::Project;
use crate::launch::commander_prompt;
use crate::launch::prompt::{self, PartVars, Parts};
use crate::launch::promptfile;
use crate::memory::{self, Memory};
use crate::staff::profile::{Profile, Role};
use chrono::NaiveDate;
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// `crew run` 的参数。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub staff: String,
    /// 任务文件；`None` 表示前台交互模式（PLAN §3.4）。
    pub task: Option<PathBuf>,
    /// 工作目录（可以是 worktree）；相对路径按进程当前目录解释。
    pub cwd: PathBuf,
    /// 汇报对象（实例名或 hc 地址）；省略时是派活人（`$HC_TERMINAL_ID`）。只用于派活模式，
    /// 记成 `crew.reports_to` 标签（PLAN §4.33）。
    pub report_to: Option<String>,
    /// 对接人（实例名或地址），记成 `crew.liaison` 标签。只用于派活模式。
    pub liaisons: Vec<String>,
    /// 「在干什么」，记成 `crew.doing` 标签；省略时取任务文件的标题行。只用于派活模式。
    pub doing: Option<String>,
    /// 运行这次派活（或 revive）的终端是本项目的 Commander 时给出（`launch::relation::caller_commander`）：
    /// 汇报对象落在它身上时存 [`report::COMMANDER_TARGET`]，不存它的名字或地址（PLAN §4.33）。
    pub commander: Option<report::Commander>,
    /// 显式实例名；省略时用 `<staff>-<项目根 basename>` 并去重。只用于派活模式。
    pub name: Option<String>,
    /// `--dry-run`：只打印 argv。原生 Windows 上提示文件按 `dry` 类写入和清理（PLAN §3.6）。
    pub dry_run: bool,
    /// `crew revive`（PLAN §4.15）：接回这个会话。有值时是派活模式（`task` 必须为 `None`），
    /// 首条消息是固定的 [`REVIVE_MESSAGE`]。
    pub resume: Option<Session>,
    /// 另加的 hc label（`key`, `value`），排在 crew 自己的 `crew` / `crew.staff` / `crew.project` /
    /// `crew.session` 之后；`crew revive` 用它把旧终端上 Commander 打的 label 带过去（PLAN §4.15）。
    pub labels: Vec<(String, String)>,
    /// `crew run <员工> [参数…]` 透传给 agent 的参数（PLAN §3.4），只用于前台交互模式。
    pub agent_args: Vec<String>,
}

/// 2026-12-01 之前 `crew run` 自己的选项。`crew run` 现在把员工名之后的参数全部交给 agent，
/// 但第一个参数是这些之一时，几乎一定是照旧用法派活（或旧的前台选项），交给 agent 只会让它报
/// 一个看不懂的错。所以只看第一个参数：命中就按用法错误拒绝，并指向 `crew dispatch`。
pub const OLD_RUN_FLAGS: [&str; 6] = [
    "--task",
    "--report-to",
    "--name",
    "--cwd",
    "--dry-run",
    "--json",
];

/// [`OLD_RUN_FLAGS`] 的判断：`args` 是员工名之后的参数。
pub fn refuse_old_run_flags(staff: &str, args: &[String]) -> Result<()> {
    let Some(first) = args.first() else {
        return Ok(());
    };
    let flag = first
        .split_once('=')
        .map_or(first.as_str(), |(flag, _)| flag);
    if !OLD_RUN_FLAGS.contains(&flag) {
        return Ok(());
    }
    Err(Error::usage(
        format!(
            "crew run passes every argument after the staff name to the agent, but {flag} looks like an option of the old crew run"
        ),
        format!(
            "to assign a task in a new hc terminal use crew dispatch {staff} --task <file> [--cwd <dir>] [--report-to <address>] [--name <name>] [--dry-run] [--json]; to talk to the agent in another directory, cd there and run crew run {staff}"
        ),
    ))
}

/// `crew revive` 上岗的首条消息（PLAN §4.15）。
pub const REVIVE_MESSAGE: &str = "机器或 WSL 重启后恢复上岗（crew revive）：接着之前的任务做。先 git status 看进度，回报地址以系统提示里的为准。";

/// hc label：预设或接回的会话 ID（PLAN §4.15）。
pub const SESSION_LABEL: &str = "crew.session";

/// hc label：前台交互用的终端（PLAN §3.4、§4.20）。这种会话没有派活终端，`crew brief` 靠它
/// 不把会话当孤儿。值定义在 `hc`，身份判断和 `crew brief` 也要读它。
pub const INTERACTIVE_LABEL: &str = crate::hc::INTERACTIVE_LABEL;

/// 上岗方式。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// 派活：交给 `hc run`，员工在新的 hc 终端里后台运行（Linux / macOS）。
    Hc(RunSpec),
    /// 派活：经 `hc connect` 发 `terminal.run`（原生 Windows）。
    HcConnect(ConnectSpec),
    /// 前台交互：在 `Plan::cwd` 下启动 agent，员工占用当前终端。unix 上 exec
    /// [`Launch::wrapped_argv`]（`/usr/bin/env K=V… <agent> <参数…>`），原生 Windows 上见 [`foreground`](super::exec::foreground)。
    Foreground(Launch),
}

/// 调用方环境。和进程环境分开，便于测试注入。
#[derive(Debug, Clone, Default)]
pub struct Environment {
    /// 调用方的 PATH，原样传给员工（pi、codex 依赖 nvm 的 node）。
    pub path: Option<OsString>,
    /// `--report-to` 的默认值。
    pub hc_terminal_id: Option<String>,
    pub user_home: Option<PathBuf>,
    /// crew 自己的绝对路径，写进规程（员工用它调 `crew mem`），不依赖 PATH 查找。
    pub crew_exe: PathBuf,
    /// `CREW_PI` / `CREW_CLAUDE` / `CREW_CODEX` 的值。
    pub agent_overrides: HashMap<&'static str, OsString>,
    pub today: Option<NaiveDate>,
    /// `std::env::consts::OS` 的取值；决定系统提示是否写成文件（[`agent::prompt_via_file`]）
    /// 和派活走哪条通道（[`via_connect`]）。
    pub os: &'static str,
    /// `std::env::temp_dir()`：原生 Windows 上系统提示文件放在它下面的 `crew` 目录。
    pub temp_dir: PathBuf,
    /// stdin 和 stdout 都是终端。前台交互只在这时认领 hc 终端：agent 的 bash 工具、管道里误跑的
    /// 前台 `crew run` 没有终端，被工具超时杀掉后会把员工身份留在调用者的终端上。
    pub stdio_tty: bool,
    /// 前台认领要记进 `crew.pid` 的值（[`hc::Claim`]）；`None` 表示读的一方没法核对（unix 上 crew
    /// 不是自己进程组的组长：`bash -c '…'`、包装脚本里启动），这时不认领。
    pub claim_pid: Option<u32>,
}

impl Environment {
    pub fn from_process() -> Result<Self> {
        let exe = std::env::current_exe().map_err(|e| {
            Error::io(
                "locate crew itself",
                Path::new("crew"),
                e,
                "run crew by its absolute path and retry",
            )
        })?;
        // 规范化：员工按这个路径调用 crew mem，软链被删或改指向时不受影响。
        // Windows 上去掉 canonicalize 加的 `\\?\`：员工在 shell 里照抄这个路径，很多工具不认该前缀。
        let crew_exe = crate::infra::project::native_root(&exe.canonicalize().unwrap_or(exe));
        let agent_overrides = Agent::ALL
            .iter()
            .filter_map(|kind| {
                std::env::var_os(kind.env_override()).map(|v| (kind.env_override(), v))
            })
            .collect();
        Ok(Environment {
            path: std::env::var_os("PATH"),
            hc_terminal_id: std::env::var("HC_TERMINAL_ID")
                .ok()
                .filter(|v| !v.is_empty()),
            user_home: std::env::home_dir(),
            crew_exe,
            agent_overrides,
            today: None,
            os: std::env::consts::OS,
            temp_dir: std::env::temp_dir(),
            stdio_tty: {
                use std::io::IsTerminal;
                std::io::stdin().is_terminal() && std::io::stdout().is_terminal()
            },
            claim_pid: super::exec::claim_pid(),
        })
    }
}

/// 一次上岗的完整计划：交给 hc 的参数已经确定。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub staff: StaffName,
    pub instance: String,
    pub project_key: String,
    pub cwd: PathBuf,
    pub target: Target,
    /// 系统提示字节数（argv 上限的参考）。
    pub prompt_bytes: usize,
    /// 需要写到 stderr 的警告（例如 cwd 不在 git 仓库里）。
    pub warnings: Vec<String>,
    /// 本次写下的系统提示文件（只在原生 Windows 上的 pi、claude，PLAN §3.6）。
    /// 派活失败、前台 agent 退出后由 crew 删掉；dry-run 的留给下一次 `crew run` 按时清理。
    pub prompt_file: Option<PathBuf>,
    /// 做计划时的平台（[`Environment::os`]），决定 `--dry-run` 的输出形状。
    pub os: &'static str,
    /// 预设或接回的会话 ID（PLAN §4.15）；前台交互、codex 新上岗、`resume --last` 时为 `None`。
    pub session: Option<String>,
    /// 前台交互时当前所在的 hc 终端和要打的 label（DESIGN 第 22 条）；不在 hc 终端里或
    /// `--dry-run` 时为 `None`。
    pub terminal: Option<TerminalClaim>,
    /// 派活时记下的 `crew.reports_to` 值（实例名或 `@地址`，PLAN §4.33）；前台交互为 `None`。
    pub reports_to: Option<String>,
    /// 本次显式给的对接人（`crew.liaison` 的各项）。
    pub liaisons: Vec<String>,
    /// 本次记下的 `crew.doing`。
    pub doing: Option<String>,
}

/// 前台交互要认成员工的终端：地址加上和派活同一套 label。agent 退出后 crew 把这些键摘掉，
/// 终端回到用户的 shell 上时不能继续算成该员工的会话。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalClaim {
    pub address: String,
    /// 完整的 `键 → 值`；摘的时候写成空值（hc 的 `key=` 就是删除）。
    pub labels: Vec<(String, String)>,
}

/// `--dry-run` 要打印的内容（PLAN §3.4、§4.11 第 2 项）；CLI 只负责格式化。
#[derive(Debug, Clone, PartialEq)]
pub enum DryRun {
    /// Linux / macOS：完整 argv（派活以 hc 开头，前台以 `/usr/bin/env` 开头）。
    Argv(Vec<String>),
    /// 原生 Windows 派活：`<hc> connect` 和 `terminal.run` 请求。
    Connect {
        hc: PathBuf,
        request_line: String,
        params: serde_json::Value,
    },
    /// 原生 Windows 前台：crew 用 `Command::envs` 设环境，在 `cwd` 下直接启动 argv。
    Foreground {
        env: Vec<(String, String)>,
        argv: Vec<String>,
        cwd: PathBuf,
    },
}

/// 派活是否走 `hc connect`：只在原生 Windows 上（用户决定，Linux / macOS 含 WSL2 保持 `hc run`）。
pub fn via_connect(os: &str) -> bool {
    os == "windows"
}

/// 上岗结果，`crew dispatch --json` 原样输出这些字段。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub staff: String,
    pub instance: String,
    pub address: String,
    pub project_key: String,
    pub cwd: PathBuf,
    /// 原样转发 hc 的 `first_message.sent`；`None` 表示 hc 没有跟踪首条消息。
    pub sent: Option<bool>,
    pub prompt_bytes: usize,
    /// 同 [`Plan::session`]。
    pub session: Option<String>,
}

/// 上岗要准备的附属文件（PLAN §3.4、§3.5）：claude 的插件目录、pi 的 MCP 扩展。
/// 原生 Windows 的命令行预算要在写文件之前按「将来的路径」查一次
/// （PLAN §4.11 第 5 项：超了就不留下写了一半的文件），所以算路径和写文件共用一份判断。
#[derive(Debug, Default)]
struct SideFiles {
    claude_plugin_dir: Option<PathBuf>,
    pi_extension: Option<PathBuf>,
}

/// 附属文件怎么准备。
#[derive(Debug, Clone, Copy)]
enum SideFilesMode<'a> {
    /// 只算将来的路径，不碰磁盘（原生 Windows 的命令行预算预查）。
    PathsOnly,
    /// 写出来（每次上岗都重建，内容与当前二进制、profile 一致）。
    Write {
        crew_exe: &'a Path,
        servers: &'a [ResolvedServer],
    },
}

/// 按 agent 准备附属文件，返回它们的路径。[`SideFilesMode::PathsOnly`] 与
/// [`SideFilesMode::Write`] 走同一份判断，预查用的路径和实际写出的路径因此不会对不上。
fn side_files(
    home: &CrewHome,
    staff: &StaffName,
    kind: Agent,
    skills: &[ResolvedSkill],
    mode: SideFilesMode<'_>,
) -> Result<SideFiles> {
    let claude_plugin_dir = match (kind, mode) {
        // 没有 skill 时也要调：`write_plugin_dir` 会删掉上一次留下的旧目录并返回 `None`。
        (Agent::Claude, SideFilesMode::Write { .. }) => {
            claude::write_plugin_dir(home, staff, skills)?
        }
        (Agent::Claude, SideFilesMode::PathsOnly) if !skills.is_empty() => {
            Some(home.claude_plugin_dir(staff))
        }
        _ => None,
    };
    let pi_extension = match (kind, mode) {
        (Agent::Pi, SideFilesMode::Write { crew_exe, servers }) => {
            Some(pi::write_extension(home, staff, crew_exe, servers)?)
        }
        (Agent::Pi, SideFilesMode::PathsOnly) => Some(home.pi_extension_file(staff)),
        _ => None,
    };
    Ok(SideFiles {
        claude_plugin_dir,
        pi_extension,
    })
}

/// `plan` 的第一阶段：校验并读取输入，不碰 hc、不写文件。能拒绝的情况都在这里拒绝，
/// 之后的步骤（解析配置、skill、MCP，拼 argv）只处理已通过校验的输入。
struct Validated {
    staff: StaffName,
    profile: Profile,
    project: Project,
    interactive: bool,
    /// 汇报对象（`--report-to` 原文或派活人地址）；交互模式为空串。
    report_to: String,
    /// `report_to` 是不是用户显式给的：显式的必须在岗，默认的派活人终端不再核对。
    report_to_explicit: bool,
    /// 清理过的「在干什么」；派活时没有 `--doing` 也没有任务标题就是 `None`。
    doing: Option<String>,
    /// `--name` 的校验结果；`None` 用默认实例名。
    explicit_name: Option<String>,
    /// 任务文件的绝对路径与原文；交互模式和 revive 都没有。
    task: Option<(PathBuf, String)>,
    warnings: Vec<String>,
}

fn validate(home: &CrewHome, req: &Request, env: &Environment) -> Result<Validated> {
    let staff = StaffName::parse(&req.staff)?;
    let paths = home.staff(&staff);
    if !paths.profile_toml().is_file() {
        return Err(Error::not_found(
            format!(
                "staff {staff} does not exist ({})",
                paths.profile_toml().display()
            ),
            "list existing staff with crew staff, or create one with crew hire",
        ));
    }
    let profile = Profile::load(&paths.profile_toml())?;
    if profile.name != staff.as_str() {
        return Err(Error::invalid(
            format!(
                "name = {:?} in {} does not match the staff directory name {staff}",
                paths.profile_toml().display(),
                profile.name
            ),
            "make them match, then run crew lint",
        ));
    }

    let cwd = std::path::absolute(&req.cwd)
        .map_err(|e| Error::io("resolve", &req.cwd, e, "use an absolute path"))?;
    let project = Project::detect(&cwd)?;
    let mut warnings: Vec<String> = project.warning().into_iter().collect();
    if !profile.available_in(&project) {
        return Err(Error::refused(
            format!(
                "staff {staff} is not available in {} (scope = project)",
                project.cwd().display()
            ),
            "run crew staff to list the staff available here, or add this path to projects in profile.toml",
        ));
    }
    if let Some(name) = profile.args.iter().find_map(|a| agent::forbidden_arg(a)) {
        return Err(Error::refused(
            format!(
                "args in profile.toml for staff {staff} contain {name}, which the adapter controls, so crew refuses to start the staff member"
            ),
            format!("{}, then run crew lint", agent::forbidden_arg_hint(name)),
        ));
    }
    if let Some((message, hint)) =
        agent::effort_conflict(profile.agent, profile.model.as_deref(), profile.effort)
    {
        return Err(Error::refused(
            format!("staff {staff}: {message}, so crew refuses to start the staff member"),
            format!("{hint}, then run crew lint"),
        ));
    }
    if req.resume.is_some() && req.task.is_some() {
        return Err(Error::usage(
            "revive uses a fixed revive message as the first message and takes no task file",
            crate::view::INTERNAL_HINT,
        ));
    }
    let interactive = req.task.is_none() && req.resume.is_none();
    if !interactive && !req.agent_args.is_empty() {
        return Err(Error::usage(
            "agent arguments only apply to an interactive crew run, not to assigning a task",
            "put arguments the staff member always needs into args in profile.toml",
        ));
    }
    if interactive
        && (req.report_to.is_some()
            || req.name.is_some()
            || !req.liaisons.is_empty()
            || req.doing.is_some())
    {
        return Err(Error::usage(
            "--report-to, --liaison, --doing and --name only apply when assigning a task; the foreground interactive mode without --task does not take them",
            "drop those options to open an interactive session, or add --task <file> to assign the task to a new hc terminal",
        ));
    }
    let report_to_explicit = req.report_to.as_deref().is_some_and(|r| !r.is_empty());
    // 交互模式不读 HC_TERMINAL_ID：前台启动时它就是员工自己所在的终端，当回报地址会发给自己。
    let report_to = if interactive {
        String::new()
    } else {
        req.report_to
            .clone()
            .filter(|r| !r.is_empty())
            .or_else(|| env.hc_terminal_id.clone())
            .ok_or_else(|| {
                Error::refused(
                    "no report address: --report-to was not given and HC_TERMINAL_ID is not set",
                    "add --report-to <instance>, or run crew dispatch inside an hc terminal (it reads $HC_TERMINAL_ID)",
                )
            })?
    };
    let explicit_name = req.name.as_deref().map(check_name).transpose()?;

    let task = match &req.task {
        Some(task) => {
            let path = std::path::absolute(task)
                .map_err(|e| Error::io("resolve", task, e, "use the task file's absolute path"))?;
            let text = std::fs::read_to_string(&path).map_err(|e| {
                Error::io(
                    "read the task file",
                    &path,
                    e,
                    "check that the file --task points at exists and is readable",
                )
            })?;
            Some((path, text))
        }
        None => None,
    };
    let doing = match (&req.doing, &task) {
        (Some(doing), _) => Some(report::clean_doing(doing)?).filter(|d| !d.is_empty()),
        (None, Some((path, text))) => match report::doing_from_task(text) {
            None => None,
            Some(report::DoingFromTask::Write(title)) => Some(title),
            Some(report::DoingFromTask::Secret { pattern }) => {
                warnings.push(format!(
                    "crew: the task title in {} looks like it contains a secret ({pattern}), so crew.doing was not set\nhint: pass --doing \"<short phrase>\" or remove the secret from the task title",
                    path.display()
                ));
                None
            }
            Some(report::DoingFromTask::ControlChars) => {
                warnings.push(format!(
                    "crew: the task title in {} contains control characters, so crew.doing was not set\nhint: keep the first line of the task file plain text, or pass --doing \"<short phrase>\"",
                    path.display()
                ));
                None
            }
            Some(report::DoingFromTask::TooLong(bytes)) => {
                warnings.push(format!(
                    "crew: the task title in {} is {bytes} bytes, over the {limit}-byte limit for crew.doing, so crew.doing was not set\nhint: shorten the title, or pass --doing \"<short phrase>\"",
                    path.display(),
                    limit = report::DOING_FROM_TASK_MAX_BYTES
                ));
                None
            }
        },
        (None, None) => None,
    };

    Ok(Validated {
        staff,
        profile,
        project,
        interactive,
        report_to,
        report_to_explicit,
        doing,
        explicit_name,
        task,
        warnings,
    })
}

/// 做出上岗计划。`live_terminals` 只在派活模式、全部校验通过后才调用
/// （`--dry-run` 传一个返回空列表的闭包，从而完全不碰 hc）；交互模式从不调用。
/// 名单为空的 dry-run 不核对汇报对象与对接人是否在岗，按原文记。
pub fn plan(
    home: &CrewHome,
    req: &Request,
    env: &Environment,
    live_terminals: impl FnOnce() -> Result<Vec<Live>>,
) -> Result<Plan> {
    let Validated {
        staff,
        profile,
        project,
        interactive,
        report_to,
        report_to_explicit,
        doing,
        explicit_name,
        task,
        mut warnings,
    } = validate(home, req, env)?;
    let paths = home.staff(&staff);
    let user_home = env.user_home.as_deref().ok_or_else(|| {
        Error::invalid(
            "cannot find the user home, so skill search paths cannot be resolved",
            "set HOME and retry",
        )
    })?;
    let config = Config::load(home)?;
    let skills = Resolver::from_config(paths.skills_dir(), &config, user_home)
        .resolve_all(&profile.skills)?;
    let mcp_toml = paths.mcp_toml();
    let mcp_servers = mcpconf::resolve(
        &mcpconf::load_private(&mcp_toml).map_err(|e| e.context(home.relative(&mcp_toml)))?,
        &config.mcp,
        &profile.mcp,
    )?;

    let kind = profile.agent;
    // agent 自己能发现的 skill 不再传（DESIGN 第 11 条：每个 skill 只读一次）。
    let native_dirs = kind.native_skill_dirs(user_home);
    let split = skills::split_native(&skills, &native_dirs);
    if !kind.fixed_skills()
        && let Some(skill) = split.pass.first()
    {
        return Err(skills::unloadable(kind.name(), skill, &native_dirs));
    }
    for (skill, native) in &split.shadowed {
        let (message, hint) = skills::shadowed_message(skill, native);
        warnings.push(format!("crew: {message}\nhint: {hint}"));
    }
    let skills = split.pass;
    let override_value = env.agent_overrides.get(kind.env_override());
    let program = kind.program(override_value.map(OsString::as_os_str), env.path.as_deref())?;
    let path_env = env
        .path
        .as_deref()
        .map(|p| {
            p.to_str().map(str::to_owned).ok_or_else(|| {
                Error::invalid(
                    "PATH is not UTF-8, so it cannot go to the staff member",
                    "clean up PATH and retry",
                )
            })
        })
        .transpose()?
        .ok_or_else(|| Error::invalid("PATH is not set", "run crew run from a login shell"))?;

    let today = env.today.unwrap_or_else(memory::today);
    let sources = Sources::with_profile(home, &staff, profile, Some(&project), today)?;
    let profile = &sources.profile;
    let system_prompt = |instance: &str, report_to: &str| {
        sources.render(&RenderVars {
            instance,
            report_to,
            crew: &env.crew_exe,
            interactive,
        })
    };
    let first_message = match (&task, &req.resume) {
        (Some((path, text)), _) => Some(prompt::first_message(path, text)?),
        (None, Some(_)) => Some(REVIVE_MESSAGE.to_owned()),
        (None, None) => None,
    };
    // 派活时 pi、claude 预设会话 ID，`crew revive` 靠它接回（PLAN §4.15）。前台交互不加：不经 hc，revive 管不到。
    let session = match &req.resume {
        Some(resume) => Some(resume.clone()),
        None if !interactive && kind.presets_session() => {
            Some(Session::Fresh(crate::infra::random::uuid_v4()?))
        }
        None => None,
    };

    // 先用基础实例名组装一次，超限等错误在查询 hc 之前就暴露出来。
    let base = explicit_name
        .clone()
        .unwrap_or_else(|| default_instance(&staff, project.root()));
    // 基础提示按原文渲染汇报对象；查到在岗名单后换成实例名再渲染一次。
    let base_system = system_prompt(&base, &report::Target::unchecked(&report_to).send_to)?;
    // PLAN §3.6 第 2 步：要写文件时，凭据扫描在查询 hc 之前（命中就不调 hc、不写文件）。
    // 实例名只含 `[a-z0-9_-]`、最多 32 个字符，去重改名不会引入新的命中。
    let via_file = agent::prompt_via_file(kind, env.os);
    if via_file {
        promptfile::check_secrets(staff.as_str(), &base_system)?;
    }

    // 先定提示文件的路径、拼出 argv，过了命令行预算才写文件（PLAN §4.11 第 5 项）。
    let prompt_dir = promptfile::dir(&env.temp_dir);
    let file_kind = if req.dry_run {
        promptfile::Kind::Dry
    } else if interactive {
        promptfile::Kind::Fg
    } else {
        promptfile::Kind::Hc
    };
    // role = commander 的 pi 员工带 `CREW_BIN`，用户自装的 Commander 扩展据此找 crew
    // （PLAN §4.20）；其他 agent、role = staff 不变。
    let commander = kind == Agent::Pi && pi::wants_commander(profile);
    let assemble = |instance: &str,
                    system: String,
                    plugin_dir: Option<&Path>,
                    pi_extension: Option<&Path>|
     -> Result<(Prompt, Launch)> {
        let prompt = Prompt {
            system_file: via_file
                .then(|| promptfile::path(&prompt_dir, file_kind, instance))
                .transpose()?,
            system,
            first_message: first_message.clone(),
        };
        let ctx = Ctx {
            program: &program,
            crew_home: home.root(),
            staff: &staff,
            crew_exe: &env.crew_exe,
            path_env: &path_env,
            skills: &skills,
            claude_plugin_dir: plugin_dir,
            mcp: &mcp_servers,
            pi_extension,
            commander,
            session: session.as_ref(),
            agent_args: &req.agent_args,
        };
        let launch = agent::launch(profile, &prompt, &ctx)?;
        check_cmdline_budget(
            env.os,
            kind,
            &staff,
            &launch,
            prompt.first_message.is_some(),
        )?;
        Ok((prompt, launch))
    };
    // 命令行预算先按基础实例名和附属文件将来的路径查一次：超了就不查询 hc、
    // 不写任何文件。实例名去重后按最终的 argv 再查一次。
    if env.os == "windows" {
        let files = side_files(home, &staff, kind, &skills, SideFilesMode::PathsOnly)?;
        assemble(
            &base,
            base_system,
            files.claude_plugin_dir.as_deref(),
            files.pi_extension.as_deref(),
        )?;
    }

    // 同一份在线名单既用于去重，也用于清理 hc 类提示文件。
    let terminals = if interactive {
        None
    } else {
        Some(live_terminals()?)
    };
    let live: Option<Vec<String>> = terminals
        .as_ref()
        .map(|t| t.iter().filter_map(|t| t.name.clone()).collect());
    let lookup = |value: &str, what: &str, explicit: bool| match &terminals {
        // dispatch 的 dry-run 不查 hc（名单是空的假值），按原文记；revive 的 dry-run 已有真名单。
        Some(terminals) if !req.dry_run || !terminals.is_empty() => {
            match report::target(value, terminals, what) {
                Err(_) if !explicit => Ok(report::Target::unchecked(value)),
                other => other,
            }
        }
        _ => Ok(report::Target::unchecked(value)),
    };
    // 汇报给本项目的 Commander：存符号，读的时候按项目现找（Commander 的终端常常没有名字，地址会变）。
    let commander = req
        .commander
        .as_ref()
        .filter(|c| c.project == project.key());
    // 规程里的 `hc send` 目标：Commander 终端有名字就用名字，没有就用地址。
    let send_to_commander = |c: &report::Commander| -> String {
        terminals
            .as_ref()
            .and_then(|ts| ts.iter().find(|t| t.address == c.address))
            .and_then(|t| t.name.clone())
            .unwrap_or_else(|| c.address.clone())
    };
    let address_of = |target: &report::Target| -> Option<String> {
        let value = target.send_to.as_str();
        terminals.as_ref().and_then(|ts| {
            ts.iter()
                .find(|t| t.address == value || t.name.as_deref() == Some(value))
                .map(|t| t.address.clone())
        })
    };
    let reports_to = if interactive {
        None
    } else if report_to == report::COMMANDER_TARGET {
        let Some(commander) = commander else {
            return Err(Error::refused(
                format!(
                    "{} means the Commander of this project, but this command does not run in a Commander terminal of {}",
                    report::COMMANDER_TARGET,
                    project.key()
                ),
                "run it from the Commander's terminal, or pass --report-to <instance>",
            ));
        };
        Some(report::Target {
            label: report::COMMANDER_TARGET.to_owned(),
            send_to: send_to_commander(commander),
        })
    } else {
        let target = lookup(&report_to, "--report-to", report_to_explicit)?;
        Some(match commander {
            Some(c)
                if address_of(&target).as_deref() == Some(c.address.as_str())
                    || target.send_to == c.address =>
            {
                report::Target {
                    label: report::COMMANDER_TARGET.to_owned(),
                    send_to: send_to_commander(c),
                }
            }
            _ => target,
        })
    };
    let liaisons = req
        .liaisons
        .iter()
        .map(|l| lookup(l, "--liaison", true))
        .collect::<Result<Vec<_>>>()?;
    warnings.extend(
        reports_to
            .iter()
            .chain(&liaisons)
            .filter_map(report::by_address_warning),
    );
    let instance = match (explicit_name, &live) {
        (Some(name), Some(live)) => {
            if live.contains(&name) {
                return Err(Error::refused(
                    format!("hc already has a live terminal named {name}"),
                    "pick another --name, or omit --name so crew appends -2, -3 and so on",
                ));
            }
            name
        }
        (None, Some(live)) => dedupe(&base, live),
        (_, None) => base,
    };
    let report_send_to = reports_to.as_ref().map_or("", |t| t.send_to.as_str());
    let system = system_prompt(&instance, report_send_to)?;
    let prompt_bytes = system.len();

    let files = side_files(
        home,
        &staff,
        kind,
        &skills,
        SideFilesMode::Write {
            crew_exe: &env.crew_exe,
            servers: &mcp_servers,
        },
    )?;
    // 直接 `pi --commander` 读的预渲染与这次上岗同源（PLAN §4.20 第三步）；--dry-run 也写，
    // 与铁律段 `teamup.md` 一样，不让 dry-run 的机器少了文件。
    if profile.role == Role::Commander {
        warnings.extend(
            commander_prompt::refresh_with(home, &staff, &env.crew_exe, today)
                .into_warnings(&staff),
        );
    }
    let (prompt, launch) = assemble(
        &instance,
        system,
        files.claude_plugin_dir.as_deref(),
        files.pi_extension.as_deref(),
    )?;
    let prompt_file = prompt.system_file.clone();
    if let Some(path) = &prompt_file {
        // dry-run 的在线名单是空的假值，不能拿来判断 hc 类文件。
        let live = live.as_deref().filter(|_| !req.dry_run);
        write_prompt_file(
            &staff,
            path,
            &prompt.system,
            live,
            env,
            user_home,
            &mut warnings,
        )?;
    }
    let session_id = session.as_ref().and_then(Session::id).map(str::to_owned);
    // 派活时打在新终端上，前台交互时打在用户这个终端上：身份（DESIGN 第 22 条）看的是同一套键。
    let mut labels = vec![
        ("crew".to_owned(), "1".to_owned()),
        ("crew.staff".to_owned(), staff.to_string()),
        ("crew.project".to_owned(), project.key().to_owned()),
    ];
    if let Some(id) = &session_id {
        labels.push((SESSION_LABEL.to_owned(), id.clone()));
    }
    // 汇报关系与「在干什么」（PLAN §4.33）：显式给出的覆盖 `req.labels` 里带过来的同名键
    // （revive 沿用旧终端的标签，没重新指定的照旧）。
    let mut relation = Vec::new();
    if let Some(t) = &reports_to {
        relation.push((report::REPORTS_TO_LABEL.to_owned(), t.label.clone()));
    }
    if !liaisons.is_empty() {
        let joined: Vec<&str> = liaisons.iter().map(|t| t.label.as_str()).collect();
        relation.push((report::LIAISON_LABEL.to_owned(), joined.join(",")));
    }
    if let Some(d) = &doing {
        relation.push((report::DOING_LABEL.to_owned(), d.clone()));
    }
    labels.extend(
        req.labels
            .iter()
            .filter(|(k, _)| !relation.iter().any(|(r, _)| r == k))
            .cloned(),
    );
    labels.extend(relation);
    // `--dry-run` 不碰 hc，所以只给真正要启动的那一次；不在 hc 终端里就没有可打的终端。
    let terminal = (interactive && !req.dry_run)
        .then(|| env.hc_terminal_id.clone())
        .flatten();
    let terminal = match terminal {
        Some(address) if !env.stdio_tty => {
            warnings.push(format!(
                "crew: hc terminal {address} is not marked as staff {staff}: stdin or stdout of this crew run is not a terminal\n\
                 hint: run crew run {staff} directly in a terminal to work with the agent there; to give staff a task from a script or an agent tool, use crew dispatch {staff} --task <file>"
            ));
            None
        }
        Some(address) if env.claim_pid.is_none() => {
            warnings.push(format!(
                "crew: hc terminal {address} is not marked as staff {staff}: this crew run is not its own job (started from bash -c, sh -c or a wrapper script), so crew could not tell later whether it still runs\n\
                 hint: type crew run {staff} directly at an interactive shell prompt (or exec it from the wrapper) to have the terminal marked as staff {staff}"
            ));
            None
        }
        other => other,
    };
    let terminal = terminal.zip(env.claim_pid).map(|(address, pid)| {
        let mut labels = labels.clone();
        labels.push((INTERACTIVE_LABEL.to_owned(), "1".to_owned()));
        // 读的一方拿它核对认领的 crew run 还在不在前台（`hc::Claim`）。
        labels.push((hc::PID_LABEL.to_owned(), pid.to_string()));
        TerminalClaim { address, labels }
    });
    let dispatch = (!interactive).then(|| Dispatch {
        name: instance.clone(),
        cwd: project.cwd().to_path_buf(),
        labels,
        caller: env.hc_terminal_id.clone(),
    });
    let target = match target(env.os, dispatch, launch) {
        Ok(target) => target,
        Err(e) => {
            remove_prompt_file(prompt_file.as_deref());
            return Err(e);
        }
    };
    Ok(Plan {
        staff,
        instance,
        project_key: project.key().to_owned(),
        cwd: project.cwd().to_path_buf(),
        target,
        prompt_bytes,
        warnings,
        prompt_file,
        os: env.os,
        session: session_id,
        terminal,
        reports_to: reports_to.map(|t| t.label),
        liaisons: liaisons.into_iter().map(|t| t.label).collect(),
        doing,
    })
}

/// 系统提示的全部来源：`crew run` 和 Commander 的预渲染（PLAN §4.20 第三步）共用这一份拼装。
#[derive(Debug, Clone)]
pub struct Sources {
    pub staff: StaffName,
    pub profile: Profile,
    /// 规程模板原文（[`prompt::load_protocol`] 的结果）；`role = "commander"` 时不读，为 `None`。
    pub protocol: Option<String>,
    /// PROFILE.md 原文；没有档案时是空字符串。
    pub profile_md: String,
    pub memory: Memory,
    /// `None`：不带项目（预渲染的 `_.md`），记忆只取没写 `project` 的条目。
    pub project: Option<Project>,
    pub today: NaiveDate,
}

/// 渲染时才定下来的变量（实例名去重之后才知道）。
#[derive(Debug, Clone, Copy)]
pub struct RenderVars<'a> {
    pub instance: &'a str,
    pub report_to: &'a str,
    pub crew: &'a Path,
    pub interactive: bool,
}

impl Sources {
    /// 读员工的 profile.toml，再读其余来源。名字与目录是否一致、员工在项目里是否可用由调用方判断。
    pub fn load(
        home: &CrewHome,
        staff: &StaffName,
        project: Option<&Project>,
        today: NaiveDate,
    ) -> Result<Self> {
        let profile = Profile::load(&home.staff(staff).profile_toml())?;
        Self::with_profile(home, staff, profile, project, today)
    }

    /// 同 [`Sources::load`]，profile 已由调用方读好（`crew run` 先用它做校验）。
    pub fn with_profile(
        home: &CrewHome,
        staff: &StaffName,
        profile: Profile,
        project: Option<&Project>,
        today: NaiveDate,
    ) -> Result<Self> {
        let paths = home.staff(staff);
        let protocol = match profile.role {
            Role::Commander => None,
            Role::Staff => Some(prompt::load_protocol(home)?),
        };
        let profile_md = match std::fs::read_to_string(paths.profile_md()) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => {
                return Err(Error::io(
                    "read",
                    &paths.profile_md(),
                    e,
                    "check the permissions on PROFILE.md",
                ));
            }
        };
        let memory = Memory::load(&paths.memory_toml())?;
        Ok(Sources {
            staff: staff.clone(),
            profile,
            protocol,
            profile_md,
            memory,
            project: project.cloned(),
            today,
        })
    }

    /// 组装系统提示（[`prompt::system_prompt_parts`]）。
    pub fn render(&self, vars: &RenderVars) -> Result<String> {
        let title = if self.profile.title.is_empty() {
            self.staff.as_str()
        } else {
            self.profile.title.as_str()
        };
        prompt::system_prompt_parts(&Parts {
            protocol: self.protocol.as_deref(),
            vars: PartVars {
                staff: self.staff.as_str(),
                title,
                instance: vars.instance,
                project_root: self.project.as_ref().map(Project::root),
                report_to: vars.report_to,
                crew: vars.crew,
            },
            profile_md: &self.profile_md,
            profile: Some(&self.profile),
            memory: &self.memory,
            today: self.today,
            project: self.project.as_ref(),
            interactive: vars.interactive,
        })
    }
}

/// 派活的终端参数（前台交互模式没有）。
struct Dispatch {
    name: String,
    cwd: PathBuf,
    labels: Vec<(String, String)>,
    /// 调用方的 `$HC_TERMINAL_ID`，只有 `hc connect` 要显式传（[`ConnectSpec::caller`]）。
    caller: Option<String>,
}

/// 按平台把适配层的 [`Launch`] 变成上岗方式。平台从参数传入，两条派活路径在 Linux 上都能测。
fn target(os: &str, dispatch: Option<Dispatch>, launch: Launch) -> Result<Target> {
    let windows = via_connect(os);
    let Some(d) = dispatch else {
        if !windows {
            // unix 前台要经 env 包装 exec，路径不合法要在这里就拒绝。
            launch.wrapped_argv()?;
        }
        return Ok(Target::Foreground(launch));
    };
    if windows {
        let mut argv = Vec::with_capacity(launch.args.len() + 1);
        argv.push(launch.program);
        argv.extend(launch.args);
        return Ok(Target::HcConnect(ConnectSpec {
            name: d.name,
            cwd: d.cwd,
            labels: d.labels,
            argv,
            env: launch.env,
            caller: d.caller,
        }));
    }
    Ok(Target::Hc(RunSpec {
        name: d.name,
        cwd: d.cwd,
        labels: d.labels.iter().map(|(k, v)| format!("{k}={v}")).collect(),
        argv: launch.wrapped_argv()?,
    }))
}

/// `--dry-run` 的内容。`hc` 是 [`hc::program_path`] 的结果，从参数传入便于测试。
pub fn dry_run(plan: &Plan, hc: &Path) -> Result<DryRun> {
    Ok(match &plan.target {
        Target::Hc(spec) => {
            let mut argv = vec![hc.to_string_lossy().into_owned()];
            argv.extend(hc::args(spec));
            DryRun::Argv(argv)
        }
        Target::HcConnect(spec) => DryRun::Connect {
            hc: hc.to_path_buf(),
            request_line: spec.request_line(),
            params: spec.params(),
        },
        Target::Foreground(launch) if via_connect(plan.os) => {
            let mut argv = vec![launch.program.clone()];
            argv.extend(launch.args.iter().cloned());
            DryRun::Foreground {
                env: launch.env.clone(),
                argv,
                cwd: plan.cwd.clone(),
            }
        }
        Target::Foreground(launch) => DryRun::Argv(launch.wrapped_argv()?),
    })
}

#[cfg(test)]
mod tests;
