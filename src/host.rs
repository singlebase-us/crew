//! crew 当前运行在哪个系统（PLAN §4.13「当前是哪个系统」）。
//!
//! 自带 skill 只装进 crew 所在系统里的 agent（DESIGN 第 14、18 条）：WSL 里的 crew 装 WSL 的
//! home，原生 Windows 的 crew 装 `%USERPROFILE%`。CLI 和网页要把这件事写明，用户才分得清
//! 装到了哪一边。判断是纯函数，Linux 上也测 Windows、macOS、WSL 的分支。

use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Host {
    /// `linux`、`macos`、`windows`；其他系统原样给出 `std::env::consts::OS`。WSL 也是 `linux`。
    pub os: String,
    /// 给人看的名字：`Linux`、`macOS`、`Windows`，WSL 为 `WSL · <发行版>`。
    pub label: String,
    /// 用户 home 的绝对路径：skill 装在它下面。
    pub home: PathBuf,
}

/// `os` 是 `std::env::consts::OS`，`osrelease` 是 `/proc/sys/kernel/osrelease` 的内容，
/// `wsl_distro` 是 `WSL_DISTRO_NAME`。内核版本串含 `microsoft` 判为 WSL，和
/// `serve::open::is_wsl` 同一规则。
pub fn describe(os: &str, osrelease: Option<&str>, wsl_distro: Option<&str>, home: &Path) -> Host {
    let wsl =
        os == "linux" && osrelease.is_some_and(|r| r.to_ascii_lowercase().contains("microsoft"));
    let label = match os {
        "linux" if wsl => match wsl_distro.map(str::trim).filter(|d| !d.is_empty()) {
            Some(distro) => format!("WSL · {distro}"),
            None => "WSL".to_owned(),
        },
        "linux" => "Linux".to_owned(),
        "macos" => "macOS".to_owned(),
        "windows" => "Windows".to_owned(),
        other => other.to_owned(),
    };
    Host {
        os: os.to_owned(),
        label,
        home: home.to_path_buf(),
    }
}

/// 当前进程所在的系统。`home` 由调用方给（通常是 `std::env::home_dir()`）。
pub fn current(home: &Path) -> Host {
    let osrelease = std::fs::read_to_string("/proc/sys/kernel/osrelease").ok();
    let distro = std::env::var("WSL_DISTRO_NAME").ok();
    describe(
        std::env::consts::OS,
        osrelease.as_deref(),
        distro.as_deref(),
        home,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const WSL2: &str = "6.6.87.2-microsoft-standard-WSL2\n";

    #[test]
    fn wsl_label_uses_distro_name() {
        let host = describe("linux", Some(WSL2), Some("Ubuntu"), Path::new("/home/u"));
        assert_eq!(host.os, "linux");
        assert_eq!(host.label, "WSL · Ubuntu");
        assert_eq!(host.home, Path::new("/home/u"));
        // WSL1 的版本串是大写的 Microsoft。
        let wsl1 = describe(
            "linux",
            Some("4.4.0-19041-Microsoft"),
            Some("Debian"),
            Path::new("/home/u"),
        );
        assert_eq!(wsl1.label, "WSL · Debian");
    }

    #[test]
    fn windows_and_macos_labels() {
        let home = Path::new(r"C:\Users\u");
        // 原生 Windows 上即使设了 WSL_DISTRO_NAME 也不是 WSL。
        let win = describe("windows", None, Some("Ubuntu"), home);
        assert_eq!(
            (win.os.as_str(), win.label.as_str()),
            ("windows", "Windows")
        );
        assert_eq!(win.home, home);
        let mac = describe("macos", None, None, Path::new("/Users/u"));
        assert_eq!((mac.os.as_str(), mac.label.as_str()), ("macos", "macOS"));
        let linux = describe(
            "linux",
            Some("6.8.0-45-generic"),
            None,
            Path::new("/home/u"),
        );
        assert_eq!(
            (linux.os.as_str(), linux.label.as_str()),
            ("linux", "Linux")
        );
        let unreadable = describe("linux", None, Some("Ubuntu"), Path::new("/home/u"));
        assert_eq!(unreadable.label, "Linux");
    }

    #[test]
    fn wsl_without_distro_env_says_wsl() {
        for distro in [None, Some(""), Some("  ")] {
            let host = describe("linux", Some(WSL2), distro, Path::new("/home/u"));
            assert_eq!(host.label, "WSL", "{distro:?}");
        }
    }

    #[test]
    fn host_json_shape() {
        let host = describe("linux", Some(WSL2), Some("Ubuntu"), Path::new("/home/u"));
        assert_eq!(
            serde_json::to_value(&host).unwrap(),
            serde_json::json!({"os": "linux", "label": "WSL · Ubuntu", "home": "/home/u"})
        );
    }
}
