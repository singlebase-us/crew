//! Starting and stopping the `crew serve` child process. Uses std only; the
//! argv comes from [`crate::launch`].

use std::io::{BufRead, BufReader, Read};
use std::net::{SocketAddr, TcpStream};
use std::process::ExitStatus;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::launch::{self, Launch, Location, Os, Problem};

/// Bytes of stderr kept for error reports.
const STDERR_KEEP: usize = 16 * 1024;
const STDERR_LINES: usize = 12;

fn command(l: &Launch) -> Command {
    let mut cmd = Command::new(&l.program);
    cmd.args(&l.args);
    if let Some(cwd) = &l.cwd {
        cmd.current_dir(cwd);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: neither wsl.exe nor a native crew.exe may flash a
        // console window. The child still gets a hidden console, so console
        // programs that crew serve starts in turn inherit it instead of each
        // opening a visible one.
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

fn spawn_problem(l: &Launch, loc: &Location, err: &std::io::Error) -> Problem {
    match loc {
        Location::Native => Problem::new(
            format!("cannot start {}: {err}", l.program),
            format!(
                "check the crew path exists and is executable; enter the absolute path to the crew-rs executable under Advanced (for example {}), or leave it empty to use the bundled crew",
                Os::current().example_crew()
            ),
        ),
        Location::Wsl { .. } => Problem::new(
            format!("cannot start wsl.exe: {err}"),
            "check WSL is installed and enabled (run wsl.exe -l -q in PowerShell)",
        ),
    }
}

/// Runs `crew serve --help` and checks it knows `--no-open`. `Ok(true)` when
/// it also knows `--exit-on-stdin-close`, i.e. whether [`start`] may pass it.
pub fn check_crew(loc: &Location, crew: &str, workdir: &str, path: &str) -> Result<bool, Problem> {
    if let Location::Native = loc {
        if !std::path::Path::new(crew).is_file() {
            return Err(Problem::new(
                format!("crew path does not exist or is not a file: {crew}"),
                format!(
                    "set the crew path under Advanced to the absolute path of the crew-rs executable (for example {}), or leave it empty to use the bundled crew",
                    Os::current().example_crew()
                ),
            ));
        }
        if !std::path::Path::new(workdir).is_dir() {
            return Err(Problem::new(
                format!("working directory does not exist: {workdir}"),
                "set the working directory under Advanced to an existing directory, or leave it empty to use the default home directory",
            )
            .advanced());
        }
    }
    let l = launch::help_launch(loc, crew, workdir, path);
    let out = command(&l)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| spawn_problem(&l, loc, &e))?;
    let stdout = launch::decode_console(&out.stdout);
    if out.status.success() && launch::help_supports_no_open(&stdout) {
        return Ok(launch::help_supports_exit_on_stdin_close(&stdout));
    }
    let stderr = launch::tail_lines(&launch::decode_console(&out.stderr), STDERR_LINES);
    let (message, hint) = if out.status.success() {
        (
            format!("{crew} serve --help has no --no-open"),
            "this crew is not crew-rs, or it is too old (the crew on PATH may be the Python crew); set the absolute path to crew-rs under Advanced".to_string(),
        )
    } else {
        let hint = match loc {
            Location::Wsl { distro } => format!(
                "check with ls -l {crew} in {distro} that the file exists and is executable, and that the working directory exists; wsl.exe --exec does not load the shell config, so Advanced needs an absolute path"
            ),
            Location::Native => {
                "check the crew path points to crew-rs, and that crew serve --help runs in a terminal".into()
            }
        };
        (format!("{crew} serve --help failed ({})", out.status), hint)
    };
    Err(Problem::new(message, hint).with_stderr(stderr))
}

/// A running `crew serve`.
pub struct Running {
    child: Child,
    // Write end of crew serve's stdin; never written. It lives exactly as long
    // as this process holds it, so if the shell is killed the OS closes it and
    // `crew serve --exit-on-stdin-close` exits (PLAN §4.12「退出」).
    _stdin: Option<ChildStdin>,
    pub url: String,
    pub id: u64,
    stderr: Arc<Mutex<Vec<u8>>>,
}

impl Running {
    pub fn stderr_tail(&self) -> Vec<String> {
        stderr_tail(&self.stderr)
    }

    /// `Some(status)` once the process has exited.
    pub fn exited(&mut self) -> Option<String> {
        match self.child.try_wait() {
            Ok(Some(status)) => Some(status.to_string()),
            Ok(None) => None,
            Err(e) => Some(e.to_string()),
        }
    }

    pub fn stop(mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn stderr_tail(buf: &Arc<Mutex<Vec<u8>>>) -> Vec<String> {
    let bytes = buf.lock().map(|b| b.clone()).unwrap_or_default();
    launch::tail_lines(&launch::decode_console(&bytes), STDERR_LINES)
}

fn collect_stderr(mut src: impl Read + Send + 'static) -> Arc<Mutex<Vec<u8>>> {
    let buf = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&buf);
    // Drains stderr for the whole life of the child: a full pipe would block
    // `crew serve`.
    thread::spawn(move || {
        let mut chunk = [0u8; 4096];
        while let Ok(n) = src.read(&mut chunk) {
            if n == 0 {
                break;
            }
            if let Ok(mut b) = sink.lock() {
                b.extend_from_slice(&chunk[..n]);
                if b.len() > STDERR_KEEP {
                    // Cut an even number of bytes so UTF-16 stays aligned.
                    let cut = (b.len() - STDERR_KEEP) & !1;
                    b.drain(..cut);
                }
            }
        }
    });
    buf
}

/// Starts `crew serve` and waits for the address line. `exit_on_stdin_close`
/// is the result of [`check_crew`].
pub fn start(
    loc: &Location,
    crew: &str,
    workdir: &str,
    path: &str,
    id: u64,
    exit_on_stdin_close: bool,
) -> Result<Running, Problem> {
    let l = launch::serve_launch(loc, crew, workdir, path, exit_on_stdin_close);
    let mut child = command(&l)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| spawn_problem(&l, loc, &e))?;
    let stdin = child.stdin.take();
    let stderr = match child.stderr.take() {
        Some(s) => collect_stderr(s),
        None => Arc::new(Mutex::new(Vec::new())),
    };
    let (tx, rx) = mpsc::channel::<Option<String>>();
    if let Some(out) = child.stdout.take() {
        thread::spawn(move || {
            let mut reader = BufReader::new(out);
            let mut first = String::new();
            let got = matches!(reader.read_line(&mut first), Ok(n) if n > 0);
            let _ = tx.send(got.then_some(first));
            // Keep draining so the child never blocks on a full pipe.
            let mut sink = Vec::new();
            let _ = reader.read_to_end(&mut sink);
        });
    }

    let fail = |mut child: Child, p: Problem| -> Problem {
        let _ = child.kill();
        let _ = child.wait();
        // Give the stderr thread a moment to collect the last lines.
        thread::sleep(Duration::from_millis(200));
        let tail = stderr_tail(&stderr);
        if p.stderr.is_empty() {
            p.with_stderr(tail)
        } else {
            p
        }
    };

    let deadline = Instant::now() + Duration::from_secs(launch::URL_TIMEOUT_SECS);
    let line = match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        Ok(Some(line)) => line,
        Ok(None) | Err(mpsc::RecvTimeoutError::Disconnected) => {
            thread::sleep(Duration::from_millis(200));
            let status = child
                .try_wait()
                .ok()
                .flatten()
                .map(|s| s.to_string())
                .unwrap_or_else(|| "stdout is closed".into());
            let tail = stderr_tail(&stderr);
            let p = Problem::new(
                format!("crew serve exited before printing its address ({status})"),
                launch::exit_hint(loc, &tail),
            );
            return Err(fail(child, p));
        }
        Err(mpsc::RecvTimeoutError::Timeout) => {
            let p = Problem::new(
                format!(
                    "no address from crew serve within {} seconds",
                    launch::URL_TIMEOUT_SECS
                ),
                "read the stderr below; run the same command by hand in a terminal to reproduce (the first start of a WSL distro can be slow, so try again)",
            );
            return Err(fail(child, p));
        }
    };
    let url = match launch::parse_url_line(&line) {
        Ok(u) => u,
        Err(p) => return Err(fail(child, p)),
    };
    if let Some(port) = launch::url_port(&url) {
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        if TcpStream::connect_timeout(&addr, Duration::from_secs(3)).is_err() {
            let hint = match loc {
                Location::Wsl { .. } => {
                    "WSL2 did not forward localhost to Windows: check localhostForwarding=true in [wsl2] of %USERPROFILE%\\.wslconfig, or switch to networkingMode=mirrored, then run wsl --shutdown and try again"
                }
                Location::Native => {
                    "check that the firewall or security software allows this local port"
                }
            };
            let p = Problem::new(format!("cannot reach {}", addr), hint);
            return Err(fail(child, p));
        }
    }
    Ok(Running {
        child,
        _stdin: stdin,
        url,
        id,
        stderr,
    })
}

