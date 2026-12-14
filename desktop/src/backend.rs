//! The shell's side of `crew serve --stdio` (PLAN §4.31): carries the page's
//! `/api/*` requests and terminal streams to serve and back. It only moves
//! bytes: it never reads the JSON it carries, knows no staff or memory, and
//! never calls hc (DESIGN 15, as amended 2026-12-03).
//!
//! One reader thread owns serve's stdout and routes frames by channel: a
//! request id to the waiting `api` call, a stream id to that terminal's
//! [`Sink`]. Writes to serve's stdin go through one writer thread, so a
//! caller never blocks on the pipe. Terminal output is batched by draining:
//! after the first frame, every frame already read from the pipe joins the
//! batch (up to [`BATCH_LIMIT`]), and the batch goes out as soon as the pipe
//! has nothing more buffered — no timer, so a keystroke echo is not held
//! back and a flood of output turns into large messages. Events serve
//! pushes on its own (PLAN §4.35) go to the [`EventSink`] as text.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::wire::{self, Frame};

/// The api level this shell speaks; serve's hello must say exactly this
/// (PLAN §4.31.3). `arch_tests::desktop_expects_the_served_api_level` in the
/// main crate checks it against `crew::serve::API_LEVEL`.
pub const EXPECTED_API: u32 = 9;

/// Largest terminal batch sent to the page in one message.
pub const BATCH_LIMIT: usize = 64 * 1024;

/// Request bodies over this are refused here, as serve would (256 KiB).
pub const MAX_BODY: usize = 256 * 1024;

/// How long an `api` call waits for serve's reply. serve bounds its own hc
/// calls; this only catches a serve that stopped answering.
pub const REPLY_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Build {
    #[serde(default)]
    pub version: String,
    pub commit: String,
}

/// serve's hello frame.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub api: u32,
    pub build: Build,
}

/// What `api` returns to the page: serve's reply, or one the shell made up
/// in the same shape (PLAN §4.31.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiReply {
    pub status: u16,
    pub etag: Option<String>,
    pub content_type: String,
    pub body: String,
}

impl ApiReply {
    /// A reply the shell makes up: `{"error", "hint"}` plus `extra` fields.
    pub fn made_up(status: u16, error: &str, hint: &str, extra: Value) -> ApiReply {
        let mut body = json!({ "error": error, "hint": hint });
        if let (Some(body), Some(extra)) = (body.as_object_mut(), extra.as_object()) {
            body.extend(extra.clone());
        }
        ApiReply {
            status,
            etag: None,
            content_type: "application/json; charset=utf-8".to_string(),
            body: body.to_string(),
        }
    }

    /// The backend is starting again or is gone: the page retries later.
    pub fn unavailable(state: &str) -> ApiReply {
        let hint = match state {
            "restarting" => "crew serve is starting again; retry in a moment",
            _ => "crew serve has stopped; pick a run location in the chooser and press Start",
        };
        ApiReply::made_up(
            503,
            "the crew backend is not available",
            hint,
            json!({ "backend": state }),
        )
    }
}

/// Where one terminal stream's output and events go (the page's two
/// channels; a fake in the tests).
pub trait Sink: Send + Sync {
    fn data(&self, bytes: Vec<u8>);
    fn event(&self, event: Value);
}

#[derive(Deserialize)]
struct ServeReply {
    status: u16,
    content_type: String,
    #[serde(default)]
    etag: Option<String>,
    body: String,
}

/// Where serve's pushed events go (PLAN §4.35.6): the `serve-event` window
/// event in the app, a fake in the tests. `payload` is the frame's text as
/// serve wrote it; the shell does not parse it, so a new `topic` needs no
/// shell change.
pub trait EventSink: Send + Sync {
    fn event(&self, payload: String);
}

