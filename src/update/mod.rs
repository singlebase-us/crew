//! crew 自更新（ADR 0012 §3.6–§3.8、PLAN §4.41.5–§4.41.6）：读发布清单、判断能不能替换自己、下载目标版本的
//! 安装脚本并在后台跑它。下载走 `infra::fetch`，起进程走 `infra::job`，这里只有判断与编排；
//! CLI（`crew update`）与 serve（`/api/update*`）共用同一份，`--json` 与接口的 JSON 同结构。
//!
//! 不自己查：只有用户跑 `crew update`、或页面请求时才联网（DESIGN 第 39 条）。

mod manifest;
mod plan;

pub use manifest::{Asset, Manifest, Missing, SCHEMA, Version};
pub use plan::{Build, Plan, Replace, plan};

use crate::error::{Error, Result};
use crate::infra::fetch;
use crate::infra::fsutil;
use crate::infra::job::{
    ArgvFor, Ending, Group, Job, Problem, Snapshot, Spec, find_setsid, remove_stale_logs,
};
use crate::infra::proc::output_within;
use crate::infra::project::Platform;
use crate::infra::sys::system_root;
use serde::Serialize;
use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// 官方发布地址（GitHub Releases 的下载前缀）；`CREW_RELEASES_URL` 可以换掉（测试与镜像）。
pub const RELEASES_URL: &str = "https://github.com/singlebase-us/crew/releases";
const MANIFEST: &str = "crew-release.json";
/// 清单：curl 自己的期限 20 秒，外层再留 5 秒（页面请求最长约 25 秒）。
const MANIFEST_MAX_TIME_SECS: u64 = 20;
const MANIFEST_DEADLINE: Duration = Duration::from_secs(25);
const MANIFEST_MAX: u64 = 256 * 1024;
/// 安装脚本本身只有几 KB。
const SCRIPT_MAX_TIME_SECS: u64 = 60;
const SCRIPT_DEADLINE: Duration = Duration::from_secs(65);
const SCRIPT_MAX: u64 = 1024 * 1024;
/// 安装最多跑这么久（ADR 0012 §3.6）。
pub const INSTALL_DEADLINE: Duration = Duration::from_secs(10 * 60);
/// 装完 `<exe> --version` 的期限与输出上限。
const VERSION_DEADLINE: Duration = Duration::from_secs(10);
const VERSION_MAX: u64 = 4096;
/// 日志临时文件名前缀；下载下来的脚本用 `crew-update-script-`，残留清理一并按前缀认。
const LOG_PREFIX: &str = "crew-update-";
const SCRIPT_PREFIX: &str = "crew-update-script-";
const PREPARING_LINE: &str = "looking up the latest release";
const BUSY_HINT: &str = "an update is already running; wait for it to finish";
const NETWORK_HINT_404: &str = "the release is not public yet, or the version does not exist";

/// 界面与错误文案里给人复制的一行安装命令（官方地址，不随 `CREW_RELEASES_URL` 变）。
pub fn install_command(os: Platform, dir: Option<&str>) -> String {
    match os {
        Platform::Unix => {
            let dir = dir.map_or_else(String::new, |d| format!(" -s -- --dir {d}"));
            format!("curl -fsSL {RELEASES_URL}/latest/download/install.sh | sh{dir}")
        }
        Platform::Windows => format!(
            "powershell -ExecutionPolicy Bypass -c \"irm {RELEASES_URL}/latest/download/install.ps1 | iex\""
        ),
    }
}

/// 下载前缀：`CREW_RELEASES_URL`（只认 `https://`、`file://`）或官方地址。
fn releases_base() -> Result<String> {
    match std::env::var("CREW_RELEASES_URL") {
        Ok(value) if !value.is_empty() => {
            if value.starts_with("https://") || value.starts_with("file://") {
                Ok(value.trim_end_matches('/').to_owned())
            } else {
                Err(Error::invalid(
                    "CREW_RELEASES_URL must start with https:// or file://",
                    "unset CREW_RELEASES_URL, or set it to an https:// or file:// address",
                ))
            }
        }
        _ => Ok(RELEASES_URL.to_owned()),
    }
}

/// 最新版 `<base>/latest/download/<资产>`，指定版本 `<base>/download/v<版本>/<资产>`。
fn asset_url(base: &str, version: Option<&str>, name: &str) -> String {
    match version {
        Some(v) => format!("{base}/download/v{v}/{name}"),
        None => format!("{base}/latest/download/{name}"),
    }
}

