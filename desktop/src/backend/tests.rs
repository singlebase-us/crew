use super::*;
use std::sync::mpsc::Receiver;

/// One end of an in-memory pipe: writes become chunks for the reader.
struct ChanWriter(Sender<Vec<u8>>);

impl Write for ChanWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0
            .send(buf.to_vec())
            .map_err(|_| std::io::Error::from(std::io::ErrorKind::BrokenPipe))?;
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The other end: hands out each chunk whole (as far as it fits), EOF once
/// every writer is gone.
struct ChanReader {
    rx: Receiver<Vec<u8>>,
    left: Vec<u8>,
}

impl Read for ChanReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.left.is_empty() {
            match self.rx.recv() {
                Ok(chunk) => self.left = chunk,
                Err(_) => return Ok(0),
            }
        }
        let n = buf.len().min(self.left.len());
        buf[..n].copy_from_slice(&self.left[..n]);
        self.left.drain(..n);
        Ok(n)
    }
}

fn pipe() -> (ChanWriter, ChanReader) {
    let (tx, rx) = mpsc::channel();
    (
        ChanWriter(tx),
        ChanReader {
            rx,
            left: Vec::new(),
        },
    )
}

#[derive(Default)]
struct Recorded {
    data: Mutex<Vec<Vec<u8>>>,
    events: Mutex<Vec<Value>>,
}

impl Sink for Recorded {
    fn data(&self, bytes: Vec<u8>) {
        lock(&self.data).push(bytes);
    }
    fn event(&self, event: Value) {
        lock(&self.events).push(event);
    }
}

impl Recorded {
    fn wait_events(&self, n: usize) -> Vec<Value> {
        for _ in 0..200 {
            let events = lock(&self.events).clone();
            if events.len() >= n {
                return events;
            }
            thread::sleep(Duration::from_millis(10));
        }
        panic!("fewer than {n} events: {:?}", lock(&self.events));
    }
}

/// A scripted serve: `serve_out` is what the shell reads, `serve_in` what it wrote.
struct FakeServe {
    out: Option<ChanWriter>,
    input: ChanReader,
}

impl FakeServe {
    fn write(&mut self, bytes: &[u8]) {
        self.out.as_mut().unwrap().write_all(bytes).unwrap();
    }
    fn frame(&mut self) -> Frame {
        wire::read_frame(&mut self.input).unwrap().unwrap()
    }
    fn hang_up(&mut self) {
        self.out.take();
    }
}

/// Records the events serve pushed, as the text the sink got.
#[derive(Default)]
struct Pushed(Mutex<Vec<String>>);

impl EventSink for Pushed {
    fn event(&self, payload: String) {
        lock(&self.0).push(payload);
    }
}

impl Pushed {
    fn wait(&self, n: usize) -> Vec<String> {
        for _ in 0..200 {
            let got = lock(&self.0).clone();
            if got.len() >= n {
                return got;
            }
            thread::sleep(Duration::from_millis(10));
        }
        panic!("fewer than {n} events: {:?}", lock(&self.0));
    }
}

fn connect() -> (Arc<Backend>, Hello, Vec<String>, FakeServe) {
    let (backend, hello, skipped, serve, _) = connect_with_events();
    (backend, hello, skipped, serve)
}

