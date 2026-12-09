//! 在 crew app 里安装 / 手动更新 herdr-core（PLAN §4.37、ADR 0007）：找 hc、查状态、查最新版本、
//! 跑安装脚本。
//!
//! 安装脚本的原文只有一份字面量（`macro_rules!`），界面显示、复制的常量与执行用的文本都由
//! `concat!` 从它拼出来，改一处两边一起变（评审 P1-1）。库不认识 `serve`：任务的进度经构造时传入的
//! 回调通知调用方。

mod job;

use super::invoke::{Failure, HC_CALL_DEADLINE, output_within};
use crate::error::{Error, Result};
use crate::infra::fsutil;
use crate::infra::project::Platform;
use serde::{Deserialize, Serialize};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use job::Job;
pub use job::JobView;

macro_rules! install_sh {
    () => {
        "curl -fsSL https://releases.herdr.dev/core/install.sh | sh"
    };
}

macro_rules! install_ps1_script {
    () => {
        "irm https://releases.herdr.dev/core/install.ps1 | iex"
    };
}

/// unix 上界面显示、复制的命令（用户 2026-12-09 给的原文）。
pub const INSTALL_SH: &str = install_sh!();
/// Windows 上 `-Command` 的参数。
pub const INSTALL_PS1_SCRIPT: &str = install_ps1_script!();
/// Windows 上界面显示、复制的命令（用户给的原文）。
pub const INSTALL_PS1: &str = concat!("powershell -c \"", install_ps1_script!(), "\"");
macro_rules! redirect {
    () => {
        "exec >\"$1\" 2>&1 </dev/null; "
    };
}

/// unix 上 `sh -c` 的文本：第一句把输出接到 `$1`（日志文件；路径作位置参数传，不拼进文本），再跑原文。
const UNIX_RUN: &str = concat!(redirect!(), install_sh!());

/// `latest.json` 的地址（与两个安装脚本读的是同一个文件）。
pub const LATEST_URL: &str = "https://releases.herdr.dev/core/latest.json";
/// 查最新版本的外层期限（curl 自己 `--max-time 10`）。
const LATEST_DEADLINE: Duration = Duration::from_secs(15);
/// `latest.json` 最多读这么多字节。
const LATEST_MAX: u64 = 64 * 1024;
/// 安装最多跑这么久（已定第 4 项）：下载时 `curl -fsSL` 没有输出，只能看总时长。
pub const INSTALL_DEADLINE: Duration = Duration::from_secs(10 * 60);
/// 日志临时文件名前缀；残留清理也按它认。
const LOG_PREFIX: &str = "crew-hc-install-";
/// 残留日志超过这么久才删（还在跑的任务不会这么久不写完）。
const STALE_LOG_AGE: Duration = Duration::from_secs(60 * 60);
/// 安装任务的环境去掉这些：装的要是「检查更新」看到的那个版本、从同一个地方下载。
const JOB_ENV_REMOVED: [&str; 3] = ["HERDR_RELEASES_URL", "HC_VERSION", "HC_BUNDLE_ONLY"];

const NETWORK_HINT: &str = "check the network or proxy, then try again";
const CREW_HC_HINT: &str = "unset CREW_HC, or point it at the hc you want crew to use";
const BUSY_HINT: &str = "an install is already running; wait for it to finish";

/// hc 是从哪找到的。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Via {
    /// `CREW_HC`（原样用，不走兜底）。
    Env,
    /// PATH 上的 `hc`。
    Path,
    /// 安装脚本的默认目录（不在 PATH 上）。
    InstallDir,
    /// 哪里都没有。
    None,
}

impl Via {
    fn name(self) -> Option<&'static str> {
        match self {
            Via::Env => Some("env"),
            Via::Path => Some("path"),
            Via::InstallDir => Some("install_dir"),
            Via::None => None,
        }
    }
}

/// [`locate`] 的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Located {
    /// `Env`：`CREW_HC` 的原值；`Path`、`InstallDir`：找到的文件；`None`：`hc`。
    pub program: PathBuf,
    pub via: Via,
    /// 安装脚本会装到的目录（`$HC_INSTALL_DIR` 或默认目录）；算不出（没有 home）时为 `None`。
    pub install_dir: Option<PathBuf>,
    /// `CREW_HC` 是单段名字（例如 `hc2`）时它在 PATH 上找到的文件：执行时操作系统按 PATH 找，显示的
    /// 路径要和执行的对上。
    env_on_path: Option<PathBuf>,
    os: Platform,
}

impl Located {
    /// 执行用、也是 unix `--dry-run` 打印的程序：PATH 上的仍是光秃秃的 `hc`（交给操作系统找，
    /// 输出形状不变），只有兜底目录里找到的才是绝对路径。
    pub fn command(&self) -> PathBuf {
        match self.via {
            Via::Env | Via::InstallDir => self.program.clone(),
            Via::Path | Via::None => PathBuf::from("hc"),
        }
    }

