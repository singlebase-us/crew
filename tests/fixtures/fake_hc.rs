//! 假 hc（PLAN §5.3）：Linux 和原生 Windows 共用，取代原来的 POSIX sh 版本。
//!
//! - argv 用 NUL 分隔追加到 `FAKE_HC_LOG`，每次调用后写分隔标记 `__CALL__`。
//! - `FAKE_HC_EXIT` 非空时在 stderr 打一行后按它的值退出，用来测失败映射；同时设了
//!   `FAKE_HC_EXIT_ON=<子命令>` 时只在该子命令上失败。
//! - `run` 输出 `FAKE_HC_RUN_REPLY`，没设时输出 `{"address":"t9","name":"<--name 的值>","state":"live"}`。
//! - `ls` 输出 `FAKE_HC_LS_REPLY`（默认 `{"terminals":[]}`）；不带 `--label` 且设置了
//!   `FAKE_HC_LS_ALL_REPLY` 时输出它（模拟带 label 与全量列表不同）。
//! - 其他子命令输出 `{}`。

use std::ffi::OsString;
use std::io::Write;

fn main() {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    if let Some(log) = non_empty("FAKE_HC_LOG") {
        let mut buf = Vec::new();
        for arg in &args {
            buf.extend_from_slice(&bytes(arg));
            buf.push(0);
        }
        buf.extend_from_slice(b"__CALL__\0");
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log)
            .expect("打开 FAKE_HC_LOG");
        file.write_all(&buf).expect("写 FAKE_HC_LOG");
    }

    // FAKE_HC_EXIT_ON 限定只让这个子命令失败（例如 `run`：`ls` 照常成功，`run` 失败）。
    let exit_here = non_empty("FAKE_HC_EXIT_ON").is_none_or(|sub| args.first() == Some(&sub));
    if let Some(code) = non_empty("FAKE_HC_EXIT").filter(|_| exit_here) {
        let code = code.to_string_lossy().into_owned();
        eprintln!("fake-hc: forced exit {code}");
        std::process::exit(code.trim().parse().expect("FAKE_HC_EXIT 是整数"));
    }

    let args: Vec<String> = args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let reply = match args.first().map(String::as_str) {
        Some("run") => match non_empty("FAKE_HC_RUN_REPLY") {
            Some(reply) => reply.to_string_lossy().into_owned(),
            None => {
                let opts = args.split(|a| a == "--").next().unwrap_or(&[]);
                let name = opts
                    .windows(2)
                    .filter(|w| w[0] == "--name")
                    .map(|w| w[1].as_str())
                    .next_back()
                    .unwrap_or("");
                format!("{{\"address\":\"t9\",\"name\":\"{name}\",\"state\":\"live\"}}")
            }
        },
        Some("ls") => {
            let labeled = args.iter().any(|a| a == "--label");
            let all = non_empty("FAKE_HC_LS_ALL_REPLY").filter(|_| !labeled);
            all.or_else(|| non_empty("FAKE_HC_LS_REPLY"))
                .map(|r| r.to_string_lossy().into_owned())
                .unwrap_or_else(|| "{\"terminals\":[]}".to_owned())
        }
        _ => "{}".to_owned(),
    };
    println!("{reply}");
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
