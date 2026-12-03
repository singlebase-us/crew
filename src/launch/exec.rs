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

/// agent 怎么结束的：退出码，以及（unix）结束它的信号。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Ended {
    /// 被信号结束时按 shell 的惯例是 128 + 信号号。
    code: i32,
    signal: Option<i32>,
}

/// 前台交互：在 `plan.cwd` 下启动 agent，返回它的退出码。
///
/// 在 hc 终端里时，启动前先给当前终端打上和派活同一套 label（DESIGN 第 22 条），agent 退出后
/// 再摘掉：终端回到用户的 shell 上时不能继续算成该员工的会话（`role = staff` 的会话里 CLI 只读）。
/// 摘 label 的代码得等到 agent 退出之后才跑，所以这时 unix 上也不能用 exec 替换进程；作业控制
/// 与信号的处理见 `exec/job.rs`。agent 被信号结束时，摘完 label 后 crew 以同一个信号结束。
pub fn foreground(plan: &Plan, launch: &Launch) -> Result<i32> {
    // 要认领终端时，信号处置在打 label **之前**就装好：打 label 的 hc 调用期间收到的 Ctrl-C 被忽略、
    // SIGTERM / SIGHUP 被记下，crew 不会在 label 打上之后、agent 起来之前直接退出。
    #[cfg(unix)]
    let guard = plan.terminal.as_ref().map(|_| job::Dispositions::install());
    #[cfg(not(unix))]
    let guard = ();
    let claimed = claim_terminal(plan);
    let ended = start_agent(plan, launch, claimed.is_some(), guard);
    release_terminal(claimed);
    let ended = ended?;
    #[cfg(unix)]
    if let Some(signal) = ended.signal {
        job::reraise(signal);
    }
    Ok(ended.code)
}

/// 启动前给当前终端打 label。失败只在 stderr 提示后照常启动：认成员工是界面和身份判断上的
/// 增强，不该挡住这次会话。不在 hc 终端里、或 stdin / stdout 不是终端时 `plan.terminal` 为空
/// （[`super::run::plan`] 已提示），什么都不做。
///
/// 终端已经带 `crew.staff`（例如 Commander 经 `crew run <commander>` 前台上岗后，在会话里又前台
/// 启动别人）时不认领：覆盖后退出时会把外层的身份一起摘掉。例外是失效的前台认领
/// （[`hc::Claim::Stale`]：认领它的 crew run 已经不在前台）：那是残留，直接覆盖。
///
/// 显示名（`crew.alias`）不是派活 label 的一部分，而是用户随时可以给终端起的名字。认领前记下
/// 终端原来的名字：退出时恢复它，会话期间新起的名字（认领前没有）则跟着 label 一起摘掉。
fn claim_terminal(plan: &Plan) -> Option<Claimed<'_>> {
    let claim = plan.terminal.as_ref()?;
    let mut alias_before = None;
    let mut clear_alias = false;
    match hc::get_terminal(&claim.address) {
        Ok(info) if info.claim() == hc::Claim::Stale => {
            eprintln!(
                "crew: hc terminal {} still carried the labels of a foreground crew run of {} that no longer runs; this session of {} replaces them",
                claim.address,
                info.label("crew.staff").unwrap_or("?"),
                plan.staff
            );
            // 残留的名字也是上一个会话的，别再带到这次会话里。
            clear_alias = true;
        }
        Ok(info) => {
            if let Some(outer) = info.label("crew.staff").filter(|s| !s.is_empty()) {
                eprintln!(
                    "crew: hc terminal {} already counts as staff {outer}, so this session of {} leaves its labels alone",
                    claim.address, plan.staff
                );
                eprintln!(
                    "hint: to have {} count as staff in the web UI and crew brief, start it from a terminal without crew labels (for example a new hc terminal)",
                    plan.staff
                );
                return None;
            }
            alias_before = info
                .label(hc::ALIAS_LABEL)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
        }
        Err(e) => {
            eprintln!(
                "crew: warning: could not read hc terminal {} before labeling it as staff {}: {}",
                claim.address,
                plan.staff,
                e.message()
            );
            eprintln!(
                "hint: {}; this interactive session starts anyway, but crew and the web UI will not see it as staff {}",
                e.hint(),
                plan.staff
            );
            return None;
        }
    }
    let mut labels = pairs(&claim.labels);
    if clear_alias {
        labels.push((hc::ALIAS_LABEL, ""));
    }
    match hc::set_labels(&claim.address, &labels) {
        Ok(()) => Some(Claimed {
            claim,
            alias_before,
        }),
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

/// agent 退出后摘掉刚打的 label（值写成空串，hc 的 `key=` 就是删除），并把显示名恢复成认领前
/// 的样子（见 [`claim_terminal`]）。失败时把能手动执行的命令打到 stderr：留着的话用户的 shell
/// 会被当成员工，写命令都会被拒。
fn release_terminal(claimed: Option<Claimed<'_>>) {
    let Some(claimed) = claimed else { return };
    let cleared = cleared(claimed.claim, claimed.alias_before.as_deref());
    if let Err(e) = hc::set_labels(&claimed.claim.address, &cleared) {
        eprintln!(
            "crew: warning: could not remove the staff labels from hc terminal {}: {}",
            claimed.claim.address,
            e.message()
        );
        eprintln!(
            "hint: run `{}` by hand; until it succeeds this terminal counts as staff and its write commands are refused",
            hc::label_clear_command(&claimed.claim.address, cleared.iter().map(|(key, _)| *key))
        );
    }
}

/// 认领成功后的终端：要摘的 claim，和认领前终端自己的显示名（`None` 表示原来没有名字）。
struct Claimed<'a> {
    claim: &'a TerminalClaim,
    alias_before: Option<String>,
}

