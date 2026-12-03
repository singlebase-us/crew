//! `crew serve` 的并发分发与 hc 调用期限（ADR 0002、PLAN §4.27）：一个卡在 hc 上的请求不挡别的
//! 请求；写请求仍按到达顺序逐个执行；hc 不应答时 5 秒回 502 带 hint；停下时等在途的请求。

mod common;

use common::Sandbox;
use common::serve::{Response, Serve};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::process::Stdio;
use std::time::{Duration, Instant};

/// 跨线程发请求用：`Serve` 里有 `Child`，不能共享，只拷端口和 token。
#[derive(Clone)]
struct Client {
    port: u16,
    token: String,
}

impl Client {
    fn of(serve: &Serve) -> Client {
        Client {
            port: serve.port,
            token: serve.token.clone(),
        }
    }

    fn host(&self) -> String {
        format!("127.0.0.1:{}", self.port)
    }

    /// 发请求，最多等 `wait`；`body` 给出时带上 JSON 的 Content-Type。
    fn send(&self, method: &str, path: &str, body: Option<&Value>, wait: Duration) -> Response {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).expect("连接 crew serve");
        stream.set_read_timeout(Some(wait)).expect("设置读超时");
        let host = self.host();
        let mut req = format!(
            "{method} {path} HTTP/1.1\r\nConnection: close\r\nHost: {host}\r\nX-Crew-Token: {}\r\n",
            self.token
        );
        let body = body.map(Value::to_string);
        if let Some(body) = &body {
            req.push_str(&format!(
                "Content-Type: application/json\r\nContent-Length: {}\r\n",
                body.len()
            ));
        }
        req.push_str("\r\n");
        req.push_str(body.as_deref().unwrap_or_default());
        stream.write_all(req.as_bytes()).expect("发请求");
        let mut raw = Vec::new();
        stream
            .read_to_end(&mut raw)
            .expect("读响应（超时说明被挡住了）");
        Response::parse(&raw)
    }

    fn get(&self, path: &str, wait: Duration) -> Response {
        self.send("GET", path, None, wait)
    }
}

/// 假 hc 的调用记录（NUL 分隔，每次调用以 `__CALL__` 结束）。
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

fn call(argv: &[&str]) -> Vec<String> {
    argv.iter().map(|s| (*s).to_owned()).collect()
}

const DEADLINE_HINT: &str = "check that the hc core is running (hc server status) and retry; if WSL is starting, wait a few seconds";

/// `/api/instances` 卡在 `hc ls` 上时，不碰 hc 的 `/api/staff` 照常 1 秒内回 200。
#[test]
fn hung_hc_ls_does_not_block_other_requests() {
    let mut sb = Sandbox::new();
    sb.set_env("FAKE_HC_HANG_ON", "ls");
    let serve = Serve::start(&sb);
    let client = Client::of(&serve);
    let hung = {
        let client = client.clone();
        std::thread::spawn(move || client.get("/api/instances", Duration::from_secs(20)))
    };
    std::thread::sleep(Duration::from_millis(300));
    let started = Instant::now();
    let staff = client.get("/api/staff", Duration::from_secs(5));
    assert_eq!(staff.status, 200, "{}", staff.body);
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "/api/staff 被挡了 {:?}",
        started.elapsed()
    );
    // 卡住的那个最后按期限回 502。
    assert_eq!(hung.join().unwrap().status, 502);
}

/// hc 不应答：`/api/instances` 5 秒左右回 502，message 和 hint 是期限的那一套（真实等 5 秒）。
#[test]
fn instances_time_out_with_502_and_hint() {
    let mut sb = Sandbox::new();
    sb.set_env("FAKE_HC_HANG_ON", "ls");
    let serve = Serve::start(&sb);
    let started = Instant::now();
    let res = Client::of(&serve).get("/api/instances", Duration::from_secs(20));
    let took = started.elapsed();
    assert_eq!(res.status, 502, "{}", res.body);
    assert_eq!(
        res.json(),
        json!({"error": "hc did not answer within 5 s (hc ls)", "hint": DEADLINE_HINT})
    );
    assert!(
        took >= Duration::from_secs(5) && took < Duration::from_secs(8),
        "{took:?}"
    );
}

/// WebSocket 握手卡在 attach 上时（它在自己的线程里等 hc），别的请求照常。
#[test]
fn hung_attach_does_not_block_other_requests() {
    let mut sb = Sandbox::new();
    sb.set_env("FAKE_HC_HANG_ON", "attach");
    let serve = Serve::start(&sb);
    let client = Client::of(&serve);
    let host = client.host();
    let token = serve.token.clone();
    let mut ws = TcpStream::connect(("127.0.0.1", serve.port)).expect("连接 crew serve");
    let handshake = format!(
        "GET /api/terminals/t1/ws?cols=80&rows=24 HTTP/1.1\r\nHost: {host}\r\n\
         X-Crew-Token: {token}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    ws.write_all(handshake.as_bytes()).expect("发握手");
    std::thread::sleep(Duration::from_millis(300));
    let started = Instant::now();
    let staff = client.get("/api/staff", Duration::from_secs(5));
    assert_eq!(staff.status, 200, "{}", staff.body);
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "/api/staff 被挡了 {:?}",
        started.elapsed()
    );
    let instances = client.get("/api/instances", Duration::from_secs(5));
    assert_eq!(instances.status, 200, "{}", instances.body);
    drop(ws);
}

