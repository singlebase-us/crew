//! `crew run` 的执行：把派活计划交给 hc、前台启动 agent，以及写删本次的系统提示文件（原生 Windows）。

use super::run::{Environment, Outcome, Plan, Target};
use crate::agent::Launch;
use crate::error::{Error, Result};
use crate::hc::{self, RunResult};
use crate::infra::fsutil;
use crate::infra::home::StaffName;
use crate::launch::promptfile;
use std::path::Path;
use std::time::SystemTime;

/// PLAN §3.6 的第 2–4 步：凭据扫描 → 清理过期文件 → 把本次的文件写到 `path`。
pub(super) fn write_prompt_file(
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

/// 删掉本次写的提示文件。只在已经要返回错误、或 agent 已退出时调用：删除失败只警告。
pub(super) fn remove_prompt_file(path: Option<&Path>) {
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