/// A connection to one running `crew serve --stdio`.
pub struct Backend {
    tx: Mutex<Option<Sender<Vec<u8>>>>,
    pending: Mutex<HashMap<u32, Sender<ApiReply>>>,
    streams: Mutex<HashMap<u32, Arc<dyn Sink>>>,
    events: Arc<dyn EventSink>,
    next_request: AtomicU32,
    next_stream: AtomicU32,
    alive: AtomicBool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Backend {
    /// Takes serve's stdin and stdout: reads the preamble and the hello frame
    /// (within `timeout`), then starts the reader and writer threads; pushed
    /// events go to `events`. Returns the backend, the hello and the lines
    /// skipped before it.
    pub fn connect(
        stdin: impl Write + Send + 'static,
        stdout: impl Read + Send + 'static,
        timeout: Duration,
        events: Arc<dyn EventSink>,
    ) -> Result<(Arc<Backend>, Hello, Vec<String>), String> {
        let backend = Arc::new(Backend {
            tx: Mutex::new(None),
            pending: Mutex::new(HashMap::new()),
            streams: Mutex::new(HashMap::new()),
            events,
            next_request: AtomicU32::new(1),
            next_stream: AtomicU32::new(1),
            alive: AtomicBool::new(true),
        });
        let (hello_tx, hello_rx) = mpsc::channel();
        let reader = Arc::clone(&backend);
        thread::spawn(move || {
            let mut input = BufReader::new(stdout);
            let greeted = wire::skip_preamble(&mut input)
                .map_err(|e| e.to_string())
                .and_then(|skipped| read_hello(&mut input).map(|hello| (hello, skipped)));
            let ok = greeted.is_ok();
            if hello_tx.send(greeted).is_err() || !ok {
                reader.die();
                return;
            }
            reader.read_loop(&mut input);
        });
        let (hello, skipped) = match hello_rx.recv_timeout(timeout) {
            Ok(Ok(greeted)) => greeted,
            Ok(Err(e)) => return Err(e),
            Err(_) => {
                return Err(format!(
                    "no hello from crew serve within {} seconds",
                    timeout.as_secs()
                ));
            }
        };
        let (tx, rx) = mpsc::channel::<Vec<u8>>();
        let mut stdin = stdin;
        let writer = Arc::clone(&backend);
        thread::spawn(move || {
            for bytes in rx {
                if stdin
                    .write_all(&bytes)
                    .and_then(|()| stdin.flush())
                    .is_err()
                {
                    writer.die();
                    return;
                }
            }
            // The queue closed (`hang_up`): dropping stdin tells serve to stop.
        });
        *lock(&backend.tx) = Some(tx);
        Ok((backend, hello, skipped))
    }

    fn send(&self, channel: u32, kind: u8, payload: &[u8]) -> bool {
        lock(&self.tx)
            .as_ref()
            .is_some_and(|tx| tx.send(wire::encode(channel, kind, payload)).is_ok())
    }

    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    /// Carries one `/api/*` request; blocks until serve replies.
    pub fn api(
        &self,
        method: &str,
        path: &str,
        body: Option<String>,
        if_match: Option<String>,
    ) -> ApiReply {
        if let Some(reply) = refuse(method, path, body.as_deref()) {
            return reply;
        }
        if !self.is_alive() {
            return ApiReply::unavailable("restarting");
        }
        let id = self.next_request.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        lock(&self.pending).insert(id, tx);
        let mut request = json!({ "method": method, "path": path });
        if let Some(body) = body {
            request["body"] = json!(body);
        }
        if let Some(if_match) = if_match {
            request["if_match"] = json!(if_match);
        }
        if !self.send(id, wire::REQUEST, request.to_string().as_bytes()) {
            lock(&self.pending).remove(&id);
            return ApiReply::unavailable("restarting");
        }
        match rx.recv_timeout(REPLY_TIMEOUT) {
            Ok(reply) => reply,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                lock(&self.pending).remove(&id);
                ApiReply::made_up(
                    504,
                    "crew serve did not answer in time",
                    "retry; if it keeps happening, quit crew from the tray and open it again",
                    json!({}),
                )
            }
            // The reader dropped every waiter: serve went away.
            Err(mpsc::RecvTimeoutError::Disconnected) => ApiReply::unavailable("restarting"),
        }
    }

