use super::connect::*;
use super::invoke::*;
use super::*;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

fn fake_hc() -> PathBuf {
    fake_program()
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
            ("FAKE_HC_LOG", OsStr::new(log.to_str().unwrap())),
            ("FAKE_HC_EXIT", OsStr::new("7")),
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
        &[("FAKE_HC_LOG", OsStr::new(log.to_str().unwrap()))],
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
        &[("FAKE_HC_LOG", OsStr::new(log.to_str().unwrap()))],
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
                ("FAKE_HC_LOG", OsStr::new(log.to_str().unwrap())),
                (
                    "FAKE_HC_LS_REPLY",
                    OsStr::new("{\"terminals\":[{\"name\":\"fe-dev-repo\"},{\"name\":\"other\"},{\"state\":\"live\"}]}"),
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
                ("FAKE_HC_LOG", OsStr::new(log.to_str().unwrap())),
                (
                    "FAKE_HC_LS_REPLY",
                    OsStr::new("{\"terminals\":[{\"address\":\"t3\",\"name\":\"fe-dev-repo\"},{\"address\":\"wsl/t9\",\"name\":\"be-dev-repo\"}]}"),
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
        ("FAKE_HC_LOG", OsStr::new(log.to_str().unwrap())),
        ("FAKE_HC_LS_REPLY", OsStr::new(reply)),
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
            ("FAKE_HC_LOG", OsStr::new(log.to_str().unwrap())),
            ("FAKE_HC_LS_REPLY", OsStr::new(reply)),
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
        ("FAKE_HC_LOG", OsStr::new(log.to_str().unwrap())),
        ("FAKE_HC_GET_DIR", OsStr::new(get_dir.to_str().unwrap())),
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
fn status_state_reads_error_from_hc_get_and_hc_ls_samples() {
    let get: TerminalInfo = serde_json::from_str(include_str!(
        "../../web/src/shell/fixtures/hc-get-status-error.json"
    ))
    .unwrap();
    assert_eq!(get.status_state(), Some("error"), "hc get object status");

    let ls: Value = serde_json::from_str(include_str!(
        "../../web/src/shell/fixtures/hc-ls-error.json"
    ))
    .unwrap();
    let terminal: TerminalInfo = serde_json::from_value(ls["terminals"][0].clone()).unwrap();
    assert_eq!(
        terminal.status_state(),
        Some("error"),
        "hc ls string status"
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
            ("FAKE_HC_LOG", OsStr::new(log.to_str().unwrap())),
            ("FAKE_HC_LS_REPLY", OsStr::new("{\"terminals\":[]}")),
            ("FAKE_HC_LS_ALL_REPLY", OsStr::new(reply)),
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
        &[("FAKE_HC_LOG", OsStr::new(log.to_str().unwrap()))],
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
        &[("FAKE_HC_LS_REPLY", OsStr::new(reply))],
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
        &[("FAKE_HC_LOG", OsStr::new(log.to_str().unwrap()))],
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
    let err = connect_with(
        &fake_hc(),
        &connect_spec(),
        &[("FAKE_HC_RUN_ERROR", OsStr::new(error))],
    )
    .unwrap_err();
    assert_eq!(err.exit_code(), 3);
    assert!(err.message().contains("name_taken"), "{}", err.message());
    assert!(err.message().contains("fe-dev-repo"), "{}", err.message());
    assert!(err.hint().contains("pick another name"), "{}", err.hint());
}

#[test]
fn connect_exit_before_reply_maps_to_external() {
    let err = connect_with(
        &fake_hc(),
        &connect_spec(),
        &[("FAKE_HC_EXIT", OsStr::new("5"))],
    )
    .unwrap_err();
    assert_eq!(err.exit_code(), 3);
    assert!(
        err.message().contains("exited with code 5"),
        "{}",
        err.message()
    );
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
            ("FAKE_HC_LOG", OsStr::new(log.to_str().unwrap())),
            ("FAKE_HC_LS_REPLY", OsStr::new("{}")),
        ],
    )
    .unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::External);
}

fn terminal(argv: &[&str], labels: serde_json::Value) -> TerminalInfo {
    serde_json::from_value(serde_json::json!({"address": "t1", "argv": argv, "labels": labels}))
        .unwrap()
}

#[test]
fn env_var_reads_only_the_env_wrapper() {
    let t = terminal(
        &[
            "/usr/bin/env",
            "CREW_HOME=/h/a",
            "CREW_STAFF=be",
            "/n/pi",
            "CREW_HOME=/x",
        ],
        serde_json::json!(null),
    );
    assert_eq!(t.env_var("CREW_HOME"), Some("/h/a"));
    assert_eq!(t.env_var("CREW_HOM"), None, "按整键匹配");
    assert_eq!(t.staff(), Some("be"), "label 缺失时取 CREW_STAFF=");
    let bare = terminal(&["/n/pi", "CREW_HOME=/h/a"], serde_json::json!(null));
    assert_eq!(bare.env_var("CREW_HOME"), None, "不是 env 包装");
}

#[test]
fn belongs_to_compares_crew_home_then_staff_dir() {
    let dir = tempfile::tempdir().unwrap();
    let home = CrewHome::at(dir.path().join("crew")).unwrap();
    std::fs::create_dir_all(dir.path().join("crew/staff/be")).unwrap();
    std::fs::write(dir.path().join("crew/staff/be/profile.toml"), "").unwrap();
    let mine = format!("CREW_HOME={}", dir.path().join("crew/../crew").display());
    let labels = serde_json::json!({"crew.staff": "be"});
    assert!(terminal(&["/usr/bin/env", &mine, "/n/pi"], labels.clone()).belongs_to(&home));
    assert!(
        !terminal(
            &["/usr/bin/env", "CREW_HOME=/elsewhere", "/n/pi"],
            labels.clone()
        )
        .belongs_to(&home)
    );
    assert!(
        terminal(&["/n/pi"], labels).belongs_to(&home),
        "无包装：员工在本 home"
    );
    assert!(!terminal(&["/n/pi"], serde_json::json!({"crew.staff": "fe"})).belongs_to(&home));
    assert!(
        terminal(&["/n/pi"], serde_json::json!(null)).belongs_to(&home),
        "看不出归属"
    );
}

fn logged_calls(log: &Path) -> Vec<Vec<String>> {
    let bytes = std::fs::read(log).unwrap();
    let text = String::from_utf8_lossy(&bytes);
    let mut calls = vec![Vec::new()];
    for token in text.split('\0').filter(|token| !token.is_empty()) {
        if token == "__CALL__" {
            calls.push(Vec::new());
        } else {
            calls.last_mut().unwrap().push(token.to_owned());
        }
    }
    calls.pop();
    calls
}

#[test]
fn shell_argv_is_exact() {
    let dir = tempfile::tempdir().unwrap();
    let log = log_path(&dir);
    let cwd = dir.path().join("work");
    let result = super::invoke::run_shell_with(
        &fake_hc(),
        "shell-2",
        &cwd,
        None,
        &[("FAKE_HC_LOG", OsStr::new(log.to_str().unwrap()))],
    )
    .unwrap();
    assert_eq!(result.address, "t9");
    assert_eq!(result.name.as_deref(), Some("shell-2"));
    let cwd = cwd.to_str().unwrap();
    assert_eq!(
        logged_calls(&log),
        [[
            "run",
            "--bg",
            "--json",
            "--no-parent",
            "--name",
            "shell-2",
            "--cwd",
            cwd,
            "--label",
            "crew.shell=1",
            "--",
            "/bin/sh",
            "-c",
            "unset CREW_BIN CREW_BUILD_CHANNEL CREW_CLAUDE CREW_CODEX CREW_HC CREW_HOME CREW_PI CREW_RELEASES_URL CREW_STAFF; exec \"${SHELL:-/bin/sh}\"",
            "crew-shell"
        ]]
    );
}

/// 包装命令 v2（PLAN §4.26 V4）：`$1` 是脚本目录，按 `$SHELL` 的文件名选注入方式，否则同 v1。
const WRAPPER_V2: &str = r#"unset CREW_BIN CREW_CLAUDE CREW_CODEX CREW_HC CREW_HOME CREW_PI CREW_STAFF; s="${SHELL:-/bin/sh}"; case "${s##*/}" in bash) [ -r "$1/crew.bash" ] && exec "$s" --init-file "$1/crew.bash";; zsh) [ -r "$1/zsh/.zshenv" ] && [ -r "$1/zsh/.zshrc" ] && export CREWSH_USER_ZDOTDIR="${ZDOTDIR-}" ZDOTDIR="$1/zsh" && exec "$s" -i;; fish) [ -r "$1/crew.fish" ] && exec "$s" --init-command "source \"$1/crew.fish\"";; esac; exec "$s""#;
/// 包装命令 v3（UP2）：`CREW_ENV_VARS` 多了两个变量，其余同 v2。
const WRAPPER_V3: &str = r#"unset CREW_BIN CREW_BUILD_CHANNEL CREW_CLAUDE CREW_CODEX CREW_HC CREW_HOME CREW_PI CREW_RELEASES_URL CREW_STAFF; s="${SHELL:-/bin/sh}"; case "${s##*/}" in bash) [ -r "$1/crew.bash" ] && exec "$s" --init-file "$1/crew.bash";; zsh) [ -r "$1/zsh/.zshenv" ] && [ -r "$1/zsh/.zshrc" ] && export CREWSH_USER_ZDOTDIR="${ZDOTDIR-}" ZDOTDIR="$1/zsh" && exec "$s" -i;; fish) [ -r "$1/crew.fish" ] && exec "$s" --init-command "source \"$1/crew.fish\"";; esac; exec "$s""#;
const INTEGRATION_DIR: &str = "/home/u/.crew/cache/shell-integration/0123456789abcdef";

#[test]
fn shell_argv_with_integration_is_exact() {
    let dir = tempfile::tempdir().unwrap();
    let log = log_path(&dir);
    let cwd = dir.path().join("work");
    super::invoke::run_shell_with(
        &fake_hc(),
        "shell-3",
        &cwd,
        Some(INTEGRATION_DIR),
        &[("FAKE_HC_LOG", OsStr::new(log.to_str().unwrap()))],
    )
    .unwrap();
    let cwd = cwd.to_str().unwrap();
    assert_eq!(
        logged_calls(&log),
        [[
            "run",
            "--bg",
            "--json",
            "--no-parent",
            "--name",
            "shell-3",
            "--cwd",
            cwd,
            "--label",
            "crew.shell=1",
            "--",
            "/bin/sh",
            "-c",
            WRAPPER_V3,
            "crew-shell",
            INTEGRATION_DIR,
        ]]
    );
}

#[test]
fn page_shell_argv_accepts_the_plain_and_the_integrated_wrapper() {
    assert!(page_shell_argv(Platform::Unix, &shell_command()));
    assert!(page_shell_argv(
        Platform::Unix,
        &shell_command_with(INTEGRATION_DIR)
    ));
    // 别的 CREW_HOME 写的目录（换过数据目录后还开着的 shell）也认。
    assert!(page_shell_argv(
        Platform::Unix,
        &shell_command_with("/tmp/other home/cache/shell-integration/fedcba9876543210")
    ));
    // v1 后面多带一项、v2 少了目录、常量被改过：都不认。
    let mut v1_extra = shell_command();
    v1_extra.push(INTEGRATION_DIR.to_owned());
    let v2_short = shell_command_with(INTEGRATION_DIR)[..4].to_vec();
    let mut v2_changed = shell_command_with(INTEGRATION_DIR);
    v2_changed[2] = v2_changed[2].replace("CREW_STAFF", "CREW_X");
    let mut v2_extra = shell_command_with(INTEGRATION_DIR);
    v2_extra.push("x".to_owned());
    for bad in [v1_extra, v2_short, v2_changed, v2_extra] {
        assert!(!page_shell_argv(Platform::Unix, &bad), "{bad:?}");
    }
}

/// 已发布过的包装命令原文（argv 创建后不变）：以后改 `CREW_ENV_VARS` 或钩子，只能加新版本，
/// 这些旧原文必须一直认得（评审 2026-12-01 architect-review-v4 R1）。原文写死在这里，不现算。
const RELEASED_UNIX_V1: &str = r#"unset CREW_BIN CREW_CLAUDE CREW_CODEX CREW_HC CREW_HOME CREW_PI CREW_STAFF; exec "${SHELL:-/bin/sh}""#;

/// v2（UP2，`CREW_ENV_VARS` 多了两个变量）。
const RELEASED_UNIX_V2: &str = r#"unset CREW_BIN CREW_BUILD_CHANNEL CREW_CLAUDE CREW_CODEX CREW_HC CREW_HOME CREW_PI CREW_RELEASES_URL CREW_STAFF; exec "${SHELL:-/bin/sh}""#;

#[test]
fn page_shell_argv_keeps_recognizing_every_released_wrapper() {
    let owned = |items: &[&str]| items.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    let unix = [
        owned(&["/bin/sh", "-c", RELEASED_UNIX_V1, "crew-shell"]),
        owned(&["/bin/sh", "-c", WRAPPER_V2, "crew-shell", INTEGRATION_DIR]),
        owned(&["/bin/sh", "-c", RELEASED_UNIX_V2, "crew-shell"]),
        owned(&["/bin/sh", "-c", WRAPPER_V3, "crew-shell", INTEGRATION_DIR]),
    ];
    for argv in &unix {
        assert!(page_shell_argv(Platform::Unix, argv), "{argv:?}");
    }
    for tail in [REMOVE_V1, REMOVE_V2, REMOVE] {
        let argv = owned(&[WINPS, "-NoLogo", "-NoExit", "-Command", tail]);
        assert!(page_shell_argv(Platform::Windows, &argv), "{tail}");
    }
}

/// 新起的 shell 用的最后一版包装命令要删掉 `CREW_ENV_VARS` 里的每一个变量。这条失败时（变量清单变了）
/// 在 `UNIX_PLAIN_WRAPPERS` / `UNIX_INTEGRATED_WRAPPERS` / `POWERSHELL_COMMANDS` 末尾**加**一版，
/// 不要改旧版（`page_shell_argv_keeps_recognizing_every_released_wrapper`）。
#[test]
fn latest_wrappers_unset_every_crew_env_var() {
    let unset = format!("unset {}; ", CREW_ENV_VARS.join(" "));
    assert!(
        shell_command()[2].starts_with(&unset),
        "{:?}",
        shell_command()
    );
    let v2 = shell_command_with(INTEGRATION_DIR);
    assert!(v2[2].starts_with(&unset), "{v2:?}");
    let vars: Vec<String> = CREW_ENV_VARS.iter().map(|v| format!("Env:{v}")).collect();
    let remove = format!(
        "Remove-Item -Path {} -ErrorAction SilentlyContinue; ",
        vars.join(",")
    );
    let ps = powershell_command(WINPS);
    assert!(ps[4].starts_with(&remove), "{ps:?}");
}

#[test]
fn page_shell_argv_refuses_an_integration_dir_outside_the_cache_shape() {
    for dir in [
        "",
        "relative/cache/shell-integration/0123456789abcdef",
        "/home/u/.crew/cache/shell-integration/0123456789ABCDEF",
        "/home/u/.crew/cache/shell-integration/0123456789abcdef0",
        "/home/u/.crew/cache/shell-integration/",
        "/home/u/.crew/shell-integration/0123456789abcdef",
        "/etc",
        "/home/$(id)/cache/shell-integration/0123456789abcdef",
        "/home/u\\/cache/shell-integration/0123456789abcdef",
        "/home/u\"/cache/shell-integration/0123456789abcdef",
        "/home/`id`/cache/shell-integration/0123456789abcdef",
        "/home/u\n/cache/shell-integration/0123456789abcdef",
    ] {
        assert!(
            !page_shell_argv(Platform::Unix, &shell_command_with(dir)),
            "{dir:?}"
        );
    }
}

#[test]
fn kill_argv_is_exact() {
    let dir = tempfile::tempdir().unwrap();
    let log = log_path(&dir);
    super::kill::kill_with(
        &fake_hc(),
        "t7",
        &[("FAKE_HC_LOG", OsStr::new(log.to_str().unwrap()))],
    )
    .unwrap();
    assert_eq!(logged_calls(&log), [["kill", "t7", "--json"]]);
}

#[test]
fn kill_maps_the_hc_json_error() {
    let dir = tempfile::tempdir().unwrap();
    let log = log_path(&dir);
    let not_found =
        r#"{"kind":"not_found","message":"no terminal \"t404\"","hint":"see `hc ls --all`"}"#;
    let err = super::kill::kill_with(
        &fake_hc(),
        "t404",
        &[
            ("FAKE_HC_LOG", OsStr::new(log.to_str().unwrap())),
            ("FAKE_HC_KILL_ERROR", OsStr::new(not_found)),
        ],
    )
    .unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::NotFound);
    assert_eq!(err.hint(), "see `hc ls --all`");

    let err = super::kill::kill_with(
        &fake_hc(),
        "t7",
        &[
            ("FAKE_HC_LOG", OsStr::new(log.to_str().unwrap())),
            ("FAKE_HC_EXIT", OsStr::new("3")),
        ],
    )
    .unwrap_err();
    assert_eq!(err.kind(), crate::ErrorKind::External);
    assert_eq!(err.message(), "hc kill t7 failed: fake-hc: forced exit 3");
}

