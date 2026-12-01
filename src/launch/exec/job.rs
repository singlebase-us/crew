//! 在 hc 终端里前台启动时 crew 夹在 shell 和 agent 之间（spawn + wait，PLAN §3.4）。
//! exec 时这些事由 shell 直接对 agent 做；包装进程要自己补上，否则：
//!
//! - 按键信号（Ctrl-C、Ctrl-\）：属于同一进程组的 agent，crew 忽略，等 agent 退出后再摘 label；
//! - SIGTERM / SIGHUP 只打到 crew（`timeout`、`kill <pid>`、关窗口）：转给 agent，接着等它退出再摘
//!   label，crew 不先走，否则 label 会留在仍在运行的终端上；
//! - agent 只停自己（`kill(getpid(), SIGTSTP)`）：crew 也停下，shell 才能拿回终端；`fg` 唤醒后
//!   让 agent 继续；
//! - agent 被信号结束：摘完 label 后 crew 以同一个信号结束，shell 看到的和 exec 时一样。
//!
//! 只用 Linux 和 macOS 都有的 libc 函数，手写声明，不为此引入 crate（AGENTS.md「依赖」）。

use std::io;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Command, ExitStatus};
use std::sync::atomic::{AtomicI32, Ordering};

const SIGHUP: i32 = 1;
const SIGINT: i32 = 2;
const SIGQUIT: i32 = 3;
const SIGTERM: i32 = 15;
#[cfg(target_os = "linux")]
const SIGSTOP: i32 = 19;
#[cfg(not(target_os = "linux"))]
const SIGSTOP: i32 = 17;
#[cfg(target_os = "linux")]
const SIGCONT: i32 = 18;
#[cfg(not(target_os = "linux"))]
const SIGCONT: i32 = 19;
/// `signal()` 的 `SIG_DFL` / `SIG_IGN`；Linux 和 macOS 上都是 0 / 1。
const SIG_DFL: usize = 0;
const SIG_IGN: usize = 1;
const WNOHANG: i32 = 1;
const WUNTRACED: i32 = 2;
#[cfg(target_os = "linux")]
const WCONTINUED: i32 = 8;
#[cfg(not(target_os = "linux"))]
const WCONTINUED: i32 = 0x10;

unsafe extern "C" {
    fn signal(signum: i32, handler: usize) -> usize;
    fn kill(pid: i32, sig: i32) -> i32;
    fn getpid() -> i32;
    fn waitpid(pid: i32, status: *mut i32, options: i32) -> i32;
    fn raise(sig: i32) -> i32;
    fn getpgrp() -> i32;
}

/// 正在等的 agent 的 pid；0 表示还没起来。信号处理函数只读它、只调 `kill`（异步信号安全）。
static CHILD: AtomicI32 = AtomicI32::new(0);
/// agent 起来之前收到的 SIGTERM / SIGHUP，起来后补转。
static PENDING: AtomicI32 = AtomicI32::new(0);

extern "C" fn forward(sig: i32) {
    let pid = CHILD.load(Ordering::SeqCst);
    if pid > 0 {
        // SAFETY: kill 是异步信号安全的，只给 agent 发同一个信号。
        unsafe { kill(pid, sig) };
    } else {
        PENDING.store(sig, Ordering::SeqCst);
    }
}

/// 等待期间 crew 的信号处置；drop 时放回原样。要在 spawn **之前**装上：spawn 和装处置之间
/// 若有空档，这时按 Ctrl-C 会让 crew 先退出、label 留下。agent 那一侧在 exec 前放回原处置
/// （[`Dispositions::restore_in_child`]），所以它看到的和 crew 被启动时一样。
pub(super) struct Dispositions {
    saved: [(i32, usize); 4],
}

impl Dispositions {
    pub(super) fn install() -> Self {
        let forward_handler = forward as extern "C" fn(i32) as usize;
        let mut saved = [
            (SIGINT, SIG_IGN),
            (SIGQUIT, SIG_IGN),
            (SIGTERM, forward_handler),
            (SIGHUP, forward_handler),
        ];
        for (signum, handler) in &mut saved {
            // SAFETY: 只改本进程的信号处置；读回的旧处置存起来，drop 时放回。
            *handler = unsafe { signal(*signum, *handler) };
        }
        Self { saved }
    }

    /// 让 `cmd` 启动的进程在 exec 前放回 crew 被启动时的处置（忽略的照样忽略，例如 nohup）。
    pub(super) fn restore_in_child(&self, cmd: &mut Command) {
        let saved = self.saved;
        // SAFETY: pre_exec 在 fork 之后、exec 之前运行，里面只调 signal()（不分配、不加锁）。
        unsafe {
            cmd.pre_exec(move || {
                for (signum, handler) in saved {
                    signal(signum, handler);
                }
                Ok(())
            });
        }
    }
}

