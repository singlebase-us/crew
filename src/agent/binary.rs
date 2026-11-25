//! 二进制解析：PATH / PATHEXT 查找、脚本包装拒绝、`--version` 探测（PLAN §3.4）。

use super::AgentKind;
use crate::error::{Error, Result};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// `--version` 只用来展示，不能让一个卡住的二进制拖住 `crew agents`。
const VERSION_TIMEOUT: Duration = Duration::from_secs(2);

impl AgentKind {
    /// 上岗用的二进制绝对路径：`CREW_PI` 等覆盖变量优先，否则在 `path_env`（调用方的 PATH）里找。
    /// 找不到或不可执行时返回 `External`（exit 3），在调用 hc 之前就拒绝。
    pub fn program(
        self,
        override_value: Option<&std::ffi::OsStr>,
        path_env: Option<&std::ffi::OsStr>,
    ) -> Result<PathBuf> {
        let candidate = match override_value.filter(|v| !v.is_empty()) {
            Some(value) => Some(
                std::path::absolute(value)
                    .map_err(|e| Error::io("resolve", Path::new(value), e, "use a full path"))?,
            ),
            None => match path_env.map(|path| lookup_in(self.name(), path)) {
                Some(Lookup::Found(program)) => Some(program),
                Some(Lookup::ScriptOnly(script)) => return Err(script_refused(self, &script)),
                Some(Lookup::NotFound) | None => None,
            },
        };
        match candidate {
            Some(program) if is_executable(&program) => Ok(program),
            Some(program) if cfg!(windows) && is_script_wrapper(&program) => {
                Err(script_refused(self, &program))
            }
            Some(program) => Err(Error::external(
                format!(
                    "{} is not an executable file (from {})",
                    program.display(),
                    self.env_override()
                ),
                format!(
                    "check where {} points, or unset it to use {} from PATH",
                    self.env_override(),
                    self.name()
                ),
            )),
            None => Err(Error::external(
                format!("{} was not found on PATH", self.name()),
                format!(
                    "install {} or add it to PATH; you can also set {}=<absolute path>",
                    self.name(),
                    self.env_override()
                ),
            )),
        }
    }
}

/// 运行 `<program> --version`，取第一行非空输出；超时、非 0 退出或没有输出都返回 `None`。
pub(super) fn probe_version(program: &Path) -> Option<String> {
    let mut child = Command::new(program)
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + VERSION_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10));
            }
            Ok(None) | Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let output = child.wait_with_output().ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let line = stdout
        .lines()
        .chain(stderr.lines())
        .map(str::trim)
        .find(|line| !line.is_empty())?;
    Some(line.chars().take(120).collect())
}

pub(super) fn find_in_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    match lookup_in(name, &path) {
        Lookup::Found(program) | Lookup::ScriptOnly(program) => Some(program),
        Lookup::NotFound => None,
    }
}

/// 在 PATH 里找 agent 的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Lookup {
    Found(PathBuf),
    /// 原生 Windows 上只找到 npm 生成的 `.cmd` / `.bat` 包装。
    ScriptOnly(PathBuf),
    NotFound,
}

#[cfg(not(windows))]
fn lookup_in(name: &str, path_env: &std::ffi::OsStr) -> Lookup {
    std::env::split_paths(path_env)
        .map(|dir| dir.join(name))
        .find(|c| is_executable(c))
        .map_or(Lookup::NotFound, Lookup::Found)
}

#[cfg(windows)]
fn lookup_in(name: &str, path_env: &std::ffi::OsStr) -> Lookup {
    let pathext = std::env::var("PATHEXT").unwrap_or_default();
    windows_lookup(name, std::env::split_paths(path_env), &pathext, |c| {
        c.is_file()
    })
}

/// Windows 默认的 PATHEXT（变量为空时用）。
const DEFAULT_PATHEXT: &str = ".COM;.EXE;.BAT;.CMD";

/// 原生 Windows 的查找规则：按 PATH 的目录顺序、每个目录里按 PATHEXT 的扩展名顺序找
/// `<name><ext>`，只接受 `.exe`。npm 生成的 `.cmd` 包装要经 cmd.exe 启动，传不了含换行的
/// 首条消息，所以哪怕排在前面也跳过；整个 PATH 都没有 `.exe`、却有 `.cmd` / `.bat` 时
/// 返回 [`Lookup::ScriptOnly`]，让调用方给出明确的提示。纯函数，Linux 上也测。
#[cfg_attr(
    not(any(windows, test)),
    expect(
        dead_code,
        reason = "only runs the lookup on native Windows; on Linux only its unit test runs"
    )
)]
pub(super) fn windows_lookup(
    name: &str,
    dirs: impl IntoIterator<Item = PathBuf>,
    pathext: &str,
    is_file: impl Fn(&Path) -> bool,
) -> Lookup {
    let pathext = if pathext.trim().is_empty() {
        DEFAULT_PATHEXT
    } else {
        pathext
    };
    let exts: Vec<&str> = pathext
        .split(';')
        .map(str::trim)
        .filter(|e| !e.is_empty())
        .collect();
    let mut script = None;
    for dir in dirs {
        for ext in &exts {
            let candidate = dir.join(format!("{name}{}", ext.to_ascii_lowercase()));
            if !is_file(&candidate) {
                continue;
            }
            if ext.eq_ignore_ascii_case(".exe") {
                return Lookup::Found(candidate);
            }
            if script.is_none() && is_script_wrapper(&candidate) {
                script = Some(candidate);
            }
        }
    }
    script.map_or(Lookup::NotFound, Lookup::ScriptOnly)
}

/// 扩展名是 `.cmd` / `.bat`。只在原生 Windows 上据此拒绝，其他平台按普通文件处理。
fn is_script_wrapper(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
}

pub(super) fn script_refused(kind: AgentKind, script: &Path) -> Error {
    Error::refused(
        format!(
            "{} is an npm-generated .cmd / .bat wrapper, so crew will not launch {} with it on native Windows",
            script.display(),
            kind.name()
        ),
        format!(
            "npm-generated .cmd wrappers go through cmd.exe, which cannot pass a first message with newlines; point {} at the native .exe instead",
            kind.env_override()
        ),
    )
}

pub(super) fn is_executable(path: &Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(windows)]
    {
        path.extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
    }
    #[cfg(not(any(unix, windows)))]
    {
        true
    }
}