const WINPS: &str = r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe";
/// 钩子 v1（V4 之前）的尾巴：仍认。
const REMOVE_V1: &str = "Remove-Item -Path Env:CREW_BIN,Env:CREW_CLAUDE,Env:CREW_CODEX,Env:CREW_HC,Env:CREW_HOME,Env:CREW_PI,Env:CREW_STAFF -ErrorAction SilentlyContinue; $global:__crew_prompt = $function:prompt; function global:prompt { [Environment]::CurrentDirectory = (Get-Location -PSProvider FileSystem).ProviderPath; & $global:__crew_prompt }";
/// 钩子 v2（PLAN §4.26 V4）：提示符前带 `OSC 633 ; P ; Cwd`。
const REMOVE_V2: &str = r"Remove-Item -Path Env:CREW_BIN,Env:CREW_CLAUDE,Env:CREW_CODEX,Env:CREW_HC,Env:CREW_HOME,Env:CREW_PI,Env:CREW_STAFF -ErrorAction SilentlyContinue; $global:__crew_prompt = $function:prompt; function global:prompt { $p = (Get-Location -PSProvider FileSystem).ProviderPath; [Environment]::CurrentDirectory = $p; ([string][char]27) + ']633;P;Cwd=' + $p.Replace('\','\\').Replace(';','\x3b') + [char]7 + (& $global:__crew_prompt) }";
/// 钩子 v3（UP2）：删的变量多了两个，其余同 v2。
const REMOVE: &str = r"Remove-Item -Path Env:CREW_BIN,Env:CREW_BUILD_CHANNEL,Env:CREW_CLAUDE,Env:CREW_CODEX,Env:CREW_HC,Env:CREW_HOME,Env:CREW_PI,Env:CREW_RELEASES_URL,Env:CREW_STAFF -ErrorAction SilentlyContinue; $global:__crew_prompt = $function:prompt; function global:prompt { $p = (Get-Location -PSProvider FileSystem).ProviderPath; [Environment]::CurrentDirectory = $p; ([string][char]27) + ']633;P;Cwd=' + $p.Replace('\','\\').Replace(';','\x3b') + [char]7 + (& $global:__crew_prompt) }";
/// 加 prompt 钩子之前（WB1-Win 复审前，未合并）的尾巴：不再认。
const REMOVE_WITHOUT_HOOK: &str = "Remove-Item -Path Env:CREW_BIN,Env:CREW_CLAUDE,Env:CREW_CODEX,Env:CREW_HC,Env:CREW_HOME,Env:CREW_PI,Env:CREW_STAFF -ErrorAction SilentlyContinue";

