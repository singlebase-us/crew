//! 尝试用系统浏览器打开地址。失败只在 stderr 警告，服务照常运行。
//!
//! 打开器在后台线程里执行：`xdg-open` 有时会等浏览器退出，不能挡住请求循环。
//! 打开器的 stdout / stderr 一律丢弃，`crew serve` 的 stdout 只能有那一行地址。

use std::process::{Command, Stdio};

/// 一个候选打开器。`trust_exit` 为假时只要能启动就算成功：
/// `explorer.exe` 打开 URL 成功时退出码也是 1。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opener {
    pub program: &'static str,
    pub trust_exit: bool,
}

/// 按平台给出候选，依次尝试。
pub fn candidates(wsl: bool) -> Vec<Opener> {
    let opener = |program, trust_exit| Opener {
        program,
        trust_exit,
    };
    if cfg!(target_os = "macos") {
        vec![opener("open", true)]
    } else if cfg!(windows) {
        vec![opener("explorer", false)]
    } else if wsl {
        vec![opener("wslview", true), opener("explorer.exe", false)]
    } else {
        vec![opener("xdg-open", true)]
    }
}

/// WSL 的内核版本串里带 `microsoft`（WSL1 是 `Microsoft`，WSL2 是 `microsoft-standard-WSL2`）。
pub fn is_wsl() -> bool {
    std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .is_ok_and(|release| release.to_ascii_lowercase().contains("microsoft"))
}

/// 在后台线程里依次尝试打开 `url`；全部失败时往 stderr 写一条警告。
pub fn spawn(url: String) {
    let openers = candidates(is_wsl());
    std::thread::spawn(move || {
        let mut tried = Vec::new();
        for opener in &openers {
            match try_open(opener, &url) {
                Ok(()) => return,
                Err(reason) => tried.push(format!("{}（{reason}）", opener.program)),
            }
        }
        eprintln!(
            "crew: 没能自动打开浏览器：{}\n提示：手工在浏览器里打开上面 stdout 打印的地址；不想自动打开就加 --no-open",
            tried.join("，")
        );
    });
}

fn try_open(opener: &Opener, url: &str) -> Result<(), String> {
    let mut child = Command::new(opener.program)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let status = child.wait().map_err(|e| e.to_string())?;
    if status.success() || !opener.trust_exit {
        Ok(())
    } else {
        Err(format!("退出码 {}", status.code().unwrap_or(-1)))
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn linux_candidates() {
        let names = |wsl| -> Vec<&str> { candidates(wsl).iter().map(|o| o.program).collect() };
        assert_eq!(names(false), vec!["xdg-open"]);
        assert_eq!(names(true), vec!["wslview", "explorer.exe"]);
        assert!(!candidates(true)[1].trust_exit);
    }
}
