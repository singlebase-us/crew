//! 原生 Windows 的 `hc connect` 通道：JSON-RPC 请求、读回复、失败映射。

use super::RunResult;
use super::invoke::{
    RUN_DEADLINE, RUN_HINT, abandon, deadline_error, last_line_detail, spawn_failed, truncate,
    within,
};
use crate::error::{Error, Result};
use serde_json::{Map, Value, json};
use std::ffi::OsStr;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// `hc connect` 的 `terminal.run` 参数（原生 Windows 派活，PLAN §4.11 第 2 项）。
/// hc CLI 不能给子进程传环境变量，Windows 上又没有 `/usr/bin/env`，所以环境变量放进 `env`，
/// 由 hc core 叠加在它自己的环境上。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectSpec {
    pub name: String,
    pub cwd: PathBuf,
    pub labels: Vec<(String, String)>,
    /// 从 agent 绝对路径开始，没有 env 包装。
    pub argv: Vec<String>,
    pub env: Vec<(String, String)>,
    /// 调用方所在的 hc 终端（`$HC_TERMINAL_ID`）。`hc run` 自己读这个变量来定父终端；
    /// API 不读，不传时新终端没有父终端（W1c spike），所以显式传。
    pub caller: Option<String>,
}

/// `terminal.run` 请求的 JSON-RPC id；`hello` 用 1。
const RUN_ID: u64 = 2;
const HELLO_ID: u64 = 1;

impl ConnectSpec {
    /// `terminal.run` 的 `params`。对象的键按字母序（serde_json 默认），输出稳定。
    pub fn params(&self) -> Value {
        let pairs = |items: &[(String, String)]| -> Map<String, Value> {
            items
                .iter()
                .map(|(k, v)| (k.clone(), Value::String(v.clone())))
                .collect()
        };
        let mut params = json!({
            "argv": self.argv,
            "name": self.name,
            "cwd": self.cwd.to_string_lossy(),
            "labels": pairs(&self.labels),
            "env": pairs(&self.env),
        });
        if let (Some(caller), Value::Object(map)) = (&self.caller, &mut params) {
            map.insert("caller".to_owned(), Value::String(caller.clone()));
        }
        params
    }

    /// 发给 `hc connect` 的那一行 `terminal.run` 请求（不含换行），`--dry-run` 原样打印。
    pub fn request_line(&self) -> String {
        rpc_line(RUN_ID, "terminal.run", self.params())
    }
}

fn rpc_line(id: u64, method: &str, params: Value) -> String {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string()
}

fn hello_line() -> String {
    rpc_line(HELLO_ID, "hello", json!({}))
}

pub(super) fn connect_with(
    program: &Path,
    spec: &ConnectSpec,
    envs: &[(&str, &OsStr)],
) -> Result<RunResult> {
    connect_within(program, spec, envs, RUN_DEADLINE)
}

/// 同 [`connect_with`]，最多等 `deadline`（hello 加 `terminal.run` 的回复；生产用 [`RUN_DEADLINE`]）。
/// 超时就结束 `hc connect`，返回 External，hint 是 [`RUN_HINT`]：`terminal.run` 会起终端，超时时
/// 终端可能已经起来了（ADR 0002，架构评审 R1）。
pub(super) fn connect_within(
    program: &Path,
    spec: &ConnectSpec,
    envs: &[(&str, &OsStr)],
    deadline: Duration,
) -> Result<RunResult> {
    let mut child = Command::new(program)
        .arg("connect")
        .envs(envs.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| spawn_failed(program, &e))?;
    // stderr 另起线程读完，免得 hc 写满管道时两边互等。
    let stderr = child.stderr.take();
    let stderr = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(mut pipe) = stderr {
            let _ = pipe.read_to_string(&mut text);
        }
        text
    });
    let (stdin, stdout) = (child.stdin.take(), child.stdout.take());
    let request = spec.request_line();
    // 读写在另一条线程里：到期时结束 `hc connect`，那条线程读到 EOF 自己退出。
    // 交换结束时那条线程丢掉 stdin，hc connect 读到 EOF 就退出；已启动的终端不受影响（W1c spike）。
    let Some(exchanged) = within(deadline, move || exchange(stdin, stdout, &request)) else {
        abandon(child);
        return Err(deadline_error(deadline, "connect, terminal.run", RUN_HINT));
    };
    let status = child.wait();
    let stderr = stderr.join().unwrap_or_default();
    let value = match exchanged {
        Ok(value) => value,
        Err(Failure::Rpc {
            method,
            kind,
            message,
            hint,
        }) => {
            let hc_hint = hint.map(|h| format!("hc hint: {h}; ")).unwrap_or_default();
            return Err(Error::external(
                format!("hc {method} failed ({kind}): {}", truncate(&message, 300)),
                format!(
                    "{hc_hint}look at the request with crew dispatch <staff> --task <file> --dry-run and check that the agent path and --cwd work; crew does not start the staff member when this fails"
                ),
            ));
        }
        Err(Failure::Hello(error)) => return Err(error),
        Err(Failure::Protocol(detail)) => {
            return Err(Error::external(
                format!("cannot parse the hc connect reply: {detail}"),
                "check that the hc version matches herdr-core (hc --version) and upgrade hc if needed",
            ));
        }
        Err(Failure::Closed(method)) => {
            // hc 在 stderr 打了 JSON 错误（core 起不来、管道没权限…）：用它的 message 和 hint（herdr 对照 S5）。
            if let Some(hc) = super::invoke::hc_error("", &stderr) {
                return Err(Error::external(
                    format!(
                        "hc connect failed before replying to {method}: {}",
                        truncate(hc.message.as_deref().unwrap_or("no message"), 300)
                    ),
                    hc.hint.unwrap_or_else(|| {
                        "check that hc core is running (hc ls) and look at its log; crew does not start the staff member when this fails".to_owned()
                    }),
                ));
            }
            let code = match &status {
                Ok(status) => status
                    .code()
                    .map(|code| code.to_string())
                    .unwrap_or_else(|| "signal".to_owned()),
                Err(e) => format!("unknown ({e})"),
            };
            return Err(Error::external(
                format!(
                    "hc connect exited with code {code} before replying to {method}{}",
                    last_line_detail(&stderr)
                ),
                "check that hc core is running (hc ls) and look at its log; crew does not start the staff member when this fails",
            ));
        }
    };
    serde_json::from_value(value).map_err(|e| {
        Error::external(
            format!("cannot parse the hc terminal.run result: {e}"),
            "check that the hc version matches herdr-core, see the request with crew dispatch <staff> --task <file> --dry-run, then retry",
        )
    })
}