    /// Opens a terminal stream at `path` (the old WebSocket path). Returns
    /// its id; whether it opened arrives at `sink` as an event.
    pub fn term_open(&self, path: &str, sink: Arc<dyn Sink>) -> u32 {
        let id = self.next_stream.fetch_add(1, Ordering::Relaxed);
        if !self.is_alive() {
            sink.event(closed_event(1012, "backend-restarted"));
            return id;
        }
        lock(&self.streams).insert(id, sink);
        self.send(
            id,
            wire::TERM_OPEN,
            json!({ "path": path }).to_string().as_bytes(),
        );
        id
    }

    pub fn term_input(&self, id: u32, bytes: &[u8]) {
        if self.has_stream(id) {
            self.send(id, wire::TERM_DATA, bytes);
        }
    }

    pub fn term_text(&self, id: u32, text: &str) {
        if self.has_stream(id) {
            self.send(id, wire::TERM_TEXT, text.as_bytes());
        }
    }

    pub fn term_ack(&self, id: u32, bytes: u32) {
        if self.has_stream(id) {
            self.send(id, wire::TERM_CREDIT, &bytes.to_le_bytes());
        }
    }

    /// Closes a stream. Unknown or already closed ids are fine: the page
    /// closes every stream it opened, including ones serve already ended.
    pub fn term_close(&self, id: u32) {
        if lock(&self.streams).remove(&id).is_some() {
            self.send(id, wire::TERM_CLOSE, b"");
        }
    }

    /// Closes every stream without telling the page (its window is gone).
    pub fn close_all_streams(&self) {
        let ids: Vec<u32> = lock(&self.streams).drain().map(|(id, _)| id).collect();
        for id in ids {
            self.send(id, wire::TERM_CLOSE, b"");
        }
    }

    /// Tells every open stream that serve is going away (`reason` is
    /// `backend-restarted` or `backend-stopped`) and forgets them.
    pub fn end_streams(&self, reason: &str) {
        let sinks: Vec<Arc<dyn Sink>> = lock(&self.streams).drain().map(|(_, s)| s).collect();
        for sink in sinks {
            sink.event(closed_event(1012, reason));
        }
    }

    /// Closes serve's stdin, which makes serve finish and exit.
    pub fn hang_up(&self) {
        lock(&self.tx).take();
    }

    fn has_stream(&self, id: u32) -> bool {
        lock(&self.streams).contains_key(&id)
    }

    /// serve is gone: every waiting request gets its answer now.
    fn die(&self) {
        self.alive.store(false, Ordering::SeqCst);
        lock(&self.pending).clear();
    }

    fn read_loop<R: Read>(&self, input: &mut BufReader<R>) {
        let mut batches: HashMap<u32, Vec<u8>> = HashMap::new();
        loop {
            let frame = match wire::read_frame(input) {
                Ok(Some(frame)) => frame,
                Ok(None) => break,
                Err(e) => {
                    eprintln!("crew-desktop: the crew serve frame stream broke: {e}");
                    break;
                }
            };
            self.route(frame, &mut batches);
            if input.buffer().is_empty() {
                self.flush(&mut batches);
            }
        }
        self.flush(&mut batches);
        self.die();
    }

