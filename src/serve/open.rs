//! 尝试用系统浏览器打开地址。失败只在 stderr 警告，服务照常运行。
//!
//! 打开器在后台线程里执行：`xdg-open` 有时会等浏览器退出，不能挡住请求循环。
//! 打开器的 stdout / stderr 一律丢弃，`crew serve` 的 stdout 只能有那一行地址。

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// 一个候选打开器。`args` 是 URL 之前的固定参数（rundll32 要先传处理函数）。
///
/// `trust_exit` 为假时只要能启动就算成功：`rundll32.exe` 打开 URL 成功时退出码是 0，
/// 但实测 dll、处理函数、URL 全都不存在时也是 0（2026-11-24 在 Windows 10.0.26200 上试过
/// 三种坏参数），退出码说明不了任何事，和原来的 `explorer.exe` 一样只能信“启动成功”。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opener {
    pub program: String,
    pub args: Vec<&'static str>,
    pub trust_exit: bool,
}

/// rundll32 调 URL 协议处理器的固定参数。
const RUNDLL32_ARGS: [&str; 1] = ["url.dll,FileProtocolHandler"];

/// 平台分支单独列出，测试才能在 Linux 上断言 Windows / macOS 的候选。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Platform {
    Macos,
    Windows,
    Unix,
}

fn current_platform() -> Platform {
    if cfg!(target_os = "macos") {
        Platform::Macos
    } else if cfg!(windows) {
        Platform::Windows
    } else {
        Platform::Unix
    }
}

/// 按平台给出候选，依次尝试。`rundll32` 是 WSL 上找不到 `rundll32.exe` 时的退路
/// （原生 Windows 直接用 PATH 上的 `rundll32.exe`）。
pub fn candidates(wsl: bool, rundll32: &str) -> Vec<Opener> {
    candidates_for(current_platform(), wsl, rundll32)
}

fn candidates_for(platform: Platform, wsl: bool, rundll32: &str) -> Vec<Opener> {
    let opener = |program: &str, args: &[&'static str], trust_exit| Opener {
        program: program.to_owned(),
        args: args.to_vec(),
        trust_exit,
    };
    match platform {
        Platform::Macos => vec![opener("open", &[], true)],
        Platform::Windows => vec![opener("rundll32.exe", &RUNDLL32_ARGS, false)],
        // wslview 是 WSL 用户自己装的浏览器桥，装了它比 rundll32 更贴近 Linux 这边的想法。
        Platform::Unix if wsl => vec![
            opener("wslview", &[], true),
            opener(rundll32, &RUNDLL32_ARGS, false),
        ],
        Platform::Unix => vec![opener("xdg-open", &[], true)],
    }
}

/// WSL 的内核版本串里带 `microsoft`（WSL1 是 `Microsoft`，WSL2 是 `microsoft-standard-WSL2`）。
pub fn is_wsl() -> bool {
    std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .is_ok_and(|release| release.to_ascii_lowercase().contains("microsoft"))
}

/// 在后台线程里依次尝试打开 `url`；全部失败时往 stderr 写一条警告。
pub fn spawn(url: String) {
    let openers = candidates(is_wsl(), &wsl_rundll32());
    std::thread::spawn(move || {
        let mut tried = Vec::new();
        for opener in &openers {
            match try_open(opener, &url) {
                Ok(()) => return,
                Err(reason) => tried.push(format!("{} ({reason})", opener.program)),
            }
        }
        eprintln!(
            "crew: could not open a browser automatically: {}\nhint: open the address printed on stdout in the browser yourself; pass --no-open to skip opening it",
            tried.join(", ")
        );
    });
}

fn try_open(opener: &Opener, url: &str) -> Result<(), String> {
    let mut child = Command::new(&opener.program)
        .args(&opener.args)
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
        Err(format!("exit code {}", status.code().unwrap_or(-1)))
    }
}

/// WSL 上 `rundll32.exe` 用的程序名：PATH 上有就用名字，否则用 `/mnt/c/...` 的绝对路径。
///
/// `/etc/wsl.conf` 的 `[interop] appendWindowsPath=false`（本机就是这样）时 Windows 目录
/// 不在 PATH 上；automount 根也可能不是 `/mnt`，所以退路从 `/etc/wsl.conf` 读。
fn wsl_rundll32() -> String {
    match std::env::var_os("PATH").and_then(|path| find_in(&path, "rundll32.exe")) {
        Some(found) => found.to_string_lossy().into_owned(),
        None => format!("{}/c/Windows/System32/rundll32.exe", automount_root()),
    }
}

