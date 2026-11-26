//! 假 hc（PLAN §5.3）：Linux 和原生 Windows 共用，取代原来的 POSIX sh 版本。
//!
//! - argv 用 NUL 分隔追加到 `FAKE_HC_LOG`，每次调用后写分隔标记 `__CALL__`。
//! - `FAKE_HC_EXIT` 非空时在 stderr 打一行后按它的值退出，用来测失败映射；同时设了
//!   `FAKE_HC_EXIT_ON=<子命令>` 时只在该子命令上失败。
//! - `run` 输出 `FAKE_HC_RUN_REPLY`，没设时输出 `{"address":"t9","name":"<--name 的值>","state":"live"}`。
//! - `ls` 输出 `FAKE_HC_LS_REPLY`（默认 `{"terminals":[]}`）；带 `--label` 且设置了
//!   `FAKE_HC_LS_LABEL_REPLY` 时输出它，带 `--all` 且设置了 `FAKE_HC_LS_ALL_REPLY` 时输出它
//!   （和真实 hc 一样：不带 `--all` 只列在线终端；`crew brief` 要分别查「带 crew=1 label 的实例」
//!   和「在线终端集合」）。
//! - `get <addr>`（PLAN §4.15）：输出 `FAKE_HC_GET_DIR/<addr>.json` 的内容；没有这个文件时
//!   在 stderr 打一行并 exit 1。
//! - `connect`（W1c，PLAN §4.11 第 2 项）：逐行读 stdin 上的 JSON-RPC 请求，每行原样作为一个
//!   NUL 分隔的记录追加在 argv 之后（读到 EOF 才写 `__CALL__`）。`hello` 回 `{}`；`terminal.run`
//!   先发一条没有 id 的通知，再回 `FAKE_HC_RUN_REPLY`（没设时同 `run` 的默认值，名字取 `params.name`）；
//!   设了 `FAKE_HC_RUN_ERROR` 时改回 `{"error": <它的值>}`。
//! - 其他子命令输出 `{}`。

use std::ffi::OsString;
use std::io::{BufRead, Write};

fn main() {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let mut record = Vec::new();
    for arg in &args {
        record.extend_from_slice(&bytes(arg));
        record.push(0);
    }

    // FAKE_HC_EXIT_ON 限定只让这个子命令失败（例如 `run`：`ls` 照常成功，`run` 失败）。
    let exit_here = non_empty("FAKE_HC_EXIT_ON").is_none_or(|sub| args.first() == Some(&sub));
    if let Some(code) = non_empty("FAKE_HC_EXIT").filter(|_| exit_here) {
        let code = code.to_string_lossy().into_owned();
        eprintln!("fake-hc: forced exit {code}");
        log(record);
        std::process::exit(code.trim().parse().expect("FAKE_HC_EXIT 是整数"));
    }

    let args: Vec<String> = args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    if args.first().map(String::as_str) == Some("connect") {
        connect(&mut record);
        log(record);
        return;
    }
    log(record);
    let reply = match args.first().map(String::as_str) {
        Some("run") => {
            let opts = args.split(|a| a == "--").next().unwrap_or(&[]);
            let name = opts
                .windows(2)
                .filter(|w| w[0] == "--name")
                .map(|w| w[1].as_str())
                .next_back()
                .unwrap_or("");
            run_reply(name)
        }
        Some("ls") => {
            let all_flag = args.iter().any(|a| a == "--all");
            let all = non_empty("FAKE_HC_LS_ALL_REPLY").filter(|_| all_flag);
            let labelled =
                non_empty("FAKE_HC_LS_LABEL_REPLY").filter(|_| args.iter().any(|a| a == "--label"));
            all.or(labelled)
                .or_else(|| non_empty("FAKE_HC_LS_REPLY"))
                .map(|r| r.to_string_lossy().into_owned())
                .unwrap_or_else(|| "{\"terminals\":[]}".to_owned())
        }
        Some("get") => {
            let addr = args.get(1).map(String::as_str).unwrap_or("");
            let file = non_empty("FAKE_HC_GET_DIR")
                .map(|dir| std::path::PathBuf::from(dir).join(format!("{addr}.json")));
            match file.and_then(|f| std::fs::read_to_string(f).ok()) {
                Some(text) => text.trim().to_owned(),
                None => {
                    eprintln!("hc: no such terminal: {addr}");
                    std::process::exit(1);
                }
            }
        }
        _ => "{}".to_owned(),
    };
    println!("{reply}");
}

fn run_reply(name: &str) -> String {
    match non_empty("FAKE_HC_RUN_REPLY") {
        Some(reply) => reply.to_string_lossy().into_owned(),
        None => serde_json::json!({"address": "t9", "name": name, "state": "live"}).to_string(),
    }
}

/// `hc connect`：一行一个请求，一行一个回复。
fn connect(record: &mut Vec<u8>) {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line.expect("读 stdin");
        record.extend_from_slice(line.as_bytes());
        record.push(0);
        let req: serde_json::Value = serde_json::from_str(&line).expect("请求是 JSON");
        let id = req["id"].clone();
        let reply = match req["method"].as_str() {
            Some("terminal.run") => {
                let note =
                    serde_json::json!({"jsonrpc": "2.0", "method": "fake.note", "params": {}});
                writeln!(out, "{note}").expect("写 stdout");
                match non_empty("FAKE_HC_RUN_ERROR") {
                    Some(error) => {
                        let error: serde_json::Value =
                            serde_json::from_str(&error.to_string_lossy())
                                .expect("FAKE_HC_RUN_ERROR 是 JSON");
                        serde_json::json!({"jsonrpc": "2.0", "id": id, "error": error})
                    }
                    None => {
                        let name = req["params"]["name"].as_str().unwrap_or("");
                        let result: serde_json::Value = serde_json::from_str(&run_reply(name))
                            .expect("FAKE_HC_RUN_REPLY 是 JSON");
                        serde_json::json!({"jsonrpc": "2.0", "id": id, "result": result})
                    }
                }
            }
            _ => serde_json::json!({"jsonrpc": "2.0", "id": id, "result": {}}),
        };
        writeln!(out, "{reply}").expect("写 stdout");
        out.flush().expect("写 stdout");
    }
}

/// 一次调用的记录（argv，connect 时再加每行请求）后接 `__CALL__`，追加到 `FAKE_HC_LOG`。
fn log(mut record: Vec<u8>) {
    let Some(path) = non_empty("FAKE_HC_LOG") else {
        return;
    };
    record.extend_from_slice(b"__CALL__\0");
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .expect("打开 FAKE_HC_LOG");
    file.write_all(&record).expect("写 FAKE_HC_LOG");
}

fn non_empty(key: &str) -> Option<OsString> {
    std::env::var_os(key).filter(|v| !v.is_empty())
}

/// 参数原样落盘：unix 上按字节，Windows 上转 UTF-8（测试只传合法 Unicode）。
fn bytes(arg: &OsString) -> Vec<u8> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        arg.as_bytes().to_vec()
    }
    #[cfg(not(unix))]
    {
        arg.to_string_lossy().into_owned().into_bytes()
    }
}
