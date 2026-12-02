//! 原生 Windows 上用到的几个系统调用（PLAN §2「平台系统调用不引入 crate」），以及 unix 上的
//! [`effective_uid`]。
//!
//! 只有五六个签名稳定的函数，手写 `extern` 声明比引入 `windows-sys` / `libc` 划算。
//! unix 上 `process_alive` 只有一个保守的兜底实现。

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;

    const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 0x0000_0002;

    #[link(name = "bcrypt")]
    unsafe extern "system" {
        fn BCryptGenRandom(algorithm: *mut c_void, buffer: *mut u8, len: u32, flags: u32) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetConsoleCtrlHandler(handler: *mut c_void, add: i32) -> i32;
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        fn GetExitCodeProcess(process: *mut c_void, code: *mut u32) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }

    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const STILL_ACTIVE: u32 = 259;
    const ERROR_ACCESS_DENIED: i32 = 5;

    /// 用系统首选的 CSPRNG 填满 `buf`。`buf` 超过 `u32::MAX` 字节时分块填。
    pub fn random_bytes(buf: &mut [u8]) -> std::io::Result<()> {
        for chunk in buf.chunks_mut(u32::MAX as usize) {
            // SAFETY: 带 BCRYPT_USE_SYSTEM_PREFERRED_RNG 时算法句柄必须为 NULL；
            // 指针和长度来自同一个有效的可变切片，长度不超过 u32::MAX。
            let status = unsafe {
                BCryptGenRandom(
                    std::ptr::null_mut(),
                    chunk.as_mut_ptr(),
                    chunk.len() as u32,
                    BCRYPT_USE_SYSTEM_PREFERRED_RNG,
                )
            };
            // NTSTATUS：非负表示成功。
            if status < 0 {
                return Err(std::io::Error::other(format!(
                    "BCryptGenRandom returned NTSTATUS {status:#010x}"
                )));
            }
        }
        Ok(())
    }

    /// 让本进程忽略（`true`）或恢复处理（`false`）Ctrl-C。
    pub fn ignore_ctrl_c(ignore: bool) -> std::io::Result<()> {
        // SAFETY: handler 为 NULL 时第二个参数只切换本进程是否忽略 Ctrl-C，
        // 不注册回调，没有生命周期要求。
        let ok = unsafe { SetConsoleCtrlHandler(std::ptr::null_mut(), i32::from(ignore)) };
        if ok == 0 {
            Err(std::io::Error::last_os_error())
        } else {
            Ok(())
        }
    }

    /// 进程 `pid` 是否还在运行。打不开但被拒绝访问（别的用户或受保护进程）时按「在运行」算：
    /// 调用方据此决定能否删文件，误判成在运行只会让文件多留一段。
    pub fn process_alive(pid: u32) -> bool {
        // SAFETY: OpenProcess 只读参数；返回的句柄在本函数内用完并关闭。
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if handle.is_null() {
            return std::io::Error::last_os_error().raw_os_error() == Some(ERROR_ACCESS_DENIED);
        }
        let mut code = 0u32;
        // SAFETY: handle 有效，code 指向本地变量。
        let ok = unsafe { GetExitCodeProcess(handle, &mut code) };
        // SAFETY: handle 由 OpenProcess 返回且只关闭这一次。
        unsafe { CloseHandle(handle) };
        // 进程自己以 259 退出时也会读成 STILL_ACTIVE：同样只会让文件多留。
        ok == 0 || code == STILL_ACTIVE
    }
}

#[cfg(windows)]
pub use imp::{ignore_ctrl_c, process_alive, random_bytes};

/// 非 Windows 上不写提示文件（PLAN §3.6），没有要按 pid 清理的东西；保守地当作在运行。
#[cfg(not(windows))]
pub fn process_alive(_pid: u32) -> bool {
    true
}

/// 本进程的有效 uid：检查 crew 自己写的可执行脚本所在目录是不是只归自己（PLAN §4.26 V4）。
#[cfg(unix)]
pub fn effective_uid() -> u32 {
    unsafe extern "C" {
        fn geteuid() -> u32;
    }
    // SAFETY: geteuid 没有参数，总会成功。
    unsafe { geteuid() }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn random_bytes_fills_and_differs() {
        let mut a = [0u8; 32];
        let mut b = [0u8; 32];
        random_bytes(&mut a).unwrap();
        random_bytes(&mut b).unwrap();
        assert_ne!(a, [0u8; 32]);
        assert_ne!(a, b);
    }

    #[test]
    fn current_pid_is_alive() {
        assert!(process_alive(std::process::id()));
        // 刚退出的子进程：wait 之后 pid 对应的进程已结束（句柄已关，pid 可能被复用，但概率极低）。
        let mut child = std::process::Command::new("cmd.exe")
            .args(["/c", "exit 0"])
            .spawn()
            .unwrap();
        let pid = child.id();
        child.wait().unwrap();
        drop(child);
        assert!(!process_alive(pid));
    }

    #[test]
    fn ignore_ctrl_c_toggles() {
        ignore_ctrl_c(true).unwrap();
        ignore_ctrl_c(false).unwrap();
    }
}
