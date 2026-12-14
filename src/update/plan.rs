//! 能不能替换正在运行的 crew（ADR 0012 §3.6「替换条件」）。纯函数：平台、程序路径、构建方式与目录探测都作
//! 参数，Linux 的 `cargo test` 也覆盖 Windows 的分支。

use super::install_command;
use crate::infra::job::Problem;
use crate::infra::project::Platform;
use std::path::{Path, PathBuf};

/// 构建方式：发布构建（`scripts/release.sh` 带 `CREW_BUILD_CHANNEL=release` 编出的）才会被自更新替换；
/// 源码构建（`make cli`、`make install-linux` 等）不替换，用户按自己编的方式更新。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Build {
    Release,
    Source { commit: String },
}

impl Build {
    pub fn name(&self) -> &'static str {
        match self {
            Build::Release => "release",
            Build::Source { .. } => "source",
        }
    }

    /// 编译期的 `CREW_BUILD_CHANNEL` 定构建方式；调试构建另可用同名的运行时变量覆盖（只给测试用，发布构建
    /// 不读）。
    pub fn current() -> Build {
        let runtime = if cfg!(debug_assertions) {
            std::env::var("CREW_BUILD_CHANNEL").ok()
        } else {
            None
        };
        Build::from_channel(
            option_env!("CREW_BUILD_CHANNEL"),
            runtime.as_deref(),
            env!("BUILD_GIT_COMMIT"),
        )
    }

    pub(super) fn from_channel(
        compiled: Option<&str>,
        runtime: Option<&str>,
        commit: &str,
    ) -> Build {
        match runtime.or(compiled) {
            Some("release") => Build::Release,
            _ => Build::Source {
                commit: commit.to_owned(),
            },
        }
    }
}

/// 能替换时装到哪里。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replace {
    /// 安装脚本的 `--dir`：当前程序所在的目录。
    pub dir: PathBuf,
    /// 目录里有 `crew-desktop` 与 `uninstall`，即这份 crew 是 crew app 的一部分。
    pub in_app: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Plan {
    Replace(Replace),
    Refuse(Problem),
}

/// 程序所在的目录，按 `os` 的分隔符切（Windows 路径在 Linux 上 `Path::parent` 切不开）。
fn parent(os: Platform, exe: &Path) -> Option<PathBuf> {
    let text = exe.to_string_lossy();
    let cut = text.rfind(|c| c == '/' || (os == Platform::Windows && c == '\\'))?;
    let dir = if cut == 0 { &text[..1] } else { &text[..cut] };
    (!dir.is_empty()).then(|| PathBuf::from(dir))
}

/// `dir_writable`：unix 上目录能不能写（Windows 不问）；`dir_has`：目录里有没有这个文件。
pub fn plan(
    os: Platform,
    exe: &Path,
    build: &Build,
    dir_writable: impl FnOnce(&Path) -> bool,
    dir_has: impl Fn(&Path, &str) -> bool,
) -> Plan {
    if let Build::Source { commit } = build {
        return Plan::Refuse(Problem::new(
            format!("this crew was built from source (commit {commit})"),
            format!(
                "update it the way you built it (for example make install-linux), or switch to release builds with {}",
                install_command(os, None)
            ),
        ));
    }
    let Some(dir) = parent(os, exe) else {
        return Plan::Refuse(Problem::new(
            format!("cannot tell which directory {} is in", exe.display()),
            format!("install crew again with {}", install_command(os, None)),
        ));
    };
    let (desktop, uninstall) = match os {
        Platform::Unix => ("crew-desktop", "uninstall"),
        Platform::Windows => ("crew-desktop.exe", "uninstall.exe"),
    };
    let in_app = dir_has(&dir, desktop) && dir_has(&dir, uninstall);
    match os {
        Platform::Windows if !in_app => Plan::Refuse(Problem::new(
            format!(
                "{} is not the crew.exe of crew app (there is no {desktop} and {uninstall} next to it)",
                exe.display()
            ),
            format!(
                "only the crew.exe installed with crew app is replaced; to update this one, install the app with {}",
                install_command(os, None)
            ),
        )),
        Platform::Unix if !dir_writable(&dir) => Plan::Refuse(Problem::new(
            format!(
                "cannot write to {}, so crew cannot replace itself there",
                dir.display()
            ),
            format!(
                "install into a directory you can write to with {}",
                install_command(os, Some("~/.local/bin"))
            ),
        )),
        _ => Plan::Replace(Replace { dir, in_app }),
    }
}

#[cfg(test)]
mod tests;