#[test]
fn powershell_shell_request_is_exact() {
    let dir = tempfile::tempdir().unwrap();
    let log = log_path(&dir);
    let cwd = Path::new(r"C:\Users\u\带 空格");
    let result = run_powershell_with(
        &fake_hc(),
        WINPS,
        "shell-2",
        cwd,
        &[("FAKE_HC_LOG", OsStr::new(log.to_str().unwrap()))],
    )
    .unwrap();
    assert_eq!(result.address, "t9");
    assert_eq!(result.name.as_deref(), Some("shell-2"));
    let tokens = connect_log(&log);
    assert_eq!(tokens.len(), 3, "{tokens:?}");
    let run: Value = serde_json::from_str(&tokens[2]).unwrap();
    // 没有 caller（没有父终端）；env 为空；label 只有 crew.shell=1。
    assert_eq!(
        run,
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "terminal.run",
            "params": {
                "argv": [WINPS, "-NoLogo", "-NoExit", "-Command", REMOVE],
                "name": "shell-2",
                "cwd": r"C:\Users\u\带 空格",
                "labels": {"crew.shell": "1"},
                "env": {},
            },
        })
    );
}

#[test]
fn powershell_shell_failure_hints_at_the_shell() {
    let error = r#"{"code":-32000,"message":"cannot start","data":{"kind":"spawn_failed"}}"#;
    let err = run_powershell_with(
        &fake_hc(),
        WINPS,
        "shell-1",
        Path::new(r"C:\w"),
        &[("FAKE_HC_RUN_ERROR", OsStr::new(error))],
    )
    .unwrap_err();
    assert_eq!(err.exit_code(), 3);
    assert_eq!(
        err.message(),
        "hc terminal.run failed (spawn_failed): cannot start"
    );
    assert_eq!(
        err.hint(),
        format!(
            "check that hc core is running (hc ls) and that {WINPS} starts in C:\\w; or open a new terminal in herdr"
        )
    );
}

