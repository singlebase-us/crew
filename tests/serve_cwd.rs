//! 终端的当前目录（PLAN §4.26 WK4-cwd）：`GET /api/terminals/<addr>/cwd`。放行规则与右键「退出」
//! 相同（左栏列得出的本机终端），目录取 `hc get` 的 `foreground.cwd`，没有时回退启动目录。
//! 假 hc 记下完整 argv。

mod common;

use common::Sandbox;
use common::serve::Serve;
use serde_json::{Value, json};

/// 左栏里的一组：Commander 终端 t1（不是 crew 实例）下挂员工实例 t2；远端实例 wsl/t5 的父 t9 不在左栏。
const CREW_LS: &str = r#"{"terminals":[{"address":"t2","name":"fe-dev-repo","parent":"t1","labels":{"crew":"1"}},{"address":"wsl/t5","name":"far","parent":"t9"}]}"#;
/// `hc ls --all`：另有用户自己的 zsh t3、网页 shell t20、只打了 label 的 t22。
const ALL_LS: &str = r#"{"terminals":[{"address":"t1"},{"address":"t2"},{"address":"t3"},{"address":"t9"},{"address":"t20"},{"address":"t22"}]}"#;
const SHELL_LS: &str =
    r#"{"terminals":[{"address":"t20","name":"shell-1"},{"address":"t22","name":"commander"}]}"#;

const CREW_CALL: [&str; 4] = ["ls", "--json", "--label", "crew=1"];
const SHELL_CALL: [&str; 4] = ["ls", "--json", "--label", "crew.shell=1"];
const ALL_CALL: [&str; 3] = ["ls", "--json", "--all"];

