//! 网页新开 shell（DESIGN 第 29 条，PLAN §4.26 WB1）：`POST /api/terminals`、`/api/instances` 的
//! `shells`、以及「退出」对网页 shell 放行。假 hc 记下完整 argv。

mod common;

use common::Sandbox;
use common::serve::{Response, Serve};
use serde_json::{Value, json};
#[cfg(not(windows))]
use std::io::Read;
#[cfg(not(windows))]
use std::path::Path;
#[cfg(not(windows))]
use std::process::Stdio;

fn hc_calls(sb: &Sandbox) -> Vec<Vec<String>> {
    let bytes = std::fs::read(sb.hc_log()).unwrap_or_default();
    let mut calls = vec![Vec::new()];
    for token in String::from_utf8_lossy(&bytes).split('\0') {
        match token {
            "" => {}
            "__CALL__" => calls.push(Vec::new()),
            _ => calls.last_mut().unwrap().push(token.to_owned()),
        }
    }
    calls.pop();
    calls
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

/// `hc run` 的完整参数：没有父终端；只有 `crew.shell=1`；`--` 之后是服务端写死的包装命令：
/// 有脚本目录时是 v2（逐字见 `hc::tests::shell_argv_with_integration_is_exact`），没有时是 v1
/// （`hc::tests::shell_argv_is_exact`）。
#[cfg(not(windows))]
fn shell_run_call(name: &str, cwd: &Path, integration: Option<&Path>) -> Vec<String> {
    let mut call = strings(&[
        "run",
        "--bg",
        "--json",
        "--no-parent",
        "--name",
        name,
        "--cwd",
        cwd.to_str().unwrap(),
        "--label",
        "crew.shell=1",
        "--",
    ]);
    call.extend(match integration {
        Some(dir) => crew::hc::shell_command_with(dir.to_str().unwrap()),
        None => crew::hc::shell_command(),
    });
    call
}

/// serve 写 shell integration 脚本的目录（PLAN §4.26 V4）。
#[cfg(not(windows))]
fn integration_dir(sb: &Sandbox) -> std::path::PathBuf {
    sb.crew_home()
        .join("cache/shell-integration")
        .join(crew::hc::integration::dir_name())
}

/// 本平台网页 shell 的 argv：unix 是 `/bin/sh` 包装命令，原生 Windows 是系统自带 PowerShell 的
/// 包装命令（`Sandbox` 留着 `SystemRoot`，crew 找到的就是它）。
fn page_argv() -> Vec<String> {
    if cfg!(windows) {
        crew::hc::powershell_command(&windows_powershell())
    } else {
        crew::hc::shell_command()
    }
}

fn windows_powershell() -> String {
    let root = std::env::var("SystemRoot").unwrap_or_default();
    format!("{root}\\System32\\WindowsPowerShell\\v1.0\\powershell.exe")
}

/// 假 hc 的 `get <地址>`：带 `crew.shell=1`，argv 由调用方给（包装命令，或伪造者的 `bash`）。
fn shell_terminal(sb: &mut Sandbox, address: &str, argv: Vec<String>) {
    let dir = sb.root().join("hc-get");
    std::fs::create_dir_all(&dir).unwrap();
    let body = json!({ "address": address, "argv": argv, "labels": { "crew.shell": "1" } });
    std::fs::write(dir.join(format!("{address}.json")), body.to_string()).unwrap();
    sb.set_env("FAKE_HC_GET_DIR", &dir);
}

fn get_call(address: &str) -> Vec<String> {
    strings(&["get", address, "--json"])
}

#[cfg(not(windows))]
const LIVE_CALL: [&str; 2] = ["ls", "--json"];
const CREW_CALL: [&str; 4] = ["ls", "--json", "--label", "crew=1"];
const SHELL_CALL: [&str; 4] = ["ls", "--json", "--label", "crew.shell=1"];
const ALL_CALL: [&str; 3] = ["ls", "--json", "--all"];

fn open(serve: &Serve, body: &Value) -> Response {
    serve.write("POST", "/api/terminals", body, None)
}

/// 起好的 serve 的 stderr：先停掉它，再读完管道。
#[cfg(not(windows))]
fn stderr_of(mut serve: Serve) -> String {
    let _ = serve.child.kill();
    let _ = serve.child.wait();
    let mut text = String::new();
    serve
        .child
        .stderr
        .take()
        .expect("stderr 接了管道")
        .read_to_string(&mut text)
        .unwrap();
    text
}

#[cfg(not(windows))]
#[test]
fn open_shell_runs_hc_with_exact_argv_and_logs_to_stderr() {
    let mut sb = Sandbox::new();
    // 已经有一个 shell-1 在线：新的叫 shell-2。
    sb.set_env(
        "FAKE_HC_LS_REPLY",
        r#"{"terminals":[{"address":"t4","name":"shell-1","state":"live"}]}"#,
    );
    let work = sb.root().join("work");
    std::fs::create_dir_all(work.join("sub")).unwrap();
    let real = common::canonical(&work);
    let serve = Serve::start_with(&sb, &[], Stdio::null(), Stdio::piped());
    // 带 `..` 的路径：启动和回显都用规范化后的目录。
    let dotted = work.join("sub").join("..");
    let res = open(&serve, &json!({ "cwd": dotted.to_str().unwrap() }));
    assert_eq!(res.status, 201, "{}", res.body);
    assert_eq!(
        res.json(),
        json!({ "address": "t9", "name": "shell-2", "cwd": real.to_str().unwrap() })
    );
    assert_eq!(
        hc_calls(&sb),
        [
            LIVE_CALL.map(String::from).to_vec(),
            shell_run_call("shell-2", &real, Some(&integration_dir(&sb)))
        ]
    );
    // 脚本已写好：内容是二进制里的常量，目录只有自己能进。
    let dir = integration_dir(&sb);
    for (relative, body) in crew::hc::integration::FILES {
        assert_eq!(
            std::fs::read_to_string(dir.join(relative)).unwrap(),
            body,
            "{relative}"
        );
    }
    use std::os::unix::fs::PermissionsExt;
    for d in [dir.clone(), dir.join("zsh")] {
        let mode = std::fs::metadata(&d).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700, "{}", d.display());
    }
    let stderr = stderr_of(serve);
    assert!(
        stderr.contains(&format!(
            "crew: opened shell t9 in {} (hc run, requested from the page)\n",
            real.display()
        )),
        "{stderr}"
    );
    assert!(!stderr.contains("shell integration is off"), "{stderr}");
}