    /// 原生 Windows `--dry-run`（connect 形状要绝对路径，PLAN §4.11）打印的程序：`CREW_HC` 是单段名字时
    /// 取 PATH 上找到的（找不到原样），否则取绝对路径；找到的文件原样；找不到时是 `hc`。
    pub fn absolute(&self) -> PathBuf {
        match self.via {
            Via::Env if self.program.components().count() <= 1 => self
                .env_on_path
                .clone()
                .unwrap_or_else(|| self.program.clone()),
            Via::Env => std::path::absolute(&self.program).unwrap_or_else(|_| self.program.clone()),
            Via::Path | Via::InstallDir => self.program.clone(),
            Via::None => PathBuf::from("hc"),
        }
    }

    /// 找到的 hc 是不是安装脚本在 Windows 上建的 `<install_dir>\hc.exe`（`herdr-core.exe` 的硬链接）：
    /// 只有这时才走硬链接分支（评审 P1-1）；PATH 上别处的 `hc.exe`（scoop、winget）不算。
    fn is_install_dir_hc_exe(&self) -> bool {
        let Some(dir) = &self.install_dir else {
            return false;
        };
        self.os == Platform::Windows
            && self.program.as_os_str().to_string_lossy().to_lowercase()
                == join(dir.as_os_str(), "hc.exe", self.os)
                    .as_os_str()
                    .to_string_lossy()
                    .to_lowercase()
    }

    /// 安装目录里的 `herdr-core`（Windows 带 `.exe`），给提示用。
    fn herdr_core(&self) -> Option<PathBuf> {
        let dir = self.install_dir.as_ref()?;
        Some(join(dir.as_os_str(), &exe("herdr-core", self.os), self.os))
    }
}

/// 找 hc（PLAN §4.37.2）：`CREW_HC` 有值就原样用；否则 PATH 上的 `hc`；再否则安装目录里的 `hc`、
/// `herdr-core`。平台和「文件在不在」作参数，PATH 按 `os` 自己切、路径按 `os` 拼，Linux 上也能测
/// Windows 的分支（评审 P2-1）。空值都当没设。
pub fn locate(
    crew_hc: Option<&OsStr>,
    path: Option<&OsStr>,
    home: Option<&Path>,
    local_app_data: Option<&OsStr>,
    hc_install_dir: Option<&OsStr>,
    os: Platform,
    is_file: impl Fn(&Path) -> bool,
) -> Located {
    let install_dir = install_dir(home, local_app_data, hc_install_dir, os);
    let found = |program: PathBuf, via: Via| Located {
        program,
        via,
        install_dir: install_dir.clone(),
        env_on_path: None,
        os,
    };
    let dirs: Vec<OsString> = path
        .map(|path| split_path(path, os))
        .unwrap_or_default()
        .into_iter()
        .map(|dir| unquote(dir, os))
        .filter(|dir| !dir.is_empty())
        .collect();
    let search = |file: &str| {
        dirs.iter()
            .map(|dir| join(dir, file, os))
            .find(|candidate| is_file(candidate))
    };
    if let Some(value) = crew_hc.filter(|v| !v.is_empty()) {
        let program = PathBuf::from(value);
        let mut located = found(program.clone(), Via::Env);
        if program.components().count() == 1 {
            let name = value.to_string_lossy();
            let file = if os == Platform::Windows && !name.to_lowercase().ends_with(".exe") {
                format!("{name}.exe")
            } else {
                name.into_owned()
            };
            located.env_on_path = search(&file);
        }
        return located;
    }
    let hc = exe("hc", os);
    let on_path = search(&hc);
    if let Some(program) = on_path {
        return found(program, Via::Path);
    }
    let in_dir = install_dir.as_ref().and_then(|dir| {
        [hc.clone(), exe("herdr-core", os)]
            .iter()
            .map(|file| join(dir.as_os_str(), file, os))
            .find(|candidate| is_file(candidate))
    });
    match in_dir {
        Some(program) => found(program, Via::InstallDir),
        None => found(PathBuf::from("hc"), Via::None),
    }
}

/// 安装脚本的目录：`$HC_INSTALL_DIR`，缺省 unix `~/.local/bin`、Windows `%LOCALAPPDATA%\Programs\herdr-core`。
fn install_dir(
    home: Option<&Path>,
    local_app_data: Option<&OsStr>,
    hc_install_dir: Option<&OsStr>,
    os: Platform,
) -> Option<PathBuf> {
    if let Some(dir) = hc_install_dir.filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    match os {
        Platform::Unix => {
            let home = home.filter(|h| !h.as_os_str().is_empty())?;
            Some(join(home.as_os_str(), ".local/bin", os))
        }
        Platform::Windows => {
            let base = local_app_data.filter(|d| !d.is_empty())?;
            Some(join(base, "Programs\\herdr-core", os))
        }
    }
}

