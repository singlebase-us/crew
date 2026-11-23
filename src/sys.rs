//! 原生 Windows 上用到的几个系统调用（PLAN §2「平台系统调用不引入 crate」）。
//!
//! 只有五六个签名稳定的函数，手写 `extern` 声明比引入 `windows-sys` 划算。
//! unix 代码路径不经过这里。

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;

    const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 0x0000_0002;

    #[link(name = "bcrypt")]
    unsafe extern "system" {
        fn BCryptGenRandom(
            algorithm: *mut c_void,
            buffer: *mut u8,
            len: u32,
            flags: u32,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetConsoleCtrlHandler(handler: *mut c_void, add: i32) -> i32;
    }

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
                    "BCryptGenRandom 返回 NTSTATUS {status:#010x}"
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
}

#[cfg(windows)]
pub use imp::{random_bytes, ignore_ctrl_c};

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
    fn ignore_ctrl_c_toggles() {
        ignore_ctrl_c(true).unwrap();
        ignore_ctrl_c(false).unwrap();
    }
}
