//! Starting and stopping the `crew serve` child process. Uses std only; the
//! argv comes from [`crate::launch`].

use std::io::{BufRead, BufReader, Read};
use std::net::{SocketAddr, TcpStream};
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
            format!("无法启动 {}：{err}", l.program),
            format!(
                "确认 crew 路径存在且可执行；填 crew-rs 可执行文件的绝对路径（例如 {}）",
                Os::current().example_crew()
            ),
        ),
        Location::Wsl { .. } => Problem::new(
            format!("无法启动 wsl.exe：{err}"),
            "确认已安装并启用 WSL（在 PowerShell 里运行 wsl.exe -l -q 检查）",
        ),
    }
}

/// Runs `crew serve --help` and checks it knows `--no-open`. `Ok(true)` when
/// it also knows `--exit-on-stdin-close`, i.e. whether [`start`] may pass it.
pub fn check_crew(loc: &Location, crew: &str, workdir: &str) -> Result<bool, Problem> {
    if let Location::Native = loc {
        if !std::path::Path::new(crew).is_file() {
            return Err(Problem::new(
                format!("crew 路径不存在或不是文件：{crew}"),
                format!(
                    "在下面把 crew 路径改成 crew-rs 可执行文件的绝对路径（例如 {}）",
                    Os::current().example_crew()
                ),
            ));
        }
        if !std::path::Path::new(workdir).is_dir() {
            return Err(Problem::new(
                format!("工作目录不存在：{workdir}"),
                "在下面把工作目录改成一个已存在的目录",
            ));
        }
    }
    let l = launch::help_launch(loc, crew, workdir);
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
            format!("{crew} serve --help 里没有 --no-open"),
            "这个 crew 不是 crew-rs 或版本太旧（PATH 上的 crew 可能是 Python 版）；改成 crew-rs 的绝对路径".to_string(),
        )
    } else {
        let hint = match loc {
            Location::Wsl { distro } => format!(
                "在 {distro} 里用 ls -l {crew} 确认文件存在且可执行，并确认工作目录存在；wsl.exe --exec 不加载 shell 配置，必须写绝对路径"
            ),
            Location::Native => {
                "确认 crew 路径指向 crew-rs，并能在终端里运行 <crew> serve --help".into()
            }
        };
        (format!("{crew} serve --help 失败（{}）", out.status), hint)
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
    id: u64,
    exit_on_stdin_close: bool,
) -> Result<Running, Problem> {
    let l = launch::serve_launch(loc, crew, workdir, exit_on_stdin_close);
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
                .unwrap_or_else(|| "stdout 已关闭".into());
            let tail = stderr_tail(&stderr);
            let p = Problem::new(
                format!("crew serve 没有打印地址就退出了（{status}）"),
                launch::exit_hint(loc, &tail),
            );
            return Err(fail(child, p));
        }
        Err(mpsc::RecvTimeoutError::Timeout) => {
            let p = Problem::new(
                format!(
                    "{} 秒内没有从 crew serve 拿到地址",
                    launch::URL_TIMEOUT_SECS
                ),
                "看下面的 stderr；在终端里手动运行同一条命令复现（WSL 首次启动发行版可能较慢，可以再试一次）",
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
                    "WSL2 没有把 localhost 转发到 Windows：检查 %USERPROFILE%\\.wslconfig 里 [wsl2] 的 localhostForwarding=true，或改用 networkingMode=mirrored，然后 wsl --shutdown 重试"
                }
                Location::Native => "本机连不上 crew serve 打印的端口；检查防火墙或安全软件",
            };
            let p = Problem::new(format!("连不上 {}", addr), hint);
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