#[test]
fn powershell_tail_reports_the_directory_and_keeps_net_in_step() {
    let argv = powershell_command(WINPS);
    assert_eq!(argv, [WINPS, "-NoLogo", "-NoExit", "-Command", REMOVE]);
    // 只有单引号：Windows 命令行拼接引号时拆不坏它。
    assert!(!REMOVE.contains('"'));
}

#[test]
fn page_shell_argv_accepts_both_powershell_hooks() {
    for tail in [REMOVE_V1, REMOVE_V2, REMOVE] {
        let argv: Vec<String> = [WINPS, "-NoLogo", "-NoExit", "-Command", tail]
            .map(str::to_owned)
            .to_vec();
        assert!(page_shell_argv(Platform::Windows, &argv), "{tail}");
    }
}

#[test]
fn page_shell_argv_accepts_both_powershells_on_windows() {
    let argv = |exe: &str| powershell_command(exe);
    for exe in [
        WINPS,
        r"C:\Program Files\PowerShell\7\pwsh.exe",
        r"D:\Tools\PowerShell\8\PWSH.EXE",
        r"\\server\share\PowerShell.exe",
    ] {
        assert!(page_shell_argv(Platform::Windows, &argv(exe)), "{exe}");
    }
    for exe in [
        "pwsh.exe",
        r"PowerShell\7\pwsh.exe",
        r"C:\Windows\System32\cmd.exe",
        r"C:\x\pwsh.exe.bat",
        "",
    ] {
        assert!(!page_shell_argv(Platform::Windows, &argv(exe)), "{exe:?}");
    }
    let mut extra = argv(WINPS);
    extra.push("-NoProfile".to_owned());
    let mut changed = argv(WINPS);
    changed[4] = changed[4].replace("Env:CREW_STAFF", "Env:CREW_X");
    let short = argv(WINPS)[..4].to_vec();
    let mut no_hook = argv(WINPS);
    no_hook[4] = REMOVE_WITHOUT_HOOK.to_owned();
    let hc_default = vec!["powershell.exe".to_owned(), "-NoExit".to_owned()];
    for bad in [
        extra,
        changed,
        short,
        hc_default,
        Vec::new(),
        shell_command(),
    ] {
        assert!(!page_shell_argv(Platform::Windows, &bad), "{bad:?}");
    }
    // 两个平台的规则互不通用。
    assert!(page_shell_argv(Platform::Unix, &shell_command()));
    assert!(!page_shell_argv(Platform::Unix, &argv(WINPS)));
}

