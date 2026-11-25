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

use crate::agent::{self, AgentKind, Ctx, Launch, Prompt, Session, claude, pi};
use crate::config::Config;
use crate::config::mcp as mcpconf;
use crate::config::skills::{self, Resolver};
use crate::error::{Error, Result};
use crate::handoff;
use crate::hc::{self, ConnectSpec, RunResult, RunSpec};
use crate::infra::fsutil;
use crate::infra::home::{CrewHome, StaffName};
use crate::infra::project::Project;
use crate::memory::{self, Memory};
use crate::prompt::{self, Input, Vars};
use crate::promptfile;
use crate::staff::profile::Profile;
use chrono::NaiveDate;
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// hc 终端名的规则：1–32 个 `a-z 0-9 - _`。
pub const NAME_MAX: usize = 32;

/// `crew run` 的参数。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub staff: String,
    /// 任务文件；`None` 表示前台交互模式（PLAN §3.4）。
    pub task: Option<PathBuf>,
    /// 工作目录（可以是 worktree）；相对路径按进程当前目录解释。
    pub cwd: PathBuf,
    /// 只用于派活模式；交互模式下必须为 `None`。
    pub report_to: Option<String>,
    /// 显式实例名；省略时用 `<staff>-<项目根 basename>` 并去重。只用于派活模式。
    pub name: Option<String>,
    /// `--dry-run`：只打印 argv。原生 Windows 上提示文件按 `dry` 类写入和清理（PLAN §3.6）。
    pub dry_run: bool,
    /// `crew revive`（PLAN §4.15）：接回这个会话。有值时是派活模式（`task` 必须为 `None`），
    /// 首条消息是固定的 [`REVIVE_MESSAGE`]。
    pub resume: Option<Session>,
}

/// `crew revive` 上岗的首条消息（PLAN §4.15）。
pub const REVIVE_MESSAGE: &str = "机器或 WSL 重启后恢复上岗（crew revive）：接着之前的任务做。先 git status 看进度，回报地址以系统提示里的为准。";

/// hc label：预设或接回的会话 ID（PLAN §4.15）。
pub const SESSION_LABEL: &str = "crew.session";

/// 上岗方式。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// 派活：交给 `hc run`，员工在新的 hc 终端里后台运行（Linux / macOS）。
    Hc(RunSpec),
    /// 派活：经 `hc connect` 发 `terminal.run`（原生 Windows）。
    HcConnect(ConnectSpec),
    /// 前台交互：在 `Plan::cwd` 下启动 agent，员工占用当前终端。unix 上 exec
    /// [`Launch::wrapped_argv`]（`/usr/bin/env K=V… <agent> <参数…>`），原生 Windows 上见 [`foreground`]。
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
}

