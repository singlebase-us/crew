//! hc 命令行通道：找程序、执行、解析最后一行 JSON、把失败映射成 External。

use super::{RunResult, RunSpec, TerminalInfo, args, is_remote_address};
use crate::error::{Error, Result};
use crate::infra::home::StaffName;
use serde::Deserialize;
use serde_json::Value;
use std::ffi::OsStr;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub(super) fn list_staff_instances_with(
    program: &Path,
    staff: &StaffName,
    envs: &[(&str, &OsStr)],
) -> Result<Value> {
    let mut value = list_labeled_with(program, &format!("crew.staff={staff}"), envs)?;
    if let Some(terms) = value.get_mut("terminals").and_then(Value::as_array_mut) {
        terms.retain(|t| {
            !t.get("address")
                .and_then(Value::as_str)
                .is_some_and(is_remote_address)
        });
    }
    Ok(value)
}

pub(super) fn list_all_terminals_with(program: &Path, envs: &[(&str, &OsStr)]) -> Result<Value> {
    list_args_with(program, &["ls", "--json", "--all"].map(str::to_owned), envs)
}

pub(super) fn get_terminal_with(
    program: &Path,
    address: &str,
    envs: &[(&str, &OsStr)],
) -> Result<TerminalInfo> {
    let args = ["get", address, "--json"].map(str::to_owned);
    let value = parse_last_json_line(&invoke(program, &args, envs)?)?;
    serde_json::from_value(value).map_err(|e| {
        Error::external(
            format!("cannot parse the hc get {address} JSON result: {e}"),
            "check that the hc version matches herdr-core, then look at the output of hc get <address> --json",
        )
    })
}

/// 带期限的 `hc get`：收到 CLOSE 帧之后的这一次查询不能把 serve 的线程拖住。core 正在停止或
/// 重启时 hc 会去拉起新 core，可能很久；到期就杀掉子进程并按「没读到」返回错误。
pub(super) fn get_terminal_within_with(
    program: &Path,
    address: &str,
    envs: &[(&str, &OsStr)],
    deadline: Duration,
) -> Result<TerminalInfo> {
    let args = ["get", address, "--json"].map(str::to_owned);
    let stdout = check_output_within(program, &args, envs, deadline)?;
    let value = parse_last_json_line(&stdout)?;
    serde_json::from_value(value).map_err(|e| {
        Error::external(
            format!("cannot parse the hc get {address} JSON result: {e}"),
            "check that the hc version matches herdr-core, then look at the output of hc get <address> --json",
        )
    })
}

pub(super) fn set_labels_with(
    program: &Path,
    address: &str,
    labels: &[(&str, &str)],
    envs: &[(&str, &OsStr)],
) -> Result<()> {
    let mut args = vec!["label".to_owned(), address.to_owned()];
    args.extend(labels.iter().map(|(k, v)| format!("{k}={v}")));
    invoke(program, &args, envs).map(|_| ())
}

pub(super) fn list_shells_with(program: &Path, envs: &[(&str, &OsStr)]) -> Result<Value> {
    let mut value = list_labeled_with(program, &format!("{}=1", super::SHELL_LABEL), envs)?;
    if let Some(terms) = value.get_mut("terminals").and_then(Value::as_array_mut) {
        terms.retain(|t| {
            !t.get("address")
                .and_then(Value::as_str)
                .is_some_and(is_remote_address)
        });
    }
    Ok(value)
}

pub(super) fn list_crew_instances_with(program: &Path, envs: &[(&str, &OsStr)]) -> Result<Value> {
    list_labeled_with(program, "crew=1", envs)
}

pub(super) fn list_labeled_with(
    program: &Path,
    label: &str,
    envs: &[(&str, &OsStr)],
) -> Result<Value> {
    let args = ["ls", "--json", "--label", label].map(str::to_owned);
    list_args_with(program, &args, envs)
}

fn list_args_with(program: &Path, args: &[String], envs: &[(&str, &OsStr)]) -> Result<Value> {
    let output = invoke(program, args, envs)?;
    let value = parse_last_json_line(&output)?;
    if !value.get("terminals").is_some_and(Value::is_array) {
        return Err(Error::external(
            "the hc ls --json output has no terminals array",
            "check that the hc version matches herdr-core, then look at the output of hc ls --json",
        ));
    }
    Ok(value)
}