/// 摘 label 用的键值：每个打过的键写成空值（hc 的 `key=` 就是删除）。显示名一并处理：认领前
/// 终端本来有名字就写回去，没有就摘掉会话期间给员工起的名字——否则下次在这个 shell 里
/// `crew run` 别人，左栏还会显示上一个员工的显示名。
fn cleared<'a>(claim: &'a TerminalClaim, alias_before: Option<&'a str>) -> Vec<(&'a str, &'a str)> {
    let mut cleared: Vec<(&str, &str)> = claim
        .labels
        .iter()
        .map(|(key, _)| (key.as_str(), ""))
        .collect();
    cleared.push((hc::ALIAS_LABEL, alias_before.unwrap_or("")));
    cleared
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
/// 只在失败时返回（exit 3）；有 label 要摘时改成 spawn + wait，返回 agent 怎么结束的。
/// 认领期间已经收到 SIGTERM / SIGHUP 时不启动 agent，按这个信号结束（label 由调用方摘）。
#[cfg(unix)]
fn start_agent(
    plan: &Plan,
    launch: &Launch,
    claimed: bool,
    guard: Option<job::Dispositions>,
) -> Result<Ended> {
    if let Some(signal) = guard.as_ref().and_then(|_| job::take_pending()) {
        return Ok(Ended {
            code: 128 + signal,
            signal: Some(signal),
        });
    }
    let cwd = plan.cwd.as_path();
    let argv = launch.wrapped_argv()?;
    if let Some(dispositions) = guard.filter(|_| claimed) {
        return wait_agent(cwd, &argv, dispositions);
    }
    // 没认领（打 label 失败、终端已有身份）：处置已在上面放回，照旧 exec。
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
fn wait_agent(cwd: &Path, argv: &[String], dispositions: job::Dispositions) -> Result<Ended> {
    use std::os::unix::process::ExitStatusExt;
    let (program, args) = split_argv(argv)?;
    let mut cmd = std::process::Command::new(program);
    cmd.args(args).current_dir(cwd);
    dispositions.restore_in_child(&mut cmd);
    let child = cmd.spawn().map_err(|e| start_failed(cwd, program, &e))?;
    let status = job::wait(child.id()).map_err(|e| {
        Error::external(
            format!("failed to wait for {program} to exit: {e}"),
            "the agent may still be running; after it exits, make sure the crew labels are gone from this terminal (hc label <address> crew= crew.staff= crew.project= crew.interactive= crew.pid= crew.alias=)",
        )
    })?;
    drop(dispositions);
    let signal = status.signal();
    Ok(Ended {
        code: status.code().unwrap_or_else(|| 128 + signal.unwrap_or(0)),
        signal,
    })
}

/// 前台交互：原生 Windows 没有 exec，改成 spawn + wait，返回 agent 的退出码。
/// 环境变量用 `Command::envs` 设置，不经 `/usr/bin/env`。同一控制台的进程都会收到 Ctrl-C，
/// 等待期间 crew 忽略它，交给 agent 自己处理，crew 不先于 agent 退出。
/// agent 退出（或没能启动）后删掉本次的提示文件。
#[cfg(windows)]
fn start_agent(plan: &Plan, launch: &Launch, _claimed: bool, _guard: ()) -> Result<Ended> {
    let result = spawn_and_wait(&plan.cwd, launch);
    remove_prompt_file(plan.prompt_file.as_deref());
    result.map(|code| Ended { code, signal: None })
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
        "check that the agent binary (or CREW_PI / CREW_CLAUDE / CREW_CODEX) and the working directory work; crew dispatch <staff> --task <file> --dry-run prints the full argv crew would use",
    )
}