impl Environment {
    pub fn from_process() -> Result<Self> {
        let exe = std::env::current_exe().map_err(|e| {
            Error::io(
                "定位 crew 自身",
                Path::new("crew"),
                e,
                "用绝对路径运行 crew 后重试",
            )
        })?;
        // 规范化：员工按这个路径调用 crew mem，软链被删或改指向时不受影响。
        // Windows 上去掉 canonicalize 加的 `\\?\`：员工在 shell 里照抄这个路径，很多工具不认该前缀。
        let crew_exe = crate::infra::project::native_root(&exe.canonicalize().unwrap_or(exe));
        let agent_overrides = AgentKind::ALL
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

/// 上岗结果，`crew run --json` 原样输出这些字段。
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

/// 做出上岗计划。`live_names` 只在派活模式、全部校验通过后才调用
/// （`--dry-run` 传一个返回空列表的闭包，从而完全不碰 hc）；交互模式从不调用。
pub fn plan(
    home: &CrewHome,
    req: &Request,
    env: &Environment,
    live_names: impl FnOnce() -> Result<Vec<String>>,
) -> Result<Plan> {
    let staff = StaffName::parse(&req.staff)?;
    let paths = home.staff(&staff);
    if !paths.profile_toml().is_file() {
        return Err(Error::not_found(
            format!("员工 {staff} 不存在（{}）", paths.profile_toml().display()),
            "用 crew staff 查看已有员工，或先用 crew hire 新建",
        ));
    }
    let profile = Profile::load(&paths.profile_toml())?;
    if profile.name != staff.as_str() {
        return Err(Error::invalid(
            format!(
                "{} 里的 name = {:?} 与员工目录名 {staff} 不一致",
                paths.profile_toml().display(),
                profile.name
            ),
            "改成一致后运行 crew lint",
        ));
    }

    let cwd = std::path::absolute(&req.cwd)
        .map_err(|e| Error::io("解析路径", &req.cwd, e, "改用绝对路径"))?;
    let project = Project::detect(&cwd)?;
    let warnings: Vec<String> = project.warning().into_iter().collect();
    if !profile.available_in(&project) {
        return Err(Error::refused(
            format!(
                "员工 {staff} 在 {} 不可用（scope = project）",
                project.cwd().display()
            ),
            "用 crew staff 查看本目录可用的员工，或在 profile.toml 的 projects 里加上这个路径",
        ));
    }
    if let Some(name) = profile.args.iter().find_map(|a| agent::forbidden_arg(a)) {
        return Err(Error::refused(
            format!("员工 {staff} 的 profile.toml args 含适配层控制的参数 {name}，拒绝启动"),
            "从 args 里删掉它（模型用 model 字段，skill 用 skills 字段），然后运行 crew lint",
        ));
    }
    if req.resume.is_some() && req.task.is_some() {
        return Err(Error::usage(
            "恢复上岗用固定的恢复说明作首条消息，不接受任务文件",
            "这是 crew 的内部错误，请带上触发它的命令报告问题",
        ));
    }
    let interactive = req.task.is_none() && req.resume.is_none();
    if interactive && (req.report_to.is_some() || req.name.is_some()) {
        return Err(Error::usage(
            "--report-to 和 --name 只用于派活模式，不带 --task 的前台交互模式不接受它们",
            "去掉 --report-to / --name 直接打开交互会话，或加上 --task <文件> 派活到新的 hc 终端",
        ));
    }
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
                    "没有回报地址：未指定 --report-to，环境里也没有 HC_TERMINAL_ID",
                    "加 --report-to <hc 地址>，或在 hc 终端里运行 crew run（自动取 $HC_TERMINAL_ID）",
                )
            })?
    };
    let explicit_name = req.name.as_deref().map(check_name).transpose()?;

    let task = match &req.task {
        Some(task) => {
            let path = std::path::absolute(task)
                .map_err(|e| Error::io("解析路径", task, e, "改用任务文件的绝对路径"))?;
            let text = std::fs::read_to_string(&path).map_err(|e| {
                Error::io(
                    "读取任务文件",
                    &path,
                    e,
                    "检查 --task 指向的文件是否存在且可读",
                )
            })?;
            Some((path, text))
        }
        None => None,
    };

    let user_home = env.user_home.as_deref().ok_or_else(|| {
        Error::invalid(
            "找不到用户 home，无法解析 skill 搜索路径",
            "设置 HOME 后重试",
        )
    })?;
    let config = Config::load(home)?;
    let skills = Resolver::from_config(paths.skills_dir(), &config, user_home)
        .resolve_all(&profile.skills)?;
    let mcp_servers = mcpconf::resolve(
        &mcpconf::load_private(&paths.mcp_toml())?,
        &config.mcp,
        &profile.mcp,
    )?;

    let kind = AgentKind::from(profile.agent);
    // agent 自己能发现的 skill 不再传（DESIGN 第 11 条：每个 skill 只读一次）。
    let native_dirs = kind.native_skill_dirs(user_home);
    let split = skills::split_native(&skills, &native_dirs);
    if !kind.fixed_skills()
        && let Some(skill) = split.pass.first()
    {
        return Err(skills::unloadable(kind.name(), skill, &native_dirs));
    }
    let mut warnings = warnings;
    for (skill, native) in &split.shadowed {
        let (message, hint) = skills::shadowed_message(skill, native);
        warnings.push(format!("crew: {message}\n提示：{hint}"));
    }
    let skills = split.pass;
    let override_value = env.agent_overrides.get(kind.env_override());
    let program = kind.program(override_value.map(OsString::as_os_str), env.path.as_deref())?;
    let path_env = env
        .path
        .as_deref()
        .map(|p| {
            p.to_str().map(str::to_owned).ok_or_else(|| {
                Error::invalid("PATH 含非 UTF-8 字符，无法传给员工", "清理 PATH 后重试")
            })
        })
        .transpose()?
        .ok_or_else(|| Error::invalid("PATH 未设置", "在正常的登录 shell 里运行 crew run"))?;

    let protocol = prompt::load_protocol(home)?;
    let profile_md = match std::fs::read_to_string(paths.profile_md()) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => {
            return Err(Error::io(
                "读取",
                &paths.profile_md(),
                e,
                "检查 PROFILE.md 的权限",
            ));
        }
    };
    let mem = Memory::load(&paths.memory_toml())?;
    let handoff = handoff::load(&paths, &project)?;
    let today = env.today.unwrap_or_else(memory::today);
    let title = if profile.title.is_empty() {
        staff.as_str()
    } else {
        profile.title.as_str()
    };
    let system_prompt = |instance: &str| {
        prompt::system_prompt(&Input {
            protocol: &protocol,
            vars: Vars {
                staff: staff.as_str(),
                title,
                instance,
                project_root: project.root(),
                report_to: &report_to,
                crew: &env.crew_exe,
            },
            profile_md: &profile_md,
            memory: &mem,
            today,
            project: &project,
            handoff: handoff.as_ref(),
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
    let base_system = system_prompt(&base)?;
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
            session: session.as_ref(),
        };
        let launch = agent::launch(&profile, &prompt, &ctx)?;
        check_cmdline_budget(
            env.os,
            kind,
            &staff,
            &launch,
            prompt.first_message.is_some(),
        )?;
        Ok((prompt, launch))
    };
    // 命令行预算先按基础实例名和插件目录、扩展文件将来的路径查一次：超了就不查询 hc、
    // 不写任何文件。实例名去重后按最终的 argv 再查一次。
    if env.os == "windows" {
        let plugin_dir = (kind == AgentKind::Claude && !skills.is_empty())
            .then(|| home.claude_plugin_dir(&staff));
        let pi_extension = (kind == AgentKind::Pi && !mcp_servers.is_empty())
            .then(|| home.pi_extension_file(&staff));
        assemble(
            &base,
            base_system,
            plugin_dir.as_deref(),
            pi_extension.as_deref(),
        )?;
    }

    // 同一份在线名单既用于去重，也用于清理 hc 类提示文件。
    let live = if interactive {
        None
    } else {
        Some(live_names()?)
    };
    let instance = match (explicit_name, &live) {
        (Some(name), Some(live)) => {
            if live.contains(&name) {
                return Err(Error::refused(
                    format!("hc 里已有在线终端叫 {name}"),
                    "换一个 --name，或省略 --name 让 crew 自动加 -2、-3",
                ));
            }
            name
        }
        (None, Some(live)) => dedupe(&base, live),
        (_, None) => base,
    };
    let system = system_prompt(&instance)?;
    let prompt_bytes = system.len();

    let plugin_dir = if kind == AgentKind::Claude {
        claude::write_plugin_dir(home, &staff, &skills)?
    } else {
        None
    };
    let pi_extension = if kind == AgentKind::Pi {
        pi::write_extension(home, &staff, &mcp_servers)?
    } else {
        None
    };
    let (prompt, launch) = assemble(
        &instance,
        system,
        plugin_dir.as_deref(),
        pi_extension.as_deref(),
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
    let dispatch = (!interactive).then(|| {
        let mut labels = vec![
            ("crew".to_owned(), "1".to_owned()),
            ("crew.staff".to_owned(), staff.to_string()),
            ("crew.project".to_owned(), project.key().to_owned()),
        ];
        if let Some(id) = &session_id {
            labels.push((SESSION_LABEL.to_owned(), id.clone()));
        }
        Dispatch {
            name: instance.clone(),
            cwd: project.cwd().to_path_buf(),
            labels,
            caller: env.hc_terminal_id.clone(),
        }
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
    })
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

/// PLAN §3.6 的第 2–4 步：凭据扫描 → 清理过期文件 → 把本次的文件写到 `path`。
fn write_prompt_file(
    staff: &StaffName,
    path: &Path,
    system: &str,
    live: Option<&[String]>,
    env: &Environment,
    user_home: &Path,
    warnings: &mut Vec<String>,
) -> Result<()> {
    promptfile::check_secrets(staff.as_str(), system)?;
    warnings.extend(promptfile::outside_profile_warning(
        &env.temp_dir,
        user_home,
    ));
    let dir = promptfile::dir(&env.temp_dir);
    warnings.extend(promptfile::cleanup(&dir, live, SystemTime::now()));
    promptfile::write(path, system)
}

/// 原生 Windows 上整条 agent 命令行的预算（UTF-16 码元，PLAN §4.11 第 5 项）。
/// W0 实测 API 通道单参数最多 32648 字符、整条上限 32767，给程序路径和 hc 侧的引号留余量。
pub const WINDOWS_CMDLINE_BUDGET: usize = 30_000;

/// 一条 Windows 命令行按段统计的 UTF-16 码元数（含引号、转义和参数间的空格）。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CmdlineSize {
    pub system_prompt: usize,
    pub first_message: usize,
    pub mcp: usize,
    /// 程序路径和其余参数。
    pub other: usize,
}

impl CmdlineSize {
    pub fn total(&self) -> usize {
        self.system_prompt + self.first_message + self.mcp + self.other
    }
}

/// 把 argv 拼成一条 Windows 命令行：规则与 std 在 Windows 上调 `CreateProcessW` 前拼命令行一致
/// （`CommandLineToArgvW` 的逆过程）。程序名总是加引号、不转义（路径不能含 `"`）；参数为空或含
/// 空格、制表符时加引号；`"` 前面的反斜杠加倍再加一个；加了引号时结尾的反斜杠加倍。
/// 换行不触发加引号，原样保留。
pub fn windows_cmdline(program: &str, args: &[String]) -> String {
    let mut line = format!("\"{program}\"");
    for arg in args {
        line.push(' ');
        line.push_str(&windows_arg(arg));
    }
    line
}

fn windows_arg(arg: &str) -> String {
    let quote = arg.is_empty() || arg.contains([' ', '\t']);
    let mut out = String::with_capacity(arg.len() + 2);
    if quote {
        out.push('"');
    }
    let mut backslashes = 0;
    for c in arg.chars() {
        if c == '\\' {
            backslashes += 1;
        } else {
            if c == '"' {
                out.extend(std::iter::repeat_n('\\', backslashes + 1));
            }
            backslashes = 0;
        }
        out.push(c);
    }
    if quote {
        out.extend(std::iter::repeat_n('\\', backslashes));
        out.push('"');
    }
    out
}

fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// [`windows_cmdline`] 的各段大小。每个参数前的空格算在该参数所属的段里，各段之和等于整条的长度。
pub fn windows_cmdline_size(launch: &Launch, first_message: bool) -> CmdlineSize {
    let mut size = CmdlineSize {
        other: utf16_len(&launch.program) + 2,
        ..CmdlineSize::default()
    };
    let parts = agent::arg_parts(&launch.args, first_message);
    for (arg, part) in launch.args.iter().zip(parts) {
        let n = 1 + utf16_len(&windows_arg(arg));
        match part {
            agent::ArgPart::SystemPrompt => size.system_prompt += n,
            agent::ArgPart::FirstMessage => size.first_message += n,
            agent::ArgPart::Mcp => size.mcp += n,
            agent::ArgPart::Other => size.other += n,
        }
    }
    size
}

/// 原生 Windows 上整条 agent 命令行超过 [`WINDOWS_CMDLINE_BUDGET`] 就拒绝，绝不截断。
/// Linux / macOS 不查（单参数 128 KiB、总量 2 MiB，Q3 的各段上限已经管住）。
/// 报错只报各段大小，不回显内容：系统提示里有档案、记忆和交接。
pub fn check_cmdline_budget(
    os: &str,
    kind: AgentKind,
    staff: &StaffName,
    launch: &Launch,
    first_message: bool,
) -> Result<()> {
    if os != "windows" {
        return Ok(());
    }
    let size = windows_cmdline_size(launch, first_message);
    let total = size.total();
    if total <= WINDOWS_CMDLINE_BUDGET {
        return Ok(());
    }
    let hint = match kind {
        AgentKind::Codex => {
            "在 WSL2 里运行这名员工，或精简它的记忆、交接（crew mem、交接文件）、PROFILE.md 或缩短任务文件后重试"
        }
        AgentKind::Pi | AgentKind::Claude => {
            "减少这名员工的 MCP 服务器或 skill、缩短任务文件后重试，或在 WSL2 里运行"
        }
    };
    Err(Error::refused(
        format!(
            "员工 {staff} 在原生 Windows 上的启动命令行有 {total} 个 UTF-16 码元，超过预算 {WINDOWS_CMDLINE_BUDGET}（系统提示 {}、首条消息 {}、MCP 配置 {}、其他 {}），超出 {}",
            size.system_prompt,
            size.first_message,
            size.mcp,
            size.other,
            total - WINDOWS_CMDLINE_BUDGET
        ),
        hint,
    ))
}

/// 删掉本次写的提示文件。只在已经要返回错误、或 agent 已退出时调用：删除失败只警告。
fn remove_prompt_file(path: Option<&Path>) {
    if let Some(path) = path
        && let Err(e) = fsutil::remove_file(path)
    {
        eprintln!("crew: 删除系统提示文件失败：{e}");
    }
}

/// 按派活计划调用 hc（`hc run` 或 `hc connect`）。
pub fn launch(plan: &Plan) -> Result<Outcome> {
    let started = match &plan.target {
        Target::Hc(spec) => hc::run(spec.clone()),
        Target::HcConnect(spec) => hc::run_connect(spec),
        Target::Foreground(_) => Err(Error::invalid(
            "前台交互计划不能交给 hc",
            "这是 crew 的内部错误，请带上触发它的命令报告问题",
        )),
    };
    let result: RunResult = match started {
        Ok(result) => result,
        Err(e) => {
            remove_prompt_file(plan.prompt_file.as_deref());
            return Err(e);
        }
    };
    Ok(Outcome {
        staff: plan.staff.to_string(),
        instance: result.name.clone().unwrap_or_else(|| plan.instance.clone()),
        address: result.address.clone(),
        project_key: plan.project_key.clone(),
        cwd: plan.cwd.clone(),
        sent: result.sent(),
        prompt_bytes: plan.prompt_bytes,
        session: plan.session.clone(),
    })
}

/// 前台交互：在 `plan.cwd` 下启动 agent。unix 上用 [`Launch::wrapped_argv`] 替换当前进程，
/// 只在失败时返回（exit 3）。unix 上没有提示文件（PLAN §3.6）。
#[cfg(unix)]
pub fn foreground(plan: &Plan, launch: &Launch) -> Result<i32> {
    use std::os::unix::process::CommandExt;
    let cwd = plan.cwd.as_path();
    let argv = launch.wrapped_argv()?;
    let Some((program, args)) = argv.split_first() else {
        return Err(Error::invalid(
            "前台启动的 argv 为空",
            "这是 crew 的内部错误，请带上触发它的命令报告问题",
        ));
    };
    let err = std::process::Command::new(program)
        .args(args)
        .current_dir(cwd)
        .exec();
    Err(start_failed(cwd, program, &err))
}

/// 前台交互：原生 Windows 没有 exec，改成 spawn + wait，返回 agent 的退出码。
/// 环境变量用 `Command::envs` 设置，不经 `/usr/bin/env`。同一控制台的进程都会收到 Ctrl-C，
/// 等待期间 crew 忽略它，交给 agent 自己处理，crew 不先于 agent 退出。
/// agent 退出（或没能启动）后删掉本次的提示文件。
#[cfg(windows)]
pub fn foreground(plan: &Plan, launch: &Launch) -> Result<i32> {
    let result = spawn_and_wait(&plan.cwd, launch);
    remove_prompt_file(plan.prompt_file.as_deref());
    result
}

#[cfg(windows)]
fn spawn_and_wait(cwd: &Path, launch: &Launch) -> Result<i32> {
    let mut cmd = std::process::Command::new(&launch.program);
    cmd.args(&launch.args)
        .envs(launch.env.iter().map(|(k, v)| (k, v)))
        .current_dir(cwd);
    let mut child = cmd
        .spawn()
        .map_err(|e| start_failed(cwd, &launch.program, &e))?;
    // 忽略失败：没有控制台时本来也收不到 Ctrl-C。
    let _ = crate::infra::sys::ignore_ctrl_c(true);
    let status = child.wait();
    let _ = crate::infra::sys::ignore_ctrl_c(false);
    let status = status.map_err(|e| {
        Error::external(
            format!("等待 {} 退出失败：{e}", launch.program),
            "agent 可能仍在运行；用任务管理器确认后重试",
        )
    })?;
    status.code().ok_or_else(|| {
        Error::external(
            format!("{} 退出了，但拿不到退出码", launch.program),
            "查看 agent 自己的输出；这不是 crew 的数据问题，可以直接重试",
        )
    })
}

fn start_failed(cwd: &Path, program: &str, err: &std::io::Error) -> Error {
    Error::external(
        format!("在 {} 启动 {program} 失败：{err}", cwd.display()),
        "用 crew run <员工> --dry-run 查看完整 argv，确认 agent 二进制和工作目录可用",
    )
}

/// 默认实例名：`<staff>-<项目根 basename>`，字符规整成 `[a-z0-9_-]`，截到 32 个字符。
pub fn default_instance(staff: &StaffName, project_root: &Path) -> String {
    let base = project_root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let normalized: String = base
        .chars()
        .map(|c| c.to_ascii_lowercase())
        .map(|c| {
            if c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let name = if normalized.is_empty() {
        staff.to_string()
    } else {
        format!("{staff}-{normalized}")
    };
    truncate(&name, NAME_MAX)
}

/// 与在线终端重名时依次追加 `-2`、`-3`……，总长仍不超过 32。
pub fn dedupe(base: &str, live: &[String]) -> String {
    if !live.iter().any(|n| n == base) {
        return base.to_owned();
    }
    (2..)
        .map(|n| {
            let suffix = format!("-{n}");
            format!("{}{suffix}", truncate(base, NAME_MAX - suffix.len()))
        })
        .find(|candidate| !live.iter().any(|n| n == candidate))
        .unwrap_or_else(|| base.to_owned())
}

fn truncate(s: &str, max: usize) -> String {
    // 名字只含 ASCII，按字节截断是安全的。
    s.chars().take(max).collect()
}

fn check_name(name: &str) -> Result<String> {
    let ok = !name.is_empty()
        && name.len() <= NAME_MAX
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
    if ok {
        Ok(name.to_owned())
    } else {
        Err(Error::invalid(
            format!("实例名 {name:?} 不合法"),
            "hc 终端名只能是 1–32 个小写字母、数字、- 和 _",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_instance_normalizes_and_truncates() {
        let s = StaffName::parse("fe-dev").unwrap();
        assert_eq!(
            default_instance(&s, Path::new("/home/u/HabiMotion")),
            "fe-dev-habimotion"
        );
        assert_eq!(
            default_instance(&s, Path::new("/home/u/my app.v2")),
            "fe-dev-my-app-v2"
        );
        let long = default_instance(&s, Path::new("/x/abcdefghijklmnopqrstuvwxyz0123456789"));
        assert_eq!(long.len(), NAME_MAX);
        assert!(long.starts_with("fe-dev-abcdef"));
        assert_eq!(default_instance(&s, Path::new("/")), "fe-dev");
    }

    #[test]
    fn dedupe_appends_suffix_within_limit() {
        let live = vec!["fe-dev-app".to_owned(), "fe-dev-app-2".to_owned()];
        assert_eq!(dedupe("fe-dev-app", &live), "fe-dev-app-3");
        assert_eq!(dedupe("other", &live), "other");
        let base = "a".repeat(NAME_MAX);
        let taken = vec![base.clone()];
        let next = dedupe(&base, &taken);
        assert_eq!(next.len(), NAME_MAX);
        assert!(next.ends_with("-2"));
    }

    fn sample_launch() -> Launch {
        Launch {
            program: "/usr/bin/pi".to_owned(),
            args: vec![
                "--model".to_owned(),
                "m".to_owned(),
                "--".to_owned(),
                "hi".to_owned(),
            ],
            env: vec![
                ("PATH".to_owned(), "/bin".to_owned()),
                ("CREW_HOME".to_owned(), "/h/.crew".to_owned()),
                ("CREW_STAFF".to_owned(), "fe-dev".to_owned()),
                ("PI_PROGRAM_STATUS".to_owned(), "1".to_owned()),
            ],
        }
    }

    fn sample_dispatch() -> Dispatch {
        Dispatch {
            name: "fe-dev-repo".to_owned(),
            cwd: PathBuf::from("/w/repo"),
            labels: vec![
                ("crew".to_owned(), "1".to_owned()),
                ("crew.staff".to_owned(), "fe-dev".to_owned()),
                ("crew.project".to_owned(), "w-repo".to_owned()),
            ],
            caller: Some("t-boss".to_owned()),
        }
    }

    fn sample_plan(os: &'static str, target: Target) -> Plan {
        Plan {
            staff: StaffName::parse("fe-dev").unwrap(),
            instance: "fe-dev-repo".to_owned(),
            project_key: "w-repo".to_owned(),
            cwd: PathBuf::from("/w/repo"),
            target,
            prompt_bytes: 0,
            warnings: Vec::new(),
            prompt_file: None,
            os,
            session: None,
        }
    }

    #[test]
    fn windows_dispatch_uses_connect_without_env_prefix() {
        let target = target("windows", Some(sample_dispatch()), sample_launch()).unwrap();
        let Target::HcConnect(spec) = target.clone() else {
            panic!("原生 Windows 派活应走 hc connect：{target:?}");
        };
        assert_eq!(
            spec.argv,
            vec!["/usr/bin/pi", "--model", "m", "--", "hi"],
            "argv 从 agent 开始，没有 env 前缀"
        );
        assert_eq!(spec.env, sample_launch().env);
        assert_eq!(spec.labels, sample_dispatch().labels);
        assert_eq!(spec.caller.as_deref(), Some("t-boss"));
        assert_eq!(spec.name, "fe-dev-repo");
        assert_eq!(spec.cwd, PathBuf::from("/w/repo"));

        let plan = sample_plan("windows", target);
        let DryRun::Connect {
            hc,
            request_line,
            params,
        } = dry_run(&plan, Path::new(r"C:\hc\hc.exe")).unwrap()
        else {
            panic!("Windows 派活的 dry-run 是 connect 形状");
        };
        assert_eq!(hc, PathBuf::from(r"C:\hc\hc.exe"));
        assert_eq!(request_line, spec.request_line());
        assert_eq!(params, spec.params());
    }

    #[test]
    fn linux_dispatch_argv_unchanged() {
        for os in ["linux", "macos"] {
            let target = target(os, Some(sample_dispatch()), sample_launch()).unwrap();
            assert_eq!(
                target,
                Target::Hc(RunSpec {
                    name: "fe-dev-repo".to_owned(),
                    cwd: PathBuf::from("/w/repo"),
                    labels: vec![
                        "crew=1".to_owned(),
                        "crew.staff=fe-dev".to_owned(),
                        "crew.project=w-repo".to_owned(),
                    ],
                    argv: [
                        "/usr/bin/env",
                        "PATH=/bin",
                        "CREW_HOME=/h/.crew",
                        "CREW_STAFF=fe-dev",
                        "PI_PROGRAM_STATUS=1",
                        "/usr/bin/pi",
                        "--model",
                        "m",
                        "--",
                        "hi",
                    ]
                    .map(str::to_owned)
                    .to_vec(),
                }),
                "{os}"
            );
            let plan = sample_plan(os, target);
            let DryRun::Argv(argv) = dry_run(&plan, Path::new("hc")).unwrap() else {
                panic!("{os} 的 dry-run 是 argv");
            };
            assert_eq!(&argv[..4], ["hc", "run", "--bg", "--json"]);
            assert_eq!(
                argv[argv.len() - 6..],
                [
                    "PI_PROGRAM_STATUS=1",
                    "/usr/bin/pi",
                    "--model",
                    "m",
                    "--",
                    "hi"
                ]
            );
        }
    }

    #[test]
    fn foreground_dry_run_shape_follows_platform() {
        let launch = sample_launch();
        let unix = sample_plan("linux", target("linux", None, launch.clone()).unwrap());
        assert_eq!(
            dry_run(&unix, Path::new("hc")).unwrap(),
            DryRun::Argv(launch.wrapped_argv().unwrap())
        );
        let windows = sample_plan("windows", target("windows", None, launch.clone()).unwrap());
        assert_eq!(
            dry_run(&windows, Path::new("hc")).unwrap(),
            DryRun::Foreground {
                env: launch.env.clone(),
                argv: ["/usr/bin/pi", "--model", "m", "--", "hi"]
                    .map(str::to_owned)
                    .to_vec(),
                cwd: PathBuf::from("/w/repo"),
            }
        );
    }

    #[test]
    fn launch_refuses_foreground_plan() {
        let plan = sample_plan("linux", Target::Foreground(sample_launch()));
        assert_eq!(launch(&plan).unwrap_err().exit_code(), 1);
    }

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn windows_cmdline_len_counts_utf16_with_quoting() {
        let argv = args(&[
            "plain",
            "with space",
            "",
            "tab\there",
            r#"say "hi""#,
            r"C:\dir with space\",
            r"C:\no-space\",
            r#"a\"b"#,
            "line1\nline2",
            "非BMP😀",
        ]);
        let line = windows_cmdline(r"C:\Program Files\pi\pi.exe", &argv);
        assert_eq!(
            line,
            concat!(
                r#""C:\Program Files\pi\pi.exe" plain "with space" "" "tab	here" "#,
                r#""say \"hi\"" "C:\dir with space\\" C:\no-space\ a\\\"b "#,
                "line1\nline2 非BMP😀"
            )
        );
        let launch = Launch {
            program: r"C:\Program Files\pi\pi.exe".to_owned(),
            args: argv,
            env: Vec::new(),
        };
        let size = windows_cmdline_size(&launch, false);
        // 非 BMP 字符算 2 个码元：按 UTF-16 数，不按 char 或字节数。
        assert_eq!(size.total(), line.encode_utf16().count());
        assert_eq!(size.total(), line.chars().count() + 1);
        assert_eq!(
            size,
            CmdlineSize {
                other: size.total(),
                ..CmdlineSize::default()
            }
        );
    }

    fn codex_launch(system: String, first_message: Option<String>) -> Launch {
        let staff = crate::agent::tests::staff();
        let program = PathBuf::from(r"C:\tools\codex.exe");
        let ctx = crate::agent::tests::ctx(&staff, &program);
        let prompt = Prompt {
            system,
            system_file: None,
            first_message,
        };
        let profile = crate::agent::tests::profile("codex", "model = \"gpt\"\n");
        agent::launch(&profile, &prompt, &ctx).unwrap()
    }

    #[test]
    fn windows_cmdline_budget_refuses_with_hint() {
        let staff = StaffName::parse("fe-dev").unwrap();
        let message = "任".repeat(WINDOWS_CMDLINE_BUDGET);
        for kind in AgentKind::ALL {
            let launch = Launch {
                program: r"C:\a\agent.exe".to_owned(),
                args: args(&[
                    "--append-system-prompt-file",
                    r"C:\t\crew\hc-fe-dev-1-2.md",
                    "--mcp-config",
                    r#"{"mcpServers":{}}"#,
                    "--model",
                    "m",
                    "--",
                    &message,
                ]),
                env: Vec::new(),
            };
            let size = windows_cmdline_size(&launch, true);
            assert_eq!(
                size,
                CmdlineSize {
                    system_prompt: 1 + 26 + 1 + 27,
                    first_message: 1 + 2 + 1 + WINDOWS_CMDLINE_BUDGET,
                    mcp: 1 + 12 + 1 + 19,
                    other: 16 + 1 + 7 + 1 + 1,
                }
            );
            let total = size.total();
            let err = check_cmdline_budget("windows", kind, &staff, &launch, true).unwrap_err();
            assert_eq!(err.exit_code(), 1, "{kind:?}");
            assert_eq!(
                err.message(),
                format!(
                    "员工 fe-dev 在原生 Windows 上的启动命令行有 {total} 个 UTF-16 码元，超过预算 30000（系统提示 55、首条消息 30004、MCP 配置 33、其他 26），超出 {}",
                    total - WINDOWS_CMDLINE_BUDGET
                )
            );
            assert!(!err.message().contains("任任"), "不回显内容");
            let hint = err.hint();
            assert!(hint.contains("WSL2"), "{hint}");
            if kind == AgentKind::Codex {
                assert!(hint.contains("crew mem"), "{hint}");
            } else {
                assert!(hint.contains("MCP 服务器或 skill"), "{hint}");
            }
        }
    }

    #[test]
    fn no_budget_check_on_linux() {
        let staff = StaffName::parse("fe-dev").unwrap();
        let launch = codex_launch("长".repeat(100_000), Some("x".repeat(50_000)));
        for os in ["linux", "macos"] {
            assert!(check_cmdline_budget(os, AgentKind::Codex, &staff, &launch, true).is_ok());
        }
        assert!(check_cmdline_budget("windows", AgentKind::Codex, &staff, &launch, true).is_err());
    }

    #[test]
    fn codex_prompt_within_windows_budget_allowed() {
        let staff = StaffName::parse("fe-dev").unwrap();
        let message = Some("任务文件：C:\\w\\task.md\n\n做 A。".to_owned());
        let small = codex_launch("## 成员规程\n\n你是 fe-dev。".to_owned(), message.clone());
        let size = windows_cmdline_size(&small, true);
        assert!(size.system_prompt > 0 && size.first_message > 0 && size.mcp > 0);
        assert!(check_cmdline_budget("windows", AgentKind::Codex, &staff, &small, true).is_ok());

        // 恰好等于预算的仍然放行：边界是「超过」才拒绝。
        let fixed = size.total() - size.system_prompt;
        let mut system = String::new();
        let at_budget = loop {
            let launch = codex_launch(system.clone(), message.clone());
            let total = windows_cmdline_size(&launch, true).total();
            if total == WINDOWS_CMDLINE_BUDGET {
                break launch;
            }
            assert!(total < WINDOWS_CMDLINE_BUDGET, "{fixed}");
            let missing = WINDOWS_CMDLINE_BUDGET - total;
            system.push_str(&"记".repeat(missing));
        };
        assert!(
            check_cmdline_budget("windows", AgentKind::Codex, &staff, &at_budget, true).is_ok()
        );
        let over = codex_launch(format!("{system}记"), message);
        assert_eq!(
            windows_cmdline_size(&over, true).total(),
            WINDOWS_CMDLINE_BUDGET + 1
        );
        assert!(check_cmdline_budget("windows", AgentKind::Codex, &staff, &over, true).is_err());
    }

    #[test]
    fn codex_prompt_over_windows_budget_refused_with_hint() {
        let staff = StaffName::parse("fe-dev").unwrap();
        let secret_like = "记忆原文";
        let system = format!("## 你的记忆\n\n{}", secret_like.repeat(10_000));
        let launch = codex_launch(system, None);
        let size = windows_cmdline_size(&launch, false);
        assert_eq!(size.first_message, 0);
        assert!(size.system_prompt > WINDOWS_CMDLINE_BUDGET);
        let err =
            check_cmdline_budget("windows", AgentKind::Codex, &staff, &launch, false).unwrap_err();
        assert_eq!(err.exit_code(), 1);
        assert!(
            err.message()
                .contains(&format!("系统提示 {}", size.system_prompt)),
            "{}",
            err.message()
        );
        assert!(!err.message().contains(secret_like), "不回显系统提示");
        assert_eq!(
            err.hint(),
            "在 WSL2 里运行这名员工，或精简它的记忆、交接（crew mem、交接文件）、PROFILE.md 或缩短任务文件后重试"
        );
    }

    #[test]
    fn explicit_name_rules() {
        assert!(check_name("fe-dev_1").is_ok());
        for bad in ["", "Fe", "a b", "a.b", &"a".repeat(33)] {
            assert!(check_name(bad).is_err(), "{bad}");
        }
    }
}