pub(super) fn run_with(
    program: &Path,
    spec: &RunSpec,
    envs: &[(&str, &OsStr)],
) -> Result<RunResult> {
    run_args_with(program, &args(spec), envs)
}

pub(super) fn run_shell_with(
    program: &Path,
    name: &str,
    cwd: &Path,
    integration: Option<&str>,
    envs: &[(&str, &OsStr)],
) -> Result<RunResult> {
    run_args_with(program, &super::shell_args(name, cwd, integration), envs)
}

fn run_args_with(program: &Path, args: &[String], envs: &[(&str, &OsStr)]) -> Result<RunResult> {
    run_args_within(program, args, envs, RUN_DEADLINE)
}

/// `hc run --bg` 最多等 `deadline`。它会起终端：超时时结果不确定（core 可能已经起来了，杀掉的只是
/// `hc` 客户端），所以 hint 是 [`RUN_HINT`]，不叫人直接重试（架构评审 R1）。
pub(super) fn run_args_within(
    program: &Path,
    args: &[String],
    envs: &[(&str, &OsStr)],
    deadline: Duration,
) -> Result<RunResult> {
    let output = invoke_output_limited(program, args, envs, deadline, RUN_HINT)?;
    let output = checked_stdout(args, &output)?;
    let value = parse_last_json_line(&output)?;
    serde_json::from_value(value).map_err(|e| {
        Error::external(
            format!("cannot parse the hc run JSON result: {e}"),
            "check that the hc version matches herdr-core, then recheck the arguments with hc run --help and retry",
        )
    })
}

pub(super) fn live_names_with(program: &Path, envs: &[(&str, &OsStr)]) -> Result<Vec<String>> {
    Ok(live_terminals_with(program, envs)?
        .into_iter()
        .filter(|terminal| !terminal.address.as_deref().is_some_and(is_remote_address))
        .filter_map(|terminal| terminal.name)
        .filter(|name| !name.is_empty())
        .collect())
}

/// 在线终端的地址与名字（远端不算），给汇报关系的解析用（PLAN §4.33）。
pub(super) fn live_named_with(
    program: &Path,
    envs: &[(&str, &OsStr)],
) -> Result<Vec<super::report::Live>> {
    Ok(live_terminals_with(program, envs)?
        .into_iter()
        .filter_map(|terminal| {
            let address = terminal.address?;
            (!is_remote_address(&address)).then_some(super::report::Live {
                address,
                name: terminal.name.filter(|n| !n.is_empty()),
            })
        })
        .collect())
}

pub(super) fn send_with(
    program: &Path,
    target: &str,
    text: &str,
    envs: &[(&str, &OsStr)],
) -> Result<()> {
    let args = ["send", target, text].map(str::to_owned);
    invoke(program, &args, envs).map(|_| ())
}

/// 在线（未结束）终端的地址；[`live_names_with`] 同一次调用里只要名字，`crew brief` 只要地址。
pub(super) fn live_addresses_with(program: &Path, envs: &[(&str, &OsStr)]) -> Result<Vec<String>> {
    Ok(live_terminals_with(program, envs)?
        .into_iter()
        .filter_map(|terminal| terminal.address)
        .filter(|address| !is_remote_address(address))
        .collect())
}

fn live_terminals_with(program: &Path, envs: &[(&str, &OsStr)]) -> Result<Vec<LsTerminal>> {
    let output = invoke(program, &["ls".to_owned(), "--json".to_owned()], envs)?;
    let value = parse_last_json_line(&output)?;
    let reply: LsReply = serde_json::from_value(value).map_err(|e| {
        Error::external(
            format!("cannot parse the hc ls JSON result: {e}"),
            "check that the hc version matches herdr-core, then look at the output of hc ls --json",
        )
    })?;
    Ok(reply.terminals)
}

#[derive(Debug, Deserialize)]
struct LsReply {
    #[serde(default)]
    terminals: Vec<LsTerminal>,
}