/// 脚本目录写不出来（这里 `cache/shell-integration` 被一个文件占着）：照样起 shell（201），包装
/// 命令退回 v1（不注入），stderr 记一行原因。
#[cfg(not(windows))]
#[test]
fn open_shell_without_integration_files_uses_the_plain_wrapper() {
    let sb = Sandbox::new();
    let blocker = sb.crew_home().join("cache/shell-integration");
    std::fs::create_dir_all(blocker.parent().unwrap()).unwrap();
    std::fs::write(&blocker, b"not a directory").unwrap();
    let root = common::canonical(sb.repo());
    let serve = Serve::start_with(&sb, &[], Stdio::null(), Stdio::piped());
    let res = open(&serve, &json!({}));
    assert_eq!(res.status, 201, "{}", res.body);
    assert_eq!(
        hc_calls(&sb),
        [
            LIVE_CALL.map(String::from).to_vec(),
            shell_run_call("shell-1", &root, None)
        ]
    );
    let stderr = stderr_of(serve);
    let line = stderr
        .lines()
        .find(|l| l.starts_with("crew: shell integration is off for t9: "))
        .unwrap_or_else(|| panic!("{stderr}"));
    assert!(
        line.starts_with(&format!(
            "crew: shell integration is off for t9: failed to create directory {}",
            integration_dir(&sb).display()
        )),
        "{line}"
    );
}

#[cfg(not(windows))]
#[test]
fn open_shell_without_cwd_starts_in_the_project_root() {
    let sb = Sandbox::new();
    let root = common::canonical(sb.repo());
    let serve = Serve::start(&sb);
    for body in [json!({}), json!({ "cwd": null })] {
        let res = open(&serve, &body);
        assert_eq!(res.status, 201, "{body}: {}", res.body);
        assert_eq!(res.json()["cwd"], root.to_str().unwrap(), "{body}");
    }
    assert_eq!(
        hc_calls(&sb),
        [
            LIVE_CALL.map(String::from).to_vec(),
            shell_run_call("shell-1", &root, Some(&integration_dir(&sb))),
            LIVE_CALL.map(String::from).to_vec(),
            shell_run_call("shell-1", &root, Some(&integration_dir(&sb))),
        ],
        "假 hc 的 ls 不会列出刚起的 shell，所以两次都取 shell-1"
    );
}

