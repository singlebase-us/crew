//! herdr-core 客户端：唯一调用 `hc` 的地方。
//!
//! 只负责拼 `hc run` / `hc ls` 的参数、`hc connect` 的请求，执行、解析 JSON，以及把失败映射成
//! `External`（退出码 3）。业务判断（实例名、label、agent argv、走哪条通道）留在 `run.rs`。

use crate::error::{Error, Result};
use crate::infra::home::StaffName;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// `hc run` 的输入。`argv` 是 `--` 之后要启动的完整命令。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunSpec {
    pub name: String,
    pub cwd: PathBuf,
    /// 完整的 `key=value` 字符串，按顺序变成 `--label`。
    pub labels: Vec<String>,
    pub argv: Vec<String>,
}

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

/// `hc run --json` / `terminal.run` 的解析结果（两者都有 `address`、`name`，W1c spike）。
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct RunResult {
    pub address: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub state: Option<String>,
    #[serde(default)]
    pub first_message: Option<FirstMessage>,
}

impl RunResult {
    /// `first_message.sent`；hc 没跟踪首条消息时是 `None`（输出里的 `null` 或字段缺失）。
    pub fn sent(&self) -> Option<bool> {
        self.first_message.as_ref().and_then(|message| message.sent)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct FirstMessage {
    #[serde(default)]
    pub sent: Option<bool>,
    #[serde(default)]
    pub reason: Option<String>,
}

/// 配置里的 hc 可执行文件；`CREW_HC` 为空时视为未设置。
pub fn program() -> PathBuf {
    resolve_program(std::env::var_os("CREW_HC"))
}

fn resolve_program(value: Option<std::ffi::OsString>) -> PathBuf {
    value
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("hc"))
}

/// `hc` 子命令参数（不含可执行文件本身），供 `--dry-run` 和测试复用。
pub fn args(spec: &RunSpec) -> Vec<String> {
    let mut args = vec![
        "run".to_owned(),
        "--bg".to_owned(),
        "--json".to_owned(),
        "--name".to_owned(),
        spec.name.clone(),
        "--cwd".to_owned(),
        spec.cwd.to_string_lossy().into_owned(),
    ];
    for label in &spec.labels {
        args.push("--label".to_owned());
        args.push(label.clone());
    }
    args.push("--".to_owned());
    args.extend(spec.argv.iter().cloned());
    args
}

/// 启动一个后台终端并返回 hc 的 JSON 结果。
pub fn run(spec: RunSpec) -> Result<RunResult> {
    run_with(&program(), &spec, &[])
}

/// 原生 Windows 派活：`hc connect` 上发 `hello` 和 `terminal.run`。
pub fn run_connect(spec: &ConnectSpec) -> Result<RunResult> {
    connect_with(&program(), spec, &[])
}

/// `--dry-run` 打印的 hc 路径：`CREW_HC` 取绝对路径；否则在 PATH 上找 `hc`（Windows 上 `hc.exe`），
/// 找不到时原样是 `hc`。
pub fn program_path() -> PathBuf {
    find_program(
        program(),
        std::env::var_os("PATH").as_deref(),
        std::env::consts::EXE_SUFFIX,
    )
}

fn find_program(program: PathBuf, path: Option<&std::ffi::OsStr>, suffix: &str) -> PathBuf {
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

/// 列出当前在线终端名字；`hc ls` 失败时向上返回 `External`。
pub fn live_names() -> Result<Vec<String>> {
    live_names_with(&program(), &[])
}

/// crew 启动的在线终端：`hc ls --json --label crew=1` 的原样 JSON（`{"terminals": [...], …}`）。
/// 不做筛选和改写，网页接口直接返回 hc 的结构。
pub fn list_crew_instances() -> Result<Value> {
    list_crew_instances_with(&program(), &[])
}

/// 某个员工的在线实例：`hc ls --json --label crew.staff=<name>`，同样原样返回。
/// 归档员工前用它确认没有在岗实例。
/// 远端机器的终端不算（[`is_remote_address`]）：那边是另一份数据，不挡本机的归档。
pub fn list_staff_instances(staff: &StaffName) -> Result<Value> {
    list_staff_instances_with(&program(), staff, &[])
}

fn list_staff_instances_with(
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

/// 所有终端（含已结束的）：`hc ls --json --all`，原样返回。
/// 在岗实例树用它给非 crew 的父终端找名字。
pub fn list_all_terminals() -> Result<Value> {
    list_all_terminals_with(&program(), &[])
}

fn list_all_terminals_with(program: &Path, envs: &[(&str, &str)]) -> Result<Value> {
    list_args_with(program, &["ls", "--json", "--all"].map(str::to_owned), envs)
}

/// `hc get <addr> --json` 里 `crew revive` 用到的字段（PLAN §4.15）。已结束的终端也保留这些。
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct TerminalInfo {
    pub address: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub argv: Vec<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub created_ms: Option<i64>,
    #[serde(default)]
    pub reason: Option<String>,
    /// hc 0.1.21 的 `hc get` 给出 `{键: 值}`；没有 label 时可能是 `null`。
    #[serde(default)]
    pub labels: Option<serde_json::Map<String, Value>>,
}

impl TerminalInfo {
    pub fn label(&self, key: &str) -> Option<&str> {
        self.labels.as_ref()?.get(key)?.as_str()
    }
}

/// 一个终端的详情（含已结束的）：`hc get <addr> --json`。
pub fn get_terminal(address: &str) -> Result<TerminalInfo> {
    get_terminal_with(&program(), address, &[])
}

fn get_terminal_with(program: &Path, address: &str, envs: &[(&str, &str)]) -> Result<TerminalInfo> {
    let args = ["get", address, "--json"].map(str::to_owned);
    let value = parse_last_json_line(&invoke(program, &args, envs)?)?;
    serde_json::from_value(value).map_err(|e| {
        Error::external(
            format!("hc get {address} 的 JSON 结果无法解析：{e}"),
            "确认 hc 版本与 herdr-core 匹配；用 hc get <地址> --json 检查输出",
        )
    })
}

/// 给终端打 label（已结束的终端也可以）：`hc label <addr> k=v…`。
pub fn set_labels(address: &str, labels: &[(&str, &str)]) -> Result<()> {
    set_labels_with(&program(), address, labels, &[])
}

fn set_labels_with(
    program: &Path,
    address: &str,
    labels: &[(&str, &str)],
    envs: &[(&str, &str)],
) -> Result<()> {
    let mut args = vec!["label".to_owned(), address.to_owned()];
    args.extend(labels.iter().map(|(k, v)| format!("{k}={v}")));
    invoke(program, &args, envs).map(|_| ())
}

fn list_crew_instances_with(program: &Path, envs: &[(&str, &str)]) -> Result<Value> {
    list_labeled_with(program, "crew=1", envs)
}

fn list_labeled_with(program: &Path, label: &str, envs: &[(&str, &str)]) -> Result<Value> {
    let args = ["ls", "--json", "--label", label].map(str::to_owned);
    list_args_with(program, &args, envs)
}

fn list_args_with(program: &Path, args: &[String], envs: &[(&str, &str)]) -> Result<Value> {
    let output = invoke(program, args, envs)?;
    let value = parse_last_json_line(&output)?;
    if !value.get("terminals").is_some_and(Value::is_array) {
        return Err(Error::external(
            "hc ls --json 的输出缺少 terminals 数组",
            "确认 hc 版本与 herdr-core 匹配；用 hc ls --json 检查输出",
        ));
    }
    Ok(value)
}

fn run_with(program: &Path, spec: &RunSpec, envs: &[(&str, &str)]) -> Result<RunResult> {
    let output = invoke(program, &args(spec), envs)?;
    let value = parse_last_json_line(&output)?;
    serde_json::from_value(value).map_err(|e| {
        Error::external(
            format!("hc run 的 JSON 结果无法解析：{e}"),
            "确认 hc 版本与 herdr-core 匹配；用 hc run --help 核对参数后重试",
        )
    })
}

fn connect_with(program: &Path, spec: &ConnectSpec, envs: &[(&str, &str)]) -> Result<RunResult> {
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
    let exchanged = exchange(&mut child, spec);
    // 关掉 stdin，hc connect 读到 EOF 就退出；已启动的终端不受影响（W1c spike）。
    drop(child.stdin.take());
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
            let hc_hint = hint
                .map(|h| format!("hc 的提示：{h}；"))
                .unwrap_or_default();
            return Err(Error::external(
                format!("hc {method} 失败（{kind}）：{}", truncate(&message, 300)),
                format!(
                    "{hc_hint}用 crew run <员工> --dry-run 查看发给 hc 的请求，确认 agent 路径和 --cwd 可用；失败时 crew 不会继续上岗"
                ),
            ));
        }
        Err(Failure::Protocol(detail)) => {
            return Err(Error::external(
                format!("hc connect 的回复无法解析：{detail}"),
                "确认 hc 版本与 herdr-core 匹配（hc --version）；必要时升级 hc",
            ));
        }
        Err(Failure::Closed(method)) => {
            let code = match &status {
                Ok(status) => status
                    .code()
                    .map(|code| code.to_string())
                    .unwrap_or_else(|| "signal".to_owned()),
                Err(e) => format!("未知（{e}）"),
            };
            return Err(Error::external(
                format!(
                    "hc connect 没有回复 {method} 就退出了（退出码 {code}）{}",
                    last_line_detail(&stderr)
                ),
                "确认 hc core 正在运行（hc ls），并检查 hc core 的日志；失败时 crew 不会继续上岗",
            ));
        }
    };
    serde_json::from_value(value).map_err(|e| {
        Error::external(
            format!("hc terminal.run 的结果无法解析：{e}"),
            "确认 hc 版本与 herdr-core 匹配；用 crew run <员工> --dry-run 查看请求后重试",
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
}

/// 发 `hello`、`terminal.run`，各等到同 id 的回复，返回 `terminal.run` 的 `result`。
fn exchange(
    child: &mut std::process::Child,
    spec: &ConnectSpec,
) -> std::result::Result<Value, Failure> {
    let (Some(stdin), Some(stdout)) = (child.stdin.as_mut(), child.stdout.take()) else {
        return Err(Failure::Closed("hello"));
    };
    let mut reader = BufReader::new(stdout);
    for (id, method, line) in [
        (HELLO_ID, "hello", hello_line()),
        (RUN_ID, "terminal.run", spec.request_line()),
    ] {
        stdin
            .write_all(format!("{line}\n").as_bytes())
            .and_then(|()| stdin.flush())
            .map_err(|_| Failure::Closed(method))?;
        let reply = read_reply(&mut reader, id, method)?;
        if method == "terminal.run" {
            return Ok(reply);
        }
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
            .map_err(|e| Failure::Protocol(format!("{method} 的回复不是 JSON：{e}")))?;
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
            None => Err(Failure::Protocol(format!("{method} 的回复缺少 result"))),
        };
    }
}

fn live_names_with(program: &Path, envs: &[(&str, &str)]) -> Result<Vec<String>> {
    let output = invoke(program, &["ls".to_owned(), "--json".to_owned()], envs)?;
    let value = parse_last_json_line(&output)?;
    let reply: LsReply = serde_json::from_value(value).map_err(|e| {
        Error::external(
            format!("hc ls 的 JSON 结果无法解析：{e}"),
            "确认 hc 版本与 herdr-core 匹配；用 hc ls --json 检查输出",
        )
    })?;
    Ok(reply
        .terminals
        .into_iter()
        .filter(|terminal| !terminal.address.as_deref().is_some_and(is_remote_address))
        .filter_map(|terminal| terminal.name)
        .filter(|name| !name.is_empty())
        .collect())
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

/// 连着的其他机器上的终端（`hc ls` 里地址形如 `wsl/t67`）。原生 Windows 和 WSL 是两份数据
/// （DESIGN 第 16 条），远端终端即使带 crew 的 label 也不是本机的在岗实例，实例名也不和它们去重。
pub fn is_remote_address(address: &str) -> bool {
    address.contains('/')
}

fn invoke(program: &Path, args: &[String], envs: &[(&str, &str)]) -> Result<String> {
    let output = Command::new(program)
        .args(args)
        .envs(envs.iter().copied())
        .output()
        .map_err(|e| spawn_failed(program, &e))?;
    if !output.status.success() {
        let code = output
            .status
            .code()
            .map(|code| code.to_string())
            .unwrap_or_else(|| "signal".to_owned());
        let detail = last_line_detail(&String::from_utf8_lossy(&output.stderr));
        return Err(Error::external(
            format!("hc 退出码 {code}{detail}"),
            "确认 hc core 正在运行（hc ls），并检查 ~/.config/herdr-core/core.log；失败时 crew 不会继续上岗",
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

fn spawn_failed(program: &Path, e: &std::io::Error) -> Error {
    Error::external(
        format!("无法执行 hc（{}）：{e}", program.display()),
        "安装 herdr-core 的 hc，或用 CREW_HC 指向可执行的 hc；用 hc --version 确认",
    )
}

/// stderr 的最后一个非空行，写成 `：<行>`；没有时为空。
fn last_line_detail(stderr: &str) -> String {
    stderr
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| format!("：{}", truncate(line, 300)))
        .unwrap_or_default()
}

fn parse_last_json_line(stdout: &str) -> Result<Value> {
    let line = stdout
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .ok_or_else(|| {
            Error::external(
                "hc 没有输出 JSON",
                "用 hc ls --json 或 hc run --json 手工确认输出；必要时升级 hc",
            )
        })?;
    serde_json::from_str(line).map_err(|e| {
        Error::external(
            format!("hc 的最后一行不是 JSON：{e}"),
            "确认 hc 版本与 herdr-core 匹配；用 hc --version 检查",
        )
    })
}

fn truncate(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{prefix}…")
    } else {
        prefix
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// 按测试二进制自己的位置找假 hc：它在 `<target>/deps/` 下，假 hc 在 `<target>/examples/`。
    /// 不用 `env!("CARGO_MANIFEST_DIR")`：测试二进制会被拷到原生 Windows 上运行（PLAN §4.11）。
    fn fake_hc() -> PathBuf {
        let exe = std::env::current_exe().unwrap();
        let target = exe.parent().and_then(Path::parent).unwrap();
        target
            .join("examples")
            .join(format!("fake-hc{}", std::env::consts::EXE_SUFFIX))
    }

    fn spec() -> RunSpec {
        RunSpec {
            name: "fe-dev-repo".to_owned(),
            cwd: PathBuf::from("/tmp/repo"),
            labels: vec![
                "crew=1".to_owned(),
                "crew.staff=fe-dev".to_owned(),
                "crew.project=tmp-repo".to_owned(),
            ],
            argv: vec![
                "env".to_owned(),
                "CREW_STAFF=fe-dev".to_owned(),
                "/usr/bin/pi".to_owned(),
                "hello".to_owned(),
            ],
        }
    }

    fn log_path(dir: &tempfile::TempDir) -> PathBuf {
        dir.path().join("hc.log")
    }

    #[test]
    fn parses_last_json_line() {
        let value = parse_last_json_line("hc: starting\n{\"address\":\"t9\"}\n\n").unwrap();
        assert_eq!(value["address"], "t9");

        let err = parse_last_json_line("noise\nnot json\n").unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::External);
        assert_eq!(err.exit_code(), 3);
        assert!(err.hint().contains("hc"));
    }

    #[test]
    fn program_honours_crew_hc_override() {
        use std::ffi::OsString;
        assert_eq!(
            resolve_program(Some(OsString::from("/opt/hc"))),
            PathBuf::from("/opt/hc")
        );
        assert_eq!(resolve_program(Some(OsString::new())), PathBuf::from("hc"));
        assert_eq!(resolve_program(None), PathBuf::from("hc"));
    }

    #[test]
    fn program_path_is_absolute_or_found_on_path() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("bin");
        std::fs::create_dir(&bin).unwrap();
        std::fs::write(bin.join("hc.exe"), "").unwrap();
        let path = std::env::join_paths([dir.path().join("empty"), bin.clone()]).unwrap();
        assert_eq!(
            find_program(PathBuf::from("hc"), Some(&path), ".exe"),
            bin.join("hc.exe")
        );
        assert_eq!(
            find_program(PathBuf::from("hc"), Some(&path), ""),
            PathBuf::from("hc"),
            "找不到时原样返回"
        );
        assert_eq!(
            find_program(PathBuf::from("hc"), None, ""),
            PathBuf::from("hc")
        );
        let relative = PathBuf::from("tools").join("hc");
        let found = find_program(relative.clone(), Some(&path), "");
        assert!(
            found.is_absolute() && found.ends_with(&relative),
            "{}",
            found.display()
        );
    }

    #[test]
    fn missing_binary_exit3_hint() {
        let err = run_with(Path::new("/definitely/not/a/real/hc"), &spec(), &[]).unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::External);
        assert_eq!(err.exit_code(), 3);
        assert!(err.hint().contains("CREW_HC"), "{}", err.hint());
    }

    #[test]
    fn nonzero_exit_maps_to_external() {
        let dir = tempfile::tempdir().unwrap();
        let log = log_path(&dir);
        let err = run_with(
            &fake_hc(),
            &spec(),
            &[
                ("FAKE_HC_LOG", log.to_str().unwrap()),
                ("FAKE_HC_EXIT", "7"),
            ],
        )
        .unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::External);
        assert_eq!(err.exit_code(), 3);
        assert!(err.hint().contains("hc"), "{}", err.hint());
        assert!(err.message().contains("7"), "{}", err.message());
    }

    #[test]
    fn first_message_absent_is_null() {
        let dir = tempfile::tempdir().unwrap();
        let log = log_path(&dir);
        let result = run_with(
            &fake_hc(),
            &spec(),
            &[("FAKE_HC_LOG", log.to_str().unwrap())],
        )
        .unwrap();
        assert_eq!(result.address, "t9");
        assert_eq!(result.name.as_deref(), Some("fe-dev-repo"));
        assert_eq!(result.sent(), None);
    }

    #[test]
    fn run_argv_is_exact() {
        let dir = tempfile::tempdir().unwrap();
        let log = log_path(&dir);
        run_with(
            &fake_hc(),
            &spec(),
            &[("FAKE_HC_LOG", log.to_str().unwrap())],
        )
        .unwrap();
        let bytes = std::fs::read(&log).unwrap();
        let mut tokens: Vec<String> = String::from_utf8_lossy(&bytes)
            .split('\0')
            .filter(|token| !token.is_empty())
            .map(str::to_owned)
            .collect();
        assert_eq!(tokens.pop().as_deref(), Some("__CALL__"));
        assert_eq!(
            tokens,
            vec![
                "run",
                "--bg",
                "--json",
                "--name",
                "fe-dev-repo",
                "--cwd",
                "/tmp/repo",
                "--label",
                "crew=1",
                "--label",
                "crew.staff=fe-dev",
                "--label",
                "crew.project=tmp-repo",
                "--",
                "env",
                "CREW_STAFF=fe-dev",
                "/usr/bin/pi",
                "hello",
            ]
        );
    }

    #[test]
    fn live_names_reads_terminals() {
        let dir = tempfile::tempdir().unwrap();
        let log = log_path(&dir);
        let names = live_names_with(
            &fake_hc(),
            &[
                ("FAKE_HC_LOG", log.to_str().unwrap()),
                (
                    "FAKE_HC_LS_REPLY",
                    "{\"terminals\":[{\"name\":\"fe-dev-repo\"},{\"name\":\"other\"},{\"state\":\"live\"}]}",
                ),
            ],
        )
        .unwrap();
        assert_eq!(names, vec!["fe-dev-repo", "other"]);
        let bytes = std::fs::read(&log).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert_eq!(text, "ls\0--json\0__CALL__\0");
    }

    #[test]
    fn live_names_skip_remote_terminals() {
        let dir = tempfile::tempdir().unwrap();
        let log = log_path(&dir);
        let names = live_names_with(
            &fake_hc(),
            &[
                ("FAKE_HC_LOG", log.to_str().unwrap()),
                (
                    "FAKE_HC_LS_REPLY",
                    "{\"terminals\":[{\"address\":\"t3\",\"name\":\"fe-dev-repo\"},{\"address\":\"wsl/t9\",\"name\":\"be-dev-repo\"}]}",
                ),
            ],
        )
        .unwrap();
        assert_eq!(names, vec!["fe-dev-repo"]);
    }

    /// 结构取自 W0 的 `evidence/win-ls.json`：Windows core 连上 WSL core 后多出 `machines`。
    #[test]
    fn ls_tolerates_machines_field() {
        let dir = tempfile::tempdir().unwrap();
        let log = log_path(&dir);
        let reply = concat!(
            "{\"hidden_finished\":38,\"machines\":[{\"name\":\"wsl\",\"state\":\"connected\"}],",
            "\"terminals\":[",
            "{\"address\":\"t14\",\"agent\":\"powershell.exe\",\"cwd\":\"C:\\\\Users\\\\u\",\"state\":\"live\",\"turn\":0,\"where\":\"~ / 1\",\"name\":\"fe-dev-app\"},",
            "{\"address\":\"wsl/t10y\",\"agent\":\"pi\",\"cwd\":\"/home/u/app\",\"name\":\"senior-be-app\",",
            "\"parent\":\"wsl/t10g\",\"state\":\"live\",\"status\":\"done\",\"turn\":1,\"where\":\"app / 1\"}",
            "]}"
        );
        let envs = [
            ("FAKE_HC_LOG", log.to_str().unwrap()),
            ("FAKE_HC_LS_REPLY", reply),
        ];
        assert_eq!(
            live_names_with(&fake_hc(), &envs).unwrap(),
            vec!["fe-dev-app"]
        );
        let value = list_crew_instances_with(&fake_hc(), &envs).unwrap();
        assert_eq!(value, serde_json::from_str::<Value>(reply).unwrap());
    }

    #[test]
    fn crew_instances_filter_by_label_and_pass_through() {
        let dir = tempfile::tempdir().unwrap();
        let log = log_path(&dir);
        let reply = "{\"hidden_finished\":1,\"terminals\":[{\"address\":\"t3\",\"name\":\"fe-dev-repo\",\"status\":\"working\"}]}";
        let value = list_crew_instances_with(
            &fake_hc(),
            &[
                ("FAKE_HC_LOG", log.to_str().unwrap()),
                ("FAKE_HC_LS_REPLY", reply),
            ],
        )
        .unwrap();
        assert_eq!(value, serde_json::from_str::<Value>(reply).unwrap());
        let bytes = std::fs::read(&log).unwrap();
        assert_eq!(
            String::from_utf8_lossy(&bytes),
            "ls\0--json\0--label\0crew=1\0__CALL__\0"
        );
    }

    #[test]
    fn get_and_label_argv() {
        let dir = tempfile::tempdir().unwrap();
        let log = log_path(&dir);
        let get_dir = dir.path().join("get");
        std::fs::create_dir(&get_dir).unwrap();
        std::fs::write(
            get_dir.join("t10.json"),
            r#"{"address":"t10","name":"scout-gui","argv":["/usr/bin/env","CREW_STAFF=scout","/n/pi"],"cwd":"/w/repo","created_ms":1795510800000,"reason":"stopped_by_restart","labels":{"crew.staff":"scout","crew.session":"x"},"turn":3}"#,
        )
        .unwrap();
        let envs = [
            ("FAKE_HC_LOG", log.to_str().unwrap()),
            ("FAKE_HC_GET_DIR", get_dir.to_str().unwrap()),
        ];
        let info = get_terminal_with(&fake_hc(), "t10", &envs).unwrap();
        assert_eq!(info.name.as_deref(), Some("scout-gui"));
        assert_eq!(info.argv, ["/usr/bin/env", "CREW_STAFF=scout", "/n/pi"]);
        assert_eq!(info.cwd.as_deref(), Some("/w/repo"));
        assert_eq!(info.created_ms, Some(1_795_510_800_000));
        assert_eq!(info.reason.as_deref(), Some("stopped_by_restart"));
        assert_eq!(info.label("crew.staff"), Some("scout"));
        assert_eq!(info.label("crew.revived"), None);
        let err = get_terminal_with(&fake_hc(), "t11", &envs).unwrap_err();
        assert_eq!(err.exit_code(), 3);
        set_labels_with(&fake_hc(), "t10", &[("crew.revived", "t12")], &envs).unwrap();
        let bytes = std::fs::read(&log).unwrap();
        assert_eq!(
            String::from_utf8_lossy(&bytes),
            "get\0t10\0--json\0__CALL__\0get\0t11\0--json\0__CALL__\0label\0t10\0crew.revived=t12\0__CALL__\0"
        );
    }

    #[test]
    fn all_terminals_lists_with_all_flag() {
        let dir = tempfile::tempdir().unwrap();
        let log = log_path(&dir);
        let reply = "{\"terminals\":[{\"address\":\"t1\",\"agent\":\"zsh\"}]}";
        let value = list_all_terminals_with(
            &fake_hc(),
            &[
                ("FAKE_HC_LOG", log.to_str().unwrap()),
                ("FAKE_HC_LS_REPLY", "{\"terminals\":[]}"),
                ("FAKE_HC_LS_ALL_REPLY", reply),
            ],
        )
        .unwrap();
        assert_eq!(value, serde_json::from_str::<Value>(reply).unwrap());
        let bytes = std::fs::read(&log).unwrap();
        assert_eq!(
            String::from_utf8_lossy(&bytes),
            "ls\0--json\0--all\0__CALL__\0"
        );
    }

    #[test]
    fn staff_instances_filter_by_staff_label() {
        let dir = tempfile::tempdir().unwrap();
        let log = log_path(&dir);
        let value = list_labeled_with(
            &fake_hc(),
            "crew.staff=fe-dev",
            &[("FAKE_HC_LOG", log.to_str().unwrap())],
        )
        .unwrap();
        assert_eq!(value, serde_json::json!({"terminals": []}));
        let bytes = std::fs::read(&log).unwrap();
        assert_eq!(
            String::from_utf8_lossy(&bytes),
            "ls\0--json\0--label\0crew.staff=fe-dev\0__CALL__\0"
        );
    }

    #[test]
    fn staff_instances_skip_remote_terminals() {
        let reply = r#"{"terminals":[{"address":"t3","name":"fe-dev-app"},{"address":"wsl/t1","name":"fe-dev-app"}]}"#;
        let value = list_staff_instances_with(
            &fake_hc(),
            &StaffName::parse("fe-dev").unwrap(),
            &[("FAKE_HC_LS_REPLY", reply)],
        )
        .unwrap();
        assert_eq!(
            value,
            serde_json::json!({"terminals": [{"address": "t3", "name": "fe-dev-app"}]})
        );
    }

    fn connect_spec() -> ConnectSpec {
        ConnectSpec {
            name: "fe-dev-repo".to_owned(),
            cwd: PathBuf::from(r"C:\work\repo"),
            labels: vec![
                ("crew".to_owned(), "1".to_owned()),
                ("crew.staff".to_owned(), "fe-dev".to_owned()),
                ("crew.project".to_owned(), "c-work-repo".to_owned()),
            ],
            argv: vec![
                r"C:\bin\pi.exe".to_owned(),
                "--".to_owned(),
                "第一行\n\"引号\"".to_owned(),
            ],
            env: vec![
                ("PATH".to_owned(), r"C:\bin;C:\Windows".to_owned()),
                ("CREW_STAFF".to_owned(), "fe-dev".to_owned()),
            ],
            caller: Some("t-boss".to_owned()),
        }
    }

    /// 假 hc 的一次 connect 记录：argv 之后是每行请求。
    fn connect_log(log: &Path) -> Vec<String> {
        let bytes = std::fs::read(log).unwrap();
        let mut tokens: Vec<String> = String::from_utf8_lossy(&bytes)
            .split('\0')
            .filter(|token| !token.is_empty())
            .map(str::to_owned)
            .collect();
        assert_eq!(tokens.pop().as_deref(), Some("__CALL__"));
        tokens
    }

    #[test]
    fn connect_request_exact() {
        let dir = tempfile::tempdir().unwrap();
        let log = log_path(&dir);
        let result = connect_with(
            &fake_hc(),
            &connect_spec(),
            &[("FAKE_HC_LOG", log.to_str().unwrap())],
        )
        .unwrap();
        assert_eq!(result.address, "t9");
        assert_eq!(result.name.as_deref(), Some("fe-dev-repo"));
        assert_eq!(result.sent(), None);

        let tokens = connect_log(&log);
        assert_eq!(tokens.len(), 3, "{tokens:?}");
        assert_eq!(tokens[0], "connect");
        let hello: Value = serde_json::from_str(&tokens[1]).unwrap();
        assert_eq!(
            hello,
            serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "hello", "params": {}})
        );
        let run: Value = serde_json::from_str(&tokens[2]).unwrap();
        assert_eq!(
            run,
            serde_json::json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "terminal.run",
                "params": {
                    "argv": [r"C:\bin\pi.exe", "--", "第一行\n\"引号\""],
                    "name": "fe-dev-repo",
                    "cwd": r"C:\work\repo",
                    "labels": {"crew": "1", "crew.staff": "fe-dev", "crew.project": "c-work-repo"},
                    "env": {"PATH": r"C:\bin;C:\Windows", "CREW_STAFF": "fe-dev"},
                    "caller": "t-boss",
                },
            })
        );
        // 发出去的就是 --dry-run 打印的那一行。
        assert_eq!(tokens[2], connect_spec().request_line());
    }

    #[test]
    fn connect_without_caller_omits_field() {
        let spec = ConnectSpec {
            caller: None,
            ..connect_spec()
        };
        assert_eq!(spec.params().get("caller"), None);
    }

    #[test]
    fn connect_rpc_error_maps_to_external_with_hc_hint() {
        let error = r#"{"code":-32000,"message":"a live terminal is already named \"fe-dev-repo\"","data":{"kind":"name_taken","hint":"pick another name"}}"#;
        let err =
            connect_with(&fake_hc(), &connect_spec(), &[("FAKE_HC_RUN_ERROR", error)]).unwrap_err();
        assert_eq!(err.exit_code(), 3);
        assert!(err.message().contains("name_taken"), "{}", err.message());
        assert!(err.message().contains("fe-dev-repo"), "{}", err.message());
        assert!(err.hint().contains("pick another name"), "{}", err.hint());
    }

    #[test]
    fn connect_exit_before_reply_maps_to_external() {
        let err = connect_with(&fake_hc(), &connect_spec(), &[("FAKE_HC_EXIT", "5")]).unwrap_err();
        assert_eq!(err.exit_code(), 3);
        assert!(err.message().contains("退出码 5"), "{}", err.message());
        assert!(err.message().contains("forced exit 5"), "{}", err.message());

        let err =
            connect_with(Path::new("/definitely/not/a/real/hc"), &connect_spec(), &[]).unwrap_err();
        assert!(err.hint().contains("CREW_HC"), "{}", err.hint());
    }

    #[test]
    fn crew_instances_reject_reply_without_terminals() {
        let dir = tempfile::tempdir().unwrap();
        let log = log_path(&dir);
        let err = list_crew_instances_with(
            &fake_hc(),
            &[
                ("FAKE_HC_LOG", log.to_str().unwrap()),
                ("FAKE_HC_LS_REPLY", "{}"),
            ],
        )
        .unwrap_err();
        assert_eq!(err.kind(), crate::ErrorKind::External);
    }
}