#[derive(Debug, Deserialize)]
struct LsTerminal {
    #[serde(default)]
    address: Option<String>,
    #[serde(default)]
    name: Option<String>,
}

/// 一次 hc CLI 调用最多等这么久（ADR 0002、PLAN §4.27）：core 不应答（WSL 正在启动、core 正在重启
/// 或卡住）时，调用方拿到一个带 hint 的错误，而不是一直等下去。
pub const HC_CALL_DEADLINE: Duration = Duration::from_secs(5);

/// 只读查询期限到了时给调用方的 hint（CLI 查询与 attach 握手共用）：查询没有副作用，可以直接重试。
pub(super) const DEADLINE_HINT: &str = "check that the hc core is running (hc server status) and retry; if WSL is starting, wait a few seconds";

/// 会起终端的调用（`hc run --bg`：派活、网页新开 shell；原生 Windows 经 `hc connect` 的
/// `terminal.run`）最多等这么久。起终端本来就比查询慢，误判越少越好；超时结果不确定（架构评审 R1）。
pub const RUN_DEADLINE: Duration = Duration::from_secs(30);

/// 会起终端的调用超时时的 hint（ADR 0002 决定 2a 的原文）：终端可能已经起来了，先确认再重试，免得多起
/// 一个员工或 shell。crew 不自动重试，也不替用户去查、去结束。
pub(super) const RUN_HINT: &str =
    "the terminal may have started anyway; check crew brief (or hc ls) before retrying";

/// 执行并把原始输出交回调用方，最多等 [`HC_CALL_DEADLINE`]。没有不带期限的版本（ADR 0002）。
pub(super) fn invoke_output(
    program: &Path,
    args: &[String],
    envs: &[(&str, &OsStr)],
) -> Result<std::process::Output> {
    invoke_output_within(program, args, envs, HC_CALL_DEADLINE)
}

/// 跑一条 hc 命令，最多等 `deadline`。stdout、stderr 各由一条线程读到 EOF（只等进程结束不读管道的话，
/// 输出超过管道缓冲区——`hc ls --all` 终端一多就会——hc 会卡在写上，被当成超时）。超时就结束子进程，
/// 返回 External；只 `kill`、不在这里等它退出（另起一条线程收尸），不让调用方被一个杀不掉的进程拖住。
pub(super) fn invoke_output_within(
    program: &Path,
    args: &[String],
    envs: &[(&str, &OsStr)],
    deadline: Duration,
) -> Result<std::process::Output> {
    invoke_output_limited(program, args, envs, deadline, DEADLINE_HINT)
}

/// 同 [`invoke_output_within`]，超时的 hint 由调用方给（会起终端的调用用 [`RUN_HINT`]）。
fn invoke_output_limited(
    program: &Path,
    args: &[String],
    envs: &[(&str, &OsStr)],
    deadline: Duration,
    hint: &'static str,
) -> Result<std::process::Output> {
    output_within(program, args, envs, deadline, u64::MAX).map_err(|failure| match failure {
        Failure::Spawn(e) => spawn_failed(program, &e),
        Failure::Deadline => deadline_error(
            deadline,
            args.first().map(String::as_str).unwrap_or(""),
            hint,
        ),
        Failure::Wait(e) => Error::external(
            format!("cannot wait for hc ({}): {e}", program.display()),
            "install the hc from herdr-core, or point CREW_HC at an executable hc; confirm it with hc --version",
        ),
    })
}

/// [`output_within`] 没拿到输出的原因；调用方按它决定说法（`hc --version` 要分清「没有这个程序」
/// 与「卡住了」，PLAN §4.37.2）。
#[derive(Debug)]
pub(super) enum Failure {
    Spawn(std::io::Error),
    Deadline,
    Wait(std::io::Error),
}