/// hc 0.1.21 把 `{"error":…}` 写到 stderr，更早的 hc 写到 stdout：两种都要认，`not_found`（含被
/// `hc rm` 删掉的终端）映射成 NotFound、带 hc 的 message 和 hint，其余是 External（实测见
/// `crew-rs-work/evidence/2026-12-02-hc-stderr/probe.log`）。
#[test]
fn hc_json_errors_are_read_from_stderr_and_from_stdout() {
    use crate::error::ErrorKind;
    let not_found =
        r#"{"hint":"see `hc ls --all`","kind":"not_found","message":"no terminal \"t9\""}"#;
    let usage = r#"{"hint":"see `hc --help`","kind":"usage","message":"invalid value 'x' for '--label <K=V>'"}"#;
    let spawn = r#"{"hint":"check the program name and cwd","kind":"spawn_failed","message":"cannot start \"pi\": No such file or directory (os error 2)"}"#;
    for stream in ["stderr", "stdout"] {
        let env = |error: &'static str, on: &'static str| {
            vec![
                ("FAKE_HC_JSON_ERROR", OsStr::new(error)),
                ("FAKE_HC_EXIT_ON", OsStr::new(on)),
                ("FAKE_HC_ERROR_STREAM", OsStr::new(stream)),
            ]
        };
        let check = |err: crate::Error, kind: ErrorKind, message: &str, hint: &str| {
            assert_eq!(
                (err.kind(), err.message(), err.hint()),
                (kind, message, hint),
                "{stream}"
            );
        };
        // hc read / hc kill（网页的 /screen、右键「退出」）。
        let read_env = [
            ("FAKE_HC_READ_ERROR", OsStr::new(not_found)),
            ("FAKE_HC_ERROR_STREAM", OsStr::new(stream)),
        ];
        check(
            super::read::screen_with(&fake_hc(), "t9", &read_env).unwrap_err(),
            ErrorKind::NotFound,
            "no terminal \"t9\"",
            "see `hc ls --all`",
        );
        let kill_env = [
            ("FAKE_HC_KILL_ERROR", OsStr::new(not_found)),
            ("FAKE_HC_ERROR_STREAM", OsStr::new(stream)),
        ];
        check(
            super::kill::kill_with(&fake_hc(), "t9", &kill_env).unwrap_err(),
            ErrorKind::NotFound,
            "no terminal \"t9\"",
            "see `hc ls --all`",
        );
        // 走 `invoke` 的子命令：get、label、ls、run。
        check(
            get_terminal_with(&fake_hc(), "t9", &env(not_found, "get")).unwrap_err(),
            ErrorKind::NotFound,
            "hc get failed (exit code 3): no terminal \"t9\"",
            "see `hc ls --all`",
        );
        check(
            set_labels_with(
                &fake_hc(),
                "t9",
                &[("crew.x", "1")],
                &env(not_found, "label"),
            )
            .unwrap_err(),
            ErrorKind::NotFound,
            "hc label failed (exit code 3): no terminal \"t9\"",
            "see `hc ls --all`",
        );
        check(
            list_crew_instances_with(&fake_hc(), &env(usage, "ls")).unwrap_err(),
            ErrorKind::External,
            "hc ls failed (exit code 3): invalid value 'x' for '--label <K=V>'",
            "see `hc --help`",
        );
        check(
            run_with(&fake_hc(), &spec(), &env(spawn, "run")).unwrap_err(),
            ErrorKind::External,
            "hc run failed (exit code 3): cannot start \"pi\": No such file or directory (os error 2)",
            "check the program name and cwd",
        );
    }
}

