//! 假 hc（PLAN §5.3）：Linux 和原生 Windows 共用，取代原来的 POSIX sh 版本。
//!
//! - argv 用 NUL 分隔追加到 `FAKE_HC_LOG`，每次调用后写分隔标记 `__CALL__`。
//! - `FAKE_HC_EXIT` 非空时在 stderr 打一行后按它的值退出，用来测失败映射；同时设了
//!   `FAKE_HC_EXIT_ON=<子命令>` 时只在该子命令上失败；`FAKE_HC_EXIT_ON=label-clear` 时只在
//!   带了 `key=`（删除）的 `label` 调用上失败；`FAKE_HC_EXIT_ON=ls-shell` 时只在
//!   `ls --label crew.shell=1`（网页新开的 shell，PLAN §4.26 WB1）上失败。
//! - `run` 输出 `FAKE_HC_RUN_REPLY`，没设时输出 `{"address":"t9","name":"<--name 的值>","state":"live"}`。
//! - `ls` 输出 `FAKE_HC_LS_REPLY`（默认 `{"terminals":[]}`）；带 `--label` 且设置了
//!   `FAKE_HC_LS_LABEL_REPLY` 时输出它，带 `--all` 且设置了 `FAKE_HC_LS_ALL_REPLY` 时输出它
//!   （和真实 hc 一样：不带 `--all` 只列在线终端；`crew brief` 要分别查「带 crew=1 label 的实例」
//!   和「在线终端集合」）。`--label crew.shell=1` 单独输出 `FAKE_HC_LS_SHELL_REPLY`（默认
//!   `{"terminals":[]}`），不和员工实例的回复混在一起；`--label crew.interactive=1`（前台认领的
//!   终端）同样单独输出 `FAKE_HC_LS_CLAIMED_REPLY`（默认 `{"terminals":[]}`）。
//! - `get <addr>`（PLAN §4.15）：输出 `FAKE_HC_GET_DIR/<addr>.json` 的内容；没有这个文件时
//!   在 stderr 打一行并 exit 1。设了 `FAKE_HC_GET_REPLY` 时直接输出它（已结束的终端，
//!   PLAN §4.26 V2-be）；设了 `FAKE_HC_GET_SLEEP_MS` 时先睡这么久再回，用来测期限。
//! - `FAKE_HC_HANG_ON=<键>`（PLAN §4.27）：命中就先记日志、再睡 600 秒、什么都不输出，模拟 core 不应答。
//!   键同 `FAKE_HC_EXIT_ON`：子命令名（`ls`、`get`、`kill`、`run`、`label`…），`ls-shell` 只命中
//!   `ls --label crew.shell=1`；`connect` 里的 `hello`、`attach`（framed）与 `run`（行模式的
//!   `terminal.run`）在收到那条请求时睡住（connect 的那条日志要到连接结束才写，所以看不到）。
//!   设了 `FAKE_HC_LOG` 时睡之前把 pid 写到 `<FAKE_HC_LOG>.hang.pid`。
//! - `FAKE_HC_SLEEP_ON=<子命令>` + `FAKE_HC_SLEEP_MS=<毫秒>`：那个子命令先记日志、睡这么久，再照常回。
//! - `FAKE_HC_LS_SHELL_FILE=<文件>`：`ls --label crew.shell=1` 的回复从这个文件读（测试中途能改），优先于
//!   `FAKE_HC_LS_SHELL_REPLY`。
//! - `connect`（W1c，PLAN §4.11 第 2 项）：逐行读 stdin 上的 JSON-RPC 请求，每行原样作为一个
//!   NUL 分隔的记录追加在 argv 之后（读到 EOF 才写 `__CALL__`）。`hello` 回照 hc 0.1.21 的 result（代数 1、
//!   方法与特性；`FAKE_HC_HELLO_REPLY` 换成别的）；`terminal.run`
//!   先发一条没有 id 的通知，再回 `FAKE_HC_RUN_REPLY`（没设时同 `run` 的默认值，名字取 `params.name`）；
//!   设了 `FAKE_HC_RUN_ERROR` 时改回 `{"error": <它的值>}`。
//! - `--version` / `-V`（PLAN §4.37）：输出 `hc ${FAKE_HC_VERSION:-0.1.21}`。
//! - `read <addr> --json`（M0，PLAN §4.23）：输出 `FAKE_HC_READ_REPLY`，默认
//!   `{"complete":true,"how":"screen","text":"$ fake screen\r\n"}`；设置了 `FAKE_HC_READ_ERROR`
//!   时像真实 hc 一样把 `{"error":{…}}` 打出来并 exit 3。打到哪个流由 `FAKE_HC_ERROR_STREAM` 定：
//!   默认 `stderr`（hc 0.1.21 实测），`stdout` 是更早的 hc。
//! - `FAKE_HC_JSON_ERROR=<error 对象>`：配合 `FAKE_HC_EXIT_ON=<子命令>`（不设就是每个子命令），在那个
//!   子命令上照真实 hc 打出 `{"error":<它>}`（同样按 `FAKE_HC_ERROR_STREAM` 选流）并 exit 3。
//! - `kill <addr> --json`（网页「退出」，PLAN §4.23 第 16 项）：输出
//!   `{"address":"<addr>","state":"finished","reason":"killed"}`；设置了 `FAKE_HC_KILL_ERROR`
//!   时同 `read`，把 `{"error":{…}}` 打出来并 exit 3。
//! - `connect` 的 framed 模式：hello 带 `params.framed=true` 后，之后只按
//!   `[channel u32 LE][kind u8][len u32 LE][payload]` 读帧；`terminal.attach` 回控制帧
//!   `{"id":1,"result":{"channel":1,"terminal":{"cols":<c>,"rows":<r>}}}`（尺寸照请求的
//!   `params.cols` / `params.rows` 回，和真实 hc 对非 observe 的 viewer 一样；请求里是
//!   `observe: true` 时回终端自己的 80x24），然后在新通道上发 `FAKE_HC_SCREEN` 的字节；
//!   每收到一个 CREDIT 帧再发一次 `FAKE_HC_SCREEN2`（没设就不发）；收到 RESIZE 帧（kind 3）
//!   记一条 `resize <整帧的十六进制>`，并在通道上回同样一行文本，测试不必等日志落盘；
//!   收到 FACTS 帧（kind 5，PLAN §4.23 第 8a 条）记一条 `facts <payload 原文>` 并同样回显；
//!   通道上的 DATA 帧（网页输入）同样记一条 `input <payload 的十六进制>` 并回显；
//!   输入正好是 `fake-hc:exit` 时什么都不记、立即退出，模拟 `hc connect` 意外死掉；
//!   收到 CLOSE 帧记一条 `close` 后结束。
//! - `events --json`（PLAN §4.38）：长连的流，serve 在后台起、什么时候起不确定，所以**不写**
//!   `FAKE_HC_LOG`（否则断言完整调用序列的测试会随机多一条），也不受 `FAKE_HC_EXIT` 等影响；每次启动往
//!   `FAKE_HC_EVENTS_LOG`（设了的话）追加一行：argv 以空格连接（`events --json`）。逐行输出 `FAKE_HC_EVENTS_FILE` 的内容（行
//!   `{"sleep_ms":N}` 表示停 N 毫秒、不输出）；没设时只输出空快照 `{"channel":null,"seq":0,"terminals":[]}`。
//!   输出完后：设了 `FAKE_HC_EVENTS_EXIT` 就退出（测重连），否则像真实 hc 一样每秒发一行 heartbeat，
//!   写不进去（serve 已退出）就退出，不留孤儿进程。
//! - 其他子命令输出 `{}`。