fn exe(name: &str, os: Platform) -> String {
    match os {
        Platform::Unix => name.to_owned(),
        Platform::Windows => format!("{name}.exe"),
    }
}

fn separator(os: Platform) -> (char, char) {
    match os {
        Platform::Unix => ('/', ':'),
        Platform::Windows => ('\\', ';'),
    }
}

/// 按 `os` 的分隔符拼路径；`dir` 已经以分隔符结尾时不重复加。
fn join(dir: &OsStr, file: &str, os: Platform) -> PathBuf {
    let (sep, _) = separator(os);
    let bytes = dir.as_encoded_bytes();
    let ends = bytes
        .last()
        .is_some_and(|b| *b == b'/' || (os == Platform::Windows && *b == b'\\'));
    let mut joined = dir.to_os_string();
    if !ends {
        joined.push(sep.to_string());
    }
    joined.push(file);
    PathBuf::from(joined)
}

/// 按 `os` 的列表分隔符切 PATH。unix 宿主上按字节切，不丢非 UTF-8 的目录；别的宿主上按文本切
/// （非 UTF-8 的目录会变样、找不到，等同不在 PATH 上）。
fn split_path(path: &OsStr, os: Platform) -> Vec<OsString> {
    let (_, list) = separator(os);
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        path.as_bytes()
            .split(|b| *b == list as u8)
            .map(|part| OsStr::from_bytes(part).to_os_string())
            .collect()
    }
    #[cfg(not(unix))]
    {
        path.to_string_lossy()
            .split(list)
            .map(OsString::from)
            .collect()
    }
}

/// Windows 的 PATH 项可以带引号（`"C:\Program Files\x"`），`std::env::split_paths` 会去掉；这里同样去掉。
fn unquote(dir: OsString, os: Platform) -> OsString {
    if os != Platform::Windows {
        return dir;
    }
    match dir.to_str() {
        Some(text) if text.len() >= 2 && text.starts_with('"') && text.ends_with('"') => {
            OsString::from(&text[1..text.len() - 1])
        }
        _ => dir,
    }
}

/// 兜底找到 hc 时子进程的 PATH：安装目录放最前面（PLAN §4.37.2，评审 P2-2）。
pub fn child_path(dir: &Path, path: Option<&OsStr>, os: Platform) -> OsString {
    let (_, list) = separator(os);
    let mut joined = dir.as_os_str().to_os_string();
    if let Some(path) = path.filter(|p| !p.is_empty()) {
        joined.push(list.to_string());
        joined.push(path);
    }
    joined
}

/// 这一次调用 hc 用的程序与子进程环境。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HcCommand {
    pub program: PathBuf,
    /// `Some` 时子进程的 PATH 换成它（安装目录在前）；不改 serve 自己的环境。
    pub path: Option<OsString>,
}

impl HcCommand {
    /// 交给 `Command::envs` 的环境。
    pub fn envs(&self) -> Vec<(&'static str, &OsStr)> {
        self.path
            .iter()
            .map(|path| ("PATH", path.as_os_str()))
            .collect()
    }
}

/// [`Located`] 对应的调用：兜底目录里找到时子进程 PATH 前置安装目录，别的情况不加环境。
pub fn hc_command(located: &Located, path: Option<&OsStr>) -> HcCommand {
    let prefixed = match (located.via, &located.install_dir) {
        (Via::InstallDir, Some(dir)) => Some(child_path(dir, path, located.os)),
        _ => None,
    };
    HcCommand {
        program: located.command(),
        path: prefixed,
    }
}

/// 按当前进程的环境找 hc。
pub fn located() -> Located {
    let var = std::env::var_os;
    locate(
        var("CREW_HC").as_deref(),
        var("PATH").as_deref(),
        std::env::home_dir().as_deref(),
        var("LOCALAPPDATA").as_deref(),
        var("HC_INSTALL_DIR").as_deref(),
        Platform::NATIVE,
        Path::is_file,
    )
}

/// 当前进程这一次调 hc 用的程序与环境（`src/hc/mod.rs` 的每个调用都经它）。
pub(super) fn located_env() -> HcCommand {
    hc_command(&located(), std::env::var_os("PATH").as_deref())
}

/// 给人看的 `{error, hint}`。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Problem {
    pub error: String,
    pub hint: String,
}

impl Problem {
    fn new(error: impl Into<String>, hint: impl Into<String>) -> Self {
        Problem {
            error: error.into(),
            hint: hint.into(),
        }
    }
}

/// hc 的状态（PLAN §4.37.2）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Ok,
    Missing,
    Other,
    Broken,
}