fn fetch_url(url: &str, max_time: u64, deadline: Duration, max: u64) -> Result<Vec<u8>> {
    let bytes = fetch::get(url, max_time, deadline, max).map_err(|e| {
        if e.message().contains("returned error: 404") {
            Error::external(e.message(), NETWORK_HINT_404)
        } else {
            e
        }
    })?;
    if bytes.len() as u64 > max {
        return Err(Error::external(
            format!("{url} is larger than {max} bytes"),
            fetch::NETWORK_HINT,
        ));
    }
    Ok(bytes)
}

fn fetch_manifest(base: &str, os: Platform, target: Option<&str>) -> Result<Manifest> {
    let url = asset_url(base, target, MANIFEST);
    let bytes = fetch_url(
        &url,
        MANIFEST_MAX_TIME_SECS,
        MANIFEST_DEADLINE,
        MANIFEST_MAX,
    )?;
    let manifest = Manifest::parse(&bytes, &install_command(os, None))?;
    if let Some(wanted) = target
        && manifest.version != wanted
    {
        return Err(Error::external(
            format!(
                "{url} describes version {}, not the {wanted} that was asked for",
                manifest.version
            ),
            "the release is broken; try again later, or check the release page",
        ));
    }
    Ok(manifest)
}

/// 本程序的版本。
pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

fn parsed_current() -> Result<Version> {
    Version::parse(current_version()).ok_or_else(|| {
        Error::invalid(
            format!(
                "this crew's own version {} is not three numbers",
                current_version()
            ),
            "build crew from a release tag, or install a release build",
        )
    })
}

/// `crew update --version` 的值：必须是 `x.y.z`。
pub fn parse_target(text: &str) -> Result<String> {
    Version::parse(text)
        .map(|_| text.to_owned())
        .ok_or_else(|| {
            Error::usage(
                format!("{text:?} is not a version like 1.2.3"),
                "give the version as three numbers, for example crew update --version 0.2.0",
            )
        })
}

/// 正在运行的这个程序：平台、路径与构建方式。
#[derive(Debug, Clone)]
pub struct Context {
    pub os: Platform,
    pub exe: PathBuf,
    pub build: Build,
}

impl Context {
    pub fn detect() -> Result<Context> {
        let exe = std::env::current_exe().map_err(|e| {
            Error::io(
                "find the running crew program",
                Path::new("crew"),
                e,
                "run crew by its full path",
            )
        })?;
        Ok(Context {
            os: Platform::NATIVE,
            exe,
            build: Build::current(),
        })
    }

    pub fn plan(&self) -> Plan {
        plan(
            self.os,
            &self.exe,
            &self.build,
            dir_writable,
            |dir, name| dir.join(name).is_file(),
        )
    }
}

/// 在 `dir` 里建、删一个临时文件：安装脚本要在同目录建新文件再 rename，所以按它的需要探测。
fn dir_writable(dir: &Path) -> bool {
    match fsutil::create_private_temp_in(dir, ".crew-write-test-", "tmp") {
        Ok((path, file)) => {
            drop(file);
            let _ = fsutil::remove_file(&path);
            true
        }
        Err(_) => false,
    }
}

/// serve 在 app 安装目录里（本机模式）：这份 crew 随 app 更新，不单独更新。
fn in_app_problem() -> Problem {
    Problem::new(
        "this crew is part of crew app",
        "update the app instead; it replaces this crew together with itself",
    )
}

/// 更新成功后给人看的提示（CLI 写 stderr）：已经在跑的进程不会变成新版本。
pub fn restart_note(os: Platform) -> &'static str {
    match os {
        Platform::Unix => {
            "crew serve and crew mcp processes that are already running keep the old version until they restart"
        }
        Platform::Windows => {
            "restart crew app to run the new version; crew serve and crew mcp processes that are already running keep the old version until they restart"
        }
    }
}

/// `crew update --check --json` 与 `GET /api/update/latest` 的回复。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpdateCheck {
    pub current: String,
    pub latest: String,
    pub newer: bool,
    pub build: &'static str,
    pub exe: String,
    pub updatable: bool,
    pub problem: Option<Problem>,
    pub notes_url: Option<String>,
    pub notes: Option<String>,
    pub api_level: Option<u32>,
    pub asset: Option<AssetView>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AssetView {
    pub name: String,
    pub size: u64,
}

