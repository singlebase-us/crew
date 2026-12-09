//! 安装任务（PLAN §4.37.2）：起脚本、每 100 ms 读一次日志文件、期限到了结束进程组、按重新查到的状态
//! 判定成败、节流后通知调用方。
//!
//! 脚本的输出写进临时文件，不接 serve 的管道：接管道时 serve 一退出，脚本下一次写输出就被 SIGPIPE
//! 杀掉，正好死在建 `hc` 链接之前（评审 P0-1）。

use super::{Group, LOG_PREFIX, Problem, Purpose, Spec, kill_group, spawn, verdict};
use crate::infra::{fsutil, secrets};
use serde::Serialize;
use std::collections::VecDeque;
use std::io::Read;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// 读日志文件的间隔（serve 内部读文件，不是页面轮询）。
const POLL: Duration = Duration::from_millis(100);
/// 两次通知之间至少隔这么久（PLAN §4.37.3）。
pub(crate) const EVENT_GAP: Duration = Duration::from_millis(200);
/// 每行最多这么多字节。
const MAX_LINE: usize = 4 * 1024;
/// 整份日志最多这么多行、这么多字节，超出丢最早的。
const MAX_LINES: usize = 200;
const MAX_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Running,
    Done,
    Failed,
}

/// `HcView.job`（PLAN §4.37.3）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct JobView {
    pub purpose: &'static str,
    pub phase: &'static str,
    pub log: Vec<String>,
    pub exit_code: Option<i32>,
    pub version: Option<String>,
    pub problem: Option<Problem>,
}

struct Shared {
    purpose: Purpose,
    phase: Phase,
    log: Log,
    exit_code: Option<i32>,
    version: Option<String>,
    problem: Option<Problem>,
}

/// 一次安装任务；进程由后台线程看着，[`Job`] 只是它的状态的一个句柄。
pub(crate) struct Job {
    shared: Arc<Mutex<Shared>>,
}

impl Job {
    /// 起脚本并立即返回。建不了日志文件、起不了进程时任务直接是 `failed`。「开始」这次通知由调用方在
    /// 放开 [`super::Installer`] 的锁之后发（评审 P2-5）；这里不调 `on_change`，后台线程只发之后的。
    pub(super) fn start(spec: Spec, on_change: Arc<dyn Fn() + Send + Sync>) -> Job {
        let Spec {
            purpose,
            argv_for,
            envs,
            group,
            deadline,
            log_dir,
            before,
            after,
        } = spec;
        let shared = Arc::new(Mutex::new(Shared {
            purpose,
            phase: Phase::Running,
            log: Log::default(),
            exit_code: None,
            version: None,
            problem: None,
        }));
        let job = Job {
            shared: Arc::clone(&shared),
        };
        let fail = |problem: Problem| {
            let mut s = lock(&shared);
            s.phase = Phase::Failed;
            s.problem = Some(problem);
        };
        let (log_path, log_file) = match fsutil::create_private_temp_in(&log_dir, LOG_PREFIX, "log")
        {
            Ok(created) => created,
            Err(e) => {
                fail(Problem::new(e.message(), e.hint()));
                return job;
            }
        };
        let argv = argv_for(&log_path);
        let borrowed: Vec<(&str, &std::ffi::OsStr)> =
            envs.iter().map(|(k, v)| (*k, v.as_os_str())).collect();
        // unix 上脚本自己 `exec >"$1"`；Windows 没有这一步，经句柄把 stdout、stderr 接到日志文件。
        let handle = (group == Group::Tree).then_some(&log_file);
        let child = spawn(&argv, &borrowed, group, handle);
        drop(log_file);
        let child = match child {
            Ok(child) => child,
            Err(e) => {
                let _ = fsutil::remove_file(&log_path);
                let program = argv
                    .first()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default();
                fail(Problem::new(
                    format!("cannot start the install script ({program}): {e}"),
                    format!(
                        "run {} in a terminal instead",
                        super::install_command(crate::infra::project::Platform::NATIVE)
                    ),
                ));
                return job;
            }
        };
        eprintln!("crew: hc {} started (pid {})", purpose.name(), child.id());
        let watch = Watch {
            purpose,
            group,
            deadline,
            before,
            after,
        };
        std::thread::spawn(move || supervise(child, log_path, watch, shared, on_change));
        job
    }

