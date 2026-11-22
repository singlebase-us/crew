//! `crew run` 的编排（PLAN §3.4）：校验 → 组装系统提示与首条消息 → 适配层拼 argv →
//! 交给 hc。
//!
//! 所有能拒绝的情况都在调用 hc 之前拒绝：员工在 cwd 不可用、profile.args 含适配层参数、
//! skill 找不到、系统提示超限、agent 二进制找不到、没有回报地址。只有全部通过后才
//! 查询在线终端名（实例名去重），最后才 `hc run`。

use crate::agent::{self, AgentKind, Ctx, Prompt, claude};
use crate::config::Config;
use crate::error::{Error, Result};
use crate::handoff;
use crate::hc::{self, RunResult, RunSpec};
use crate::home::{CrewHome, StaffName};
use crate::memory::{self, Memory};
use crate::profile::Profile;
use crate::project::Project;
use crate::prompt::{self, Input, Vars};
use crate::skills::Resolver;
use chrono::NaiveDate;
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// hc 终端名的规则：1–32 个 `a-z 0-9 - _`。
pub const NAME_MAX: usize = 32;

/// `crew run` 的参数。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub staff: String,
    pub task: PathBuf,
    /// 工作目录（可以是 worktree）；相对路径按进程当前目录解释。
    pub cwd: PathBuf,
    pub report_to: Option<String>,
    /// 显式实例名；省略时用 `<staff>-<项目根 basename>` 并去重。
    pub name: Option<String>,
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
        let crew_exe = exe.canonicalize().unwrap_or(exe);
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
            user_home: dirs::home_dir(),
            crew_exe,
            agent_overrides,
            today: None,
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
    pub spec: RunSpec,
    /// 系统提示字节数（argv 上限的参考）。
    pub prompt_bytes: usize,
    /// 需要写到 stderr 的警告（例如 cwd 不在 git 仓库里）。
    pub warnings: Vec<String>,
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
}

/// 做出上岗计划。`live_names` 只在全部校验通过、且没有显式 `--name` 时才调用
/// （`--dry-run` 传一个返回空列表的闭包，从而完全不碰 hc）。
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
    let report_to = req
        .report_to
        .clone()
        .filter(|r| !r.is_empty())
        .or_else(|| env.hc_terminal_id.clone())
        .ok_or_else(|| {
            Error::refused(
                "没有回报地址：未指定 --report-to，环境里也没有 HC_TERMINAL_ID",
                "加 --report-to <hc 地址>，或在 hc 终端里运行 crew run（自动取 $HC_TERMINAL_ID）",
            )
        })?;
    let explicit_name = req.name.as_deref().map(check_name).transpose()?;

    let task_path = std::path::absolute(&req.task)
        .map_err(|e| Error::io("解析路径", &req.task, e, "改用任务文件的绝对路径"))?;
    let task_text = std::fs::read_to_string(&task_path).map_err(|e| {
        Error::io(
            "读取任务文件",
            &task_path,
            e,
            "检查 --task 指向的文件是否存在且可读",
        )
    })?;

    let user_home = env.user_home.as_deref().ok_or_else(|| {
        Error::invalid(
            "找不到用户 home，无法解析 skill 搜索路径",
            "设置 HOME 后重试",
        )
    })?;
    let config = Config::load(home)?;
    let skills = Resolver::from_config(paths.skills_dir(), &config, user_home)
        .resolve_all(&profile.skills)?;

    let kind = AgentKind::from(profile.agent);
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
        })
    };
    let first_message = prompt::first_message(&task_path, &task_text)?;

    // 先用基础实例名组装一次，超限等错误在查询 hc 之前就暴露出来。
    let base = explicit_name
        .clone()
        .unwrap_or_else(|| default_instance(&staff, project.root()));
    system_prompt(&base)?;

    let instance = match explicit_name {
        Some(name) => {
            let live = live_names()?;
            if live.contains(&name) {
                return Err(Error::refused(
                    format!("hc 里已有在线终端叫 {name}"),
                    "换一个 --name，或省略 --name 让 crew 自动加 -2、-3",
                ));
            }
            name
        }
        None => dedupe(&base, &live_names()?),
    };
    let system = system_prompt(&instance)?;

    let plugin_dir = if kind == AgentKind::Claude {
        claude::write_plugin_dir(home, &staff, &skills)?
    } else {
        None
    };
    let ctx = Ctx {
        program: &program,
        crew_home: home.root(),
        staff: &staff,
        crew_exe: &env.crew_exe,
        path_env: &path_env,
        skills: &skills,
        claude_plugin_dir: plugin_dir.as_deref(),
    };
    let prompt_bytes = system.len();
    let launch = agent::launch(
        &profile,
        &Prompt {
            system,
            first_message,
        },
        &ctx,
    )?;
    let spec = RunSpec {
        name: instance.clone(),
        cwd: project.cwd().to_path_buf(),
        labels: vec![
            "crew=1".to_owned(),
            format!("crew.staff={staff}"),
            format!("crew.project={}", project.key()),
        ],
        argv: launch.wrapped_argv()?,
    };
    Ok(Plan {
        staff,
        instance,
        project_key: project.key().to_owned(),
        cwd: project.cwd().to_path_buf(),
        spec,
        prompt_bytes,
        warnings,
    })
}

/// 按计划调用 `hc run`。
pub fn launch(plan: &Plan) -> Result<Outcome> {
    let result: RunResult = hc::run(plan.spec.clone())?;
    Ok(Outcome {
        staff: plan.staff.to_string(),
        instance: result.name.clone().unwrap_or_else(|| plan.instance.clone()),
        address: result.address.clone(),
        project_key: plan.project_key.clone(),
        cwd: plan.cwd.clone(),
        sent: result.sent(),
        prompt_bytes: plan.prompt_bytes,
    })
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

    #[test]
    fn explicit_name_rules() {
        assert!(check_name("fe-dev_1").is_ok());
        for bad in ["", "Fe", "a b", "a.b", &"a".repeat(33)] {
            assert!(check_name(bad).is_err(), "{bad}");
        }
    }
}