/// 写请求只有一个写线程：两个「退出」几乎同时到，第二个的 hc 调用在第一个做完之后才开始。
#[test]
fn writes_run_one_at_a_time_in_arrival_order() {
    let mut sb = Sandbox::new();
    sb.set_env(
        "FAKE_HC_LS_LABEL_REPLY",
        r#"{"terminals":[{"address":"t1","name":"a-1","state":"live"},{"address":"t2","name":"b-2","state":"live"}]}"#,
    );
    sb.set_env("FAKE_HC_SLEEP_ON", "kill");
    sb.set_env("FAKE_HC_SLEEP_MS", "400");
    let serve = Serve::start(&sb);
    let client = Client::of(&serve);
    let started = Instant::now();
    let first = {
        let client = client.clone();
        std::thread::spawn(move || {
            client.send(
                "POST",
                "/api/terminals/t1/kill",
                Some(&json!({})),
                Duration::from_secs(10),
            )
        })
    };
    std::thread::sleep(Duration::from_millis(100));
    let second = client.send(
        "POST",
        "/api/terminals/t2/kill",
        Some(&json!({})),
        Duration::from_secs(10),
    );
    let first = first.join().unwrap();
    assert_eq!(
        (first.status, second.status),
        (200, 200),
        "{} / {}",
        first.body,
        second.body
    );
    assert!(
        started.elapsed() >= Duration::from_millis(800),
        "两个各睡 400 ms 的 kill 应当一个接一个：{:?}",
        started.elapsed()
    );
    // 没名字的行要查认领（没有 get 回复，照常放行），见 hc::instances::sidebar_terminal。
    let calls: Vec<Vec<String>> = hc_calls(&sb)
        .into_iter()
        .filter(|c| c.first().is_some_and(|s| s != "get"))
        .collect();
    assert_eq!(
        calls,
        [
            call(&["ls", "--json", "--label", "crew=1"]),
            call(&["kill", "t1", "--json"]),
            call(&["ls", "--json", "--label", "crew=1"]),
            call(&["kill", "t2", "--json"]),
        ],
        "第二个写请求的 hc 调用要在第一个的 kill 之后"
    );
}

/// 第一次轮询卡在 `hc get` 上（label 缓存在 hc 调用期间不持锁）：第二次轮询的 `hc ls` 照常发出。
#[test]
fn concurrent_instances_polls_do_not_wait_on_each_other() {
    let mut sb = Sandbox::new();
    // 没有终端名的实例要 `hc get` 补 staff。
    sb.set_env(
        "FAKE_HC_LS_REPLY",
        r#"{"terminals":[{"address":"t5","name":null,"state":"live"}]}"#,
    );
    sb.set_env("FAKE_HC_HANG_ON", "get");
    let serve = Serve::start(&sb);
    let client = Client::of(&serve);
    let polls: Vec<_> = (0..2)
        .map(|i| {
            let client = client.clone();
            std::thread::sleep(Duration::from_millis(300 * i));
            std::thread::spawn(move || client.get("/api/instances", Duration::from_secs(20)))
        })
        .collect();
    std::thread::sleep(Duration::from_millis(1000));
    let crew_ls = call(&["ls", "--json", "--label", "crew=1"]);
    let lists = hc_calls(&sb).iter().filter(|c| **c == crew_ls).count();
    assert_eq!(lists, 2, "第二次轮询不该等第一次放锁：{:?}", hc_calls(&sb));
    for poll in polls {
        // 卡在 get 上的那步按期限放弃；get 失败只丢 staff，不影响列表本身。
        assert_eq!(poll.join().unwrap().status, 200);
    }
}