#[cfg(unix)]
mod job;

/// 前台认领记进 `crew.pid` 的值（[`hc::Claim`]）：crew 自己的 pid。hc 的 `foreground.pid` 在 unix
/// 上是前台进程组的组长，所以只有 crew 自己是组长时才给值（[`job::leads_own_group`]），否则 `None`、
/// 不认领；原生 Windows 上它是 shell 的直接子进程，就是 crew 自己。
pub(super) fn claim_pid() -> Option<u32> {
    #[cfg(unix)]
    return job::leads_own_group().then(std::process::id);
    #[cfg(not(unix))]
    return Some(std::process::id());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::launch::run::TerminalClaim;

    /// 改信号处置的测试共用整个进程：串行跑，免得一个放回默认处置时另一个正好发信号。
    #[cfg(unix)]
    static SIGNAL_TESTS: std::sync::Mutex<()> = std::sync::Mutex::new(());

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

    /// 等待 agent 期间：Ctrl-C / Ctrl-\ 忽略（否则 crew 先于 agent 退出，label 就摘不掉），
    /// SIGTERM / SIGHUP 换成转发给 agent 的处理函数；等待结束后都放回原来的处置。
    #[cfg(unix)]
    #[test]
    fn signals_are_handled_while_waiting_and_restored_after() {
        let _serial = SIGNAL_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        use job::probe::{FORWARDED, IGNORED, KEYS, disposition};
        let before: Vec<usize> = KEYS
            .iter()
            .chain(&FORWARDED)
            .map(|s| disposition(*s))
            .collect();
        let installed = job::Dispositions::install();
        for key in KEYS {
            assert_eq!(disposition(key), IGNORED);
        }
        for sig in FORWARDED {
            let handler = disposition(sig);
            assert!(handler > IGNORED, "{sig} 应换成处理函数，实际 {handler}");
        }
        // 真的发一次 SIGINT：忽略的话测试继续跑；默认处置会让整个测试进程直接被杀。
        unsafe extern "C" {
            fn raise(sig: i32) -> i32;
        }
        // SAFETY: raise 只给本进程发 SIGINT。
        unsafe { raise(KEYS[0]) };
        drop(installed);
        let after: Vec<usize> = KEYS
            .iter()
            .chain(&FORWARDED)
            .map(|s| disposition(*s))
            .collect();
        assert_eq!(after, before);
    }

    /// 打 label 期间（agent 还没起来）收到的 SIGTERM 被记下而不是让 crew 直接退出，
    /// 调用方取走后不再启动 agent。
    #[cfg(unix)]
    #[test]
    fn terminating_signal_before_the_agent_starts_is_kept() {
        let _serial = SIGNAL_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        use job::probe::{FORWARDED, raise_here};
        let installed = job::Dispositions::install();
        assert_eq!(job::take_pending(), None);
        raise_here(FORWARDED[0]);
        assert_eq!(job::take_pending(), Some(FORWARDED[0]));
        assert_eq!(job::take_pending(), None, "取走一次就清掉");
        drop(installed);
    }

    /// 摘 label 时写的是空值：hc 的 `key=` 就是删除这一个键。断言的是 release_terminal 实际用的函数。
    /// 显示名也一起摘：会话期间起的名字不能留给用户 shell 里的下一次 `crew run`。
    #[test]
    fn cleared_labels_are_empty_strings_for_every_claimed_key() {
        let claim = claim();
        assert_eq!(
            cleared(&claim, None),
            [
                ("crew", ""),
                ("crew.staff", ""),
                ("crew.project", ""),
                (hc::ALIAS_LABEL, "")
            ]
        );
    }

    /// 终端本来就有名字（用户给 shell 起的）：认领不夺走它，退出时写回去。
    #[test]
    fn cleared_labels_restore_the_name_the_terminal_had_before() {
        let claim = claim();
        assert_eq!(
            cleared(&claim, Some("web log")).last(),
            Some(&(hc::ALIAS_LABEL, "web log"))
        );
    }
}
