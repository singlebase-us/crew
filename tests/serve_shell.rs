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

/// `hc run` 的完整参数：不带 `--` 和程序，hc 起登录 shell；没有父终端；只有 `crew.shell=1`。
#[cfg(not(windows))]
fn shell_run_call(name: &str, cwd: &Path) -> Vec<String> {
    strings(&[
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
    ])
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
            shell_run_call("shell-2", &real)
        ]
    );
    let stderr = stderr_of(serve);
    assert!(
        stderr.contains(&format!(
            "crew: opened shell t9 in {} (hc run, requested from the page)\n",
            real.display()
        )),
        "{stderr}"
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
            shell_run_call("shell-1", &root),
            LIVE_CALL.map(String::from).to_vec(),
            shell_run_call("shell-1", &root),
        ],
        "假 hc 的 ls 不会列出刚起的 shell，所以两次都取 shell-1"
    );
}

#[test]
fn open_shell_needs_x_crew_request_and_same_origin() {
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
    let no_marker = serve.send(
        "POST",
        "/api/terminals",
        &[base.as_slice(), &[("Origin", origin.as_str())]].concat(),
        Some(body),
    );
    no_marker.assert_rejected(403);
    assert!(
        no_marker.body.contains("X-Crew-Request"),
        "{}",
        no_marker.body
    );
    let cross = serve.send(
        "POST",
        "/api/terminals",
        &[
            base.as_slice(),
            &[("Origin", "http://evil.example"), ("X-Crew-Request", "1")],
        ]
        .concat(),
        Some(body),
    );
    cross.assert_rejected(403);
    let no_origin = serve.send(
        "POST",
        "/api/terminals",
        &[base.as_slice(), &[("X-Crew-Request", "1")]].concat(),
        Some(body),
    );
    no_origin.assert_rejected(403);
    let text = serve.send(
        "POST",
        "/api/terminals",
        &[
            ("Host", host.as_str()),
            ("X-Crew-Token", token.as_str()),
            ("Origin", origin.as_str()),
            ("X-Crew-Request", "1"),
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

/// 原生 Windows 上 `terminal.run` 不带程序会不会起 shell 还没实测：先 409 + hint，不调 hc
/// （PLAN §4.26 WB1 的 Windows 退路）。
#[cfg(windows)]
#[test]
fn open_shell_is_refused_on_native_windows() {
    let sb = Sandbox::new();
    let serve = Serve::start(&sb);
    let res = open(&serve, &json!({}));
    res.assert_rejected(409);
    assert!(
        res.body.contains("open a new terminal in herdr"),
        "{}",
        res.body
    );
    assert!(!sb.hc_log().exists(), "Windows 上不调 hc");
}

#[test]
fn instances_lists_shells_and_survives_a_failed_shell_listing() {
    let mut sb = Sandbox::new();
    let shells = json!({ "terminals": [
        { "address": "t20", "name": "shell-1", "cwd": "/w", "state": "live", "status": "idle" },
        { "address": "wsl/t21", "name": "shell-1", "state": "live" },
    ]});
    sb.set_env("FAKE_HC_LS_SHELL_REPLY", shells.to_string());
    let serve = Serve::start(&sb);
    let api = serve.get_json("/api/instances");
    assert_eq!(
        api["shells"],
        json!([{ "address": "t20", "name": "shell-1", "cwd": "/w", "state": "live", "status": "idle" }]),
        "远端的 shell 不列"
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
            strings(&["kill", "t20", "--json"]),
            CREW_CALL.map(String::from).to_vec(),
            SHELL_CALL.map(String::from).to_vec(),
            ALL_CALL.map(String::from).to_vec(),
        ]
    );
}