/// 跑一个程序，最多等 `deadline`。stdout、stderr 各由一条线程读到 EOF（只等进程结束不读管道的话，
/// 输出超过管道缓冲区——`hc ls --all` 终端一多就会——hc 会卡在写上，被当成超时）。stdout 只留前
/// `max_stdout + 1` 个字节，其余照读照丢（不读就会卡住子进程），调用方看长度就知道超没超。
/// 超时就结束子进程；只 `kill`、不在这里等它退出（另起一条线程收尸），不让调用方被一个杀不掉的进程拖住。
pub(super) fn output_within<S: AsRef<OsStr>>(
    program: &Path,
    args: &[S],
    envs: &[(&str, &OsStr)],
    deadline: Duration,
    max_stdout: u64,
) -> std::result::Result<std::process::Output, Failure> {
    let mut child = Command::new(program)
        .args(args)
        .envs(envs.iter().copied())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(Failure::Spawn)?;
    let started = Instant::now();
    let collect = |pipe: Option<Box<dyn std::io::Read + Send>>, max: u64| {
        let (tx, rx) = std::sync::mpsc::channel();
        if let Some(mut pipe) = pipe {
            std::thread::spawn(move || {
                let mut bytes = Vec::new();
                let _ = pipe
                    .by_ref()
                    .take(max.saturating_add(1))
                    .read_to_end(&mut bytes);
                let _ = std::io::copy(&mut pipe, &mut std::io::sink());
                let _ = tx.send(bytes);
            });
        } else {
            let _ = tx.send(Vec::new());
        }
        rx
    };
    let stdout = collect(
        child
            .stdout
            .take()
            .map(|p| Box::new(p) as Box<dyn std::io::Read + Send>),
        max_stdout,
    );
    let stderr = collect(
        child
            .stderr
            .take()
            .map(|p| Box::new(p) as Box<dyn std::io::Read + Send>),
        u64::MAX,
    );
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() >= deadline => {
                abandon(child);
                return Err(Failure::Deadline);
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(e) => {
                abandon(child);
                return Err(Failure::Wait(e));
            }
        }
    };
    // 进程退出后管道通常马上读完；它的子进程（例如被拉起的 core）还占着管道时，最多再等到期限。
    let left = deadline
        .saturating_sub(started.elapsed())
        .max(Duration::from_millis(100));
    let stdout = stdout.recv_timeout(left).map_err(|_| Failure::Deadline)?;
    let stderr = stderr.recv_timeout(left).map_err(|_| Failure::Deadline)?;
    Ok(std::process::Output {
        status,
        stdout,
        stderr,
    })
}

/// `hc connect` 握手（hello 加 attach，或原生 Windows 的 `terminal.run`）最多等这么久（ADR 0002）。
pub const ATTACH_DEADLINE: Duration = Duration::from_secs(10);

/// 在另一条线程里跑 `work`，最多等 `deadline`；到期返回 `None`（那条线程留给调用方去解开，
/// 通常是结束它正在读的子进程）。
pub(super) fn within<T: Send + 'static>(
    deadline: Duration,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
    rx.recv_timeout(deadline).ok()
}

/// 期限到了时的错误：`hc did not answer within <n> s (hc <what>)`。
pub(super) fn deadline_error(deadline: Duration, what: &str, hint: &str) -> Error {
    Error::external(
        format!(
            "hc did not answer within {} s (hc {what})",
            deadline.as_secs_f64().ceil()
        ),
        hint,
    )
}

/// 结束子进程并在后台收尸：调用方不等它（杀不掉也不卡住调用方，stderr 记一行）。
pub(super) fn abandon(mut child: std::process::Child) {
    if let Err(e) = child.kill() {
        eprintln!(
            "crew: could not end an hc process (pid {}) that did not answer: {e}",
            child.id()
        );
    }
    std::thread::spawn(move || {
        let _ = child.wait();
    });
}

fn invoke(program: &Path, args: &[String], envs: &[(&str, &OsStr)]) -> Result<String> {
    let output = invoke_output(program, args, envs)?;
    checked_stdout(args, &output)
}

fn check_output_within(
    program: &Path,
    args: &[String],
    envs: &[(&str, &OsStr)],
    deadline: Duration,
) -> Result<String> {
    let output = invoke_output_within(program, args, envs, deadline)?;
    checked_stdout(args, &output)
}

