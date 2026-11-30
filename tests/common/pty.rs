//! 伪终端：前台 `crew run` 只在 stdin 和 stdout 都是终端时认领 hc 终端（PLAN §3.4），
//! 测这条路径要把 crew 的 stdin / stdout 接到一个 pty 的从端上。只在 Linux 上用：
//! 手写 libc 声明（`posix_openpt` 等），不为测试引入 crate。

use std::ffi::{CStr, c_char};
use std::fs::{File, OpenOptions};
use std::io::Read;
use std::os::fd::FromRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread::JoinHandle;

unsafe extern "C" {
    fn posix_openpt(flags: i32) -> i32;
    fn grantpt(fd: i32) -> i32;
    fn unlockpt(fd: i32) -> i32;
    fn ptsname_r(fd: i32, buf: *mut c_char, len: usize) -> i32;
}

const O_RDWR: i32 = 2;
const O_NOCTTY: i32 = 0o400;

/// 一个 pty：主端留在测试里，从端交给子进程。
pub struct Pty {
    master: File,
    slave: PathBuf,
}

impl Pty {
    pub fn open() -> Self {
        // SAFETY: 标准的 posix_openpt → grantpt → unlockpt → ptsname_r 流程；fd 交给 File 管。
        unsafe {
            let fd = posix_openpt(O_RDWR | O_NOCTTY);
            assert!(fd >= 0, "posix_openpt: {}", std::io::Error::last_os_error());
            let master = File::from_raw_fd(fd);
            assert_eq!(grantpt(fd), 0, "grantpt");
            assert_eq!(unlockpt(fd), 0, "unlockpt");
            let mut buf = [0 as c_char; 128];
            assert_eq!(ptsname_r(fd, buf.as_mut_ptr(), buf.len()), 0, "ptsname_r");
            let slave = PathBuf::from(CStr::from_ptr(buf.as_ptr()).to_str().unwrap());
            Pty { master, slave }
        }
    }

    /// 把 `cmd` 的 stdin / stdout 接到从端（不当控制终端），stderr 走管道。
    pub fn attach(&self, cmd: &mut Command) {
        let slave = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(O_NOCTTY)
            .open(&self.slave)
            .expect("打开 pty 从端");
        cmd.stdin(slave.try_clone().expect("复制从端"))
            .stdout(slave)
            .stderr(Stdio::piped());
    }

    /// 后台读主端，直到所有从端都关掉（Linux 上读到 EIO）。`cmd` 要先 drop，否则它手里的从端
    /// 让读永远不结束。
    pub fn drain(&self) -> JoinHandle<Vec<u8>> {
        let mut master = self.master.try_clone().expect("复制主端");
        std::thread::spawn(move || {
            let mut out = Vec::new();
            let mut buf = [0u8; 4096];
            loop {
                match master.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => out.extend_from_slice(&buf[..n]),
                }
            }
            out
        })
    }
}