/// `--exit-on-stdin-close`：stdin 关了以后不再接新请求，但已经在处理、已经排队的读请求做完再退出。
#[test]
fn stdin_eof_waits_for_in_flight_requests_then_exits() {
    let mut sb = Sandbox::new();
    sb.set_env("FAKE_HC_SLEEP_ON", "ls");
    sb.set_env("FAKE_HC_SLEEP_MS", "700");
    let mut serve = Serve::start_with(
        &sb,
        &["--exit-on-stdin-close"],
        Stdio::piped(),
        Stdio::piped(),
    );
    let client = Client::of(&serve);
    let in_flight: Vec<_> = (0..2)
        .map(|_| {
            let client = client.clone();
            std::thread::spawn(move || client.get("/api/instances", Duration::from_secs(20)))
        })
        .collect();
    std::thread::sleep(Duration::from_millis(300));
    drop(serve.child.stdin.take());
    for poll in in_flight {
        let res = poll.join().unwrap();
        assert_eq!(res.status, 200, "在途的请求要做完：{}", res.body);
    }
    let deadline = Instant::now() + Duration::from_secs(4);
    let status = loop {
        if let Some(status) = serve.child.try_wait().expect("查询 crew serve") {
            break status;
        }
        assert!(Instant::now() < deadline, "做完在途请求后应当退出");
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(status.code(), Some(0));
    let mut stderr = String::new();
    serve
        .child
        .stderr
        .take()
        .expect("stderr 已接管道")
        .read_to_string(&mut stderr)
        .expect("读 stderr");
    assert!(
        stderr.contains("crew: stdin is closed, stopping the server"),
        "{stderr}"
    );
    assert!(!stderr.contains("did not finish"), "{stderr}");
}

/// 慢的协作图请求（卡在 `hc get` 上）开始时取了缓存的快照；它跑的期间 `/api/instances` 发现网页 shell
/// t20 已经不在了、把它从 shell 缓存里删掉。协作图结束时不能把旧快照写回去「复活」t20：下次 t20 再
/// 出现时要重新 `hc get` 核对 argv（架构评审 R2）。
#[test]
fn a_slow_flow_graph_does_not_bring_back_a_removed_shell() {
    let mut sb = Sandbox::new();
    // t6 有终端名、没有 get 回复：协作图每次都要 `hc get t6` 补员工名（失败不缓存），每次睡 1.5 秒；
    // `/api/instances` 只问没有终端名的终端，不问它，所以协作图比轮询慢。
    sb.set_env(
        "FAKE_HC_LS_REPLY",
        r#"{"terminals":[{"address":"t6","name":"fe-dev-x","state":"live"}]}"#,
    );
    sb.set_env("FAKE_HC_SLEEP_ON", "get");
    sb.set_env("FAKE_HC_SLEEP_MS", "1500");
    let shell_file = sb.root().join("ls-shell.json");
    let listed = r#"{"terminals":[{"address":"t20","name":"shell-1"}]}"#;
    std::fs::write(&shell_file, listed).unwrap();
    sb.set_env("FAKE_HC_LS_SHELL_FILE", &shell_file);
    let get_dir = sb.root().join("hc-get");
    std::fs::create_dir_all(&get_dir).unwrap();
    // 本平台网页 shell 的包装命令（原生 Windows 认的是 PowerShell 那一套，同 tests/serve_shell.rs）。
    let argv = if cfg!(windows) {
        crew::hc::powershell_command(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe")
    } else {
        crew::hc::shell_command()
    };
    let shell = json!({"address": "t20", "argv": argv, "labels": {"crew.shell": "1"}});
    std::fs::write(get_dir.join("t20.json"), shell.to_string()).unwrap();
    sb.set_env("FAKE_HC_GET_DIR", &get_dir);
    let serve = Serve::start(&sb);
    let client = Client::of(&serve);
    let wait = Duration::from_secs(30);
    let shells = |res: &Response| res.json()["shells"].clone();

    // 1. t20 被核对过，进了 shell 缓存。
    let first = client.get("/api/instances", wait);
    assert_eq!(
        shells(&first),
        json!([{"address": "t20", "name": "shell-1", "alias": null}])
    );
    // 2. 慢的协作图请求开始（取快照，然后卡在 get t6 上）。
    let flow = {
        let client = client.clone();
        std::thread::spawn(move || client.get("/api/flow/graph", Duration::from_secs(30)))
    };
    std::thread::sleep(Duration::from_millis(300));
    // 3. t20 没了：这次轮询把它从 shell 缓存里删掉，先于协作图写回。
    std::fs::write(&shell_file, r#"{"terminals":[]}"#).unwrap();
    let second = client.get("/api/instances", wait);
    assert_eq!(shells(&second), json!([]));
    assert_eq!(flow.join().unwrap().status, 200);
    // 4. t20 又出现了：缓存里不该还有它，要再 `hc get t20` 核对一次。
    std::fs::write(&shell_file, listed).unwrap();
    let third = client.get("/api/instances", wait);
    assert_eq!(
        shells(&third),
        json!([{"address": "t20", "name": "shell-1", "alias": null}])
    );
    let get_t20 = call(&["get", "t20", "--json"]);
    let asked = hc_calls(&sb).iter().filter(|c| **c == get_t20).count();
    // 每次核对 Shell 都要两次 `hc get`：一次判断是不是 shell，一次取显示名（§4.8）。
    // 被旧快照写回的话第二次核对不会发生，只剩第一次的两次。
    assert_eq!(
        asked,
        4,
        "删掉的 shell 条目被旧快照写回了：{:?}",
        hc_calls(&sb)
    );
}
