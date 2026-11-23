//! herdr-core 客户端：唯一调用 `hc` 的地方。
//!
//! 只负责拼 `hc run` / `hc ls` 的参数、执行、解析最后一行 JSON，以及把失败映射成
//! `External`（退出码 3）。业务判断（实例名、label、agent argv）留在 `run.rs`。

use crate::error::{Error, Result};
use crate::home::StaffName;
use serde::Deserialize;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

/// `hc run` 的输入。`argv` 是 `--` 之后要启动的完整命令。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunSpec {
    pub name: String,
    pub cwd: PathBuf,
    /// 完整的 `key=value` 字符串，按顺序变成 `--label`。
    pub labels: Vec<String>,
    pub argv: Vec<String>,
}

/// `hc run --json` 的解析结果。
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
        .map_err(|e| {
            Error::external(
                format!("无法执行 hc（{}）：{e}", program.display()),
                "安装 herdr-core 的 hc，或用 CREW_HC 指向可执行的 hc；用 hc --version 确认",
            )
        })?;
    if !output.status.success() {
        let code = output
            .status
            .code()
            .map(|code| code.to_string())
            .unwrap_or_else(|| "signal".to_owned());
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr
            .lines()
            .rev()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .map(|line| format!("：{}", truncate(line, 300)))
            .unwrap_or_default();
        return Err(Error::external(
            format!("hc 退出码 {code}{detail}"),
            "确认 hc core 正在运行（hc ls），并检查 ~/.config/herdr-core/core.log；失败时 crew 不会继续上岗",
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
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