fn connect_with_events() -> (Arc<Backend>, Hello, Vec<String>, FakeServe, Arc<Pushed>) {
    let (shell_stdin, serve_in) = pipe();
    let (mut serve_out, shell_stdout) = pipe();
    let mut greeting = b"wsl: notice\n".to_vec();
    greeting.extend_from_slice(wire::MAGIC);
    greeting.extend(wire::encode(
        0,
        wire::HELLO,
        format!(r#"{{"api":{EXPECTED_API},"build":{{"version":"0.0.1","commit":"abc1234"}}}}"#)
            .as_bytes(),
    ));
    serve_out.write_all(&greeting).unwrap();
    let pushed = Arc::new(Pushed::default());
    let events: Arc<dyn EventSink> = pushed.clone();
    let (backend, hello, skipped) =
        Backend::connect(shell_stdin, shell_stdout, Duration::from_secs(5), events).unwrap();
    let serve = FakeServe {
        out: Some(serve_out),
        input: serve_in,
    };
    (backend, hello, skipped, serve, pushed)
}

#[test]
fn an_event_frame_reaches_the_event_sink_unparsed() {
    let (backend, _, _, mut serve, pushed) = connect_with_events();
    // The shell does not read the JSON: a topic it has never heard of, and
    // text that is not JSON at all, both reach the sink byte for byte.
    serve.write(&wire::encode(0, wire::EVENT, br#"{"topic":"staff"}"#));
    serve.write(&wire::encode(0, wire::EVENT, br#"{"topic":"later","n":1}"#));
    serve.write(&wire::encode(0, wire::EVENT, b"not json"));
    assert_eq!(
        pushed.wait(3),
        [
            r#"{"topic":"staff"}"#,
            r#"{"topic":"later","n":1}"#,
            "not json"
        ]
    );
    // Requests keep working around events.
    let caller = Arc::clone(&backend);
    let call = thread::spawn(move || caller.api("GET", "/api/staff", None, None));
    let request = serve.frame();
    serve.write(&wire::encode(0, wire::EVENT, br#"{"topic":"staff"}"#));
    serve.write(&wire::encode(
        request.channel,
        wire::RESPONSE,
        br#"{"status":200,"content_type":"application/json; charset=utf-8","body":"[]"}"#,
    ));
    assert_eq!(call.join().unwrap().body, "[]");
    assert_eq!(pushed.wait(4).len(), 4);
}

#[test]
fn hello_and_a_request_round_trip() {
    let (backend, hello, skipped, mut serve) = connect();
    assert_eq!(hello.api, EXPECTED_API);
    assert_eq!(hello.build.commit, "abc1234");
    assert_eq!(skipped, ["wsl: notice"]);
    let caller = Arc::clone(&backend);
    let call = thread::spawn(move || {
        caller.api(
            "PUT",
            "/api/staff/a/docs/profile",
            Some(r#"{"text":"x"}"#.into()),
            Some("\"v1\"".into()),
        )
    });
    let request = serve.frame();
    assert_eq!(request.kind, wire::REQUEST);
    let sent: Value = serde_json::from_slice(&request.payload).unwrap();
    assert_eq!(
        sent,
        json!({ "method": "PUT", "path": "/api/staff/a/docs/profile", "body": "{\"text\":\"x\"}", "if_match": "\"v1\"" })
    );
    serve.write(&wire::encode(
        request.channel,
        wire::RESPONSE,
        br#"{"status":200,"content_type":"application/json; charset=utf-8","etag":"\"v2\"","body":"{}"}"#,
    ));
    let reply = call.join().unwrap();
    assert_eq!(
        reply,
        ApiReply {
            status: 200,
            etag: Some("\"v2\"".into()),
            content_type: "application/json; charset=utf-8".into(),
            body: "{}".into(),
        }
    );
    assert_eq!(
        serde_json::to_value(&reply).unwrap()["contentType"],
        "application/json; charset=utf-8"
    );
}

#[test]
fn only_api_paths_with_the_four_methods_reach_serve() {
    let (backend, _, _, _serve) = connect();
    assert_eq!(backend.api("PATCH", "/api/staff", None, None).status, 400);
    assert_eq!(backend.api("GET", "/etc/passwd", None, None).status, 400);
    assert_eq!(
        backend.api("GET", "http://evil/api/x", None, None).status,
        400
    );
    let big = "x".repeat(MAX_BODY + 1);
    assert_eq!(
        backend.api("POST", "/api/staff", Some(big), None).status,
        413
    );
    let body: Value = serde_json::from_str(&backend.api("GET", "/x", None, None).body).unwrap();
    assert!(body["hint"].as_str().is_some_and(|h| !h.is_empty()));
}

#[test]
fn terminal_output_already_read_goes_out_as_one_batch_before_the_close() {
    let (backend, _, _, mut serve) = connect();
    let sink = Arc::new(Recorded::default());
    let id = backend.term_open("/api/terminals/t1/ws?cols=80&rows=24", sink.clone());
    let open = serve.frame();
    assert_eq!((open.channel, open.kind), (id, wire::TERM_OPEN));
    assert_eq!(
        serde_json::from_slice::<Value>(&open.payload).unwrap(),
        json!({ "path": "/api/terminals/t1/ws?cols=80&rows=24" })
    );
    // Size, three output frames and the close arrive in one chunk.
    let mut chunk = wire::encode(id, wire::TERM_TEXT, br#"{"cols":80,"rows":24}"#);
    for part in [&b"a"[..], b"b", b"c"] {
        chunk.extend(wire::encode(id, wire::TERM_DATA, part));
    }
    chunk.extend(wire::encode(
        id,
        wire::TERM_CLOSE,
        br#"{"code":4000,"reason":"{\"exit_code\":3}"}"#,
    ));
    serve.write(&chunk);
    let events = sink.wait_events(2);
    assert_eq!(lock(&sink.data).clone(), [b"abc".to_vec()]);
    assert_eq!(
        events,
        [
            json!({ "type": "size", "cols": 80, "rows": 24 }),
            json!({ "type": "closed", "code": 4000, "reason": "{\"exit_code\":3}" }),
        ]
    );
    // Closing an id serve already ended is fine and sends nothing.
    backend.term_close(id);
    backend.term_close(999);
}

#[test]
fn input_text_ack_and_close_are_carried_as_frames() {
    let (backend, _, _, mut serve) = connect();
    let sink = Arc::new(Recorded::default());
    let id = backend.term_open("/api/terminals/t1/ws?cols=80&rows=24", sink);
    serve.frame();
    backend.term_input(id, b"ls\r");
    backend.term_text(id, r#"{"cols":100,"rows":30}"#);
    backend.term_ack(id, 4096);
    backend.term_close(id);
    let got: Vec<(u8, Vec<u8>)> = (0..4)
        .map(|_| serve.frame())
        .map(|f| (f.kind, f.payload))
        .collect();
    assert_eq!(
        got,
        [
            (wire::TERM_DATA, b"ls\r".to_vec()),
            (wire::TERM_TEXT, br#"{"cols":100,"rows":30}"#.to_vec()),
            (wire::TERM_CREDIT, 4096_u32.to_le_bytes().to_vec()),
            (wire::TERM_CLOSE, Vec::new()),
        ]
    );
    // After the close nothing more goes out for that id.
    backend.term_input(id, b"x");
    backend.hang_up();
    assert!(wire::read_frame(&mut serve.input).unwrap().is_none());
}

#[test]
fn a_serve_that_goes_away_answers_waiting_calls_and_new_streams() {
    let (backend, _, _, mut serve) = connect();
    let caller = Arc::clone(&backend);
    let call = thread::spawn(move || caller.api("GET", "/api/staff", None, None));
    serve.frame();
    let sink = Arc::new(Recorded::default());
    backend.term_open("/api/terminals/t1/ws?cols=80&rows=24", sink.clone());
    serve.hang_up();
    let reply = call.join().unwrap();
    assert_eq!(reply.status, 503);
    assert_eq!(
        serde_json::from_str::<Value>(&reply.body).unwrap()["backend"],
        "restarting"
    );
    // The shell then ends the open streams with the reason it chose.
    backend.end_streams("backend-restarted");
    assert_eq!(
        sink.wait_events(1),
        [json!({ "type": "closed", "code": 1012, "reason": "backend-restarted" })]
    );
    for _ in 0..200 {
        if !backend.is_alive() {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    let late = Arc::new(Recorded::default());
    backend.term_open("/api/terminals/t1/ws?cols=80&rows=24", late.clone());
    assert_eq!(late.wait_events(1)[0]["code"], 1012);
    assert_eq!(backend.api("GET", "/api/staff", None, None).status, 503);
}

#[test]
fn a_serve_without_hello_is_refused() {
    let (shell_stdin, _serve_in) = pipe();
    let (mut serve_out, shell_stdout) = pipe();
    serve_out
        .write_all(b"http://127.0.0.1:1/?token=x\n")
        .unwrap();
    drop(serve_out);
    let err = Backend::connect(
        shell_stdin,
        shell_stdout,
        Duration::from_secs(5),
        Arc::new(Pushed::default()),
    )
    .err()
    .unwrap();
    assert!(err.contains("CREW-STDIO/1"), "{err}");
}