/// Runs `l` with stdin closed, collecting stdout and stderr; kills it after
/// `timeout`. `Err(None)` means it timed out.
fn output_within(
    l: &Launch,
    timeout: Duration,
) -> Result<(ExitStatus, Vec<u8>, Vec<u8>), Option<std::io::Error>> {
    let mut child = command(l)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(Some)?;
    let drain = |src: Option<Box<dyn Read + Send>>| {
        let (tx, rx) = mpsc::channel();
        if let Some(mut src) = src {
            thread::spawn(move || {
                let mut buf = Vec::new();
                let _ = src.read_to_end(&mut buf);
                let _ = tx.send(buf);
            });
        }
        rx
    };
    let out = drain(
        child
            .stdout
            .take()
            .map(|s| Box::new(s) as Box<dyn Read + Send>),
    );
    let err = drain(
        child
            .stderr
            .take()
            .map(|s| Box::new(s) as Box<dyn Read + Send>),
    );
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(50)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(None);
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Some(e));
            }
        }
    };
    // The process is gone; a grandchild could still hold a pipe, so do not
    // wait for EOF forever.
    let grace = Duration::from_secs(2);
    Ok((
        status,
        out.recv_timeout(grace).unwrap_or_default(),
        err.recv_timeout(grace).unwrap_or_default(),
    ))
}