#[test]
fn open_shell_refuses_web_pages_and_non_json() {
    let sb = Sandbox::new();
    let serve = Serve::start(&sb);
    let (host, token) = (serve.host(), serve.token.clone());
    let origin = format!("http://{host}");
    let body = br#"{"cwd":null}"#;
    let base = [
        ("Host", host.as_str()),
        ("X-Crew-Token", token.as_str()),
        ("Content-Type", "application/json"),
    ];
    for origin in [origin.as_str(), "http://evil.example"] {
        let from_page = serve.send(
            "POST",
            "/api/terminals",
            &[base.as_slice(), &[("Origin", origin)]].concat(),
            Some(body),
        );
        from_page.assert_rejected(403);
        assert!(from_page.body.contains("Origin"), "{}", from_page.body);
    }
    let text = serve.send(
        "POST",
        "/api/terminals",
        &[
            ("Host", host.as_str()),
            ("X-Crew-Token", token.as_str()),
            ("Content-Type", "text/plain"),
        ],
        Some(body),
    );
    text.assert_rejected(415);
    serve.get("/api/terminals").assert_rejected(405);
    assert!(!sb.hc_log().exists(), "被拒的请求不调 hc");
}

#[test]
fn open_shell_rejects_unknown_fields_without_calling_hc() {
    let sb = Sandbox::new();
    let serve = Serve::start(&sb);
    let file = sb.root().join("file.txt");
    std::fs::write(&file, "x").unwrap();
    let missing = sb.root().join("missing");
    // 只有 cwd：带程序、参数、环境变量的请求一律 400（这条路起不了员工）。
    for body in [
        json!({ "cwd": null, "argv": ["pi"] }),
        json!({ "env": { "CREW_STAFF": "fe-dev" } }),
        json!({ "cwd": null, "label": "crew.staff=fe-dev" }),
        json!({ "cwd": 7 }),
    ] {
        let res = open(&serve, &body);
        res.assert_rejected(400);
        assert!(res.json()["hint"].is_string(), "{body}: {}", res.body);
    }
    let hint = format!(
        "pass an absolute path of an existing directory, or omit cwd to start in {}",
        common::canonical(sb.repo()).display()
    );
    for (cwd, error) in [
        (
            "src".to_owned(),
            "the shell's starting directory \"src\" is not an absolute path".to_owned(),
        ),
        (
            missing.to_str().unwrap().to_owned(),
            format!(
                "the shell's starting directory {} does not exist",
                missing.display()
            ),
        ),
        (
            file.to_str().unwrap().to_owned(),
            format!(
                "the shell's starting directory {} is not a directory",
                file.display()
            ),
        ),
    ] {
        let res = open(&serve, &json!({ "cwd": cwd }));
        res.assert_rejected(400);
        assert_eq!(res.json(), json!({ "error": error, "hint": hint }), "{cwd}");
    }
    assert!(!sb.hc_log().exists(), "校验失败不调 hc");
}

#[cfg(not(windows))]
#[test]
fn open_shell_maps_an_hc_failure_to_502() {
    let mut sb = Sandbox::new();
    sb.set_env("FAKE_HC_EXIT", "1");
    sb.set_env("FAKE_HC_EXIT_ON", "run");
    let serve = Serve::start(&sb);
    let res = open(&serve, &json!({}));
    res.assert_rejected(502);
    assert!(res.body.contains("hc exited with code 1"), "{}", res.body);
    assert_eq!(hc_calls(&sb).len(), 2, "ls 之后的 run 失败");
}

/// 原生 Windows：经 `hc connect` 发 `terminal.run`，程序是系统自带 PowerShell 的包装命令，
/// 没有 `caller`（没有父终端），label 只有 `crew.shell=1`（PLAN §4.26 WB1-Win）。
#[cfg(windows)]
#[test]
fn open_shell_on_native_windows_runs_powershell_through_hc_connect() {
    let sb = Sandbox::new();
    let root = common::canonical(sb.repo());
    let serve = Serve::start(&sb);
    let res = open(&serve, &json!({}));
    assert_eq!(res.status, 201, "{}", res.body);
    assert_eq!(
        res.json(),
        json!({ "address": "t9", "name": "shell-1", "cwd": root.to_str().unwrap() })
    );
    let calls = hc_calls(&sb);
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert_eq!(calls[0], strings(&["ls", "--json"]));
    assert_eq!(
        calls[1].len(),
        3,
        "connect + hello + terminal.run：{:?}",
        calls[1]
    );
    assert_eq!(calls[1][0], "connect");
    let run: Value = serde_json::from_str(&calls[1][2]).unwrap();
    assert_eq!(
        run,
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "terminal.run",
            "params": {
                "argv": page_argv(),
                "name": "shell-1",
                "cwd": root.to_str().unwrap(),
                "labels": { "crew.shell": "1" },
                "env": {},
            },
        })
    );
}

