//! 假 agent（PLAN §5.3）：Linux 和原生 Windows 共用，取代原来的 POSIX sh 版本。
//!
//! - 日志路径：`FAKE_AGENT_LOG`；没有时用 `$CREW_HOME/../fake-agent.log`——`CREW_HOME`
//!   由 crew 注入，不依赖 hc core 给终端什么环境。
//! - 把 argv 用 NUL 分隔写到日志，环境（`K=V` 每行一个）写到 `<日志>.env`，
//!   工作目录（规范化后）写到 `<日志>.cwd`。日志最后改名生成：观察方看到它时 env、cwd 都已写好。
//! - 然后挂起 600 秒，像真实 agent 一样占住终端，等测试脚本 kill。`FAKE_AGENT_NO_WAIT`
//!   非空时记录完就退出（前台交互模式），退出码取 `FAKE_AGENT_EXIT`（默认 0）。
//! - `FAKE_AGENT_SELF_TSTP` 非空（unix）：记录完后只给自己发 SIGTSTP（`kill(getpid(), SIGTSTP)`，
//!   raw 模式 TUI 处理 Ctrl-Z 的常见写法），被继续后再按上一条退出或挂起。
//! - 快照（前台交互的 label 要在启动前打完）：`FAKE_AGENT_SNAPSHOT` 指向的文件当时的内容
//!   复制到 `<日志>.snapshot`，测试据此断言 agent 起步时 crew 已经做过哪些事。
//! - 系统提示文件（原生 Windows，PLAN §3.6）：`--append-system-prompt` 或
//!   `--append-system-prompt-file` 后面的参数是已存在的文件时，把内容复制到 `<日志>.prompt`，
//!   并在 stderr 打一行 `fake-agent: prompt <字节数> bytes fnv1a64=<十六进制>`（联调脚本用 `hc read` 核对）。
//! - 版本探测（`crew agents`）：设置了 `FAKE_AGENT_VERSION` 且第一个参数是 `--version` 时，
//!   把参数逐行追加到 `<可执行文件所在目录>/../<文件名去掉扩展名>.log`，输出
//!   `<文件名去掉扩展名>-<FAKE_AGENT_VERSION>` 后退出；测试把本程序复制成 pi、claude、codex 用。

use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};

fn main() {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();

    if let Some(version) = non_empty("FAKE_AGENT_VERSION")
        && args.first().is_some_and(|a| a == "--version")
    {
        probe_version(&args, &version.to_string_lossy());
        return;
    }

    let log = non_empty("FAKE_AGENT_LOG").map(PathBuf::from).or_else(|| {
        non_empty("CREW_HOME").map(|home| {
            Path::new(&home)
                .parent()
                .unwrap_or(Path::new(""))
                .join("fake-agent.log")
        })
    });
    let prompt = prompt_file(&args).map(|path| std::fs::read(path).expect("读系统提示文件"));
    if let Some(prompt) = &prompt {
        eprintln!(
            "fake-agent: prompt {} bytes fnv1a64={:016x}",
            prompt.len(),
            fnv1a64(prompt)
        );
    }
    if let Some(log) = log {
        if let Some(watch) = non_empty("FAKE_AGENT_SNAPSHOT") {
            let seen = std::fs::read(PathBuf::from(&watch)).unwrap_or_default();
            std::fs::write(with_suffix(&log, ".snapshot"), seen).expect("写 <日志>.snapshot");
        }
        if let Some(prompt) = &prompt {
            std::fs::write(with_suffix(&log, ".prompt"), prompt).expect("写 <日志>.prompt");
        }
        let mut env = String::new();
        for (k, v) in std::env::vars_os() {
            env.push_str(&format!(
                "{}={}\n",
                k.to_string_lossy(),
                v.to_string_lossy()
            ));
        }
        std::fs::write(with_suffix(&log, ".env"), env).expect("写 <日志>.env");
        let cwd = std::env::current_dir().expect("取工作目录");
        let cwd = cwd.canonicalize().unwrap_or(cwd);
        std::fs::write(
            with_suffix(&log, ".cwd"),
            format!("{}\n", strip_verbatim(&cwd).display()),
        )
        .expect("写 <日志>.cwd");
        let mut argv = Vec::new();
        for arg in &args {
            argv.extend_from_slice(&bytes(arg));
            argv.push(0);
        }
        let tmp = with_suffix(&log, ".tmp");
        std::fs::write(&tmp, argv).expect("写 <日志>.tmp");
        std::fs::rename(&tmp, &log).expect("改名成日志");
    }

    #[cfg(unix)]
    if non_empty("FAKE_AGENT_SELF_TSTP").is_some() {
        stop_self();
    }
    if non_empty("FAKE_AGENT_NO_WAIT").is_some() {
        let code = non_empty("FAKE_AGENT_EXIT")
            .map(|c| {
                c.to_string_lossy()
                    .trim()
                    .parse()
                    .expect("FAKE_AGENT_EXIT 是整数")
            })
            .unwrap_or(0);
        std::process::exit(code);
    }
    std::thread::sleep(std::time::Duration::from_secs(600));
}

/// 提示参数后面跟的是已存在的文件时返回它（文本形式的提示不会是一个存在的路径）。
fn prompt_file(args: &[OsString]) -> Option<PathBuf> {
    args.windows(2).find_map(|pair| {
        let flag = pair[0].to_str()?;
        let is_flag = flag == "--append-system-prompt" || flag == "--append-system-prompt-file";
        let path = PathBuf::from(&pair[1]);
        (is_flag && path.is_file()).then_some(path)
    })
}

/// FNV-1a 64 位：联调脚本在 hc 屏幕上核对内容，不需要密码学强度。
fn fnv1a64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, b| {
        (hash ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
    })
}

fn probe_version(args: &[OsString], version: &str) {
    let exe = std::env::current_exe().expect("取自身路径");
    let stem = exe
        .file_stem()
        .expect("可执行文件有名字")
        .to_string_lossy()
        .into_owned();
    let dir = exe
        .parent()
        .and_then(Path::parent)
        .expect("可执行文件有上两级目录");
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(format!("{stem}.log")))
        .expect("打开版本探测日志");
    for arg in args {
        writeln!(file, "{}", arg.to_string_lossy()).expect("写版本探测日志");
    }
    println!("{stem}-{version}");
}

fn non_empty(key: &str) -> Option<OsString> {
    std::env::var_os(key).filter(|v| !v.is_empty())
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

/// Windows 上 `canonicalize` 返回 `\\?\C:\…`，测试比较的是普通写法。
fn strip_verbatim(path: &Path) -> PathBuf {
    let s = path.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC\\") => PathBuf::from(rest),
        _ => path.to_path_buf(),
    }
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

/// 只停自己（不是整个进程组）：前台包装进程要能看见、并把自己也停下（PLAN §3.4）。
#[cfg(unix)]
fn stop_self() {
    unsafe extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
        fn getpid() -> i32;
    }
    #[cfg(target_os = "linux")]
    const SIGTSTP: i32 = 20;
    #[cfg(not(target_os = "linux"))]
    const SIGTSTP: i32 = 18;
    // SAFETY: 只给本进程发信号。
    unsafe { kill(getpid(), SIGTSTP) };
}