    pub(crate) fn running(&self) -> bool {
        lock(&self.shared).phase == Phase::Running
    }

    pub(crate) fn view(&self) -> JobView {
        let s = lock(&self.shared);
        JobView {
            purpose: s.purpose.name(),
            phase: match s.phase {
                Phase::Running => "running",
                Phase::Done => "done",
                Phase::Failed => "failed",
            },
            log: s.log.lines(),
            exit_code: s.exit_code,
            version: s.version.clone(),
            problem: s.problem.clone(),
        }
    }
}

fn lock(shared: &Mutex<Shared>) -> std::sync::MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(|e| e.into_inner())
}

/// 后台线程要用的那部分 [`Spec`]。
struct Watch {
    purpose: Purpose,
    group: Group,
    deadline: Duration,
    before: super::HcStatus,
    after: super::AfterFn,
}

/// 后台线程：读日志、等进程、到期结束进程组，最后判定并通知。
fn supervise(
    mut child: std::process::Child,
    log_path: std::path::PathBuf,
    spec: Watch,
    shared: Arc<Mutex<Shared>>,
    on_change: Arc<dyn Fn() + Send + Sync>,
) {
    let started = Instant::now();
    let mut reader = std::fs::File::open(&log_path).ok();
    let mut splitter = Splitter::default();
    let mut throttle = Throttle::new(EVENT_GAP);
    throttle.poke(started);
    let mut timed_out = false;
    let pump = |reader: &mut Option<std::fs::File>, splitter: &mut Splitter, end: bool| {
        let mut bytes = Vec::new();
        if let Some(file) = reader.as_mut() {
            let _ = file.read_to_end(&mut bytes);
        }
        let mut lines = splitter.feed(&bytes);
        if end {
            lines.extend(splitter.finish());
        }
        let changed = !lines.is_empty();
        let mut s = lock(&shared);
        for line in lines {
            s.log.push(line);
        }
        changed
    };
    let status = loop {
        std::thread::sleep(POLL);
        let changed = pump(&mut reader, &mut splitter, false);
        let now = Instant::now();
        if (changed && throttle.poke(now)) || (!changed && throttle.due(now)) {
            on_change();
        }
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if started.elapsed() < spec.deadline => {}
            Ok(None) | Err(_) => {
                timed_out = started.elapsed() >= spec.deadline;
                kill_group(&mut child, spec.group);
                break child.wait().ok();
            }
        }
    };
    pump(&mut reader, &mut splitter, true);
    drop(reader);
    if let Err(e) = fsutil::remove_file(&log_path) {
        eprintln!("crew: {}", e.render());
    }
    let exit = status.and_then(|s| s.code());
    let result = if timed_out {
        Err(Problem::new(
            format!(
                "the install script did not finish within {}",
                spoken(spec.deadline)
            ),
            "check the network or proxy (the download may be stuck), then retry",
        ))
    } else {
        let after = (spec.after)(&spec.before);
        let verdict = verdict(spec.purpose, exit, &spec.before, &after);
        lock(&shared).version = after.status.version.clone();
        verdict
    };
    eprintln!(
        "crew: hc {} ended: exit code {} after {} s",
        spec.purpose.name(),
        exit.map(|c| c.to_string())
            .unwrap_or_else(|| "none".to_owned()),
        started.elapsed().as_secs()
    );
    {
        let mut s = lock(&shared);
        s.exit_code = exit;
        match result {
            Ok(warning) => {
                s.phase = Phase::Done;
                s.problem = warning;
            }
            Err(problem) => {
                s.phase = Phase::Failed;
                s.problem = Some(problem);
            }
        }
    }
    std::thread::sleep(throttle.wait(Instant::now()));
    on_change();
}

/// `10 minutes`；不到一分钟或不是整分钟时按秒（单测的短期限）。
fn spoken(d: Duration) -> String {
    let secs = d.as_millis().div_ceil(1000);
    if secs > 0 && secs.is_multiple_of(60) {
        format!("{} minutes", secs / 60)
    } else {
        format!("{secs} s")
    }
}

/// 事件节流（评审 P2-4）：两次之间至少隔 `gap`；窗口里来的变化记成待发，窗口结束时补发一条
/// （下载阶段没有输出，不补就要等到结束）。
pub(crate) struct Throttle {
    gap: Duration,
    last: Option<Instant>,
    pending: bool,
}