/// Looks for crew-rs inside `distro` (PLAN §4.12「WSL 自动探测」). The name
/// must already have passed [`launch::check_distro`].
pub fn probe_wsl(distro: &str) -> Result<launch::Probe, Problem> {
    let l = launch::wsl_probe_launch(distro);
    let secs = launch::PROBE_TIMEOUT_SECS;
    match output_within(&l, Duration::from_secs(secs)) {
        // The script's output is UTF-8 from Linux; reading it as such keeps
        // the marker lines intact even if wsl.exe mixes in UTF-16 notices.
        Ok((status, stdout, stderr)) => {
            let probe = launch::parse_probe(&String::from_utf8_lossy(&stdout));
            if status.success() || probe.found.is_some() || !probe.rejected.is_empty() {
                return Ok(probe);
            }
            Err(Problem::new(
                format!("crew search failed in {distro} ({status})"),
                format!(
                    "check that {distro} starts (run wsl.exe -d {distro} in PowerShell); you can also enter the absolute path to crew-rs under Advanced"
                ),
            )
            .with_stderr(launch::tail_lines(
                &launch::decode_console(&stderr),
                STDERR_LINES,
            )))
        }
        Err(None) => Err(Problem::new(
            format!("crew search in {distro} took over {secs} seconds"),
            "the login shell config (.bashrc, .zshrc and so on) may be waiting for input or slow; enter the absolute path to crew-rs under Advanced",
        )),
        Err(Some(e)) => Err(spawn_problem(
            &l,
            &Location::Wsl {
                distro: distro.into(),
            },
            &e,
        )),
    }
}

/// `wsl.exe -l -q`; empty when WSL is missing or this is not Windows.
pub fn list_distros() -> Vec<String> {
    if !cfg!(windows) {
        return Vec::new();
    }
    let l = Launch {
        program: launch::WSL_EXE.into(),
        args: vec!["-l".into(), "-q".into()],
        cwd: None,
    };
    match command(&l).stdin(Stdio::null()).output() {
        Ok(out) if out.status.success() => launch::decode_wsl_list(&out.stdout),
        _ => Vec::new(),
    }
}