    fn route(&self, frame: Frame, batches: &mut HashMap<u32, Vec<u8>>) {
        let id = frame.channel;
        match frame.kind {
            wire::RESPONSE => {
                let reply = serde_json::from_slice::<ServeReply>(&frame.payload)
                    .map(|r| ApiReply {
                        status: r.status,
                        etag: r.etag,
                        content_type: r.content_type,
                        body: r.body,
                    })
                    .unwrap_or_else(|e| {
                        ApiReply::made_up(
                            502,
                            &format!("crew serve sent a reply the shell cannot read: {e}"),
                            "check that the crew in this run location matches the app version",
                            json!({}),
                        )
                    });
                if let Some(waiter) = lock(&self.pending).remove(&id) {
                    let _ = waiter.send(reply);
                }
            }
            wire::TERM_DATA => {
                let batch = batches.entry(id).or_default();
                batch.extend_from_slice(&frame.payload);
                if batch.len() >= BATCH_LIMIT {
                    let bytes = std::mem::take(batch);
                    self.deliver(id, bytes);
                }
            }
            wire::TERM_TEXT => {
                let size: Value = serde_json::from_slice(&frame.payload).unwrap_or(Value::Null);
                if let (Some(cols), Some(rows)) = (size["cols"].as_u64(), size["rows"].as_u64())
                    && let Some(sink) = self.sink(id)
                {
                    sink.event(json!({ "type": "size", "cols": cols, "rows": rows }));
                }
            }
            wire::TERM_CLOSE | wire::TERM_ERROR => {
                // Output read before the close goes first.
                if let Some(bytes) = batches.remove(&id).filter(|b| !b.is_empty()) {
                    self.deliver(id, bytes);
                }
                let sink = lock(&self.streams).remove(&id);
                let body: Value = serde_json::from_slice(&frame.payload).unwrap_or(Value::Null);
                let event = if frame.kind == wire::TERM_CLOSE {
                    json!({ "type": "closed", "code": body["code"], "reason": body["reason"] })
                } else {
                    json!({ "type": "error", "status": body["status"], "error": body["error"], "hint": body["hint"] })
                };
                if let Some(sink) = sink {
                    sink.event(event);
                }
            }
            wire::EVENT => match String::from_utf8(frame.payload) {
                Ok(payload) => self.events.event(payload),
                Err(_) => {
                    eprintln!("crew-desktop: ignored an event from crew serve that is not UTF-8")
                }
            },
            other => {
                eprintln!("crew-desktop: ignored a frame of kind {other:#04x} from crew serve")
            }
        }
    }

    fn flush(&self, batches: &mut HashMap<u32, Vec<u8>>) {
        for (id, bytes) in batches.drain() {
            if !bytes.is_empty() {
                self.deliver(id, bytes);
            }
        }
    }

    fn deliver(&self, id: u32, bytes: Vec<u8>) {
        if let Some(sink) = self.sink(id) {
            sink.data(bytes);
        }
    }

    fn sink(&self, id: u32) -> Option<Arc<dyn Sink>> {
        lock(&self.streams).get(&id).cloned()
    }
}

fn closed_event(code: u16, reason: &str) -> Value {
    json!({ "type": "closed", "code": code, "reason": reason })
}

fn read_hello<R: BufRead>(input: &mut R) -> Result<Hello, String> {
    let frame = wire::read_frame(input)
        .map_err(|e| format!("cannot read the hello frame from crew serve: {e}"))?
        .ok_or_else(|| "crew serve ended its output before the hello frame".to_string())?;
    if frame.kind != wire::HELLO {
        return Err(format!(
            "the first frame from crew serve is {:#04x}, not hello",
            frame.kind
        ));
    }
    serde_json::from_slice(&frame.payload)
        .map_err(|e| format!("crew serve sent a hello the shell cannot read: {e}"))
}

/// The request checks the shell makes before anything reaches serve: the
/// page may only reach `/api/*`, with the four methods, and bodies up to
/// [`MAX_BODY`].
fn refuse(method: &str, path: &str, body: Option<&str>) -> Option<ApiReply> {
    if !matches!(method, "GET" | "POST" | "PUT" | "DELETE") {
        return Some(ApiReply::made_up(
            400,
            &format!("the method {method:?} is not carried to crew serve"),
            "use GET, POST, PUT or DELETE",
            json!({}),
        ));
    }
    if !path.starts_with("/api/") || path.chars().any(char::is_control) {
        return Some(ApiReply::made_up(
            400,
            "only /api/ paths are carried to crew serve",
            "call api with a path such as /api/staff",
            json!({}),
        ));
    }
    if body.is_some_and(|b| b.len() > MAX_BODY) {
        return Some(ApiReply::made_up(
            413,
            "request body is over 256 KiB",
            "shorten the content; PROFILE.md has a smaller character limit",
            json!({}),
        ));
    }
    None
}

#[cfg(test)]
mod tests;