impl State {
    fn name(self) -> &'static str {
        match self {
            State::Ok => "ok",
            State::Missing => "missing",
            State::Other => "other",
            State::Broken => "broken",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HcStatus {
    pub state: State,
    /// `ok` 时 `hc --version` 里的版本号（`0.1.21`，带后缀时原样）。
    pub version: Option<String>,
    pub located: Located,
    pub problem: Option<Problem>,
}

impl HcStatus {
    /// crew 能不能替用户装（评审 P1-4）：`CREW_HC` 时脚本不会装到它指的地方；`other` 时装好后 PATH
    /// 上那个别的 `hc` 仍然优先。
    pub fn installable(&self) -> bool {
        self.located.via != Via::Env && self.state != State::Other
    }
}

/// `hc --version` 的第一行是不是 herdr-core：匹配 `^hc (\d+)\.(\d+)\.(\d+)\S*$` 时返回 `hc ` 之后的版本号。
pub fn version_line(stdout: &str) -> Option<String> {
    let line = stdout.lines().next()?.trim_end_matches('\r');
    let version = line.strip_prefix("hc ")?;
    if version.chars().any(char::is_whitespace) {
        return None;
    }
    let mut rest = version;
    for part in 0..3 {
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if digits == 0 {
            return None;
        }
        rest = &rest[digits..];
        if part < 2 {
            rest = rest.strip_prefix('.')?;
        }
    }
    Some(version.to_owned())
}

/// 查 hc 的状态：`<program> --version`，最多 [`HC_CALL_DEADLINE`]。
pub fn status() -> HcStatus {
    let located = located();
    let command = hc_command(&located, std::env::var_os("PATH").as_deref());
    let outcome = output_within(
        &command.program,
        &["--version"],
        &command.envs(),
        HC_CALL_DEADLINE,
        LATEST_MAX,
    );
    classify(located, outcome)
}

/// 把 `hc --version` 的结果归到四种状态之一，并给出 `problem`。
fn classify(
    located: Located,
    outcome: std::result::Result<std::process::Output, Failure>,
) -> HcStatus {
    let shown = located.absolute().display().to_string();
    let (state, version, problem) = match outcome {
        Ok(output) if output.status.success() => {
            let stdout = String::from_utf8_lossy(&output.stdout);
            match version_line(&stdout) {
                Some(version) => (State::Ok, Some(version), None),
                None => (State::Other, None, Some(other_problem(&located, &shown))),
            }
        }
        Ok(output) => {
            let code = output
                .status
                .code()
                .map(|c| c.to_string())
                .unwrap_or_else(|| "signal".to_owned());
            let detail = scanned_detail(&output.stderr);
            let error = format!("hc --version failed ({shown}): exit code {code}{detail}");
            (State::Broken, None, Some(broken_problem(&located, error)))
        }
        Err(Failure::Spawn(e)) if e.kind() == std::io::ErrorKind::NotFound => {
            let problem = (located.via == Via::Env).then(|| {
                Problem::new(
                    format!("CREW_HC points at {shown}, which does not exist"),
                    CREW_HC_HINT,
                )
            });
            (State::Missing, None, problem)
        }
        Err(Failure::Spawn(e) | Failure::Wait(e)) => {
            let error = format!("cannot run hc ({shown}): {e}");
            (State::Broken, None, Some(broken_problem(&located, error)))
        }
        Err(Failure::Deadline) => {
            let error = format!(
                "hc did not answer within {} s (hc --version, {shown})",
                HC_CALL_DEADLINE.as_secs()
            );
            (State::Broken, None, Some(broken_problem(&located, error)))
        }
    };
    HcStatus {
        state,
        version,
        located,
        problem,
    }
}

/// stderr 的最后一个非空行（`: <行>`），先过凭据扫描：命中就只给模式名，不回显原文（同安装日志）。
fn scanned_detail(stderr: &[u8]) -> String {
    let detail = super::invoke::last_line_detail(&String::from_utf8_lossy(stderr));
    match crate::infra::secrets::scan(&detail).first() {
        Some(hit) => format!(": [hidden: looks like {}]", hit.pattern),
        None => detail,
    }
}

/// 界面显示、复制的安装命令。
pub fn install_command(os: Platform) -> &'static str {
    match os {
        Platform::Unix => INSTALL_SH,
        Platform::Windows => INSTALL_PS1,
    }
}

fn other_problem(located: &Located, shown: &str) -> Problem {
    let target = located
        .herdr_core()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "the installed herdr-core".to_owned());
    Problem::new(
        format!("{shown} is not the hc from herdr-core"),
        format!(
            "another program named hc comes first on PATH ({shown}); install herdr-core in a terminal with {}, then set CREW_HC to {target}",
            install_command(located.os)
        ),
    )
}