use std::ffi::OsString;
use std::io::{BufRead, Read, Write};

fn main() {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let mut record = Vec::new();
    for arg in &args {
        record.extend_from_slice(&bytes(arg));
        record.push(0);
    }

    if args.first().is_some_and(|a| a == "events") {
        events(&args);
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
    // FAKE_HC_EXIT_ON=label-clear：只让「摘 label」那一次失败（参数里有 `key=`），用来测 agent
    // 退出后摘不掉时 stderr 里那条能手动执行的命令。
    let clear_here = non_empty("FAKE_HC_EXIT_ON").is_some_and(|sub| sub == "label-clear")
        && args.first().map(String::as_str) == Some("label")
        && args.iter().skip(2).any(|a| a.ends_with('='));
    let shells =
        args.first().map(String::as_str) == Some("ls") && args.iter().any(|a| a == "crew.shell=1");
    let claimed = args.first().map(String::as_str) == Some("ls")
        && args.iter().any(|a| a == "crew.interactive=1");
    let clear_here =
        clear_here || (shells && non_empty("FAKE_HC_EXIT_ON").is_some_and(|sub| sub == "ls-shell"));
    if let Some(code) = non_empty("FAKE_HC_EXIT").filter(|_| clear_here) {
        let code = code.to_string_lossy().into_owned();
        eprintln!("fake-hc: forced exit {code}");
        log(record);
        std::process::exit(code.trim().parse().expect("FAKE_HC_EXIT 是整数"));
    }
    if let Some(error) = non_empty("FAKE_HC_JSON_ERROR")
        && args.first().map(String::as_str) == Some("connect")
        && non_empty("FAKE_HC_EXIT_ON").is_some_and(|sub| sub == "connect")
    {
        // `hc connect` 起不来（core 没权限、起不来）：真实 hc 在 stderr 打 JSON 错误后退出。
        log(record);
        json_error(&error.to_string_lossy());
    }
    if args.first().map(String::as_str) == Some("connect") {
        connect(&mut record);
        log(record);
        return;
    }
    if let Some(error) = non_empty("FAKE_HC_JSON_ERROR") {
        let here = non_empty("FAKE_HC_EXIT_ON")
            .is_none_or(|sub| args.first().is_some_and(|a| *a == sub.to_string_lossy()));
        if here {
            log(record);
            json_error(&error.to_string_lossy());
        }
    }
    log(record);
    let hang = non_empty("FAKE_HC_HANG_ON").is_some_and(|key| {
        let key = key.to_string_lossy();
        if key == "ls-shell" {
            shells
        } else {
            args.first().is_some_and(|sub| *sub == key)
        }
    });
    if hang {
        hang_forever();
    }
    // FAKE_HC_SLEEP_ON=<子命令> + FAKE_HC_SLEEP_MS：先落日志、再睡这么久、照常回（测写请求是否串行）。
    if let (Some(sub), Some(ms)) = (non_empty("FAKE_HC_SLEEP_ON"), non_empty("FAKE_HC_SLEEP_MS"))
        && args.first().is_some_and(|a| *a == sub.to_string_lossy())
    {
        let ms: u64 = ms
            .to_string_lossy()
            .trim()
            .parse()
            .expect("FAKE_HC_SLEEP_MS 是整数");
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
    // FAKE_HC_GET_SLEEP_MS：`get` 先睡这么久再回，用来测 CLOSE 帧之后那次查询的期限。
    // 先落日志再睡，所以被 serve 杀掉时调用记录仍然在。
    if args.first().map(String::as_str) == Some("get")
        && let Some(ms) = non_empty("FAKE_HC_GET_SLEEP_MS")
    {
        let ms: u64 = ms
            .to_string_lossy()
            .trim()
            .parse()
            .expect("FAKE_HC_GET_SLEEP_MS 是整数");
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
    let reply = match args.first().map(String::as_str) {
        // PLAN §4.37：crew 按第一行 `hc <版本>` 认 herdr-core。
        Some("--version" | "-V") => format!(
            "hc {}",
            non_empty("FAKE_HC_VERSION")
                .map(|v| v.to_string_lossy().into_owned())
                .unwrap_or_else(|| "0.1.21".to_owned())
        ),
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
        Some("ls") if shells => non_empty("FAKE_HC_LS_SHELL_FILE")
            .and_then(|f| std::fs::read_to_string(f).ok())
            .or_else(|| {
                non_empty("FAKE_HC_LS_SHELL_REPLY").map(|r| r.to_string_lossy().into_owned())
            })
            .unwrap_or_else(|| "{\"terminals\":[]}".to_owned()),
        Some("ls") if claimed => non_empty("FAKE_HC_LS_CLAIMED_REPLY")
            .map(|r| r.to_string_lossy().into_owned())
            .unwrap_or_else(|| "{\"terminals\":[]}".to_owned()),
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
        Some("get") if non_empty("FAKE_HC_GET_REPLY").is_some() => non_empty("FAKE_HC_GET_REPLY")
            .map(|r| r.to_string_lossy().into_owned())
            .unwrap(),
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
        Some("read") => {
            if let Some(error) = non_empty("FAKE_HC_READ_ERROR") {
                json_error(&error.to_string_lossy());
            }
            non_empty("FAKE_HC_READ_REPLY")
                .map(|r| r.to_string_lossy().into_owned())
                .unwrap_or_else(|| {
                    serde_json::json!({
                        "complete": true,
                        "how": "screen",
                        "text": "$ fake screen\r\n",
                    })
                    .to_string()
                })
        }
        Some("kill") => {
            if let Some(error) = non_empty("FAKE_HC_KILL_ERROR") {
                json_error(&error.to_string_lossy());
            }
            let addr = args.get(1).map(String::as_str).unwrap_or("");
            serde_json::json!({"address": addr, "state": "finished", "reason": "killed"})
                .to_string()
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

/// `hc connect`：先一行 `hello`，之后看它要不要 framed 模式。
fn connect(record: &mut Vec<u8>) {
    let stdin = std::io::stdin();
    let mut input = std::io::BufReader::new(stdin.lock());
    let mut out = std::io::stdout().lock();
    let mut line = String::new();
    if input.read_line(&mut line).expect("读 stdin") == 0 {
        return;
    }
    record.extend_from_slice(line.trim_end().as_bytes());
    record.push(0);
    let hello: serde_json::Value = serde_json::from_str(&line).expect("请求是 JSON");
    if hangs_on("hello") {
        hang_until_eof(&mut input);
    }
    // hello 的 result：默认照 hc 0.1.21 的样子（代数、方法、特性，crew 会核对）；
    // FAKE_HC_HELLO_REPLY 换成别的（模拟太旧、太新的 hc）。
    let result: serde_json::Value = non_empty("FAKE_HC_HELLO_REPLY")
        .map(|r| serde_json::from_str(&r.to_string_lossy()).expect("FAKE_HC_HELLO_REPLY 是 JSON"))
        .unwrap_or_else(|| {
            serde_json::json!({
                "generation": 1,
                "version": "0.1.21",
                "framed": hello["params"]["framed"].as_bool().unwrap_or(false),
                "methods": ["hello", "terminal.run", "terminal.list", "terminal.get", "terminal.kill",
                            "terminal.label", "terminal.read", "terminal.attach", "events.subscribe"],
                "features": ["framed", "attach", "events", "status", "shell", "resize_notifications",
                             "automatic_input"],
            })
        });
    let reply = serde_json::json!({"jsonrpc": "2.0", "id": hello["id"], "result": result});
    writeln!(out, "{reply}").expect("写 stdout");
    out.flush().expect("写 stdout");
    if hello["params"]["framed"].as_bool().unwrap_or(false) {
        connect_framed(record, &mut input, &mut out);
    } else {
        connect_lines(record, &mut input, &mut out);
    }
}

/// 行模式：一行一个请求，一行一个回复。
fn connect_lines(record: &mut Vec<u8>, input: &mut impl BufRead, out: &mut impl Write) {
    for line in input.lines() {
        let line = line.expect("读 stdin");
        record.extend_from_slice(line.as_bytes());
        record.push(0);
        let req: serde_json::Value = serde_json::from_str(&line).expect("请求是 JSON");
        let id = req["id"].clone();
        let reply = match req["method"].as_str() {
            Some("terminal.run") if hangs_on("run") => hang_until_eof(input),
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

/// framed 模式：`[channel u32 LE][kind u8][len u32 LE][payload]`。
///
/// 记日志时把控制帧的 JSON 原文记下来（测试要断言 attach 的参数），其他帧记成
/// `kind=<n> channel=<c> len=<len>`，这样 CREDIT 往返也能断言。
fn connect_framed(record: &mut Vec<u8>, input: &mut impl Read, out: &mut impl Write) {
    /// 终端数据的通道；attach 回复里报给客户端的就是它。
    const CHANNEL: u32 = 1;
    const KIND_DATA: u8 = 0;
    const KIND_CREDIT: u8 = 1;
    const KIND_CLOSE: u8 = 2;
    const KIND_RESIZE: u8 = 3;
    const KIND_FACTS: u8 = 5;

    let mut queued: Option<Vec<u8>> =
        non_empty("FAKE_HC_SCREEN2").map(|v| v.to_string_lossy().into_owned().into_bytes());
    loop {
        let Some((channel, kind, payload)) = read_frame(input) else {
            return;
        };
        match (channel, kind) {
            (0, KIND_DATA) => {
                let text = String::from_utf8_lossy(&payload).into_owned();
                record.extend_from_slice(text.as_bytes());
                record.push(0);
                let req: serde_json::Value = serde_json::from_str(&text).expect("请求是 JSON");
                if req["method"].as_str() == Some("terminal.attach") && hangs_on("attach") {
                    hang_until_eof(input);
                }
                if req["method"].as_str() != Some("terminal.attach") {
                    let reply =
                        serde_json::json!({"jsonrpc": "2.0", "id": req["id"], "result": {}});
                    write_frame(out, 0, KIND_DATA, reply.to_string().as_bytes());
                    continue;
                }
                if let Some(error) = non_empty("FAKE_HC_ATTACH_ERROR") {
                    let error: serde_json::Value = serde_json::from_str(&error.to_string_lossy())
                        .expect("FAKE_HC_ATTACH_ERROR 是 JSON");
                    let reply =
                        serde_json::json!({"jsonrpc": "2.0", "id": req["id"], "error": error});
                    write_frame(out, 0, KIND_DATA, reply.to_string().as_bytes());
                    continue;
                }
                // 非 observe 的 viewer 拿到的是它要的尺寸；observe 只能看终端自己的尺寸。
                let params = &req["params"];
                let (cols, rows) = if params["observe"] == false {
                    (params["cols"].clone(), params["rows"].clone())
                } else {
                    (serde_json::json!(80), serde_json::json!(24))
                };
                let reply = serde_json::json!({
                    "jsonrpc": "2.0",
                    "id": req["id"],
                    "result": { "channel": CHANNEL, "terminal": { "cols": cols, "rows": rows } },
                });
                write_frame(out, 0, KIND_DATA, reply.to_string().as_bytes());
                if let Some(screen) = non_empty("FAKE_HC_SCREEN") {
                    write_frame(out, CHANNEL, KIND_DATA, screen.to_string_lossy().as_bytes());
                }
                // 终端结束：真实 hc 在通道上发 CLOSE 帧（PLAN §4.26 V2-be）。
                if non_empty("FAKE_HC_CLOSE").is_some() {
                    // FAKE_HC_CLOSE_PAYLOAD：CLOSE 帧的 payload（真实 hc 是 `{"exit_code","finished_ms",
                    // "reason","signal"}`）；不设时是空的（读不出来，crew 退回 `hc get`）。
                    let payload = non_empty("FAKE_HC_CLOSE_PAYLOAD")
                        .map(|p| p.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    write_frame(out, CHANNEL, KIND_CLOSE, payload.as_bytes());
                    let _ = out.flush();
                }
                // 只死掉 `hc connect`、不发 CLOSE 帧：用来区分「终端结束」与「连接断了」。
                if non_empty("FAKE_HC_EOF_AFTER_SCREEN").is_some() {
                    return;
                }
            }
            (CHANNEL, KIND_CREDIT) => {
                let note = format!("credit len={}", payload.len());
                record.extend_from_slice(note.as_bytes());
                record.push(0);
                if let Some(next) = queued.take() {
                    write_frame(out, CHANNEL, KIND_DATA, &next);
                }
            }
            (CHANNEL, KIND_RESIZE) => {
                let mut whole = Vec::with_capacity(9 + payload.len());
                whole.extend_from_slice(&channel.to_le_bytes());
                whole.push(kind);
                whole.extend_from_slice(&(payload.len() as u32).to_le_bytes());
                whole.extend_from_slice(&payload);
                let hex: String = whole.iter().map(|byte| format!("{byte:02x}")).collect();
                let note = format!("resize {hex}");
                record.extend_from_slice(note.as_bytes());
                record.push(0);
                write_frame(out, CHANNEL, KIND_DATA, format!("{note}\r\n").as_bytes());
            }
            (CHANNEL, KIND_FACTS) => {
                // viewer 的配色与格子尺寸（PLAN §4.23 第 8a 条）：payload 原文（JSON）记下来并回显。
                let note = format!("facts {}", String::from_utf8_lossy(&payload));
                record.extend_from_slice(note.as_bytes());
                record.push(0);
                write_frame(out, CHANNEL, KIND_DATA, format!("{note}\r\n").as_bytes());
            }
            (CHANNEL, KIND_DATA) if payload == b"fake-hc:exit" => std::process::exit(0),
            (CHANNEL, KIND_DATA) => {
                // 网页里敲的字：按十六进制记下，测试断言完整字节。
                let hex: String = payload.iter().map(|byte| format!("{byte:02x}")).collect();
                let note = format!("input {hex}");
                record.extend_from_slice(note.as_bytes());
                record.push(0);
                write_frame(out, CHANNEL, KIND_DATA, format!("{note}\r\n").as_bytes());
            }
            (CHANNEL, KIND_CLOSE) => {
                record.extend_from_slice(b"close\0");
                return;
            }
            _ => {}
        }
    }
}

/// 读一帧；EOF 回 `None`。
fn read_frame(input: &mut impl Read) -> Option<(u32, u8, Vec<u8>)> {
    let mut header = [0_u8; 9];
    input.read_exact(&mut header).ok()?;
    let channel = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
    let kind = header[4];
    let len = u32::from_le_bytes([header[5], header[6], header[7], header[8]]) as usize;
    let mut payload = vec![0_u8; len];
    input.read_exact(&mut payload).ok()?;
    Some((channel, kind, payload))
}

fn write_frame(out: &mut impl Write, channel: u32, kind: u8, payload: &[u8]) {
    out.write_all(&channel.to_le_bytes())
        .and_then(|()| out.write_all(&[kind]))
        .and_then(|()| out.write_all(&(payload.len() as u32).to_le_bytes()))
        .and_then(|()| out.write_all(payload))
        .and_then(|()| out.flush())
        .expect("写 stdout");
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

/// 照真实 hc 打出 `{"error":<error>}` 并 exit 3：hc 0.1.21 写 stderr（默认），更早的写 stdout
/// （`FAKE_HC_ERROR_STREAM=stdout`）。
fn json_error(error: &str) -> ! {
    let line = format!("{{\"error\":{error}}}");
    if non_empty("FAKE_HC_ERROR_STREAM").is_some_and(|stream| stream == "stdout") {
        println!("{line}");
    } else {
        eprintln!("{line}");
    }
    std::process::exit(3);
}

/// `FAKE_HC_HANG_ON` 是不是这个键（connect 里的 `hello`、`attach`、`run`）。
fn hangs_on(key: &str) -> bool {
    non_empty("FAKE_HC_HANG_ON").is_some_and(|value| value == key)
}

/// 模拟 core 不应答：睡 600 秒、不输出。调用方的期限到了会杀掉这个进程。设了 `FAKE_HC_LOG` 时先把
/// 自己的 pid 写到 `<FAKE_HC_LOG>.hang.pid`，测试据此确认进程确实被结束了。
fn hang_forever() -> ! {
    if let Some(log) = non_empty("FAKE_HC_LOG") {
        let mut path = log;
        path.push(".hang.pid");
        let _ = std::fs::write(path, std::process::id().to_string());
    }
    std::thread::sleep(std::time::Duration::from_secs(600));
    std::process::exit(0);
}

/// connect 模式里的挂起：不回复，读 stdin 直到 EOF 再退出。和真实 `hc connect` 一样，调用方（或它的
/// 父进程）没了、stdin 关了它就跟着走，测试提前结束时不留 600 秒的睡眠进程。也写 pid 文件（见
/// [`hang_forever`]）。
fn hang_until_eof(input: &mut impl Read) -> ! {
    if let Some(log) = non_empty("FAKE_HC_LOG") {
        let mut path = log;
        path.push(".hang.pid");
        let _ = std::fs::write(path, std::process::id().to_string());
    }
    let mut sink = Vec::new();
    let _ = input.read_to_end(&mut sink);
    std::process::exit(0);
}

/// `hc events` 的替身（见文件头）。
fn events(args: &[OsString]) -> ! {
    if let Some(path) = non_empty("FAKE_HC_EVENTS_LOG") {
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .expect("FAKE_HC_EVENTS_LOG 可写");
        let argv: Vec<String> = args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        writeln!(file, "{}", argv.join(" ")).expect("写 FAKE_HC_EVENTS_LOG");
    }
    let mut out = std::io::stdout().lock();
    let mut emit = |line: &str| {
        if writeln!(out, "{line}").and_then(|()| out.flush()).is_err() {
            std::process::exit(0);
        }
    };
    match non_empty("FAKE_HC_EVENTS_FILE") {
        Some(path) => {
            let script = std::fs::read_to_string(path).expect("读 FAKE_HC_EVENTS_FILE");
            for line in script.lines().filter(|l| !l.trim().is_empty()) {
                let pause = serde_json::from_str::<serde_json::Value>(line)
                    .ok()
                    .and_then(|v| v.get("sleep_ms").and_then(serde_json::Value::as_u64));
                match pause {
                    Some(ms) => std::thread::sleep(std::time::Duration::from_millis(ms)),
                    None => emit(line),
                }
            }
        }
        None => emit(r#"{"channel":null,"seq":0,"terminals":[]}"#),
    }
    if non_empty("FAKE_HC_EVENTS_EXIT").is_some() {
        std::process::exit(0);
    }
    loop {
        std::thread::sleep(std::time::Duration::from_secs(1));
        emit(r#"{"jsonrpc":"2.0","method":"heartbeat","params":{"seq":0}}"#);
    }
}