/// `hc connect` 一次往返失败的原因，由 [`connect_with`] 换成带提示的错误。
enum Failure {
    /// 回复是 JSON-RPC 错误。
    Rpc {
        method: &'static str,
        kind: String,
        message: String,
        hint: Option<String>,
    },
    /// 回复不是 JSON，或缺 `result`。
    Protocol(String),
    /// 写请求失败或读到 EOF：hc connect 已退出，原因看它的退出码和 stderr。
    Closed(&'static str),
    /// hello 的回复说明这个 hc 不支持 crew 要用的东西（[`super::hello::check`]）。
    Hello(Error),
}

/// 发 `hello`、`terminal.run`（`request` 是它的那一行），各等到同 id 的回复，返回
/// `terminal.run` 的 `result`。返回时丢掉 stdin。
fn exchange(
    stdin: Option<std::process::ChildStdin>,
    stdout: Option<std::process::ChildStdout>,
    request: &str,
) -> std::result::Result<Value, Failure> {
    let (Some(mut stdin), Some(stdout)) = (stdin, stdout) else {
        return Err(Failure::Closed("hello"));
    };
    let mut reader = BufReader::new(stdout);
    for (id, method, line) in [
        (HELLO_ID, "hello", hello_line()),
        (RUN_ID, "terminal.run", request.to_owned()),
    ] {
        stdin
            .write_all(format!("{line}\n").as_bytes())
            .and_then(|()| stdin.flush())
            .map_err(|_| Failure::Closed(method))?;
        let reply = read_reply(&mut reader, id, method)?;
        if method == "terminal.run" {
            return Ok(reply);
        }
        super::hello::check(&reply, &["terminal.run"], &[]).map_err(Failure::Hello)?;
    }
    Err(Failure::Closed("terminal.run"))
}

/// 读到 `id` 相同的回复为止；没有 id 的通知跳过。
fn read_reply(
    reader: &mut impl BufRead,
    id: u64,
    method: &'static str,
) -> std::result::Result<Value, Failure> {
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => return Err(Failure::Closed(method)),
            Ok(_) => {}
        }
        let text = line.trim();
        if text.is_empty() {
            continue;
        }
        let mut msg: Value = serde_json::from_str(text)
            .map_err(|e| Failure::Protocol(format!("the reply to {method} is not JSON: {e}")))?;
        if msg.get("id").and_then(Value::as_u64) != Some(id) {
            continue;
        }
        if let Some(error) = msg.get("error") {
            let field = |key: &str| {
                error
                    .get("data")
                    .and_then(|d| d.get(key))
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            };
            return Err(Failure::Rpc {
                method,
                kind: field("kind").unwrap_or_else(|| "error".to_owned()),
                message: error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                hint: field("hint"),
            });
        }
        return match msg.get_mut("result") {
            Some(result) => Ok(result.take()),
            None => Err(Failure::Protocol(format!(
                "the reply to {method} has no result"
            ))),
        };
    }
}