/// hc 没打 JSON（崩了、版本太老）：照旧是 External，message 带 stderr 最后一行，hint 是 crew 的默认。
#[test]
fn hc_failure_without_a_json_error_keeps_the_stderr_line() {
    let err = get_terminal_with(
        &fake_hc(),
        "t9",
        &[
            ("FAKE_HC_EXIT", OsStr::new("4")),
            ("FAKE_HC_EXIT_ON", OsStr::new("get")),
        ],
    )
    .unwrap_err();
    assert_eq!(err.kind(), crate::error::ErrorKind::External);
    assert_eq!(
        err.message(),
        "hc exited with code 4: fake-hc: forced exit 4"
    );
    assert_eq!(
        err.hint(),
        "check that hc core is running (hc ls) and look at ~/.config/herdr-core/core.log; crew does not start the staff member when this fails"
    );
}

/// 读 fake-hc 挂起前写下的 pid，等它真的没了（期限到了要结束子进程，不能留着）。
fn hung_process_is_gone(log: &Path) -> bool {
    let pid_file = PathBuf::from(format!("{}.hang.pid", log.display()));
    let Ok(pid) = std::fs::read_to_string(&pid_file) else {
        return false;
    };
    if !cfg!(target_os = "linux") {
        // 只在 Linux 上按 /proc 查；别的平台只确认挂起确实发生过。
        return true;
    }
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while std::time::Instant::now() < deadline {
        if !Path::new(&format!("/proc/{}", pid.trim())).exists() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    false
}

/// hc CLI 不应答：到期限就放弃、结束子进程，错误带 hint（ADR 0002，PLAN §4.27）。
#[test]
fn invoke_gives_up_after_the_deadline_and_kills_the_child() {
    let dir = tempfile::tempdir().unwrap();
    let log = log_path(&dir);
    let started = std::time::Instant::now();
    let err = invoke_output_within(
        &fake_hc(),
        &["get".to_owned(), "t1".to_owned(), "--json".to_owned()],
        &[
            ("FAKE_HC_LOG", OsStr::new(log.to_str().unwrap())),
            ("FAKE_HC_HANG_ON", OsStr::new("get")),
        ],
        std::time::Duration::from_millis(1000),
    )
    .unwrap_err();
    let took = started.elapsed();
    assert!(
        took < std::time::Duration::from_secs(5),
        "到期就回，不等 hc"
    );
    // 不早于期限（架构评审 R4：真实 hc 实测时 curl 量到的比期限短，这里在进程内直接量）。
    assert!(took >= std::time::Duration::from_millis(1000), "{took:?}");
    assert_eq!(err.kind(), crate::error::ErrorKind::External);
    assert_eq!(err.message(), "hc did not answer within 1 s (hc get)");
    assert_eq!(
        err.hint(),
        "check that the hc core is running (hc server status) and retry; if WSL is starting, wait a few seconds"
    );
    assert!(hung_process_is_gone(&log), "挂起的 hc 要被结束");
    // 生产代码用的期限就是 5 秒。
    assert_eq!(HC_CALL_DEADLINE, std::time::Duration::from_secs(5));
}

/// `hc connect` 握手（hello、attach）不应答：到期限就放弃（ADR 0002）。
#[test]
fn attach_handshake_gives_up_after_the_deadline() {
    for key in ["hello", "attach"] {
        let dir = tempfile::tempdir().unwrap();
        let log = log_path(&dir);
        let started = std::time::Instant::now();
        let err = super::stream::attach_within(
            &fake_hc(),
            "t1",
            TermSize::new(80, 24).unwrap(),
            0,
            None,
            &[
                ("FAKE_HC_LOG", OsStr::new(log.to_str().unwrap())),
                ("FAKE_HC_HANG_ON", OsStr::new(key)),
            ],
            std::time::Duration::from_millis(300),
        )
        .err()
        .unwrap_or_else(|| panic!("{key}: 挂起时 attach 不该成功"));
        assert!(
            started.elapsed() < std::time::Duration::from_secs(2),
            "{key}"
        );
        assert_eq!(
            (err.kind(), err.message()),
            (
                crate::error::ErrorKind::External,
                "hc did not answer within 1 s (hc connect, terminal.attach)"
            ),
            "{key}"
        );
        assert!(
            hung_process_is_gone(&log),
            "{key}: 挂起的 hc connect 要被结束"
        );
    }
    assert_eq!(ATTACH_DEADLINE, std::time::Duration::from_secs(10));
}

/// 原生 Windows 派活的 `terminal.run`（经 `hc connect`）同样有期限。
#[test]
fn connect_run_gives_up_after_the_deadline() {
    let dir = tempfile::tempdir().unwrap();
    let log = log_path(&dir);
    let started = std::time::Instant::now();
    let err = connect_within(
        &fake_hc(),
        &connect_spec(),
        &[
            ("FAKE_HC_LOG", OsStr::new(log.to_str().unwrap())),
            ("FAKE_HC_HANG_ON", OsStr::new("run")),
        ],
        std::time::Duration::from_millis(300),
    )
    .unwrap_err();
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
    assert_eq!(err.kind(), crate::error::ErrorKind::External);
    assert_eq!(
        err.message(),
        "hc did not answer within 1 s (hc connect, terminal.run)"
    );
    assert!(hung_process_is_gone(&log), "挂起的 hc connect 要被结束");
}

/// 会起终端的 `hc run --bg` 超时：结果不确定（core 可能已经起来了），hint 不叫人直接重试
/// （ADR 0002 决定 2a）。生产期限是 30 秒。
#[test]
fn run_timeout_says_the_terminal_may_have_started() {
    let dir = tempfile::tempdir().unwrap();
    let log = log_path(&dir);
    let err = run_args_within(
        &fake_hc(),
        &args(&spec()),
        &[
            ("FAKE_HC_LOG", OsStr::new(log.to_str().unwrap())),
            ("FAKE_HC_HANG_ON", OsStr::new("run")),
        ],
        std::time::Duration::from_millis(1000),
    )
    .unwrap_err();
    assert_eq!(err.kind(), crate::error::ErrorKind::External);
    assert_eq!(err.message(), "hc did not answer within 1 s (hc run)");
    assert_eq!(
        err.hint(),
        "the terminal may have started anyway; check crew brief (or hc ls) before retrying"
    );
    assert!(!err.hint().contains("retry;"), "{}", err.hint());
    assert!(hung_process_is_gone(&log), "挂起的 hc run 要被结束");
    assert_eq!(RUN_DEADLINE, std::time::Duration::from_secs(30));
}

/// 原生 Windows 的 `terminal.run`（经 `hc connect`）同样会起终端：超时 hint 同上。
#[test]
fn connect_run_timeout_says_the_terminal_may_have_started() {
    let dir = tempfile::tempdir().unwrap();
    let log = log_path(&dir);
    let err = connect_within(
        &fake_hc(),
        &connect_spec(),
        &[
            ("FAKE_HC_LOG", OsStr::new(log.to_str().unwrap())),
            ("FAKE_HC_HANG_ON", OsStr::new("run")),
        ],
        std::time::Duration::from_millis(300),
    )
    .unwrap_err();
    assert_eq!(
        (err.message(), err.hint()),
        (
            "hc did not answer within 1 s (hc connect, terminal.run)",
            "the terminal may have started anyway; check crew brief (or hc ls) before retrying"
        )
    );
}

/// 原生 Windows 派活走 `hc connect` 的 `terminal.run`：hello 说明 hc 没有这个方法时不发请求，直接报
/// 版本不对（herdr 对照 S4）。
#[test]
fn connect_run_refuses_an_hc_without_terminal_run() {
    let dir = tempfile::tempdir().unwrap();
    let log = log_path(&dir);
    let err = connect_with(
        &fake_hc(),
        &connect_spec(),
        &[
            ("FAKE_HC_LOG", OsStr::new(log.to_str().unwrap())),
            (
                "FAKE_HC_HELLO_REPLY",
                OsStr::new(
                    r#"{"generation":1,"version":"0.1.3","methods":["hello"],"features":[]}"#,
                ),
            ),
        ],
    )
    .unwrap_err();
    assert_eq!(err.kind(), crate::error::ErrorKind::External);
    assert_eq!(
        (err.message(), err.hint()),
        (
            "hc 0.1.3 is too old for crew: its hc connect lacks method terminal.run",
            "update hc so that it matches herdr-core (hc update), then retry"
        )
    );
    // 只发了 hello，没有发 terminal.run。
    let tokens = connect_log(&log);
    assert!(
        !tokens.iter().any(|t| t.contains("terminal.run")),
        "{tokens:?}"
    );
}

/// `hc connect` 在握手前就退出、stderr 只有普通文字：原来的 message 后面接上 stderr 的最后一行
/// （herdr 对照 S5）。原来那句（写失败或读到 EOF）看时机。
#[test]
fn attach_failure_carries_the_last_stderr_line() {
    let err = super::stream::attach_with(
        &fake_hc(),
        "t1",
        TermSize::new(80, 24).unwrap(),
        0,
        None,
        &[
            ("FAKE_HC_EXIT", OsStr::new("4")),
            ("FAKE_HC_EXIT_ON", OsStr::new("connect")),
        ],
    )
    .err()
    .expect("hc connect 起不来时 attach 失败");
    assert_eq!(err.kind(), crate::error::ErrorKind::External);
    // 前半句看时机：hc connect 先退出时写 hello 失败（broken pipe），晚一点退出时是读到 EOF。
    assert!(
        err.message().ends_with(": fake-hc: forced exit 4"),
        "{}",
        err.message()
    );
}

/// 原生 Windows 派活的 `hc connect`：stderr 上的 JSON 错误换成 hc 的 message 和 hint。
#[test]
fn connect_run_failure_uses_the_json_error_on_stderr() {
    let err = connect_with(
        &fake_hc(),
        &connect_spec(),
        &[
            (
                "FAKE_HC_JSON_ERROR",
                OsStr::new(r#"{"hint":"stop it with hc server stop in an elevated terminal","kind":"unavailable","message":"the core pipe cannot be accessed"}"#),
            ),
            ("FAKE_HC_EXIT_ON", OsStr::new("connect")),
        ],
    )
    .unwrap_err();
    assert_eq!(
        (err.message(), err.hint()),
        (
            "hc connect failed before replying to hello: the core pipe cannot be accessed",
            "stop it with hc server stop in an elevated terminal"
        )
    );
}

/// 原生 Windows 派活：stderr 上 hc JSON 错误的 message 很长时截到 300 字（架构评审 R2）。
#[test]
fn connect_run_failure_truncates_a_long_json_error() {
    let long = "y".repeat(1000);
    let error = format!(r#"{{"hint":"h","kind":"unavailable","message":"{long}"}}"#);
    let err = connect_with(
        &fake_hc(),
        &connect_spec(),
        &[
            ("FAKE_HC_JSON_ERROR", OsStr::new(error.as_str())),
            ("FAKE_HC_EXIT_ON", OsStr::new("connect")),
        ],
    )
    .unwrap_err();
    assert_eq!(
        err.message(),
        format!(
            "hc connect failed before replying to hello: {}…",
            "y".repeat(300)
        )
    );
}
