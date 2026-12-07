//! `crew serve --stdio`：桌面外壳经子进程的 stdin / stdout 与 serve 通信（PLAN §4.31.2，ADR 0003）。
//!
//! 不开端口、不用 token：管道只有父进程（外壳）持有，拿到管道就等于鉴权，所以这里不过
//! [`guard`](super::guard)。WSL 里的 serve 经 `wsl.exe` 的 stdio 中继到达外壳，不依赖 WSL2 的
//! localhost 转发。
//!
//! 先写一行 [`frame::MAGIC`]，然后只写帧（布局同 hc connect：`channel u32 LE`、`kind u8`、
//! `len u32 LE`、payload）。请求照 §4.27 分发：读请求进读池、写请求进唯一的写线程，路由与
//! HTTP 是同一个 [`App::dispatch`]。终端流每条一个线程，输出写成 `TERM_DATA`；serve 不替页面给
//! hc 记 CREDIT，只转发外壳的 `TERM_CREDIT`，背压从页面一路传到 hc。没有 ping 与看门狗：外壳死了
//! stdin 就 EOF，serve 收尾退出。员工数据变了由 serve 主动发 `EVENT` 帧（PLAN §4.35）。

pub mod frame;

use super::body::Req;
use super::dispatch::{self, Pool};
use super::reply::Reply;
use super::term::{self, Opened};
use super::{App, STOP_GRACE, split_url};
use crate::hc;
use crate::infra::home::CrewHome;
use crate::infra::project::Project;
use frame::{Frame, Kind};
use serde::Deserialize;
use serde_json::json;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

/// 写 stdout 的唯一出口：帧排进队列，由一条写线程按顺序写出。调用方从不阻塞在管道上；
/// 外壳不读了（死了）时，阻塞的只有写线程，stdin 那头随后 EOF。
#[derive(Clone)]
struct Out {
    tx: Sender<Vec<u8>>,
}

impl Out {
    fn start(mut output: impl Write + Send + 'static) -> (Out, thread::JoinHandle<()>) {
        let (tx, rx) = mpsc::channel::<Vec<u8>>();
        let writer = thread::spawn(move || {
            for bytes in rx {
                if output
                    .write_all(&bytes)
                    .and_then(|()| output.flush())
                    .is_err()
                {
                    // 外壳那头关了：再写也没人收，丢掉剩下的帧。stdin 会随之 EOF。
                    return;
                }
            }
        });
        (Out { tx }, writer)
    }

    fn send(&self, channel: u32, kind: Kind, payload: &[u8]) {
        let _ = self.tx.send(frame::encode(channel, kind, payload));
    }

    fn json(&self, channel: u32, kind: Kind, value: &serde_json::Value) {
        self.send(channel, kind, value.to_string().as_bytes());
    }

    fn raw(&self, bytes: Vec<u8>) {
        let _ = self.tx.send(bytes);
    }
}

/// `REQUEST` 的 payload。
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RequestBody {
    method: String,
    path: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    if_match: Option<String>,
}

/// `TERM_OPEN` 的 payload。
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OpenBody {
    path: String,
}

/// 排进线程池的一个请求（拥有自己的数据，跨线程）。
struct Job {
    id: u32,
    method: tiny_http::Method,
    url: String,
    if_match: Option<String>,
    body: Vec<u8>,
}

/// 一条终端流的写端：stdin 读线程转尺寸、键入、CREDIT；`TERM_CLOSE` 或 serve 退出时丢掉
/// （`Drop` 发 CLOSE 并结束 `hc connect`）。
type Writer = Arc<Mutex<Option<hc::TermWriter>>>;

#[derive(Default)]
struct Streams {
    open: Mutex<HashMap<u32, Writer>>,
}

impl Streams {
    fn insert(&self, id: u32, writer: Writer) {
        self.lock().insert(id, writer);
    }

    fn get(&self, id: u32) -> Option<Writer> {
        self.lock().get(&id).cloned()
    }

    fn remove(&self, id: u32) -> Option<Writer> {
        self.lock().remove(&id)
    }

