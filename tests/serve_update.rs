//! 自更新的三条路由（PLAN §4.41.6）：`GET /api/update`、`GET /api/update/latest`、`POST /api/update`，
//! 以及 `EVENT` topic `update`。假 release 在 `file://` 下，被更新的是沙箱里的 crew 副本（serve 就是用
//! 这份副本起的）。unix 专用（假安装脚本是 sh）。

#![cfg(unix)]

mod common;
#[path = "fixtures/release.rs"]
mod release;

use common::Sandbox;
use common::serve::{Response, Serve};
use release::{FakeRelease, crew_copy, fake_release};
use serde_json::{Value, json};
use std::io::{BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// 用沙箱里的 crew 副本起 `crew serve`（`Serve::start` 起的是共用 target 里的那份，更新不许碰它）。
fn serve_copy(sb: &Sandbox, exe: &Path) -> Serve {
    let mut child = release::retry_busy(|| {
        release::command_for(sb, exe)
            .args(["serve", "--port", "0", "--no-open"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
    });
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut line = String::new();
    std::io::BufRead::read_line(&mut stdout, &mut line).unwrap();
    let url = line.trim_end().to_owned();
    let rest = url.strip_prefix("http://127.0.0.1:").expect("地址行");
    let (port, token) = rest.split_once("/?token=").expect("地址带 token");
    Serve {
        port: port.parse().unwrap(),
        token: token.to_owned(),
        url,
        child,
        stdout,
    }
}

fn setup(version: &str) -> (Sandbox, FakeRelease, PathBuf) {
    let mut sb = Sandbox::new();
    let release = fake_release(&mut sb, version);
    let exe = crew_copy(&sb);
    (sb, release, exe)
}

fn post(serve: &Serve, body: &Value) -> Response {
    serve.write("POST", "/api/update", body, None)
}

/// 等 `job.phase` 不是 `running`，返回那时的 `UpdateView`。
fn wait_job(serve: &Serve) -> Value {
    let until = Instant::now() + Duration::from_secs(30);
    loop {
        let view = serve.get_json("/api/update");
        if !view["job"].is_null() && view["job"]["phase"] != "running" {
            return view;
        }
        assert!(Instant::now() < until, "更新 30 秒还没结束：{view}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn view_reports_the_build_without_going_online() {
    let (mut sb, _release, exe) = setup("99.0.0");
    // 没有这个 release 也能读：GET /api/update 不联网。
    sb.set_env("CREW_RELEASES_URL", "file:///nonexistent");
    let serve = serve_copy(&sb, &exe);
    assert_eq!(
        serve.get_json("/api/update"),
        json!({
            "build": "release", "current": CURRENT, "exe": exe.display().to_string(),
            "updatable": true, "problem": null, "job": null,
        })
    );
}

#[test]
fn latest_matches_cli_json() {
    let (sb, _release, exe) = setup("99.0.0");
    let serve = serve_copy(&sb, &exe);
    let from_serve = serve.get_json("/api/update/latest");
    let cli = release::retry_busy(|| {
        release::command_for(&sb, &exe)
            .args(["update", "--check", "--json"])
            .output()
    });
    assert!(cli.status.success());
    let from_cli: Value = serde_json::from_slice(&cli.stdout).unwrap();
    assert_eq!(from_serve, from_cli);
    assert_eq!(from_serve["latest"], "99.0.0");
    assert_eq!(from_serve["newer"], true);
    assert_eq!(from_serve["notes"], release::notes_for("99.0.0"));
}

#[test]
fn latest_has_null_notes_when_the_manifest_has_none() {
    let (sb, release, exe) = setup("99.0.0");
    release.publish_with_notes("99.0.0", true, None);
    let serve = serve_copy(&sb, &exe);
    let body = serve.get_json("/api/update/latest");
    assert_eq!(body["notes"], Value::Null);
    assert_eq!(body["latest"], "99.0.0");
}

#[test]
fn latest_is_502_with_hint_when_the_release_cannot_be_read() {
    let (mut sb, _release, exe) = setup("99.0.0");
    sb.set_env("CREW_RELEASES_URL", "file:///nonexistent");
    let serve = serve_copy(&sb, &exe);
    let res = serve.get("/api/update/latest");
    assert_eq!(res.status, 502, "{}", res.body);
    let body = res.json();
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .starts_with("cannot fetch file:///nonexistent/"),
        "{body}"
    );
    assert!(!body["hint"].as_str().unwrap().is_empty());
}

#[test]
fn post_starts_a_job_and_sends_update_events() {
    let (sb, release, exe) = setup("99.0.0");
    let serve = serve_copy(&sb, &exe);
    let mut events = Events::open(&serve);

    let started = post(&serve, &json!({}));
    assert_eq!(started.status, 202, "{}", started.body);
    let started = started.json();
    assert_eq!(started["job"]["phase"], "running");
    assert_eq!(started["job"]["result"], Value::Null);
    assert_eq!(started["current"], CURRENT);

    // 开始、有输出、结束都推 `{"topic":"update"}`；至少收到开始与结束两条（中间的被节流合并）。
    let first = events.next(Duration::from_secs(10)).expect("开始的事件");
    assert_eq!(first, br#"{"topic":"update"}"#);

    let done = wait_job(&serve);
    let result = &done["job"]["result"];
    assert_eq!(done["job"]["phase"], "done", "{done}");
    assert_eq!(
        *result,
        json!({ "from": CURRENT, "to": "99.0.0", "exe": exe.display().to_string(), "problem": null })
    );
    let log: Vec<&str> = done["job"]["log"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l.as_str().unwrap())
        .collect();
    assert_eq!(
        log,
        [
            format!(
                "installing crew 99.0.0 into {}",
                exe.parent().unwrap().display()
            )
            .as_str(),
            "installed",
        ]
    );
    assert_eq!(
        release.installs(),
        [format!(
            "--dir {} --version 99.0.0",
            exe.parent().unwrap().display()
        )]
    );
    // 最后一条事件在任务结束之后：页面据此重取就看到 done。
    let mut last = first;
    while let Some(next) = events.next(Duration::from_secs(1)) {
        assert_eq!(next, br#"{"topic":"update"}"#);
        last = next;
    }
    assert_eq!(last, br#"{"topic":"update"}"#);
    // 已经装好：serve 仍是旧进程，但再点更新，副本是新版本、下一次检查发现没有更新的版本了。
    assert_eq!(
        release::retry_busy(|| std::process::Command::new(&exe).arg("--version").output()).stdout,
        b"crew 99.0.0\n"
    );
}

#[test]
fn post_is_409_while_one_is_running() {
    let (mut sb, release, exe) = setup("99.0.0");
    sb.set_env("FAKE_INSTALL_MODE", "slow");
    let serve = serve_copy(&sb, &exe);
    assert_eq!(post(&serve, &json!({})).status, 202);
    let second = post(&serve, &json!({}));
    assert_eq!(second.status, 409, "{}", second.body);
    let body = second.json();
    assert_eq!(body["error"], "an update is already running");
    assert_eq!(
        body["hint"],
        "an update is already running; wait for it to finish"
    );
    let done = wait_job(&serve);
    assert_eq!(done["job"]["phase"], "done", "{done}");
    assert_eq!(release.installs().len(), 1);
}

#[test]
fn post_reports_a_failed_script_in_the_job() {
    let (mut sb, _release, exe) = setup("99.0.0");
    sb.set_env("FAKE_INSTALL_MODE", "fail");
    let serve = serve_copy(&sb, &exe);
    assert_eq!(post(&serve, &json!({})).status, 202);
    let done = wait_job(&serve);
    assert_eq!(done["job"]["phase"], "failed", "{done}");
    assert_eq!(
        done["job"]["result"]["problem"]["error"],
        "the install script exited with code 4"
    );
    assert_eq!(
        done["job"]["log"],
        json!([
            "installing crew 99.0.0 into ".to_owned()
                + &exe.parent().unwrap().display().to_string(),
            "disk full"
        ])
    );
}

#[test]
fn post_with_nothing_newer_ends_done_without_running_the_script() {
    let (sb, release, exe) = setup(CURRENT);
    let serve = serve_copy(&sb, &exe);
    assert_eq!(post(&serve, &json!({})).status, 202);
    let done = wait_job(&serve);
    assert_eq!(done["job"]["phase"], "done", "{done}");
    assert_eq!(done["job"]["result"]["to"], CURRENT);
    assert_eq!(release.installs(), Vec::<String>::new());
}

#[test]
fn post_ending_before_the_script_reports_the_problem() {
    let (mut sb, _release, exe) = setup("99.0.0");
    sb.set_env("CREW_RELEASES_URL", "file:///nonexistent");
    let serve = serve_copy(&sb, &exe);
    assert_eq!(post(&serve, &json!({})).status, 202);
    let done = wait_job(&serve);
    assert_eq!(done["job"]["phase"], "failed", "{done}");
    assert_eq!(done["job"]["result"]["to"], Value::Null);
    assert!(
        done["job"]["result"]["problem"]["error"]
            .as_str()
            .unwrap()
            .starts_with("cannot fetch file:///nonexistent/")
    );
}

#[test]
fn post_is_409_for_a_source_build() {
    let (mut sb, release, exe) = setup("99.0.0");
    sb.set_env("CREW_BUILD_CHANNEL", "source");
    let serve = serve_copy(&sb, &exe);
    let view = serve.get_json("/api/update");
    assert_eq!(view["build"], "source");
    assert_eq!(view["updatable"], false);
    let res = post(&serve, &json!({}));
    assert_eq!(res.status, 409, "{}", res.body);
    let body = res.json();
    assert!(
        body["error"]
            .as_str()
            .unwrap()
            .starts_with("this crew was built from source (commit "),
        "{body}"
    );
    assert!(
        body["hint"]
            .as_str()
            .unwrap()
            .contains("make install-linux"),
        "{body}"
    );
    assert_eq!(view["problem"]["error"], body["error"]);
    assert_eq!(release.installs(), Vec::<String>::new());
}

#[test]
fn post_is_409_inside_the_app_dir() {
    let (sb, release, exe) = setup("99.0.0");
    // app 目录：程序旁边有 crew-desktop 与 uninstall。
    for name in ["crew-desktop", "uninstall"] {
        std::fs::write(exe.parent().unwrap().join(name), "").unwrap();
    }
    let serve = serve_copy(&sb, &exe);
    let res = post(&serve, &json!({}));
    assert_eq!(res.status, 409, "{}", res.body);
    assert_eq!(
        res.json(),
        json!({
            "error": "this crew is part of crew app",
            "hint": "update the app instead; it replaces this crew together with itself",
        })
    );
    // GET /api/update 如实报告：app 目录里的 crew 不单独更新，problem 与 409 的内容一致。
    let view = serve.get_json("/api/update");
    assert_eq!(view["updatable"], false);
    assert_eq!(view["problem"], res.json());
    assert_eq!(release.installs(), Vec::<String>::new());
}

#[test]
fn post_body_with_fields_is_400() {
    let (sb, release, exe) = setup("99.0.0");
    let serve = serve_copy(&sb, &exe);
    for body in [json!({ "version": "0.0.1" }), json!({ "dir": "/tmp" })] {
        let res = post(&serve, &body);
        assert_eq!(res.status, 400, "{}", res.body);
        assert!(res.json()["hint"].as_str().is_some_and(|h| !h.is_empty()));
    }
    assert_eq!(release.installs(), Vec::<String>::new());
}

/// `GET /api/events/ws` 的最小读取端（握手 + 读文本帧；服务端的 ping 不回也行）。
struct Events {
    stream: TcpStream,
}

impl Events {
    fn open(serve: &Serve) -> Events {
        let mut stream = TcpStream::connect(("127.0.0.1", serve.port)).unwrap();
        let request = format!(
            "GET /api/events/ws HTTP/1.1\r\nHost: {}\r\nX-Crew-Token: {}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n",
            serve.host(),
            serve.token
        );
        stream.write_all(request.as_bytes()).unwrap();
        let mut head = Vec::new();
        let mut byte = [0_u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            assert_eq!(stream.read(&mut byte).unwrap(), 1);
            head.push(byte[0]);
        }
        assert!(String::from_utf8_lossy(&head).starts_with("HTTP/1.1 101 "));
        Events { stream }
    }

    /// `wait` 内的下一条文本帧的内容；ping 帧跳过，超时返回 `None`。
    fn next(&mut self, wait: Duration) -> Option<Vec<u8>> {
        let deadline = Instant::now() + wait;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            self.stream.set_read_timeout(Some(left)).unwrap();
            let mut head = [0_u8; 2];
            match self.stream.read_exact(&mut head) {
                Ok(()) => {}
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    return None;
                }
                Err(e) => panic!("读 WS 帧：{e}"),
            }
            self.stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            let len = usize::from(head[1] & 0x7f);
            assert!(len < 126, "事件帧都很短");
            let mut payload = vec![0_u8; len];
            self.stream.read_exact(&mut payload).unwrap();
            if head[0] & 0x0f == 0x1 {
                return Some(payload);
            }
        }
    }
}