impl Drop for Dispositions {
    fn drop(&mut self) {
        CHILD.store(0, Ordering::SeqCst);
        PENDING.store(0, Ordering::SeqCst);
        for (signum, handler) in self.saved {
            // SAFETY: 放回 install() 时读到的处置。
            unsafe { signal(signum, handler) };
        }
    }
}

/// crew 是不是自己进程组的组长（被作业控制 shell 当作一个作业直接启动）。hc 的 `foreground.pid`
/// 是前台进程组的组长：只有这时它在 crew 死后会变，认领才能被读的一方核对（[`crate::hc::Claim`]）。
/// `bash -c '…'`、包装脚本里的 crew 和外层同组，外层在 crew 被杀后仍是组长，残留会一直被认成有效。
pub(super) fn leads_own_group() -> bool {
    // SAFETY: getpgrp、getpid 没有参数，总会成功。
    unsafe { getpgrp() == getpid() }
}

/// agent 起来之前收到的 SIGTERM / SIGHUP（打 label 的那段时间）：取走它，调用方据此不再启动 agent，
/// 摘掉 label 后以这个信号结束。
pub(super) fn take_pending() -> Option<i32> {
    match PENDING.swap(0, Ordering::SeqCst) {
        0 => None,
        sig => Some(sig),
    }
}

/// 等 `pid` 结束（退出或被信号杀死）。期间它停下时 crew 也停下（见模块说明）。
pub(super) fn wait(pid: u32) -> io::Result<ExitStatus> {
    let pid = i32::try_from(pid).map_err(|_| io::Error::other("pid out of range"))?;
    CHILD.store(pid, Ordering::SeqCst);
    let pending = PENDING.swap(0, Ordering::SeqCst);
    if pending != 0 {
        // SAFETY: 补转 agent 起来之前 crew 收到的信号。
        unsafe { kill(pid, pending) };
    }
    loop {
        let status = wait_once(pid, WUNTRACED)?;
        let Some(status) = status else { continue };
        if status.stopped_signal().is_none() {
            return Ok(status);
        }
        // Ctrl-Z（cooked 模式）时整个进程组一起停，crew 醒来时 agent 往往已被 `fg` 继续：
        // 先看它在这期间有没有被继续过，有就不再停一次（否则用户得多按一次 fg）。
        match wait_once(pid, WNOHANG | WCONTINUED)? {
            Some(again) if again.continued() => continue,
            Some(ended) if ended.stopped_signal().is_none() => return Ok(ended),
            _ => {}
        }
        // SAFETY: 停下自己（SIGSTOP 不能被忽略），shell 看到作业停了、拿回终端；
        // 被 SIGCONT 唤醒后从这里接着跑，再让 agent 继续。
        unsafe {
            kill(getpid(), SIGSTOP);
            kill(pid, SIGCONT);
        }
    }
}

/// 一次 `waitpid`。被信号打断（EINTR）或 `WNOHANG` 下没有变化时是 `None`。
fn wait_once(pid: i32, options: i32) -> io::Result<Option<ExitStatus>> {
    let mut raw = 0;
    // SAFETY: raw 是有效的输出位置；只等自己 spawn 的子进程。
    let got = unsafe { waitpid(pid, &mut raw, options) };
    if got < 0 {
        let err = io::Error::last_os_error();
        return if err.kind() == io::ErrorKind::Interrupted {
            Ok(None)
        } else {
            Err(err)
        };
    }
    Ok((got == pid).then(|| ExitStatus::from_raw(raw)))
}

/// agent 被信号 `sig` 结束、label 也摘了：crew 以同一个信号结束，shell 看到「被信号杀死」，
/// 和 exec 时一样（`crew run x; next` 这类脚本在 Ctrl-C 后会停下）。处置放回默认后再发；
/// 发了还活着（例如这个信号停不掉进程）就返回，由调用方按 128 + 信号号退出。
pub(super) fn reraise(sig: i32) {
    // SAFETY: 只改本进程的处置并给自己发信号。
    unsafe {
        signal(sig, SIG_DFL);
        raise(sig);
    }
}

#[cfg(test)]
pub(super) mod probe {
    //! 测试用：读当前处置（设成 SIG_IGN 再放回去）。
    use super::*;

    pub(in crate::launch::exec) fn disposition(signum: i32) -> usize {
        // SAFETY: 读出后立刻放回，不改变处置。
        unsafe {
            let current = signal(signum, SIG_IGN);
            signal(signum, current);
            current
        }
    }

    pub(in crate::launch::exec) const KEYS: [i32; 2] = [SIGINT, SIGQUIT];
    pub(in crate::launch::exec) const FORWARDED: [i32; 2] = [SIGTERM, SIGHUP];
    pub(in crate::launch::exec) const IGNORED: usize = SIG_IGN;

    /// 给本进程发一个信号（测试 SIGTERM 在 agent 起来前被记下）。
    pub(in crate::launch::exec) fn raise_here(sig: i32) {
        // SAFETY: 只给本进程发；调用方已装好处理函数。
        unsafe { raise(sig) };
    }
}