fn broken_problem(located: &Located, error: String) -> Problem {
    let hint = if located.via == Via::Env {
        CREW_HC_HINT.to_owned()
    } else {
        format!(
            "install hc again from the crew app settings, or in a terminal with {}",
            install_command(located.os)
        )
    };
    Problem::new(error, hint)
}

/// `latest.json` 里用到的字段。
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Latest {
    pub version: String,
    #[serde(default)]
    pub generation: Option<u64>,
}

/// 解析 `latest.json`；只认 `version`、`generation`，超过 [`LATEST_MAX`] 算坏了。
pub fn parse_latest(bytes: &[u8]) -> Result<Latest> {
    if bytes.len() as u64 > LATEST_MAX {
        return Err(Error::external(
            format!("{LATEST_URL} is larger than {LATEST_MAX} bytes"),
            NETWORK_HINT,
        ));
    }
    let latest: Latest = serde_json::from_slice(bytes)
        .map_err(|e| Error::external(format!("cannot parse {LATEST_URL}: {e}"), NETWORK_HINT))?;
    parse_version(&latest.version)
        .map_err(|e| Error::external(format!("{LATEST_URL}: {}", e.message()), NETWORK_HINT))?;
    Ok(latest)
}

/// 取最新版本的程序与参数：unix 是 PATH 上的 `curl`，Windows 是 `%SystemRoot%\System32\curl.exe`。
pub fn latest_argv(os: Platform, system_root: &str) -> Vec<String> {
    let curl = match os {
        Platform::Unix => "curl".to_owned(),
        Platform::Windows => format!("{system_root}\\System32\\curl.exe"),
    };
    [curl.as_str(), "-fsSL", "--max-time", "10", LATEST_URL]
        .map(str::to_owned)
        .to_vec()
}

/// 查最新版本（只在用户点「检查更新」时调）。不带查询参数、cookie 或自定义 User-Agent。
pub fn latest() -> Result<Latest> {
    let argv = latest_argv(Platform::NATIVE, &system_root());
    let (program, args) = argv
        .split_first()
        .ok_or_else(|| Error::external("no curl command to run", NETWORK_HINT))?;
    let output = output_within(Path::new(program), args, &[], LATEST_DEADLINE, LATEST_MAX)
        .map_err(|failure| {
            let why = match failure {
                Failure::Spawn(e) | Failure::Wait(e) => format!("cannot run {program}: {e}"),
                Failure::Deadline => format!(
                    "{program} did not finish within {} s",
                    LATEST_DEADLINE.as_secs()
                ),
            };
            Error::external(format!("cannot fetch {LATEST_URL}: {why}"), NETWORK_HINT)
        })?;
    if !output.status.success() {
        let code = output
            .status
            .code()
            .map(|c| c.to_string())
            .unwrap_or_else(|| "signal".to_owned());
        let detail = scanned_detail(&output.stderr);
        return Err(Error::external(
            format!("cannot fetch {LATEST_URL}: curl exited with code {code}{detail}"),
            NETWORK_HINT,
        ));
    }
    parse_latest(&output.stdout)
}

/// `major.minor.patch`，忽略 `-`、`+` 之后的后缀（[`version_line`] 也认 `hc 1.2.3+abc`）。
fn parse_version(text: &str) -> Result<[u64; 3]> {
    let core = text.split(['-', '+']).next().unwrap_or("");
    let parts: Vec<&str> = core.split('.').collect();
    let bad = || {
        Error::external(
            format!("{text} is not a major.minor.patch version"),
            "check the hc version with hc --version and the manifest at https://releases.herdr.dev/core/latest.json",
        )
    };
    if parts.len() != 3 {
        return Err(bad());
    }
    let mut numbers = [0u64; 3];
    for (slot, part) in numbers.iter_mut().zip(&parts) {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return Err(bad());
        }
        *slot = part.parse().map_err(|_| bad())?;
    }
    Ok(numbers)
}

/// `latest` 是否比 `current` 新：只按数字比 major.minor.patch，忽略 `-` 后缀（与 `install.sh` 的 awk 相同）；
/// 任何一边解析不了就报错，不猜。
pub fn newer(current: &str, latest: &str) -> Result<bool> {
    Ok(parse_version(latest)? > parse_version(current)?)
}

/// `GET /api/hc/latest` 的回复。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LatestView {
    pub current: Option<String>,
    pub latest: String,
    pub newer: bool,
}

/// 当前版本与最新版本的比较；没装（或不是 `ok`）时 `current` 为 `null`、`newer` 为真。
pub fn latest_view() -> Result<LatestView> {
    let current = status().version;
    let latest = latest()?;
    let newer = match &current {
        Some(current) => newer(current, &latest.version)?,
        None => true,
    };
    Ok(LatestView {
        current,
        latest: latest.version,
        newer,
    })
}

