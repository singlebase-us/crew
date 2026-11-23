//! 假 agent（PLAN §5.3）：Linux 和原生 Windows 共用，取代原来的 POSIX sh 版本。
//!
//! - 日志路径：`FAKE_AGENT_LOG`；没有时用 `$CREW_HOME/../fake-agent.log`——`CREW_HOME`
//!   由 crew 注入，不依赖 hc core 给终端什么环境。
//! - 把 argv 用 NUL 分隔写到日志，环境（`K=V` 每行一个）写到 `<日志>.env`，
//!   工作目录（规范化后）写到 `<日志>.cwd`。日志最后改名生成：观察方看到它时 env、cwd 都已写好。
//! - 然后挂起 600 秒，像真实 agent 一样占住终端，等测试脚本 kill。`FAKE_AGENT_NO_WAIT`
//!   非空时记录完就退出（前台交互模式），退出码取 `FAKE_AGENT_EXIT`（默认 0）。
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
    if let Some(log) = log {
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