/// 网页起的 shell 也能在左栏起显示名（PLAN §4.23 第 17 项）：写的是同一个 `crew.alias` label。
#[test]
fn alias_works_for_a_shell_opened_from_the_page() {
    let mut sb = Sandbox::new();
    sb.set_env(
        "FAKE_HC_LS_SHELL_REPLY",
        json!({ "terminals": [
            { "address": "t20", "name": "shell-1", "cwd": "/w", "state": "live", "status": "idle" },
        ]})
        .to_string(),
    );
    shell_terminal(&mut sb, "t20", page_argv());
    let serve = Serve::start(&sb);
    let res = serve.write(
        "POST",
        "/api/terminals/t20/alias",
        &json!({ "alias": "构建日志" }),
        None,
    );
    assert_eq!(res.status, 200, "{}", res.body);
    assert_eq!(
        serde_json::from_str::<Value>(&res.body).unwrap(),
        json!({ "address": "t20", "alias": "构建日志" })
    );
    let labels: Vec<Vec<String>> = hc_calls(&sb)
        .into_iter()
        .filter(|call| call[0] == "label")
        .collect();
    assert_eq!(labels, [strings(&["label", "t20", "crew.alias=构建日志"])]);
    // 下一次轮询里，左栏的 shell 行也带上显示名：显示名每轮从 `hc get` 现问（PLAN §4.8），
    // 所以这里照 hc 的行为把新 label 写进 get 的回复。
    let dir = sb.root().join("hc-get");
    let body = json!({
        "address": "t20",
        "argv": page_argv(),
        "labels": { "crew.shell": "1", "crew.alias": "构建日志" },
    });
    std::fs::write(dir.join("t20.json"), body.to_string()).unwrap();
    let api = serve.get_json("/api/instances");
    assert_eq!(api["shells"][0]["alias"], "构建日志", "{api}");
}

#[test]
fn instances_lists_shells_and_survives_a_failed_shell_listing() {
    let mut sb = Sandbox::new();
    // t20：网页起的（argv 是包装命令）；t22：事后只打了 label 的终端；wsl/t21：远端的。
    let shells = json!({ "terminals": [
        { "address": "t20", "name": "shell-1", "cwd": "/w", "state": "live", "status": "idle" },
        { "address": "t22", "name": "commander", "state": "live" },
        { "address": "wsl/t21", "name": "shell-1", "state": "live" },
    ]});
    sb.set_env("FAKE_HC_LS_SHELL_REPLY", shells.to_string());
    shell_terminal(&mut sb, "t20", page_argv());
    shell_terminal(&mut sb, "t22", strings(&["/usr/bin/bash"]));
    let serve = Serve::start(&sb);
    for _ in 0..2 {
        let api = serve.get_json("/api/instances");
        assert_eq!(
            api["shells"],
            json!([{ "address": "t20", "name": "shell-1", "alias": null, "cwd": "/w", "state": "live", "status": "idle" }]),
            "只打 label 的、远端的都不列"
        );
    }
    // 每个本机 shell 的 argv 只 hc get 一次（按地址缓存）；列出来的 shell 每轮为显示名再问一次
    // （并进 `with_relations` 那一轮）；远端不问。
    let gets: Vec<Vec<String>> = hc_calls(&sb)
        .into_iter()
        .filter(|call| call[0] == "get")
        .collect();
    assert_eq!(
        gets,
        [
            get_call("t20"),
            get_call("t22"),
            get_call("t20"),
            get_call("t20")
        ]
    );
    drop(serve);

    sb.set_env("FAKE_HC_EXIT", "1");
    sb.set_env("FAKE_HC_EXIT_ON", "ls-shell");
    let serve = Serve::start(&sb);
    let api = serve.get_json("/api/instances");
    assert_eq!(api["shells"], Value::Null, "读不到只让这一组是 null");
    assert_eq!(api["terminals"], json!([]), "其余键照常：{api}");
    assert!(api["tree"].is_array(), "{api}");
}