    fn drain(&self) -> Vec<Writer> {
        self.lock().drain().map(|(_, w)| w).collect()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<u32, Writer>> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// 写端在锁外丢：`Drop` 要等 `hc connect` 退出，最多半秒，不能拖住 stdin 读线程。
fn drop_writer(writer: Writer) {
    let taken = writer.lock().unwrap_or_else(PoisonError::into_inner).take();
    if taken.is_some() {
        thread::spawn(move || drop(taken));
    }
}

/// 前台跑到 stdin EOF（或读坏）为止；之后不再收新请求，等在途的做完，超过 [`STOP_GRACE`]
/// 就直接退出进程（与 `--exit-on-stdin-close` 相同的收尾）。
pub fn run(
    home: CrewHome,
    project: Project,
    input: impl Read,
    output: impl Write + Send + 'static,
) {
    let app = Arc::new(App::new(home, project));
    let (out, writer_thread) = Out::start(output);
    // 写 HELLO 之前订阅：页面收到 hello 之后发出的第一次请求之后的任何变化都有事件（§4.35.5）。
    let forwarder = forward_events(app.events.subscribe(), out.clone());
    let mut hello = frame::MAGIC.to_vec();
    hello.extend(frame::encode(
        0,
        Kind::Hello,
        json!({ "api": super::API_LEVEL, "build": super::build_info() })
            .to_string()
            .as_bytes(),
    ));
    out.raw(hello);

    let respond = {
        let app = Arc::clone(&app);
        let out = out.clone();
        move |job: Job| {
            let reply = handle(&app, &job);
            out.json(job.id, Kind::Response, &response_json(&reply));
        }
    };
    let reads = {
        let respond = respond.clone();
        Pool::new(
            dispatch::READ_WORKERS,
            dispatch::READ_QUEUE,
            "crew-read",
            respond,
        )
    };
    let writes = Pool::new(1, dispatch::WRITE_QUEUE, "crew-write", respond);
    let streams = Arc::new(Streams::default());

    let reason = serve_frames(input, &out, &reads, &writes, &streams);
    let line = format!("crew: {reason}, stopping the server\n");
    let _ = std::io::stderr().write_all(line.as_bytes());
    // 兜底：在途的请求或 hc 卡住时，宽限期一到就退出进程，不让父进程死后留下 serve。
    thread::spawn(|| {
        thread::sleep(STOP_GRACE);
        let _ = writeln!(
            std::io::stderr(),
            "crew: requests in flight did not finish within {} seconds, exiting",
            STOP_GRACE.as_secs()
        );
        std::process::exit(0);
    });
    for writer in streams.drain() {
        drop_writer(writer);
    }
    reads.finish();
    writes.finish();
    // 丢掉订阅，转发线程随之退出并放开它那份 `Out`，写线程才能收完。
    app.events.close();
    if let Some(forwarder) = forwarder {
        let _ = forwarder.join();
    }
    drop(out);
    let _ = writer_thread.join();
}

/// 一条转发线程：事件写成 channel 0 的 `EVENT` 帧，经同一个 `Out` 队列，不碰 stdin 读循环。
fn forward_events(events: mpsc::Receiver<String>, out: Out) -> Option<thread::JoinHandle<()>> {
    let spawned = thread::Builder::new()
        .name("crew-events".to_owned())
        .spawn(move || {
            for payload in events {
                out.send(0, Kind::Event, payload.as_bytes());
            }
        });
    match spawned {
        Ok(handle) => Some(handle),
        Err(e) => {
            eprintln!(
                "crew: cannot start the event forwarding thread ({e}); the app's staff list will not follow outside changes"
            );
            None
        }
    }
}

/// 读帧直到 EOF；返回停下的原因（写进 stderr）。
fn serve_frames(
    mut input: impl Read,
    out: &Out,
    reads: &Pool<Job>,
    writes: &Pool<Job>,
    streams: &Arc<Streams>,
) -> String {
    loop {
        let frame = match frame::read_frame(&mut input) {
            Ok(Some(frame)) => frame,
            Ok(None) => return "stdin is closed".to_owned(),
            Err(e) => return format!("cannot read a frame from stdin ({e})"),
        };
        match Kind::from_u8(frame.kind) {
            Some(Kind::Request) => request(frame, out, reads, writes),
            Some(Kind::TermOpen) => open(frame, out, streams),
            Some(Kind::TermText) => {
                if let Some(writer) = streams.get(frame.channel) {
                    with_writer(&writer, |w| {
                        if let Some(size) = term::parse_size(&frame.payload) {
                            w.resize(size)
                        } else if let Some(display) = term::parse_display(&frame.payload) {
                            w.facts(&display)
                        } else {
                            Ok(())
                        }
                    });
                }
            }
            Some(Kind::TermData) => {
                let bytes = term::input_bytes(&frame.payload);
                if let Some(writer) = streams.get(frame.channel)
                    && !bytes.is_empty()
                {
                    with_writer(&writer, |w| w.input(&bytes));
                }
            }
            Some(Kind::TermCredit) => {
                if let (Some(writer), Ok(bytes)) = (
                    streams.get(frame.channel),
                    <[u8; 4]>::try_from(frame.payload.as_slice()),
                ) {
                    with_writer(&writer, |w| w.credit(u32::from_le_bytes(bytes)));
                }
            }
            Some(Kind::TermClose) => {
                if let Some(writer) = streams.remove(frame.channel) {
                    drop_writer(writer);
                }
            }
            _ => eprintln!(
                "crew: ignored a stdio frame of kind {:#04x} on channel {}",
                frame.kind, frame.channel
            ),
        }
    }
}

/// 转给 hc 失败（`hc connect` 已经没了）只记一行：读线程随后读到 EOF，照常发 `TERM_CLOSE`。
fn with_writer(writer: &Writer, f: impl FnOnce(&mut hc::TermWriter) -> crate::error::Result<()>) {
    let mut guard = writer.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(w) = guard.as_mut()
        && let Err(e) = f(w)
    {
        eprintln!("crew: {e}");
    }
}

fn request(frame: Frame, out: &Out, reads: &Pool<Job>, writes: &Pool<Job>) {
    let id = frame.channel;
    let parsed = serde_json::from_slice::<RequestBody>(&frame.payload)
        .ok()
        .and_then(|body| {
            let method = body.method.parse::<tiny_http::Method>().ok()?;
            Some((method, body))
        });
    let Some((method, body)) = parsed else {
        let reply = Reply::error(
            400,
            "the stdio request is not {\"method\",\"path\",\"body\"?,\"if_match\"?}",
            "this is a bug in the desktop app; see docs/PLAN.md §4.31.2 for the frame format",
        );
        out.json(id, Kind::Response, &response_json(&reply));
        return;
    };
    let write = match method {
        tiny_http::Method::Get => false,
        tiny_http::Method::Post | tiny_http::Method::Put | tiny_http::Method::Delete => true,
        _ => {
            let reply = Reply::error(
                405,
                "unsupported request method",
                "serve accepts only GET, POST, PUT and DELETE; see docs/PLAN.md §4.7 for the endpoints",
            );
            out.json(id, Kind::Response, &response_json(&reply));
            return;
        }
    };
    let job = Job {
        id,
        method,
        url: body.path,
        if_match: body.if_match,
        body: body.body.map(String::into_bytes).unwrap_or_default(),
    };
    let queued = if write {
        writes.submit(job)
    } else {
        reads.submit(job)
    };
    if let Err(job) = queued {
        out.json(job.id, Kind::Response, &response_json(&dispatch::busy()));
    }
}

fn handle(app: &App, job: &Job) -> Reply {
    if job.body.len() > super::guard::MAX_BODY {
        return Reply::error(
            413,
            "request body is over 256 KiB",
            "shorten the content; PROFILE.md has a smaller character limit",
        );
    }
    let (path, query) = split_url(&job.url);
    let req = Req {
        method: job.method.clone(),
        path,
        query,
        if_match: job.if_match.clone(),
        body: &job.body,
    };
    app.dispatch(&req)
}

/// `RESPONSE` 的 payload：状态码、类型、`ETag`（有的话）与正文。正文是 serve 自己生成的
/// JSON 或 Markdown，都是 UTF-8。
fn response_json(reply: &Reply) -> serde_json::Value {
    let mut value = json!({
        "status": reply.status_code(),
        "content_type": reply.content_type(),
        "body": String::from_utf8_lossy(reply.body()),
    });
    if let Some(etag) = reply.header_value("ETag") {
        value["etag"] = json!(etag);
    }
    value
}

fn open(frame: Frame, out: &Out, streams: &Arc<Streams>) {
    let id = frame.channel;
    let target = serde_json::from_slice::<OpenBody>(&frame.payload)
        .ok()
        .and_then(|body| {
            let (path, query) = split_url(&body.path);
            match term::split(path) {
                Some((address, term::Sub::Stream)) => Some((address.to_owned(), query.to_owned())),
                _ => None,
            }
        });
    let Some((address, query)) = target else {
        let error = json!({
            "status": 400,
            "error": "the stdio terminal open is not {\"path\": \"/api/terminals/<address>/ws?…\"}",
            "hint": "this is a bug in the desktop app; see docs/PLAN.md §4.31.2 for the frame format",
        });
        out.json(id, Kind::TermError, &error);
        return;
    };
    let (out, streams) = (out.clone(), Arc::clone(streams));
    // attach 会调 hc（带期限），放到自己的线程里，不拖住 stdin 读线程。
    let spawned = thread::Builder::new()
        .name("crew-term".to_owned())
        .spawn(move || stream(id, &address, &query, &out, &streams));
    if let Err(e) = spawned {
        eprintln!("crew: cannot start the terminal stream thread: {e}");
    }
}

fn stream(id: u32, address: &str, query: &str, out: &Out, streams: &Streams) {
    let attached = match term::open_terminal(address, query) {
        Ok(Opened::Live(attached)) => attached,
        Ok(Opened::Finished(exit_code)) => {
            close(out, id, term::CLOSE_FINISHED, &term::exit_reason(exit_code));
            return;
        }
        Err(reply) => {
            let body: serde_json::Value =
                serde_json::from_slice(reply.body()).unwrap_or_else(|_| json!({}));
            let error = json!({
                "status": reply.status_code(),
                "error": body["error"],
                "hint": body["hint"],
            });
            out.json(id, Kind::TermError, &error);
            return;
        }
    };
    let hc::Attached {
        mut reader,
        writer,
        cols,
        rows,
    } = attached;
    let writer: Writer = Arc::new(Mutex::new(Some(writer)));
    streams.insert(id, Arc::clone(&writer));
    out.json(id, Kind::TermText, &json!({ "cols": cols, "rows": rows }));
    let ended = loop {
        match reader.next_payload() {
            Ok(hc::Payload::Data(bytes)) => out.send(id, Kind::TermData, &bytes),
            Ok(hc::Payload::Closed(ended)) => break Some(ended),
            Ok(hc::Payload::Eof) => break None,
            Err(e) => {
                eprintln!("crew: {e}");
                break None;
            }
        }
    };
    // 先放掉 hc 再告诉外壳：页面收到关闭就可能重开，这时旧的 attach 已经不占终端尺寸了。
    let closed_by_shell = streams.remove(id).is_none();
    drop_writer(writer);
    if closed_by_shell {
        // 外壳已经 `TERM_CLOSE` 过：它不再等这个流的任何帧。
        return;
    }
    let (code, reason) = match ended {
        // 同 WS（§4.26 V2-be）：CLOSE 的 payload 说明程序结束了就用它的退出码，否则问一次 hc。
        Some(ended) => match ended
            .as_ref()
            .and_then(hc::Ended::finished_exit_code)
            .or_else(|| term::finished_exit_code(address))
        {
            Some(exit_code) => (term::CLOSE_FINISHED, term::exit_reason(exit_code)),
            None => (term::CLOSE_NORMAL, String::new()),
        },
        None => (term::CLOSE_NORMAL, String::new()),
    };
    close(out, id, code, &reason);
}

fn close(out: &Out, id: u32, code: u16, reason: &str) {
    out.json(
        id,
        Kind::TermClose,
        &json!({ "code": code, "reason": reason }),
    );
}
