//! hc 的安装与手动更新（PLAN §4.37.3、§4.37.6）：`GET /api/hc`、`GET /api/hc/latest`、`POST /api/hc/install`。
//!
//! unix 专用：用假 `curl`（`tests/common/curl.rs`）代替网络与安装脚本，`PATH` 只有它的目录和
//! `/usr/bin:/bin`，`CREW_HC` 不设（[`Sandbox::without_hc`]）；装进去的是假 hc。

#![cfg(unix)]

mod common;

use common::curl::{self, FakeCurl};
use common::serve::{Response, Serve};
use common::{Sandbox, fake_hc};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const INSTALL_URL: &str = "https://releases.herdr.dev/core/install.sh";
const LATEST_URL: &str = "https://releases.herdr.dev/core/latest.json";

fn sandbox() -> (Sandbox, FakeCurl) {
    let mut sb = Sandbox::new();
    let curl = curl::install(&mut sb);
    (sb, curl)
}

fn post_install(serve: &Serve, body: &Value) -> Response {
    serve.write("POST", "/api/hc/install", body, None)
}

/// 等 `job.phase` 不是 `running`，返回那时的 `HcView`。
fn wait_job(serve: &Serve) -> Value {
    let until = Instant::now() + Duration::from_secs(30);
    loop {
        let view = serve.get_json("/api/hc");
        if view["job"]["phase"] != "running" {
            return view;
        }
        assert!(Instant::now() < until, "安装 30 秒还没结束：{view}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn installed_hc(sb: &Sandbox) -> String {
    sb.home()
        .join(".local/bin/hc")
        .to_string_lossy()
        .into_owned()
}

#[test]
fn status_reports_missing_when_hc_is_nowhere() {
    let (sb, _curl) = sandbox();
    let serve = Serve::start(&sb);
    assert_eq!(
        serve.get_json("/api/hc"),
        json!({
            "state": "missing", "version": null, "path": null, "via": null,
            "installable": true, "problem": null, "job": null,
        })
    );
}

#[test]
fn install_runs_the_fixed_command_and_finds_hc_afterwards() {
    let (sb, curl) = sandbox();
    let serve = Serve::start(&sb);
    let started = post_install(&serve, &json!({}));
    assert_eq!(started.status, 202, "{}", started.body);
    let started = started.json();
    assert_eq!(started["state"], "missing");
    assert_eq!(started["job"]["purpose"], "install");
    assert_eq!(started["job"]["phase"], "running");

    let done = wait_job(&serve);
    assert_eq!(
        done,
        json!({
            "state": "ok", "version": "0.1.21", "path": installed_hc(&sb), "via": "install_dir",
            "installable": true, "problem": null,
            "job": {
                "purpose": "install", "phase": "done", "log": ["installed"],
                "exit_code": 0, "version": "0.1.21", "problem": null,
            },
        })
    );
    assert_eq!(
        curl.calls(),
        [vec!["-fsSL".to_owned(), INSTALL_URL.to_owned()]]
    );
    // 装好以后不重启 serve 就能用：兜底目录里的 hc 被找到、调用照常走。
    assert_eq!(serve.get_json("/api/instances")["terminals"], json!([]));
}

#[test]
fn install_that_exits_0_without_hc_is_a_failure() {
    let (mut sb, _curl) = sandbox();
    sb.set_env("FAKE_CURL_MODE", "empty");
    let serve = Serve::start(&sb);
    assert_eq!(post_install(&serve, &json!({})).status, 202);
    let done = wait_job(&serve);
    assert_eq!(done["state"], "missing");
    let job = &done["job"];
    assert_eq!(job["phase"], "failed", "{done}");
    assert_eq!(job["exit_code"], 0);
    assert_eq!(
        job["problem"]["error"],
        "the install script finished but hc was not found"
    );
    let hint = job["problem"]["hint"].as_str().unwrap();
    assert!(
        hint.contains(".local/bin") && hint.contains("CREW_HC"),
        "{hint}"
    );
}

#[test]
fn second_install_while_running_is_409_with_hint() {
    let (mut sb, _curl) = sandbox();
    sb.set_env("FAKE_CURL_MODE", "slow");
    let serve = Serve::start(&sb);
    assert_eq!(post_install(&serve, &json!({})).status, 202);
    let second = post_install(&serve, &json!({}));
    second.assert_rejected(409);
    assert_eq!(
        second.json()["hint"],
        "an install is already running; wait for it to finish"
    );
    assert_eq!(wait_job(&serve)["job"]["phase"], "done");
}

#[test]
fn install_refuses_when_crew_hc_is_set() {
    let (mut sb, curl) = sandbox();
    sb.set_env("CREW_HC", fake_hc());
    let serve = Serve::start(&sb);
    let view = serve.get_json("/api/hc");
    assert_eq!(
        (&view["state"], &view["via"], &view["installable"]),
        (&json!("ok"), &json!("env"), &json!(false))
    );
    let refused = post_install(&serve, &json!({}));
    refused.assert_rejected(409);
    assert_eq!(
        refused.json()["hint"],
        "unset CREW_HC, or point it at the hc you want crew to use"
    );
    assert!(curl.calls().is_empty(), "没有跑安装脚本");
}

#[test]
fn install_refuses_when_another_hc_comes_first() {
    use std::os::unix::fs::PermissionsExt;
    let (sb, curl) = sandbox();
    let other = curl.bin.join("hc");
    std::fs::write(&other, "#!/bin/sh\necho 'herbstclient 0.9.5'\n").unwrap();
    std::fs::set_permissions(&other, std::fs::Permissions::from_mode(0o755)).unwrap();
    let serve = Serve::start(&sb);
    let view = serve.get_json("/api/hc");
    assert_eq!(view["state"], "other");
    assert_eq!(view["installable"], false);
    let hint = format!(
        "another program named hc comes first on PATH ({}); install herdr-core in a terminal with curl -fsSL {INSTALL_URL} | sh, then set CREW_HC to {}",
        other.display(),
        sb.home().join(".local/bin/herdr-core").display()
    );
    assert_eq!(view["problem"]["hint"], hint);
    let refused = post_install(&serve, &json!({}));
    refused.assert_rejected(409);
    assert_eq!(refused.json()["hint"], hint);
    assert!(curl.calls().is_empty());
}

#[test]
fn install_body_with_fields_is_400() {
    let (sb, curl) = sandbox();
    let serve = Serve::start(&sb);
    post_install(&serve, &json!({ "force": true })).assert_rejected(400);
    assert!(curl.calls().is_empty());
    assert_eq!(serve.get_json("/api/hc")["job"], Value::Null);
}

#[test]
fn latest_compares_with_the_installed_version() {
    let (mut sb, curl) = sandbox();
    sb.set_env("CREW_HC", fake_hc());
    let serve = Serve::start(&sb);
    assert_eq!(
        serve.get_json("/api/hc/latest"),
        json!({ "current": "0.1.21", "latest": "0.1.23", "newer": true })
    );
    assert_eq!(
        curl.calls(),
        [[
            "-fsSL",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-time",
            "10",
            "--max-filesize",
            "65536",
            LATEST_URL
        ]
        .map(str::to_owned)
        .to_vec()]
    );
    drop(serve);
    sb.set_env("FAKE_HC_VERSION", "0.1.23");
    let serve = Serve::start(&sb);
    assert_eq!(
        serve.get_json("/api/hc/latest"),
        json!({ "current": "0.1.23", "latest": "0.1.23", "newer": false })
    );
}

#[test]
fn latest_network_failure_is_502_with_hint() {
    let (mut sb, _curl) = sandbox();
    sb.set_env("FAKE_CURL_MODE", "fail");
    let serve = Serve::start(&sb);
    let res = serve.get("/api/hc/latest");
    res.assert_rejected(502);
    let body = res.json();
    assert_eq!(body["hint"], "check the network or proxy, then try again");
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .contains("Could not resolve host"),
        "{body}"
    );
}

/// 评审 P0-1 的端到端回归：安装开始后 serve 被 SIGKILL（关 app、W5 重启），脚本照样跑完、`hc` 装好；
/// 脚本输出写在临时目录的日志文件里，没人删（等下一次任务清理）。
#[test]
fn install_finishes_after_serve_is_killed() {
    let (mut sb, _curl) = sandbox();
    sb.set_env("FAKE_CURL_MODE", "slow");
    let mut serve = Serve::start(&sb);
    assert_eq!(post_install(&serve, &json!({})).status, 202);
    std::thread::sleep(Duration::from_millis(500));
    serve.child.kill().unwrap();
    serve.child.wait().unwrap();

    let hc = sb.home().join(".local/bin/hc");
    let until = Instant::now() + Duration::from_secs(20);
    while !hc.exists() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(hc.exists(), "serve 死后脚本没跑完");
    let leftover: Vec<String> = std::fs::read_dir(sb.tmp_dir())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("crew-hc-install-") && name.ends_with(".log"))
        .collect();
    assert_eq!(leftover.len(), 1, "{leftover:?}");
    // 最后一行可能比 hc 文件晚一点点写出来。
    let log = sb.tmp_dir().join(&leftover[0]);
    let until = Instant::now() + Duration::from_secs(5);
    while !std::fs::read_to_string(&log).unwrap().contains("installed") && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(
        std::fs::read_to_string(&log).unwrap(),
        "downloading\ninstalled\n"
    );
}