#[test]
fn kill_ends_a_shell_opened_from_the_page() {
    let mut sb = Sandbox::new();
    sb.set_env(
        "FAKE_HC_LS_SHELL_REPLY",
        r#"{"terminals":[{"address":"t20","name":"shell-1"}]}"#,
    );
    shell_terminal(&mut sb, "t20", page_argv());
    // t3 是用户自己的终端：hc 认得，但不是网页的 shell，照旧 409。
    sb.set_env(
        "FAKE_HC_LS_ALL_REPLY",
        r#"{"terminals":[{"address":"t3","name":"zsh"},{"address":"t20","name":"shell-1"}]}"#,
    );
    let serve = Serve::start(&sb);
    let kill = |address: &str| {
        serve.write(
            "POST",
            &format!("/api/terminals/{address}/kill"),
            &json!({}),
            None,
        )
    };
    let res = kill("t20");
    assert_eq!(res.status, 200, "{}", res.body);
    assert_eq!(res.json(), json!({ "address": "t20" }));
    kill("t3").assert_rejected(409);
    assert_eq!(
        hc_calls(&sb),
        [
            CREW_CALL.map(String::from).to_vec(),
            SHELL_CALL.map(String::from).to_vec(),
            get_call("t20"),
            strings(&["kill", "t20", "--json"]),
            CREW_CALL.map(String::from).to_vec(),
            SHELL_CALL.map(String::from).to_vec(),
            ALL_CALL.map(String::from).to_vec(),
        ],
        "argv 现查：get 在 kill 之前；t3 不在 shell 列表里，不必 get"
    );
}

/// 只打了 `crew.shell=1` 的终端（例如员工事后给 Commander 的终端打上）：argv 对不上包装命令，
/// 网页不结束它（409），也不调 hc kill。
#[test]
fn kill_refuses_a_terminal_that_only_carries_the_shell_label() {
    let mut sb = Sandbox::new();
    sb.set_env(
        "FAKE_HC_LS_SHELL_REPLY",
        r#"{"terminals":[{"address":"t22","name":"commander"}]}"#,
    );
    sb.set_env(
        "FAKE_HC_LS_ALL_REPLY",
        r#"{"terminals":[{"address":"t22","name":"commander"}]}"#,
    );
    shell_terminal(&mut sb, "t22", strings(&["/usr/bin/pi", "--commander"]));
    let serve = Serve::start(&sb);
    let res = serve.write("POST", "/api/terminals/t22/kill", &json!({}), None);
    res.assert_rejected(409);
    assert!(
        res.body.contains("nor a shell opened from the page"),
        "{}",
        res.body
    );
    assert_eq!(
        hc_calls(&sb),
        [
            CREW_CALL.map(String::from).to_vec(),
            SHELL_CALL.map(String::from).to_vec(),
            get_call("t22"),
            ALL_CALL.map(String::from).to_vec(),
        ],
        "没有 hc kill"
    );
}

/// 注入后（包装命令 v2）起的 shell 也认：列在 `shells` 里、能结束；换过 `CREW_HOME` 的旧 shell
/// （目录不在本 serve 的数据目录下）同样认（PLAN §4.26 V4）。
#[cfg(not(windows))]
#[test]
fn kill_ends_an_integrated_shell_opened_from_the_page() {
    let mut sb = Sandbox::new();
    sb.set_env(
        "FAKE_HC_LS_SHELL_REPLY",
        r#"{"terminals":[{"address":"t20","name":"shell-1"},{"address":"t21","name":"shell-2"}]}"#,
    );
    let ours = integration_dir(&sb);
    shell_terminal(
        &mut sb,
        "t20",
        crew::hc::shell_command_with(ours.to_str().unwrap()),
    );
    shell_terminal(
        &mut sb,
        "t21",
        crew::hc::shell_command_with("/tmp/old-home/cache/shell-integration/0123456789abcdef"),
    );
    let serve = Serve::start(&sb);
    let listed = serve.get_json("/api/instances");
    assert_eq!(
        listed["shells"],
        json!([{"address": "t20", "name": "shell-1", "alias": null}, {"address": "t21", "name": "shell-2", "alias": null}])
    );
    for address in ["t20", "t21"] {
        let res = serve.write(
            "POST",
            &format!("/api/terminals/{address}/kill"),
            &json!({}),
            None,
        );
        assert_eq!(res.status, 200, "{address}: {}", res.body);
    }
}