/// `hc` 成功时交出 stdout。失败时 hc 给了 JSON 错误（[`hc_error`]）就用它的 message 和 hint，
/// `kind` 是 `not_found` 时映射成 NotFound；没有就是带默认 hint 的 External，带上 stderr 的最后一行。
fn checked_stdout(args: &[String], output: &std::process::Output) -> Result<String> {
    if !output.status.success() {
        let code = output
            .status
            .code()
            .map(|code| code.to_string())
            .unwrap_or_else(|| "signal".to_owned());
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let hint = "check that hc core is running (hc ls) and look at ~/.config/herdr-core/core.log; crew does not start the staff member when this fails";
        let Some(error) = hc_error(&stdout, &stderr) else {
            return Err(Error::external(
                format!("hc exited with code {code}{}", last_line_detail(&stderr)),
                hint,
            ));
        };
        let verb = args.first().map(String::as_str).unwrap_or("");
        let message = format!(
            "hc {verb} failed (exit code {code}): {}",
            error.message.as_deref().unwrap_or("no message")
        );
        let not_found = error.is_not_found();
        let hint = error.hint.unwrap_or_else(|| hint.to_owned());
        return Err(if not_found {
            Error::not_found(message, hint)
        } else {
            Error::external(message, hint)
        });
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// hc 失败时打出的 `{"error":{"kind","message","hint"}}`。hc 0.1.21 把它写到 **stderr**（实测
/// `read`、`kill`、`get`、`label`、`rm`、`ls`、`run` 都是，exit 非零、stdout 为空，
/// `crew-rs-work/evidence/2026-12-02-hc-stderr/probe.log`）；更早的版本写在 stdout。两边都找：
/// 先 stdout，再 stderr，各取最后一个非空行。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct HcError {
    pub kind: Option<String>,
    pub message: Option<String>,
    pub hint: Option<String>,
}

impl HcError {
    /// 地址不存在（含被 `hc rm` 删掉的终端）。老版本的 `kind` 可能不是 `not_found`，但 message 仍是
    /// `no terminal "t1"`。
    pub fn is_not_found(&self) -> bool {
        self.kind.as_deref() == Some("not_found")
            || self
                .message
                .as_deref()
                .is_some_and(|message| message.starts_with("no terminal"))
    }
}

pub(super) fn hc_error(stdout: &str, stderr: &str) -> Option<HcError> {
    [stdout, stderr].into_iter().find_map(|text| {
        let error = parse_last_json_line(text).ok()?.get("error")?.clone();
        let field = |name: &str| {
            error
                .get(name)
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .map(str::to_owned)
        };
        error.is_object().then(|| HcError {
            kind: field("kind"),
            message: field("message"),
            hint: field("hint"),
        })
    })
}

pub(super) fn spawn_failed(program: &Path, e: &std::io::Error) -> Error {
    Error::external(
        format!("cannot run hc ({}): {e}", program.display()),
        "install the hc from herdr-core, or point CREW_HC at an executable hc; confirm it with hc --version",
    )
}

/// stderr 的最后一个非空行，写成 `: <行>`；没有时为空。
pub(super) fn last_line_detail(stderr: &str) -> String {
    stderr
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| format!(": {}", truncate(line, 300)))
        .unwrap_or_default()
}

pub(super) fn parse_last_json_line(stdout: &str) -> Result<Value> {
    let line = stdout
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .ok_or_else(|| {
            Error::external(
                "hc printed no JSON",
                "run hc ls --json or hc run --json by hand to see its output, and upgrade hc if needed",
            )
        })?;
    serde_json::from_str(line).map_err(|e| {
        Error::external(
            format!("the last line from hc is not JSON: {e}"),
            "check that the hc version matches herdr-core with hc --version",
        )
    })
}

pub(super) fn truncate(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{prefix}…")
    } else {
        prefix
    }
}

/// 起 `hc events --json`（工作时长的跟随线程，`work_events.rs`）：stdout 接管道逐行读，stderr 丢掉
/// （断开与重连由跟随线程自己记一行）。起进程只放在这个文件（`arch_tests::only_allowlisted_files_spawn_processes`）。
pub(super) fn spawn_events(
    program: &Path,
    envs: &[(&str, &OsStr)],
) -> std::io::Result<std::process::Child> {
    Command::new(program)
        .args(["events", "--json"])
        .envs(envs.iter().copied())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
}