impl UpdateCheck {
    fn new(ctx: &Context, plan: &Plan, manifest: &Manifest) -> Result<UpdateCheck> {
        let newer = match (Version::parse(&manifest.version), parsed_current()?) {
            (Some(latest), current) => latest > current,
            (None, _) => false,
        };
        let problem = match plan {
            Plan::Replace(_) => None,
            Plan::Refuse(problem) => Some(problem.clone()),
        };
        Ok(UpdateCheck {
            current: current_version().to_owned(),
            latest: manifest.version.clone(),
            newer,
            build: ctx.build.name(),
            exe: ctx.exe.display().to_string(),
            updatable: problem.is_none(),
            problem,
            notes_url: manifest.notes_url.clone(),
            notes: manifest.notes.clone(),
            api_level: manifest.api_level,
            asset: manifest
                .asset_for(std::env::consts::OS, std::env::consts::ARCH)
                .map(|a| AssetView {
                    name: a.name.clone(),
                    size: a.size,
                }),
        })
    }

    /// `--check` 打印的一到两行。
    pub fn render(&self) -> String {
        if !self.newer {
            return format!("crew {} is up to date", self.current);
        }
        let mut text = format!(
            "crew {} is available (you have {}); run crew update",
            self.latest, self.current
        );
        if let Some(problem) = &self.problem {
            text.push_str(&format!("\nnote: {}", problem.error));
        }
        if let Some(notes) = self.notes.as_deref().filter(|n| !n.trim().is_empty()) {
            // 清单来自网络，原文里的 ESC / OSC 到了终端会生效；只留换行与制表符（--json 与 serve 照旧原样给页面）。
            let safe: String = notes
                .chars()
                .filter(|c| matches!(c, '\n' | '\t') || !c.is_control())
                .collect();
            text.push_str(&format!("\n\n{safe}"));
        }
        text
    }
}

/// 读最新清单并与自己比较（不下载别的，不改任何东西）。
pub fn check() -> Result<UpdateCheck> {
    let ctx = Context::detect()?;
    let manifest = fetch_manifest(&releases_base()?, ctx.os, None)?;
    UpdateCheck::new(&ctx, &ctx.plan(), &manifest)
}

/// `crew update` 的结果与 `UpdateView.job.result`；`problem` 在失败时是原因，成功时可以是警告。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpdateResult {
    pub from: String,
    pub to: Option<String>,
    pub exe: String,
    pub problem: Option<Problem>,
}

/// `UpdateView.job`。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct JobView {
    pub phase: &'static str,
    pub log: Vec<String>,
    pub result: Option<UpdateResult>,
}

/// `GET /api/update` 的回复（不联网）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpdateView {
    pub build: &'static str,
    pub current: String,
    pub exe: String,
    pub updatable: bool,
    pub problem: Option<Problem>,
    pub job: Option<JobView>,
}

impl UpdateView {
    fn new(job: Option<JobView>) -> Result<UpdateView> {
        let ctx = Context::detect()?;
        // serve 不替换 app 自己的 crew（POST 回 409），所以这里也如实报「不可更新」。
        let problem = match ctx.plan() {
            Plan::Replace(replace) if replace.in_app => Some(in_app_problem()),
            Plan::Replace(_) => None,
            Plan::Refuse(problem) => Some(problem),
        };
        Ok(UpdateView {
            build: ctx.build.name(),
            current: current_version().to_owned(),
            exe: ctx.exe.display().to_string(),
            updatable: problem.is_none(),
            problem,
            job,
        })
    }
}

/// 下载下来的脚本：用完（含超时、起不来）就删。
struct TempScript(PathBuf);

impl Drop for TempScript {
    fn drop(&mut self) {
        if let Err(e) = fsutil::remove_file(&self.0) {
            eprintln!("crew: {}", e.render());
        }
    }
}