/// 任务的目的：由 serve 按当前状态定（`ok` 是更新，否则是安装）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Install,
    Update,
}

impl Purpose {
    fn name(self) -> &'static str {
        match self {
            Purpose::Install => "install",
            Purpose::Update => "update",
        }
    }
}

/// 任务结束后重新查到的状态；`herdr_core` 是安装目录里 `herdr-core.exe --version` 的版本号，只在
/// Windows 上更新后版本没变时才查（硬链接分支，评审 P1-3）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct After {
    pub status: HcStatus,
    pub herdr_core: Option<String>,
}

/// 判定任务成败（PLAN §4.37.2，评审 P2-6），以重新查到的状态为准：`curl … | sh` 在 curl 失败时 sh 仍以
/// 0 退出。`exit` 为 `None` 是被信号结束。成功时可以带一个警告（硬链接分支）。
pub fn verdict(
    purpose: Purpose,
    exit: Option<i32>,
    before: &HcStatus,
    after: &After,
) -> std::result::Result<Option<Problem>, Problem> {
    let now = &after.status;
    let command = install_command(now.located.os);
    let dir = now
        .located
        .install_dir
        .as_ref()
        .map(|d| d.display().to_string())
        .unwrap_or_else(|| "the install directory".to_owned());
    match exit {
        Some(0) => {}
        Some(code) => {
            return Err(Problem::new(
                format!("the install script exited with code {code}"),
                format!(
                    "read the log above, fix the cause (network, proxy, disk space) and retry, or run {command} in a terminal"
                ),
            ));
        }
        None => {
            return Err(Problem::new(
                "the install script was stopped by a signal",
                format!("retry, or run {command} in a terminal"),
            ));
        }
    }
    match now.state {
        State::Ok => {}
        State::Missing => {
            let target = now
                .located
                .herdr_core()
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "the installed herdr-core".to_owned());
            return Err(Problem::new(
                "the install script finished but hc was not found",
                format!(
                    "look for hc in {dir}; add that directory to PATH, or set CREW_HC to {target}, then restart the crew app"
                ),
            ));
        }
        State::Other | State::Broken => {
            return Err(now.problem.clone().unwrap_or_else(|| {
                Problem::new(
                    "the install script finished but hc does not work",
                    format!("run hc --version in a terminal, or run {command} there"),
                )
            }));
        }
    }
    if purpose == Purpose::Install || now.version != before.version {
        return Ok(None);
    }
    let old = before.version.as_deref().unwrap_or("unknown");
    if let Some(core) = &after.herdr_core
        && now.located.is_install_dir_hc_exe()
        && core.as_str() != old
    {
        return Ok(Some(Problem::new(
            format!(
                "hc.exe in {dir} still runs the old build (it is a hard link to the replaced file)"
            ),
            format!(
                "delete {dir}\\hc.exe and run the install again; the script recreates the link"
            ),
        )));
    }
    Err(Problem::new(
        format!("the install script finished but hc still reports {old}"),
        format!(
            "the hc at {} may come from a package manager; update it there, or remove it so crew finds the one in {dir}",
            now.located.absolute().display()
        ),
    ))
}

/// 安装目录里 `herdr-core.exe --version` 的版本号（Windows 硬链接分支）。
fn herdr_core_version(located: &Located) -> Option<String> {
    let program = located.herdr_core()?;
    let output = output_within(&program, &["--version"], &[], HC_CALL_DEADLINE, LATEST_MAX).ok()?;
    output
        .status
        .success()
        .then(|| version_line(&String::from_utf8_lossy(&output.stdout)))
        .flatten()
}

/// 跑完以后重新查状态。
fn after(purpose: Purpose, before: &HcStatus) -> After {
    let status = status();
    let herdr_core = (purpose == Purpose::Update
        && status.located.is_install_dir_hc_exe()
        && status.state == State::Ok
        && status.version == before.version)
        .then(|| herdr_core_version(&status.located))
        .flatten();
    After { status, herdr_core }
}

fn system_root() -> String {
    std::env::var("SystemRoot")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "C:\\Windows".to_owned())
}

/// unix 上起新会话用的 `setsid`（util-linux）；找不到（例如 macOS）时为 `None`，改用 `process_group(0)`。
fn find_setsid() -> Option<&'static str> {
    ["/usr/bin/setsid", "/bin/setsid"]
        .into_iter()
        .find(|p| Path::new(p).is_file())
}

