//! `crew run` 的执行：把派活计划交给 hc、前台启动 agent，以及写删本次的系统提示文件（原生 Windows）。

use super::run::{Environment, Outcome, Plan, Target, TerminalClaim};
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
        eprintln!("crew: failed to delete the system prompt file: {e}");
    }
}

/// 按派活计划调用 hc（`hc run` 或 `hc connect`）。
pub fn launch(plan: &Plan) -> Result<Outcome> {
    let started = match &plan.target {
        Target::Hc(spec) => hc::run(spec.clone()),
        Target::HcConnect(spec) => hc::run_connect(spec),
        Target::Foreground(_) => Err(Error::invalid(
            "a foreground interactive plan cannot go to hc",
            crate::view::INTERNAL_HINT,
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

/// 前台交互：在 `plan.cwd` 下启动 agent，返回它的退出码。
///
/// 在 hc 终端里时，启动前先给当前终端打上和派活同一套 label（DESIGN 第 22 条），agent 退出后
/// 再摘掉：终端回到用户的 shell 上时不能继续算成该员工的会话（`role = staff` 的会话里 CLI 只读）。
/// 摘 label 的代码得等到 agent 退出之后才跑，所以这时 unix 上也不能用 exec 替换进程。
pub fn foreground(plan: &Plan, launch: &Launch) -> Result<i32> {
    let claimed = claim_terminal(plan);
    let code = start_agent(plan, launch, claimed.is_some());
    release_terminal(claimed);
    code
}

/// 启动前给当前终端打 label。失败只在 stderr 提示后照常启动：认成员工是界面和身份判断上的
/// 增强，不该挡住这次会话。不在 hc 终端里（没有 `$HC_TERMINAL_ID`）时什么都不做、也不提示。
fn claim_terminal(plan: &Plan) -> Option<&TerminalClaim> {
    let claim = plan.terminal.as_ref()?;
    match hc::set_labels(&claim.address, &pairs(&claim.labels)) {
        Ok(()) => Some(claim),
        Err(e) => {
            eprintln!(
                "crew: warning: could not label hc terminal {} as staff {}: {}",
                claim.address,
                plan.staff,
                e.message()
            );
            eprintln!(
                "hint: {}; this interactive session starts anyway, but crew and the web UI will not see it as staff {}",
                e.hint(),
                plan.staff
            );
            None
        }
    }
}

/// agent 退出后摘掉刚打的 label（值写成空串，hc 的 `key=` 就是删除）。失败时把能手动执行的
/// 命令打到 stderr：留着的话用户的 shell 会被当成员工，写命令都会被拒。
fn release_terminal(claim: Option<&TerminalClaim>) {
    let Some(claim) = claim else { return };
    let cleared: Vec<(&str, &str)> = claim
        .labels
        .iter()
        .map(|(key, _)| (key.as_str(), ""))
        .collect();
    if let Err(e) = hc::set_labels(&claim.address, &cleared) {
        eprintln!(
            "crew: warning: could not remove the staff labels from hc terminal {}: {}",
            claim.address,
            e.message()
        );
        let keys: Vec<String> = cleared.iter().map(|(key, _)| format!("{key}=")).collect();
        eprintln!(
            "hint: run `hc label {} {}` by hand; until it succeeds this terminal counts as staff and its write commands are refused",
            claim.address,
            keys.join(" ")
        );
    }
}

fn pairs(labels: &[(String, String)]) -> Vec<(&str, &str)> {
    labels
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect()
}

/// 前台用的 argv：第一项是程序，其余是参数；空 argv 是内部错误。
/// 原生 Windows 上没有 exec，前台不用它，只在 unix 和测试里需要。
#[cfg(any(unix, test))]
fn split_argv(argv: &[String]) -> Result<(&str, &[String])> {
    match argv.split_first() {
        Some((program, args)) => Ok((program, args)),
        None => Err(Error::invalid(
            "the foreground argv is empty",
            crate::view::INTERNAL_HINT,
        )),
    }
}

/// 启动 agent：没有 label 要摘时在 unix 上用 [`Launch::wrapped_argv`] 替换当前进程，
/// 只在失败时返回（exit 3）；有 label 要摘时改成 spawn + wait，返回 agent 的退出码。
#[cfg(unix)]
fn start_agent(plan: &Plan, launch: &Launch, claimed: bool) -> Result<i32> {
    let cwd = plan.cwd.as_path();
    let argv = launch.wrapped_argv()?;
    if claimed {
        return wait_agent(cwd, &argv);
    }
    let (program, args) = split_argv(&argv)?;
    use std::os::unix::process::CommandExt;
    let err = std::process::Command::new(program)
        .args(args)
        .current_dir(cwd)
        .exec();
    Err(start_failed(cwd, program, &err))
}

/// 等 agent 退出。退出码按 shell 的惯例：被信号结束时是 128 + 信号号。
#[cfg(unix)]
fn wait_agent(cwd: &Path, argv: &[String]) -> Result<i32> {
    use std::os::unix::process::ExitStatusExt;
    let (program, args) = split_argv(argv)?;
    let mut child = std::process::Command::new(program)
        .args(args)
        .current_dir(cwd)
        .spawn()
        .map_err(|e| start_failed(cwd, program, &e))?;
    // 同一个终端里的 Ctrl-C / Ctrl-\ 也会打到 crew：等待期间忽略它们，crew 得活到 agent 退出、
    // 摘掉 label 之后。忽略的处置会被子进程继承，所以要在 spawn 之后才设。
    let _keys = IgnoreKeys::on();
    let status = child.wait().map_err(|e| {
        Error::external(
            format!("failed to wait for {program} to exit: {e}"),
            "the agent may still be running; after it exits, make sure the crew labels are gone from this terminal (hc label <address> crew= crew.staff= crew.project= crew.interactive=)",
        )
    })?;
    Ok(status
        .code()
        .unwrap_or_else(|| 128 + status.signal().unwrap_or(0)))
}

/// 前台交互：原生 Windows 没有 exec，改成 spawn + wait，返回 agent 的退出码。
/// 环境变量用 `Command::envs` 设置，不经 `/usr/bin/env`。同一控制台的进程都会收到 Ctrl-C，
/// 等待期间 crew 忽略它，交给 agent 自己处理，crew 不先于 agent 退出。
/// agent 退出（或没能启动）后删掉本次的提示文件。
#[cfg(windows)]
fn start_agent(plan: &Plan, launch: &Launch, _claimed: bool) -> Result<i32> {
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
            format!("failed to wait for {} to exit: {e}", launch.program),
            "the agent may still be running; check it in the task manager, then retry",
        )
    })?;
    status.code().ok_or_else(|| {
        Error::external(
            format!("{} exited but its exit code is unavailable", launch.program),
            "look at the agent's own output; this is not a crew data problem, so retry directly",
        )
    })
}

fn start_failed(cwd: &Path, program: &str, err: &std::io::Error) -> Error {
    Error::external(
        format!("failed to start {program} in {}: {err}", cwd.display()),
        "see the full argv with crew run <staff> --dry-run and check that the agent binary and the working directory work",
    )
}

/// 等待 agent 期间忽略的按键信号：Ctrl-C（SIGINT）和 Ctrl-\（SIGQUIT）。它们本来就属于同一
/// 进程组的 agent；crew 若按默认动作一起退出，label 就摘不掉，用户的 shell 会继续被当成员工。
#[cfg(unix)]
struct IgnoreKeys([(i32, usize); 2]);

#[cfg(unix)]
const SIGINT: i32 = 2;
#[cfg(unix)]
const SIGQUIT: i32 = 3;
/// `signal()` 的 `SIG_IGN`；Linux 和 macOS 上都是 1。
#[cfg(unix)]
const SIG_IGN: usize = 1;

#[cfg(unix)]
unsafe extern "C" {
    fn signal(signum: i32, handler: usize) -> usize;
}

#[cfg(unix)]
impl IgnoreKeys {
    fn on() -> Self {
        let mut old = [(SIGINT, 0), (SIGQUIT, 0)];
        for (signum, previous) in &mut old {
            // SAFETY: signal() 只改本进程的信号处置，SIG_IGN 是标准写法；读到的旧处置在 drop 时放回。
            *previous = unsafe { signal(*signum, SIG_IGN) };
        }
        Self(old)
    }
}

#[cfg(unix)]
impl Drop for IgnoreKeys {
    fn drop(&mut self) {
        for (signum, previous) in self.0 {
            // SAFETY: 放回 on() 时读到的处置。
            unsafe { signal(signum, previous) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::launch::run::TerminalClaim;

    fn claim() -> TerminalClaim {
        TerminalClaim {
            address: "t7".to_owned(),
            labels: vec![
                ("crew".to_owned(), "1".to_owned()),
                ("crew.staff".to_owned(), "fe-dev".to_owned()),
                ("crew.project".to_owned(), "w-repo".to_owned()),
            ],
        }
    }

    #[test]
    fn pairs_keep_the_label_values() {
        let claim = claim();
        assert_eq!(
            pairs(&claim.labels),
            [
                ("crew", "1"),
                ("crew.staff", "fe-dev"),
                ("crew.project", "w-repo")
            ]
        );
    }

    #[test]
    fn empty_argv_is_an_internal_error() {
        assert!(split_argv(&[]).is_err());
    }

    /// 等待 agent 期间 Ctrl-C 被忽略（否则 crew 先于 agent 退出，label 就摘不掉），
    /// 等待结束后把原来的处置放回去。
    #[cfg(unix)]
    #[test]
    fn ctrl_c_is_ignored_while_waiting_and_restored_after() {
        unsafe extern "C" {
            fn raise(sig: i32) -> i32;
        }
        let keys = IgnoreKeys::on();
        // 把 SIGINT 再设成 SIG_IGN 并读回旧值：on() 之后它就是 SIG_IGN。
        // SAFETY: 只改本进程的信号处置。
        let current = unsafe { signal(SIGINT, SIG_IGN) };
        assert_eq!(current, SIG_IGN);
        // 真的发一次：忽略的话测试继续跑；默认处置会让整个测试进程直接被杀。
        // SAFETY: raise 只给本进程发 SIGINT。
        unsafe { raise(SIGINT) };
        drop(keys);
        // SAFETY: 读回 drop 后的处置，再把它设回去，不影响同一个测试进程里的其他测试。
        let restored = unsafe { signal(SIGINT, SIG_IGN) };
        assert_ne!(restored, SIG_IGN);
        // SAFETY: 还原成读到的处置。
        unsafe { signal(SIGINT, restored) };
    }

    /// 摘 label 时写的是空值：hc 的 `key=` 就是删除这一个键。
    #[test]
    fn pairs_of_cleared_labels_are_empty_strings() {
        let claim = claim();
        let cleared: Vec<(&str, &str)> = claim
            .labels
            .iter()
            .map(|(key, _)| (key.as_str(), ""))
            .collect();
        assert_eq!(
            cleared,
            [("crew", ""), ("crew.staff", ""), ("crew.project", "")]
        );
    }
}