fn get_call(address: &str) -> Vec<String> {
    ["get", address, "--json"].map(str::to_owned).to_vec()
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

/// 本平台网页 shell 的 argv（`hc::page_shell_argv` 按编译目标的规则认）。
fn page_argv() -> Vec<String> {
    if cfg!(windows) {
        crew::hc::powershell_command(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe")
    } else {
        crew::hc::shell_command()
    }
}

/// 假 hc：上面的三份列表，加上 `hc get` 的各个终端。
fn cwd_sandbox(gets: &[(&str, Value)]) -> Sandbox {
    let mut sb = Sandbox::new();
    sb.set_env("FAKE_HC_LS_LABEL_REPLY", CREW_LS);
    sb.set_env("FAKE_HC_LS_ALL_REPLY", ALL_LS);
    sb.set_env("FAKE_HC_LS_SHELL_REPLY", SHELL_LS);
    let dir = sb.root().join("hc-get");
    std::fs::create_dir_all(&dir).unwrap();
    for (address, body) in gets {
        std::fs::write(dir.join(format!("{address}.json")), body.to_string()).unwrap();
    }
    sb.set_env("FAKE_HC_GET_DIR", &dir);
    sb
}

/// hc 0.1.21 `hc get` 的形状：`cwd` 是启动目录，`foreground.cwd` 是此刻的目录。
fn live(address: &str, launch: &str, now: &str) -> Value {
    json!({
        "address": address, "cwd": launch, "state": "live",
        "foreground": { "argv": ["/bin/bash"], "cwd": now, "name": "bash", "pid": 42 },
    })
}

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

#[test]
fn cwd_of_a_staff_instance_is_the_foreground_directory() {
    let sb = cwd_sandbox(&[("t2", live("t2", "/w/repo", "/w/repo/src"))]);
    let serve = Serve::start(&sb);
    let body = serve.get_json("/api/terminals/t2/cwd");
    assert_eq!(
        body,
        json!({ "address": "t2", "cwd": "/w/repo/src", "source": "foreground" })
    );
    assert_eq!(
        hc_calls(&sb),
        [strings(&CREW_CALL), get_call("t2")],
        "员工实例：一次 ls、一次 get"
    );
}

#[test]
fn cwd_of_a_group_header_is_allowed() {
    let sb = cwd_sandbox(&[("t1", live("t1", "/home/u", "/home/u/proj"))]);
    let serve = Serve::start(&sb);
    let body = serve.get_json("/api/terminals/t1/cwd");
    assert_eq!(
        body,
        json!({ "address": "t1", "cwd": "/home/u/proj", "source": "foreground" })
    );
    assert_eq!(hc_calls(&sb), [strings(&CREW_CALL), get_call("t1")]);
}

#[test]
fn cwd_falls_back_to_the_launch_directory_when_hc_has_no_foreground() {
    // 已结束的终端：hc 给 foreground: null。
    let finished =
        json!({ "address": "t2", "cwd": "/w/repo", "state": "finished", "foreground": null });
    let sb = cwd_sandbox(&[("t2", finished)]);
    let serve = Serve::start(&sb);
    let body = serve.get_json("/api/terminals/t2/cwd");
    assert_eq!(
        body,
        json!({ "address": "t2", "cwd": "/w/repo", "source": "launch" })
    );
}

#[test]
fn cwd_of_a_page_shell_reuses_the_ownership_check() {
    let mut shell = live("t20", "/w", "/w/sub");
    shell["argv"] = json!(page_argv());
    shell["labels"] = json!({ "crew.shell": "1" });
    let sb = cwd_sandbox(&[("t20", shell)]);
    let serve = Serve::start(&sb);
    let body = serve.get_json("/api/terminals/t20/cwd");
    assert_eq!(
        body,
        json!({ "address": "t20", "cwd": "/w/sub", "source": "foreground" })
    );
    assert_eq!(
        hc_calls(&sb),
        [strings(&CREW_CALL), strings(&SHELL_CALL), get_call("t20")],
        "认网页 shell 时 get 过一次，目录直接用那次的结果"
    );
}

#[test]
fn cwd_refuses_terminals_the_page_does_not_list() {
    // t3：用户自己的 zsh；t9：只是远端实例的父；t22：只打了 crew.shell=1，argv 不是包装命令。
    let mut forged = live("t22", "/w", "/w");
    forged["argv"] = json!(["/usr/bin/pi", "--commander"]);
    forged["labels"] = json!({ "crew.shell": "1" });
    let sb = cwd_sandbox(&[("t22", forged)]);
    let serve = Serve::start(&sb);
    for address in ["t3", "t9", "t22"] {
        let res = serve.get(&format!("/api/terminals/{address}/cwd"));
        res.assert_rejected(409);
        assert_eq!(
            res.json(),
            json!({
                "error": format!("terminal {address} is neither a staff instance, the parent of one, nor a shell opened from the page, so the page will not read its directory"),
                "hint": "only the instances, group headers and shells listed in the sidebar are available here; read other terminals with hc get",
            })
        );
    }
    let mut expected = Vec::new();
    for address in ["t3", "t9", "t22"] {
        expected.push(strings(&CREW_CALL));
        expected.push(strings(&SHELL_CALL));
        if address == "t22" {
            expected.push(get_call("t22"));
        }
        expected.push(strings(&ALL_CALL));
    }
    assert_eq!(hc_calls(&sb), expected, "拒绝时不读目录");
}

#[test]
fn cwd_unknown_address_is_404_with_hint() {
    let sb = cwd_sandbox(&[]);
    let serve = Serve::start(&sb);
    let res = serve.get("/api/terminals/t404/cwd");
    res.assert_rejected(404);
    assert_eq!(
        res.json(),
        json!({
            "error": "hc has no terminal t404",
            "hint": "reload the page; the instance list shows the addresses whose directory can be read",
        })
    );
    assert_eq!(
        hc_calls(&sb),
        [
            strings(&CREW_CALL),
            strings(&SHELL_CALL),
            strings(&ALL_CALL)
        ]
    );
}

#[test]
fn cwd_refuses_a_remote_address_without_calling_hc() {
    let sb = cwd_sandbox(&[]);
    let serve = Serve::start(&sb);
    let res = serve.get("/api/terminals/wsl/t5/cwd");
    res.assert_rejected(409);
    assert_eq!(
        res.json(),
        json!({
            "error": "terminal wsl/t5 is on another machine",
            "hint": "ask the crew serve of that machine; this page only reads terminals on this machine",
        })
    );
    assert!(!sb.hc_log().exists(), "远端地址不调 hc");
}

#[test]
fn cwd_needs_the_token_and_only_answers_get() {
    let sb = cwd_sandbox(&[("t2", live("t2", "/w/repo", "/w/repo/src"))]);
    let serve = Serve::start(&sb);
    let host = serve.host();
    // 先过 serve::guard：没有 token 401，不调 hc。
    serve
        .request("GET", "/api/terminals/t2/cwd", &[("Host", &host)])
        .assert_rejected(401);
    assert!(!sb.hc_log().exists(), "guard 拒绝时不调 hc");
    let post = serve.write("POST", "/api/terminals/t2/cwd", &json!({}), None);
    assert_eq!(post.status, 405, "{}", post.body);
    assert!(!sb.hc_log().exists(), "405 不调 hc");
}

#[test]
fn cwd_maps_an_hc_failure_to_502() {
    let mut sb = cwd_sandbox(&[]);
    sb.set_env("FAKE_HC_EXIT", "1");
    sb.set_env("FAKE_HC_EXIT_ON", "get");
    let serve = Serve::start(&sb);
    let res = serve.get("/api/terminals/t2/cwd");
    res.assert_rejected(502);
    assert!(res.body.contains("hc exited with code 1"), "{}", res.body);
}