/// 执行安装的完整 argv（PLAN §4.37.2）。unix：`[<setsid>, /bin/sh, -c, <exec 重定向 + 原文>, sh, <日志>]`；
/// Windows：`[<SystemRoot>\System32\WindowsPowerShell\v1.0\powershell.exe, -NoProfile, -NonInteractive,
/// -Command, <原文>]`，输出由调用方经句柄接到日志文件。
pub fn install_argv(
    os: Platform,
    setsid: Option<&str>,
    system_root: &str,
    log: &Path,
) -> Vec<OsString> {
    match os {
        Platform::Unix => setsid
            .into_iter()
            .map(OsString::from)
            .chain(
                ["/bin/sh", "-c", UNIX_RUN, "sh"]
                    .into_iter()
                    .map(OsString::from),
            )
            .chain([log.as_os_str().to_os_string()])
            .collect(),
        Platform::Windows => [
            format!("{system_root}\\System32\\WindowsPowerShell\\v1.0\\powershell.exe").as_str(),
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            INSTALL_PS1_SCRIPT,
        ]
        .into_iter()
        .map(OsString::from)
        .collect(),
    }
}

/// 结束整个进程组的方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Group {
    /// argv 以 `setsid` 开头：子进程自己就是新会话的组长（不能再设 `process_group(0)`，否则 setsid
    /// 会 fork、`wait` 提前返回）。
    Setsid,
    /// 没有 setsid：`process_group(0)`。
    Pgid,
    /// Windows：`taskkill /T /F`。
    Tree,
}

/// 安装任务额外设的环境：与 hc 调用同一份 PATH 前置（更新时 core 由脚本里的 `update --from` 重启，
/// 新 core 的环境也要带着安装目录，评审 P1-2）。
fn job_envs(before: &HcStatus, path: Option<&OsStr>) -> Vec<(&'static str, OsString)> {
    hc_command(&before.located, path)
        .path
        .map(|p| vec![("PATH", p)])
        .unwrap_or_default()
}