impl Throttle {
    pub(crate) fn new(gap: Duration) -> Self {
        Throttle {
            gap,
            last: None,
            pending: false,
        }
    }

    fn open(&self, now: Instant) -> bool {
        self.last
            .is_none_or(|last| now.saturating_duration_since(last) >= self.gap)
    }

    /// 有新变化：窗口已过就返回真（现在发），否则记成待发。
    pub(crate) fn poke(&mut self, now: Instant) -> bool {
        if self.open(now) {
            self.last = Some(now);
            self.pending = false;
            true
        } else {
            self.pending = true;
            false
        }
    }

    /// 没有新变化时调：有待发的且窗口已过就返回真。
    pub(crate) fn due(&mut self, now: Instant) -> bool {
        if self.pending && self.open(now) {
            self.last = Some(now);
            self.pending = false;
            true
        } else {
            false
        }
    }

    /// 最后一条之前还要等多久才不违反间隔。
    pub(crate) fn wait(&self, now: Instant) -> Duration {
        self.last
            .map(|last| self.gap.saturating_sub(now.saturating_duration_since(last)))
            .unwrap_or_default()
    }
}

/// 把读到的字节按 `\n`、`\r` 切成行；没结束的一行留到下次，最多攒 [`MAX_LINE`] 字节，多的丢掉。
#[derive(Default)]
pub(crate) struct Splitter {
    partial: Vec<u8>,
}

impl Splitter {
    pub(crate) fn feed(&mut self, bytes: &[u8]) -> Vec<String> {
        let mut lines = Vec::new();
        for &b in bytes {
            if b == b'\n' || b == b'\r' {
                lines.extend(clean_line(&self.partial));
                self.partial.clear();
            } else if self.partial.len() < MAX_LINE {
                self.partial.push(b);
            }
        }
        lines
    }

    pub(crate) fn finish(&mut self) -> Vec<String> {
        let line = clean_line(&self.partial);
        self.partial.clear();
        line.into_iter().collect()
    }
}

/// 一行日志对外的样子：去掉 ANSI 转义与控制字符，最多 [`MAX_LINE`] 字节；空行不要；像凭据的整行换掉
/// （只给模式名，不回显原文）。
pub(crate) fn clean_line(raw: &[u8]) -> Option<String> {
    let text = strip_ansi(&String::from_utf8_lossy(raw));
    let text = text.trim_end();
    if text.is_empty() {
        return None;
    }
    let mut end = text.len().min(MAX_LINE);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    let text = &text[..end];
    Some(match secrets::scan(text).first() {
        Some(hit) => format!("[line hidden: looks like {}]", hit.pattern),
        None => text.to_owned(),
    })
}

/// 去掉 CSI（`ESC [ … 终止字节`）、OSC（`ESC ] … BEL / ESC \`）和其余两字节的 ESC 序列，以及制表符
/// 以外的控制字符。
fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            match chars.next() {
                Some('[') => {
                    for c in chars.by_ref() {
                        if ('\u{40}'..='\u{7e}').contains(&c) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    while let Some(c) = chars.next() {
                        if c == '\u{7}' {
                            break;
                        }
                        if c == '\u{1b}' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                _ => {}
            }
        } else if c == '\t' || !c.is_control() {
            out.push(c);
        }
    }
    out
}

/// 内存里的日志：最多 [`MAX_LINES`] 行、[`MAX_BYTES`] 字节，超出丢最早的并记数。
#[derive(Default)]
pub(crate) struct Log {
    lines: VecDeque<String>,
    bytes: usize,
    dropped: usize,
}

impl Log {
    pub(crate) fn push(&mut self, line: String) {
        self.bytes += line.len();
        self.lines.push_back(line);
        while self.lines.len() > MAX_LINES || self.bytes > MAX_BYTES {
            match self.lines.pop_front() {
                Some(old) => {
                    self.bytes -= old.len();
                    self.dropped += 1;
                }
                None => break,
            }
        }
    }

    pub(crate) fn lines(&self) -> Vec<String> {
        let mut out = Vec::with_capacity(self.lines.len() + 1);
        if self.dropped > 0 {
            out.push(format!("… {} lines dropped", self.dropped));
        }
        out.extend(self.lines.iter().cloned());
        out
    }
}