/// 装完后 `<exe> --version` 报的版本（`crew 0.2.0` → `0.2.0`）；跑不了或输出不对时给原因。
fn installed_version(exe: &Path) -> std::result::Result<String, String> {
    let output = output_within(exe, &["--version"], VERSION_DEADLINE, VERSION_MAX)
        .map_err(|e| format!("{e:?}"))?;
    if !output.status.success() {
        return Err(format!("it exited with {}", output.status));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    text.lines()
        .next()
        .and_then(|line| line.trim().strip_prefix("crew "))
        .map(str::to_owned)
        .ok_or_else(|| "its --version output does not start with \"crew \"".to_owned())
}

/// 判定一次更新：脚本的退出码正常，且装完 `<exe> --version` 正是目标版本。
fn verdict(
    os: Platform,
    exit: Option<i32>,
    after: std::result::Result<String, String>,
    to: &str,
    exe: &Path,
) -> std::result::Result<Option<Problem>, Problem> {
    match exit {
        Some(0) => {}
        Some(code) => {
            return Err(Problem::new(
                format!("the install script exited with code {code}"),
                "read the log above, fix the cause (network, proxy, disk space, a locked file) and retry",
            ));
        }
        None => {
            return Err(Problem::new(
                "the install script was stopped by a signal",
                "retry crew update",
            ));
        }
    }
    let retry = format!("run {} in a terminal", install_command(os, None));
    match after {
        Err(why) => Err(Problem::new(
            format!(
                "the install script finished but {} does not run: {why}",
                exe.display()
            ),
            retry,
        )),
        Ok(v) if v == to => Ok(None),
        Ok(v) => Err(Problem::new(
            format!(
                "the install script finished but {} still reports {v}",
                exe.display()
            ),
            format!("another crew may come first on PATH, or the file is locked; {retry}"),
        )),
    }
}

/// 执行安装脚本的完整 argv（ADR 0012 §3.6）。unix：`[<setsid>, /bin/sh, -c, <接日志后 exec>, sh, <日志>, <脚本>,
/// --dir, <目录>, --version, <版本>]`；Windows：`powershell.exe -File <脚本> -Version <v> -InstallDir <目录>
/// -NoModifyPath`，输出由 `infra::job` 经句柄接到日志。
pub fn installer_argv(
    os: Platform,
    setsid: Option<&str>,
    system_root: &str,
    log: &Path,
    script: &Path,
    dir: &Path,
    version: &str,
) -> Vec<OsString> {
    match os {
        Platform::Unix => {
            let mut argv: Vec<OsString> = setsid.into_iter().map(OsString::from).collect();
            argv.extend(
                [
                    "/bin/sh",
                    "-c",
                    "exec >\"$1\" 2>&1 </dev/null; shift; exec /bin/sh \"$@\"",
                    "sh",
                ]
                .map(OsString::from),
            );
            argv.push(log.into());
            argv.push(script.into());
            argv.extend([
                "--dir".into(),
                dir.into(),
                "--version".into(),
                version.into(),
            ]);
            argv
        }
        Platform::Windows => {
            let mut argv = vec![OsString::from(format!(
                "{system_root}\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"
            ))];
            argv.extend(
                [
                    "-NoProfile",
                    "-NonInteractive",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-File",
                ]
                .map(OsString::from),
            );
            argv.push(script.into());
            argv.extend([
                "-Version".into(),
                version.into(),
                "-InstallDir".into(),
                dir.into(),
            ]);
            argv.push("-NoModifyPath".into());
            argv
        }
    }
}

type OnChange = Arc<dyn Fn() + Send + Sync>;

/// 一次正在跑或已结束的更新。
pub struct Run {
    job: Job,
    from: String,
    to: String,
    exe: String,
}

impl Run {
    fn result_of(&self, snapshot: &Snapshot) -> Option<UpdateResult> {
        (snapshot.phase != "running").then(|| UpdateResult {
            from: self.from.clone(),
            to: Some(self.to.clone()),
            exe: self.exe.clone(),
            problem: snapshot.problem.clone(),
        })
    }

    fn view(&self) -> JobView {
        let snapshot = self.job.snapshot();
        let result = self.result_of(&snapshot);
        JobView {
            phase: snapshot.phase,
            log: snapshot.log,
            result,
        }
    }

    /// 等任务结束；日志每出现新的一行就交给 `on_line`（CLI 接到 stderr）。
    pub fn wait(&self, mut on_line: impl FnMut(&str)) -> UpdateResult {
        let mut printed = 0;
        loop {
            let snapshot = self.job.snapshot();
            for line in snapshot.log.iter().skip(printed) {
                on_line(line);
            }
            printed = snapshot.log.len();
            if let Some(result) = self.result_of(&snapshot) {
                return result;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// [`prepare`] 的结论。
pub enum Prepared {
    /// 不需要更新：已经是最新（或就是指定的版本）。
    UpToDate(UpdateResult),
    Started(Run),
}

/// 读清单、判断要不要更新、能不能替换，需要且能就下载目标版本的安装脚本并在后台跑起来。`target` 为
/// `None` 取最新（只在更新的版本存在时更新），为 `Some` 装指定版本（可以降级）。`on_change` 在任务
/// 有新日志、结束时被调用（节流见 `infra::job`）。
pub fn prepare(ctx: &Context, target: Option<&str>, on_change: OnChange) -> Result<Prepared> {
    let base = releases_base()?;
    let manifest = fetch_manifest(&base, ctx.os, target)?;
    let current = parsed_current()?;
    let wanted = Version::parse(&manifest.version).ok_or_else(|| {
        Error::external(
            format!("version {} is not three numbers", manifest.version),
            fetch::NETWORK_HINT,
        )
    })?;
    let needed = if target.is_some() {
        wanted != current
    } else {
        wanted > current
    };
    let exe = ctx.exe.display().to_string();
    if !needed {
        return Ok(Prepared::UpToDate(UpdateResult {
            from: current_version().to_owned(),
            to: Some(current_version().to_owned()),
            exe,
            problem: None,
        }));
    }
    let replace = match ctx.plan() {
        Plan::Replace(replace) => replace,
        Plan::Refuse(problem) => return Err(Error::refused(problem.error, problem.hint)),
    };
    let (os, arch) = (std::env::consts::OS, std::env::consts::ARCH);
    if manifest.asset_for(os, arch).is_none() {
        let why = manifest
            .missing_reason(os, arch)
            .map(|r| format!(" ({r})"))
            .unwrap_or_default();
        return Err(Error::refused(
            format!(
                "crew {} has no build for {os} {arch}{why}",
                manifest.version
            ),
            "build crew from source, or wait for a release that has this platform",
        ));
    }
    let run = start(ctx, &replace, &base, &manifest.version, on_change)?;
    Ok(Prepared::Started(run))
}

/// 下载 `to` 版本的安装脚本到私有临时文件，起后台任务。
fn start(
    ctx: &Context,
    replace: &Replace,
    base: &str,
    to: &str,
    on_change: OnChange,
) -> Result<Run> {
    let (name, ext) = match ctx.os {
        Platform::Unix => ("install.sh", "sh"),
        Platform::Windows => ("install.ps1", "ps1"),
    };
    let url = asset_url(base, Some(to), name);
    let bytes = fetch_url(&url, SCRIPT_MAX_TIME_SECS, SCRIPT_DEADLINE, SCRIPT_MAX)?;
    if bytes.is_empty() {
        return Err(Error::external(
            format!("{url} is empty"),
            "the release is broken; try again later, or check the release page",
        ));
    }
    let tmp = std::env::temp_dir();
    remove_stale_logs(&tmp, LOG_PREFIX);
    let (path, mut file) = fsutil::create_private_temp_in(&tmp, SCRIPT_PREFIX, ext)?;
    let script = TempScript(path);
    file.write_all(&bytes)
        .and_then(|()| file.flush())
        .map_err(|e| {
            Error::io(
                "write the install script to",
                &script.0,
                e,
                "check free space in the temporary directory and retry",
            )
        })?;
    drop(file);

    let os = ctx.os;
    let group = match os {
        Platform::Windows => Group::Tree,
        Platform::Unix if find_setsid().is_some() => Group::Setsid,
        Platform::Unix => Group::Pgid,
    };
    let argv_for: ArgvFor = {
        let (script, dir, to) = (script.0.clone(), replace.dir.clone(), to.to_owned());
        Box::new(move |log| {
            installer_argv(os, find_setsid(), &system_root(), log, &script, &dir, &to)
        })
    };
    let (exe, version) = (ctx.exe.clone(), to.to_owned());
    let job = Job::start(
        Spec {
            kind: "update",
            label: "crew update".to_owned(),
            script: "the install script",
            argv_for,
            envs: Vec::new(),
            env_removed: &[],
            group,
            deadline: INSTALL_DEADLINE,
            log_dir: tmp,
            log_prefix: LOG_PREFIX,
            start_hint: format!("run {} in a terminal instead", install_command(os, None)),
            timeout_hint: "check the network or proxy (the download may be stuck), then retry",
            judge: Box::new(move |exit| {
                let _script = script;
                let after = installed_version(&exe);
                let result = verdict(os, exit, after.clone(), &version, &exe);
                Ending {
                    version: after.ok(),
                    result,
                }
            }),
        },
        on_change,
    );
    Ok(Run {
        job,
        from: current_version().to_owned(),
        to: to.to_owned(),
        exe: ctx.exe.display().to_string(),
    })
}

enum State {
    Idle,
    /// 清单与脚本还在下载（后台线程里），任务还没起。
    Preparing,
    Active(Run),
    /// 没起任务就结束了：已是最新，或准备阶段失败。
    Ended(UpdateResult),
}

struct Inner {
    state: Mutex<State>,
    on_change: OnChange,
}

/// serve 进程里唯一的更新器：同一时间一个任务；记着最近一次给 `UpdateView.job`。
pub struct Updater {
    inner: Arc<Inner>,
}

impl Updater {
    /// `on_change` 在任务开始、有新日志行、结束时被调用。
    pub fn new(on_change: impl Fn() + Send + Sync + 'static) -> Updater {
        Updater {
            inner: Arc::new(Inner {
                state: Mutex::new(State::Idle),
                on_change: Arc::new(on_change),
            }),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.inner.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn job_view(&self) -> Option<JobView> {
        match &*self.state() {
            State::Idle => None,
            State::Preparing => Some(JobView {
                phase: "running",
                log: vec![PREPARING_LINE.to_owned()],
                result: None,
            }),
            State::Active(run) => Some(run.view()),
            State::Ended(result) => Some(JobView {
                phase: if result.problem.is_some() {
                    "failed"
                } else {
                    "done"
                },
                log: Vec::new(),
                result: Some(result.clone()),
            }),
        }
    }

    /// 当前状态与最近一次任务（不联网）。
    pub fn view(&self) -> Result<UpdateView> {
        UpdateView::new(self.job_view())
    }

    /// 开始更新到最新版，立即返回：不能替换、已有任务、serve 在 app 安装目录里都是 `Refused`（serve 回
    /// 409）。联网的部分（清单、脚本）在后台线程里，不占 serve 的写线程。
    pub fn start(&self) -> Result<UpdateView> {
        let ctx = Context::detect()?;
        match ctx.plan() {
            Plan::Refuse(problem) => return Err(Error::refused(problem.error, problem.hint)),
            Plan::Replace(replace) if replace.in_app => {
                let problem = in_app_problem();
                return Err(Error::refused(problem.error, problem.hint));
            }
            Plan::Replace(_) => {}
        }
        let started = JobView {
            phase: "running",
            log: vec![PREPARING_LINE.to_owned()],
            result: None,
        };
        {
            let mut state = self.state();
            let busy = match &*state {
                State::Preparing => true,
                State::Active(run) => run.job.running(),
                State::Idle | State::Ended(_) => false,
            };
            if busy {
                return Err(Error::refused("an update is already running", BUSY_HINT));
            }
            *state = State::Preparing;
        }
        let inner = Arc::clone(&self.inner);
        let spawned = std::thread::Builder::new()
            .name("crew-update-prepare".to_owned())
            .spawn(move || {
                let outcome = prepare(&ctx, None, Arc::clone(&inner.on_change));
                let next = match outcome {
                    Ok(Prepared::Started(run)) => State::Active(run),
                    Ok(Prepared::UpToDate(result)) => State::Ended(result),
                    Err(e) => State::Ended(UpdateResult {
                        from: current_version().to_owned(),
                        to: None,
                        exe: ctx.exe.display().to_string(),
                        problem: Some(Problem::new(e.message(), e.hint())),
                    }),
                };
                *inner.state.lock().unwrap_or_else(|e| e.into_inner()) = next;
                (inner.on_change)();
            });
        if let Err(e) = spawned {
            *self.state() = State::Idle;
            return Err(Error::external(
                format!("cannot start the update thread: {e}"),
                "retry; if it keeps failing, run crew update in a terminal",
            ));
        }
        // 锁外通知：`on_change` 不得反过来调 Updater。回复用开始时的状态：后台线程可能已经往下走了。
        (self.inner.on_change)();
        UpdateView::new(Some(started))
    }
}

#[cfg(test)]
mod tests;
