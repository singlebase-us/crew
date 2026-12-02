//! hc 命令行通道：找程序、执行、解析最后一行 JSON、把失败映射成 External。

use super::{RunResult, RunSpec, TerminalInfo, args, is_remote_address};
use crate::error::{Error, Result};
use crate::infra::home::StaffName;
use serde::Deserialize;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub(super) fn resolve_program(value: Option<std::ffi::OsString>) -> PathBuf {
    value
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("hc"))
}

pub(super) fn find_program(
    program: PathBuf,
    path: Option<&std::ffi::OsStr>,
    suffix: &str,
) -> PathBuf {
    if program.components().count() > 1 {
        return std::path::absolute(&program).unwrap_or(program);
    }
    let file = format!("{}{suffix}", program.display());
    path.and_then(|path| {
        std::env::split_paths(path)
            .map(|dir| dir.join(&file))
            .find(|candidate| candidate.is_file())
    })
    .unwrap_or(program)
}

pub(super) fn list_staff_instances_with(
    program: &Path,
    staff: &StaffName,
    envs: &[(&str, &str)],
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

pub(super) fn list_all_terminals_with(program: &Path, envs: &[(&str, &str)]) -> Result<Value> {
    list_args_with(program, &["ls", "--json", "--all"].map(str::to_owned), envs)
}

pub(super) fn get_terminal_with(
    program: &Path,
    address: &str,
    envs: &[(&str, &str)],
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
    envs: &[(&str, &str)],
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
    envs: &[(&str, &str)],
) -> Result<()> {
    let mut args = vec!["label".to_owned(), address.to_owned()];
    args.extend(labels.iter().map(|(k, v)| format!("{k}={v}")));
    invoke(program, &args, envs).map(|_| ())
}

pub(super) fn list_shells_with(program: &Path, envs: &[(&str, &str)]) -> Result<Value> {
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

pub(super) fn list_crew_instances_with(program: &Path, envs: &[(&str, &str)]) -> Result<Value> {
    list_labeled_with(program, "crew=1", envs)
}

pub(super) fn list_labeled_with(
    program: &Path,
    label: &str,
    envs: &[(&str, &str)],
) -> Result<Value> {
    let args = ["ls", "--json", "--label", label].map(str::to_owned);
    list_args_with(program, &args, envs)
}

fn list_args_with(program: &Path, args: &[String], envs: &[(&str, &str)]) -> Result<Value> {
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

pub(super) fn run_with(program: &Path, spec: &RunSpec, envs: &[(&str, &str)]) -> Result<RunResult> {
    run_args_with(program, &args(spec), envs)
}

pub(super) fn run_shell_with(
    program: &Path,
    name: &str,
    cwd: &Path,
    integration: Option<&str>,
    envs: &[(&str, &str)],
) -> Result<RunResult> {
    run_args_with(program, &super::shell_args(name, cwd, integration), envs)
}

fn run_args_with(program: &Path, args: &[String], envs: &[(&str, &str)]) -> Result<RunResult> {
    let output = invoke(program, args, envs)?;
    let value = parse_last_json_line(&output)?;
    serde_json::from_value(value).map_err(|e| {
        Error::external(
            format!("cannot parse the hc run JSON result: {e}"),
            "check that the hc version matches herdr-core, then recheck the arguments with hc run --help and retry",
        )
    })
}

pub(super) fn live_names_with(program: &Path, envs: &[(&str, &str)]) -> Result<Vec<String>> {
    Ok(live_terminals_with(program, envs)?
        .into_iter()
        .filter(|terminal| !terminal.address.as_deref().is_some_and(is_remote_address))
        .filter_map(|terminal| terminal.name)
        .filter(|name| !name.is_empty())
        .collect())
}

/// 在线（未结束）终端的地址；[`live_names_with`] 同一次调用里只要名字，`crew brief` 只要地址。
pub(super) fn live_addresses_with(program: &Path, envs: &[(&str, &str)]) -> Result<Vec<String>> {
    Ok(live_terminals_with(program, envs)?
        .into_iter()
        .filter_map(|terminal| terminal.address)
        .filter(|address| !is_remote_address(address))
        .collect())
}

fn live_terminals_with(program: &Path, envs: &[(&str, &str)]) -> Result<Vec<LsTerminal>> {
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

/// 执行并把原始输出交回调用方：`hc read --json` 失败时也把错误写成 JSON 打到 **stdout**
/// （实测 exit 3 + `{"error":{…}}`），只看 stderr 会丢掉 hc 给的 hint。
pub(super) fn invoke_output(
    program: &Path,
    args: &[String],
    envs: &[(&str, &str)],
) -> Result<std::process::Output> {
    Command::new(program)
        .args(args)
        .envs(envs.iter().copied())
        .output()
        .map_err(|e| spawn_failed(program, &e))
}

/// 跑一条 hc 命令，最多等 `deadline`：超时就杀掉子进程，返回 External 错误。
fn invoke_output_within(
    program: &Path,
    args: &[String],
    envs: &[(&str, &str)],
    deadline: Duration,
) -> Result<std::process::Output> {
    let mut child = Command::new(program)
        .args(args)
        .envs(envs.iter().copied())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| spawn_failed(program, &e))?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Error::external(
                    format!(
                        "hc {} did not answer within {} s",
                        args.join(" "),
                        deadline.as_secs()
                    ),
                    "check that hc core is running (hc ls) and look at ~/.config/herdr-core/core.log",
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(e) => {
                return Err(Error::external(
                    format!("cannot wait for hc ({}): {e}", program.display()),
                    "install the hc from herdr-core, or point CREW_HC at an executable hc; confirm it with hc --version",
                ));
            }
        }
    }
    child.wait_with_output().map_err(|e| {
        Error::external(
            format!("cannot collect the hc output ({}): {e}", program.display()),
            "install the hc from herdr-core, or point CREW_HC at an executable hc; confirm it with hc --version",
        )
    })
}

fn invoke(program: &Path, args: &[String], envs: &[(&str, &str)]) -> Result<String> {
    let output = invoke_output(program, args, envs)?;
    checked_stdout(args, &output)
}

fn check_output_within(
    program: &Path,
    args: &[String],
    envs: &[(&str, &str)],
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