/// 起安装脚本的进程：继承 serve 的环境，去掉 [`JOB_ENV_REMOVED`]，加上 `envs`（PATH 前置）；
/// stdin 接 null；Windows 上 stdout、stderr 接日志文件（unix 由 `exec >"$1"` 自己接）。
fn command(
    argv: &[OsString],
    envs: &[(&str, &OsStr)],
    group: Group,
    log: Option<&std::fs::File>,
) -> std::io::Result<Command> {
    let (program, args) = argv
        .split_first()
        .ok_or_else(|| std::io::Error::other("empty install command"))?;
    let mut cmd = Command::new(program);
    cmd.args(args).stdin(Stdio::null());
    for key in JOB_ENV_REMOVED {
        cmd.env_remove(key);
    }
    cmd.envs(envs.iter().copied());
    match log {
        Some(file) => {
            cmd.stdout(Stdio::from(file.try_clone()?))
                .stderr(Stdio::from(file.try_clone()?));
        }
        None => {
            cmd.stdout(Stdio::null()).stderr(Stdio::null());
        }
    }
    #[cfg(unix)]
    if group == Group::Pgid {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    #[cfg(not(unix))]
    let _ = group;
    Ok(cmd)
}

/// 起安装进程。
fn spawn(
    argv: &[OsString],
    envs: &[(&str, &OsStr)],
    group: Group,
    log: Option<&std::fs::File>,
) -> std::io::Result<Child> {
    command(argv, envs, group, log)?.spawn()
}

/// 结束 `pid` 为组长的整个进程组：unix 先 `TERM`、2 秒后还在就 `KILL`（shell 内建的 kill；写成 POSIX 的
/// `kill -s TERM -- -<pgid>`，dash 不认 `kill -TERM -- -<pgid>`）；
/// Windows `taskkill /T /F`。只发信号，收尸由调用方做。
fn kill_group(child: &mut Child, group: Group) {
    let pid = child.id().to_string();
    match group {
        Group::Setsid | Group::Pgid => {
            let signal = |sig: &str| {
                let _ = Command::new("/bin/sh")
                    .args(["-c", &format!("kill -s {sig} -- -\"$1\""), "sh", &pid])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            };
            signal("TERM");
            let until = std::time::Instant::now() + Duration::from_secs(2);
            while std::time::Instant::now() < until {
                if matches!(child.try_wait(), Ok(Some(_))) {
                    // 组长退了，组里可能还有别的进程（脚本起的 curl）。
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            signal("KILL");
        }
        Group::Tree => {
            let _ = Command::new(format!("{}\\System32\\taskkill.exe", system_root()))
                .args(["/T", "/F", "/PID", &pid])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }
    let _ = child.kill();
}

/// 删掉临时目录里同前缀、超过 [`STALE_LOG_AGE`] 的残留日志（serve 中途退出时留下的）；删不掉就跳过。
fn remove_stale_logs(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let stale = entry.file_name().to_string_lossy().starts_with(LOG_PREFIX)
            && entry
                .metadata()
                .ok()
                .filter(|m| m.is_file())
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age > STALE_LOG_AGE);
        if stale {
            let _ = fsutil::remove_file(&entry.path());
        }
    }
}

/// 由日志文件路径给出执行的 argv。
pub(crate) type ArgvFor = Box<dyn FnOnce(&Path) -> Vec<OsString> + Send>;
/// 跑完以后重新查状态（参数是开始前的状态）。
pub(crate) type AfterFn = Box<dyn FnOnce(&HcStatus) -> After + Send>;

/// 一次任务的输入（[`Job`] 的内部构造函数用，单测可以换 argv、期限、目录和查状态的办法）。
pub(crate) struct Spec {
    pub purpose: Purpose,
    pub argv_for: ArgvFor,
    pub envs: Vec<(&'static str, OsString)>,
    pub group: Group,
    pub deadline: Duration,
    pub log_dir: PathBuf,
    pub before: HcStatus,
    pub after: AfterFn,
}

/// `GET /api/hc` 的回复（PLAN §4.37.3）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HcView {
    pub state: &'static str,
    pub version: Option<String>,
    pub path: Option<String>,
    pub via: Option<&'static str>,
    pub installable: bool,
    pub problem: Option<Problem>,
    pub job: Option<JobView>,
}

impl HcView {
    pub fn new(status: &HcStatus, job: Option<JobView>) -> Self {
        let found = status.located.via != Via::None;
        HcView {
            state: status.state.name(),
            version: status.version.clone(),
            path: found.then(|| status.located.absolute().display().to_string()),
            via: status.located.via.name(),
            installable: status.installable(),
            problem: status.problem.clone(),
            job,
        }
    }
}

/// serve 进程里唯一的安装器：同一时间只有一个任务；记着最近一次任务给 `HcView.job`。
pub struct Installer {
    last: Mutex<Option<Job>>,
    on_change: Arc<dyn Fn() + Send + Sync>,
}

impl Installer {
    /// `on_change` 在任务开始、有新日志行、结束时被调用（两次之间至少隔 200 ms，窗口结束时补发）。
    pub fn new(on_change: impl Fn() + Send + Sync + 'static) -> Self {
        Installer {
            last: Mutex::new(None),
            on_change: Arc::new(on_change),
        }
    }

    fn job_view(&self) -> Option<JobView> {
        let last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        last.as_ref().map(Job::view)
    }

    /// 当前状态与最近一次任务。
    pub fn view(&self) -> HcView {
        HcView::new(&status(), self.job_view())
    }

    /// 开始安装 / 更新，立即返回。已有任务在跑、或 `installable` 为假时拒绝（`Refused`，serve 回 409）。
    pub fn start(&self) -> Result<HcView> {
        let before = status();
        let os = Platform::NATIVE;
        let group = match os {
            Platform::Windows => Group::Tree,
            Platform::Unix if find_setsid().is_some() => Group::Setsid,
            Platform::Unix => Group::Pgid,
        };
        let envs = job_envs(&before, std::env::var_os("PATH").as_deref());
        let purpose = if before.state == State::Ok {
            Purpose::Update
        } else {
            Purpose::Install
        };
        let spec = Spec {
            purpose,
            argv_for: Box::new(move |log| install_argv(os, find_setsid(), &system_root(), log)),
            envs,
            group,
            deadline: INSTALL_DEADLINE,
            log_dir: std::env::temp_dir(),
            before,
            after: Box::new(move |before| after(purpose, before)),
        };
        self.start_with(spec)
    }

    /// [`Installer::start`] 的内部版本：argv、期限、目录与查状态的办法都由 `spec` 给（单测用）。
    pub(crate) fn start_with(&self, spec: Spec) -> Result<HcView> {
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        if last.as_ref().is_some_and(Job::running) {
            return Err(Error::refused(
                "an install of hc is already running",
                BUSY_HINT,
            ));
        }
        if !spec.before.installable() {
            let problem = refusal(&spec.before);
            return Err(Error::refused(problem.error, problem.hint));
        }
        remove_stale_logs(&spec.log_dir);
        let view_status = spec.before.clone();
        let job = Job::start(spec, Arc::clone(&self.on_change));
        let view = HcView::new(&view_status, Some(job.view()));
        *last = Some(job);
        drop(last);
        // 锁外通知（评审 P2-5）：`on_change` 不得反过来调 Installer，锁外发就没有锁顺序问题。
        (self.on_change)();
        Ok(view)
    }
}

/// `installable` 为假时拒绝安装的原因。
fn refusal(status: &HcStatus) -> Problem {
    if status.located.via == Via::Env {
        return Problem::new(
            format!(
                "CREW_HC is set ({}), so crew does not install hc",
                status.located.program.display()
            ),
            CREW_HC_HINT,
        );
    }
    status.problem.clone().unwrap_or_else(|| {
        other_problem(
            &status.located,
            &status.located.absolute().display().to_string(),
        )
    })
}

#[cfg(test)]
mod tests;