/// 在 `path_env` 的目录里找可执行文件名，不执行它。
fn find_in(path_env: &OsStr, name: &str) -> Option<PathBuf> {
    std::env::split_paths(path_env)
        .filter(|dir| !dir.as_os_str().is_empty())
        .map(|dir| dir.join(name))
        .find(|candidate| is_file(candidate))
}

fn is_file(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|meta| meta.is_file())
}

/// WSL automount 根：`/etc/wsl.conf` 的 `[automount] root`，没写就用 WSL 默认的 `/mnt`。
fn automount_root() -> String {
    std::fs::read_to_string("/etc/wsl.conf")
        .ok()
        .and_then(|text| automount_root_from(&text))
        .unwrap_or_else(|| "/mnt".to_owned())
}

/// 只认 `[automount]` 段里的 `root`；值两边的引号（INI 允许）和末尾 `/` 去掉。
fn automount_root_from(text: &str) -> Option<String> {
    let mut in_automount = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_automount = line == "[automount]";
            continue;
        }
        if !in_automount {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim() != "root" {
            continue;
        }
        let root = value.trim().trim_matches('"').trim_end_matches('/');
        if !root.is_empty() {
            return Some(root.to_owned());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(wsl: bool, rundll32: &str) -> Vec<String> {
        candidates_for(Platform::Unix, wsl, rundll32)
            .into_iter()
            .map(|o| o.program)
            .collect()
    }

    #[test]
    fn candidates_are_exact_for_each_platform() {
        let rundll32 = "/mnt/c/Windows/System32/rundll32.exe";
        assert_eq!(
            candidates_for(Platform::Unix, true, rundll32),
            vec![
                Opener {
                    program: "wslview".into(),
                    args: vec![],
                    trust_exit: true,
                },
                Opener {
                    program: rundll32.into(),
                    args: vec!["url.dll,FileProtocolHandler"],
                    trust_exit: false,
                },
            ]
        );
        assert_eq!(
            candidates_for(Platform::Unix, false, rundll32),
            vec![Opener {
                program: "xdg-open".into(),
                args: vec![],
                trust_exit: true,
            }]
        );
        assert_eq!(
            candidates_for(Platform::Windows, false, rundll32),
            vec![Opener {
                program: "rundll32.exe".into(),
                args: vec!["url.dll,FileProtocolHandler"],
                trust_exit: false,
            }]
        );
        assert_eq!(
            candidates_for(Platform::Macos, false, rundll32),
            vec![Opener {
                program: "open".into(),
                args: vec![],
                trust_exit: true,
            }]
        );
    }

    #[test]
    fn wsl_prefers_wslview_and_never_explorer() {
        assert_eq!(
            names(true, "/mnt/c/rundll32.exe"),
            ["wslview", "/mnt/c/rundll32.exe"]
        );
        assert_eq!(names(false, "/mnt/c/rundll32.exe"), ["xdg-open"]);
    }

    #[test]
    fn automount_root_reads_only_the_automount_section() {
        assert_eq!(automount_root_from(""), None);
        assert_eq!(automount_root_from("[boot]\nroot = /boot\n"), None);
        assert_eq!(
            automount_root_from("[boot]\nsystemd=true\n\n[automount]\nroot = /mnt2\n"),
            Some("/mnt2".to_owned())
        );
        assert_eq!(
            automount_root_from("[automount]\nroot=\"/windrive/\"\n"),
            Some("/windrive".to_owned())
        );
        // 段后的 root 不算。
        assert_eq!(
            automount_root_from("[automount]\nenabled = true\n[interop]\nroot = /nope\n"),
            None
        );
    }

    #[test]
    fn find_in_returns_file_from_first_matching_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let empty = tmp.path().join("empty");
        let first = tmp.path().join("first");
        let second = tmp.path().join("second");
        std::fs::create_dir_all(&empty).unwrap();
        std::fs::create_dir_all(&first).unwrap();
        std::fs::create_dir_all(&second).unwrap();
        let name = "rundll32.exe";
        std::fs::write(first.join(name), b"").unwrap();
        std::fs::write(second.join(name), b"").unwrap();
        let path = std::env::join_paths([&empty, &first, &second]).unwrap();
        assert_eq!(find_in(&path, name), Some(first.join(name)));
        assert_eq!(find_in(&path, "absent.exe"), None);
        // 目录同名不算找到。
        std::fs::create_dir(second.join("dir.exe")).unwrap();
        assert_eq!(find_in(&path, "dir.exe"), None);
    }
}
