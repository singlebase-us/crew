//! herdr-core 客户端：唯一调用 `hc` 的地方。
//!
//! 只负责拼 `hc run` / `hc ls` / `hc kill` 等的参数、`hc connect` 的请求，执行、解析 JSON，以及把失败映射成
//! `External`（退出码 3）。业务判断（实例名、label、agent argv、走哪条通道）留在 `run.rs`。

mod caller;
mod claim;
mod connect;
mod cwd;
mod hello;
pub mod install;
pub mod instances;
pub mod integration;
mod invoke;
mod kill;
pub mod labels;
mod read;
pub mod report;
mod stream;
pub mod work;
mod work_events;

pub use caller::{caller_staff, caller_staff_terminal, caller_terminal, caller_terminal_info};
pub use claim::{Claim, PID_LABEL};
pub use connect::ConnectSpec;
use connect::connect_with;
pub use cwd::{CwdSource, TerminalCwd};
use invoke::{
    get_terminal_with, get_terminal_within_with, list_all_terminals_with, list_shells_with,
    list_staff_instances_with, live_addresses_with, live_names_with, run_shell_with, run_with,
    set_labels_with,
};
pub use labels::{LabelCache, ShellCache};
pub use read::Screen;
pub use stream::{Attached, Display, Ended, Payload, TermReader, TermSize, TermWriter};
pub use work::{Work, WorkClock};
pub use work_events::follow_work;

use crate::error::{Error, Result};
use crate::infra::home::{CrewHome, StaffName};
use crate::infra::project::Platform;
use serde::Deserialize;
use serde_json::Value;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// `hc run` 的输入。`argv` 是 `--` 之后要启动的完整命令。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunSpec {
    pub name: String,
    pub cwd: PathBuf,
    /// 完整的 `key=value` 字符串，按顺序变成 `--label`。
    pub labels: Vec<String>,
    pub argv: Vec<String>,
}

/// `hc run --json` / `terminal.run` 的解析结果（两者都有 `address`、`name`，W1c spike）。
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct RunResult {
    pub address: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub state: Option<String>,
    #[serde(default)]
    pub first_message: Option<FirstMessage>,
}

impl RunResult {
    /// `first_message.sent`；hc 没跟踪首条消息时是 `None`（输出里的 `null` 或字段缺失）。
    pub fn sent(&self) -> Option<bool> {
        self.first_message.as_ref().and_then(|message| message.sent)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct FirstMessage {
    #[serde(default)]
    pub sent: Option<bool>,
    #[serde(default)]
    pub reason: Option<String>,
}

/// 执行用、也是 unix `--dry-run` 打印的 hc（PLAN §4.37.2）：`CREW_HC` 有值就原样用（空值当没设）；
/// PATH 上有 `hc` 时是光秃秃的 `hc`；只在安装目录里找到时是那个绝对路径；都没有时是 `hc`。
pub fn program() -> PathBuf {
    install::located().command()
}

/// `hc` 子命令参数（不含可执行文件本身），供 `--dry-run` 和测试复用。
pub fn args(spec: &RunSpec) -> Vec<String> {
    let mut args = vec![
        "run".to_owned(),
        "--bg".to_owned(),
        "--json".to_owned(),
        "--name".to_owned(),
        spec.name.clone(),
        "--cwd".to_owned(),
        spec.cwd.to_string_lossy().into_owned(),
    ];
    for label in &spec.labels {
        args.push("--label".to_owned());
        args.push(label.clone());
    }
    args.push("--".to_owned());
    args.extend(spec.argv.iter().cloned());
    args
}

/// 启动一个后台终端并返回 hc 的 JSON 结果。
pub fn run(spec: RunSpec) -> Result<RunResult> {
    let hc = install::located_env();
    run_with(&hc.program, &spec, &hc.envs())
}

/// 原生 Windows 派活：`hc connect` 上发 `hello` 和 `terminal.run`。
pub fn run_connect(spec: &ConnectSpec) -> Result<RunResult> {
    let hc = install::located_env();
    connect_with(&hc.program, spec, &hc.envs())
}

/// 原生 Windows `--dry-run`（connect 形状）打印的 hc 路径：`CREW_HC` 取绝对路径；否则是 PATH 上或安装目录里
/// 找到的 `hc`（Windows 上 `hc.exe`），找不到时原样是 `hc`。
pub fn program_path() -> PathBuf {
    install::located().absolute()
}

/// 网页新开 shell 的 label（PLAN §4.26 WB1）：只有这一个，不带 `crew=1` / `crew.staff`，所以不是员工。
pub const SHELL_LABEL: &str = "crew.shell";

/// crew 自己读的环境变量（PLAN §4.26 WB1）。网页 shell 的包装命令在 exec 用户的 shell 之前把它们
/// unset：hc core 的环境来自第一个拉起它的进程，可能就是 `crew serve`，这些变量不能带进人的 shell。
/// 其它变量（PATH、密钥等）不碰，和 VS Code 的 `sanitizeProcessEnvironment` 一样只去掉自己的。
/// `arch_tests::crew_env_literals_are_listed` 检查生产代码里出现的每个 `"CREW_…"` 都在这里。
/// 放在 `hc` 而不是 `infra`：`"CREW_HC"` 这个字面量只许出现在 `src/hc/`（`only_hc_module_reads_crew_hc`）。
pub const CREW_ENV_VARS: [&str; 9] = [
    "CREW_BIN",
    "CREW_BUILD_CHANNEL",
    "CREW_CLAUDE",
    "CREW_CODEX",
    "CREW_HC",
    "CREW_HOME",
    "CREW_PI",
    "CREW_RELEASES_URL",
    "CREW_STAFF",
];

/// 历代包装命令的原文，**只增不删、写死、不由 [`CREW_ENV_VARS`] 现算**：hc 记下的 argv 创建后不变，
/// 改了原文就认不出还开着的旧 shell（[`page_shell_argv`]）。要改（例如 `CREW_ENV_VARS` 多了一个变量，
/// `hc::tests::latest_wrappers_unset_every_crew_env_var` 会失败提醒）就在末尾加一版，新起的 shell 用最后一版。
///
/// unix 不注入：`/bin/sh -c <这段> crew-shell`。先 unset crew 的变量，再 exec core 环境里 `$SHELL`
/// 指定的 shell（没有时 `/bin/sh`）。
const UNIX_PLAIN_WRAPPERS: [&str; 2] = [
    // v1（WB1）
    r#"unset CREW_BIN CREW_CLAUDE CREW_CODEX CREW_HC CREW_HOME CREW_PI CREW_STAFF; exec "${SHELL:-/bin/sh}""#,
    // v2（UP2，多了 CREW_BUILD_CHANNEL、CREW_RELEASES_URL）
    r#"unset CREW_BIN CREW_BUILD_CHANNEL CREW_CLAUDE CREW_CODEX CREW_HC CREW_HOME CREW_PI CREW_RELEASES_URL CREW_STAFF; exec "${SHELL:-/bin/sh}""#,
];

/// unix 注入（PLAN §4.26 V4）：`/bin/sh -c <这段> crew-shell <dir>`。先 unset crew 的变量，再按
/// `$SHELL` 的文件名选注入方式（bash `--init-file`、zsh `ZDOTDIR`、fish `--init-command`），对应的
/// 脚本不可读或是别的 shell 就和不注入一样 `exec "$SHELL"`。`CREWSH_` 前缀的变量不是 crew 的配置。
const UNIX_INTEGRATED_WRAPPERS: [&str; 2] = [
    // v2（V4）
    r#"unset CREW_BIN CREW_CLAUDE CREW_CODEX CREW_HC CREW_HOME CREW_PI CREW_STAFF; s="${SHELL:-/bin/sh}"; case "${s##*/}" in bash) [ -r "$1/crew.bash" ] && exec "$s" --init-file "$1/crew.bash";; zsh) [ -r "$1/zsh/.zshenv" ] && [ -r "$1/zsh/.zshrc" ] && export CREWSH_USER_ZDOTDIR="${ZDOTDIR-}" ZDOTDIR="$1/zsh" && exec "$s" -i;; fish) [ -r "$1/crew.fish" ] && exec "$s" --init-command "source \"$1/crew.fish\"";; esac; exec "$s""#,
    // v3（UP2）
    r#"unset CREW_BIN CREW_BUILD_CHANNEL CREW_CLAUDE CREW_CODEX CREW_HC CREW_HOME CREW_PI CREW_RELEASES_URL CREW_STAFF; s="${SHELL:-/bin/sh}"; case "${s##*/}" in bash) [ -r "$1/crew.bash" ] && exec "$s" --init-file "$1/crew.bash";; zsh) [ -r "$1/zsh/.zshenv" ] && [ -r "$1/zsh/.zshrc" ] && export CREWSH_USER_ZDOTDIR="${ZDOTDIR-}" ZDOTDIR="$1/zsh" && exec "$s" -i;; fish) [ -r "$1/crew.fish" ] && exec "$s" --init-command "source \"$1/crew.fish\"";; esac; exec "$s""#,
];

/// 原生 Windows：`<exe> -NoLogo -NoExit -Command <这段>`。先删 crew 的变量，再装 crew 的 prompt
/// 钩子：PowerShell 的 `cd` 不改进程的当前目录，不装钩子时 `[IO.File]::…('相对路径')` 这类 .NET 调用
/// 一直按起点目录解析（hc 自己起的 PowerShell 也装了同类钩子，WB1-Win T0、T3b 实测）。钩子在每次显示
/// 提示符前把 .NET 的当前目录同步到当前位置，再调原来的 prompt（用户 profile 定义的也照常生效）。
/// 都不含双引号：hc 在 Windows 上把 argv 拼成命令行时加的引号拆不坏它（`-Command` 会把其后的参数拼回
/// 一条命令）；v1 一个引号都没有，v2 只有单引号。
const POWERSHELL_COMMANDS: [&str; 3] = [
    // v1（WB1-Win）：只同步 .NET 的当前目录。
    r#"Remove-Item -Path Env:CREW_BIN,Env:CREW_CLAUDE,Env:CREW_CODEX,Env:CREW_HC,Env:CREW_HOME,Env:CREW_PI,Env:CREW_STAFF -ErrorAction SilentlyContinue; $global:__crew_prompt = $function:prompt; function global:prompt { [Environment]::CurrentDirectory = (Get-Location -PSProvider FileSystem).ProviderPath; & $global:__crew_prompt }"#,
    // v2（V4）：再在提示符前带 `OSC 633 ; P ; Cwd` 报当前目录（转义同 VS Code：`\` → `\\`、`;` → `\x3b`）。
    r#"Remove-Item -Path Env:CREW_BIN,Env:CREW_CLAUDE,Env:CREW_CODEX,Env:CREW_HC,Env:CREW_HOME,Env:CREW_PI,Env:CREW_STAFF -ErrorAction SilentlyContinue; $global:__crew_prompt = $function:prompt; function global:prompt { $p = (Get-Location -PSProvider FileSystem).ProviderPath; [Environment]::CurrentDirectory = $p; ([string][char]27) + ']633;P;Cwd=' + $p.Replace('\','\\').Replace(';','\x3b') + [char]7 + (& $global:__crew_prompt) }"#,
    // v3（UP2）：删的变量多了 CREW_BUILD_CHANNEL、CREW_RELEASES_URL，其余同 v2。
    r#"Remove-Item -Path Env:CREW_BIN,Env:CREW_BUILD_CHANNEL,Env:CREW_CLAUDE,Env:CREW_CODEX,Env:CREW_HC,Env:CREW_HOME,Env:CREW_PI,Env:CREW_RELEASES_URL,Env:CREW_STAFF -ErrorAction SilentlyContinue; $global:__crew_prompt = $function:prompt; function global:prompt { $p = (Get-Location -PSProvider FileSystem).ProviderPath; [Environment]::CurrentDirectory = $p; ([string][char]27) + ']633;P;Cwd=' + $p.Replace('\','\\').Replace(';','\x3b') + [char]7 + (& $global:__crew_prompt) }"#,
];

fn latest(versions: &[&'static str]) -> &'static str {
    versions.last().copied().unwrap_or_default()
}

/// 网页 shell 的程序，不注入（V4 起只在脚本目录写不出来时用）：服务端写死的包装命令
/// （[`UNIX_PLAIN_WRAPPERS`] 的最后一版），不来自请求。末项 `crew-shell` 是 `$0`。hc 记下的 argv
/// 创建后不变，所以它同时是「这是网页起的 shell」的凭据（[`is_page_shell`]）。
pub fn shell_command() -> Vec<String> {
    plain_argv(latest(&UNIX_PLAIN_WRAPPERS))
}

fn plain_argv(script: &str) -> Vec<String> {
    vec![
        "/bin/sh".to_owned(),
        "-c".to_owned(),
        script.to_owned(),
        "crew-shell".to_owned(),
    ]
}

/// 网页 shell 的程序，注入 shell integration（PLAN §4.26 V4）：`/bin/sh -c <W> crew-shell <dir>`，
/// `<W>` 是 [`UNIX_INTEGRATED_WRAPPERS`] 的最后一版，`dir` 是 [`integration`] 脚本所在的绝对路径
/// （调用方已用 [`integration::check_dir`] 查过）。
pub fn shell_command_with(dir: &str) -> Vec<String> {
    let mut argv = plain_argv(latest(&UNIX_INTEGRATED_WRAPPERS));
    argv.push(dir.to_owned());
    argv
}

/// 原生 Windows 上网页 shell 的程序（DESIGN 第 29 条）：`<exe> -NoLogo -NoExit -Command <…>`，`<…>`
/// 是 [`POWERSHELL_COMMANDS`] 的最后一版。Windows 没有 `exec`，`-NoExit -Command` 在同一个 PowerShell
/// 进程里先删 [`CREW_ENV_VARS`] 再停在提示符，不多一层父进程。`Env:` 不分大小写，与 Windows 的环境
/// 变量语义一致。命令里没有双引号（见 [`POWERSHELL_COMMANDS`]）。
pub fn powershell_command(exe: &str) -> Vec<String> {
    let mut argv = vec![exe.to_owned()];
    argv.extend(powershell_tail(latest(&POWERSHELL_COMMANDS)));
    argv
}

/// [`powershell_command`] 里程序之后的 4 项；认网页 shell 时逐字比较这一段。
fn powershell_tail(command: &str) -> [String; 4] {
    [
        "-NoLogo".to_owned(),
        "-NoExit".to_owned(),
        "-Command".to_owned(),
        command.to_owned(),
    ]
}

/// hc 记下的 argv 是不是 crew 的网页 shell 包装命令，历代版本都认（只增不删）。unix：逐字等于
/// 某一版不注入的包装命令（[`UNIX_PLAIN_WRAPPERS`]），或前 4 项逐字等于某一版注入的包装命令
/// （[`UNIX_INTEGRATED_WRAPPERS`]）、第 5 项是 [`integration::is_integration_dir`] 那种目录（不管是哪个
/// `CREW_HOME` 的）。Windows：程序是 `pwsh.exe` / `powershell.exe` 的绝对路径（文件名不分大小写），
/// 其余参数逐字等于某一版 [`POWERSHELL_COMMANDS`] 的尾巴——PowerShell 升级或新装后路径会变，旧的网页 shell 照样认得；
/// argv 创建后不变，所以事后打 label 的终端仍然对不上。写成带平台参数的纯函数，Linux 上也能测。
pub fn page_shell_argv(platform: Platform, argv: &[String]) -> bool {
    match platform {
        Platform::Unix => {
            let plain = UNIX_PLAIN_WRAPPERS
                .iter()
                .any(|script| argv == plain_argv(script).as_slice());
            let integrated = argv.len() == 5
                && integration::is_integration_dir(&argv[4])
                && UNIX_INTEGRATED_WRAPPERS
                    .iter()
                    .any(|script| argv[..4] == plain_argv(script)[..]);
            plain || integrated
        }
        Platform::Windows => match argv.split_first() {
            Some((exe, tail)) => {
                is_powershell_exe(exe)
                    && POWERSHELL_COMMANDS
                        .iter()
                        .any(|command| tail == powershell_tail(command).as_slice())
            }
            None => false,
        },
    }
}

/// `X:\…\pwsh.exe` 或 `\\server\…\powershell.exe`；按 Windows 规则判断，与运行平台无关。
fn is_powershell_exe(exe: &str) -> bool {
    let bytes = exe.as_bytes();
    let absolute = exe.starts_with("\\\\")
        || (bytes.len() > 3
            && bytes[0].is_ascii_alphabetic()
            && bytes[1] == b':'
            && matches!(bytes[2], b'\\' | b'/'));
    let file = exe.rsplit(['\\', '/']).next().unwrap_or("");
    absolute
        && (file.eq_ignore_ascii_case("pwsh.exe") || file.eq_ignore_ascii_case("powershell.exe"))
}

/// 网页起的 shell：本机、带 `crew.shell=1`、**并且** hc 记下的 argv 是 crew 的包装命令
/// （[`page_shell_argv`]）。只打了 label 的终端（例如事后给 Commander 的终端打上 `crew.shell=1`）
/// 不算：网页不列、不结束它（参考 VS Code 只结束自己 pty host 起的进程）。
pub fn is_page_shell(info: &TerminalInfo) -> bool {
    !is_remote_address(&info.address)
        && info.label(SHELL_LABEL) == Some("1")
        && page_shell_argv(Platform::NATIVE, &info.argv)
}

/// 原生 Windows 上起网页 shell 的 `terminal.run`（PLAN §4.26 WB1-Win）：程序是
/// [`powershell_command`]；`env` 为空（core 的环境原样，`CREW_*` 由包装命令删）；不传 `caller`，
/// 所以没有父终端（同 unix 的 `--no-parent`）；label 只有 `crew.shell=1`。
pub fn powershell_spec(exe: &str, name: &str, cwd: &Path) -> ConnectSpec {
    ConnectSpec {
        name: name.to_owned(),
        cwd: cwd.to_path_buf(),
        labels: vec![(SHELL_LABEL.to_owned(), "1".to_owned())],
        argv: powershell_command(exe),
        env: Vec::new(),
        caller: None,
    }
}

/// 按 [`powershell_spec`] 经 `hc connect` 起网页 shell。`hc connect` 失败时的提示原本面向派活，
/// 这里换成面向网页 shell 的下一步（kind 与消息不变）。
pub fn run_powershell(exe: &str, name: &str, cwd: &Path) -> Result<RunResult> {
    let hc = install::located_env();
    run_powershell_with(&hc.program, exe, name, cwd, &hc.envs())
}

fn run_powershell_with(
    program: &Path,
    exe: &str,
    name: &str,
    cwd: &Path,
    envs: &[(&str, &OsStr)],
) -> Result<RunResult> {
    connect_with(program, &powershell_spec(exe, name, cwd), envs).map_err(|e| {
        Error::new(
            e.kind(),
            e.message(),
            format!(
                "check that hc core is running (hc ls) and that {exe} starts in {}; or open a new terminal in herdr",
                cwd.display()
            ),
        )
    })
}

/// 网页新开 shell 的 `hc` 参数（PLAN §4.26 WB1）：`--` 之后是包装命令——有 `integration`（脚本目录，
/// PLAN §4.26 V4）时是 v2（[`shell_command_with`]），没有时是 v1（[`shell_command`]）；
/// `--no-parent`：不挂在 `crew serve` 所在的终端下，不随它结束；label 只有 `crew.shell=1`。
pub fn shell_args(name: &str, cwd: &Path, integration: Option<&str>) -> Vec<String> {
    let mut args = vec![
        "run".to_owned(),
        "--bg".to_owned(),
        "--json".to_owned(),
        "--no-parent".to_owned(),
        "--name".to_owned(),
        name.to_owned(),
        "--cwd".to_owned(),
        cwd.to_string_lossy().into_owned(),
        "--label".to_owned(),
        format!("{SHELL_LABEL}=1"),
        "--".to_owned(),
    ];
    args.extend(match integration {
        Some(dir) => shell_command_with(dir),
        None => shell_command(),
    });
    args
}

/// 按 [`shell_args`] 起一个 shell。是否允许、起在哪、叫什么、注不注入由 `crate::shell` 决定。
pub fn run_shell(name: &str, cwd: &Path, integration: Option<&str>) -> Result<RunResult> {
    let hc = install::located_env();
    run_shell_with(&hc.program, name, cwd, integration, &hc.envs())
}

/// 网页新开的 shell：`hc ls --json --label crew.shell=1`，去掉远端地址（那边是另一台机器的 crew）。
pub fn list_shells() -> Result<Value> {
    let hc = install::located_env();
    list_shells_with(&hc.program, &hc.envs())
}

/// 列出当前在线终端名字；`hc ls` 失败时向上返回 `External`。
pub fn live_names() -> Result<Vec<String>> {
    let hc = install::located_env();
    live_names_with(&hc.program, &hc.envs())
}

/// 在线（未结束）终端的地址：`hc ls --json`（不带 `--all`）里的 address，远端不算。
/// `crew brief` 用它判断实例的 `parent` 是否还在线。
pub fn live_addresses() -> Result<Vec<String>> {
    let hc = install::located_env();
    live_addresses_with(&hc.program, &hc.envs())
}

/// crew 启动的在线终端：`hc ls --json --label crew=1` 的原样 JSON（`{"terminals": [...], …}`）。
/// 不做筛选和改写，网页接口直接返回 hc 的结构。
pub fn list_crew_instances() -> Result<Value> {
    list_crew_instances_within(invoke::HC_CALL_DEADLINE)
}

/// 判断 hc 调用是否达到期限，独立于错误文案。
pub(crate) fn is_deadline(err: &Error) -> bool {
    invoke::is_deadline(err)
}

/// 同 [`list_crew_instances`]，由调用方提供剩余时间。
pub fn list_crew_instances_within(deadline: std::time::Duration) -> Result<Value> {
    let hc = install::located_env();
    invoke::list_crew_instances_within_with(&hc.program, &hc.envs(), deadline)
}

/// 某个员工的在线实例：`hc ls --json --label crew.staff=<name>`，同样原样返回。
/// 删除员工前用它确认没有在岗实例。
/// 远端机器的终端不算（[`is_remote_address`]）：那边是另一份数据，不挡本机的删除。
pub fn list_staff_instances(staff: &StaffName) -> Result<Value> {
    let hc = install::located_env();
    list_staff_instances_with(&hc.program, staff, &hc.envs())
}

/// 带前台认领标记的本机终端：`hc ls --json --label crew.interactive=1`，远端去掉。在岗列表用它
/// 找出要核对认领的终端，不管有没有终端名（[`Claim`]，PLAN §4.8）。
pub fn list_claimed() -> Result<Value> {
    let hc = install::located_env();
    let mut value =
        invoke::list_labeled_with(&hc.program, &format!("{INTERACTIVE_LABEL}=1"), &hc.envs())?;
    if let Some(terms) = value.get_mut("terminals").and_then(Value::as_array_mut) {
        terms.retain(|t| {
            !t.get("address")
                .and_then(Value::as_str)
                .is_some_and(is_remote_address)
        });
    }
    Ok(value)
}

/// 所有终端（含已结束的）：`hc ls --json --all`，原样返回。
/// 在岗实例树用它给非 crew 的父终端找名字。
pub fn list_all_terminals() -> Result<Value> {
    let hc = install::located_env();
    list_all_terminals_with(&hc.program, &hc.envs())
}

/// `hc get <addr> --json` 里 `crew revive` 用到的字段（PLAN §4.15）。已结束的终端也保留这些。
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct TerminalInfo {
    pub address: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub argv: Vec<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub created_ms: Option<i64>,
    #[serde(default)]
    pub reason: Option<String>,
    /// hc 0.1.21 的 `hc get` 给出 `{键: 值}`；没有 label 时可能是 `null`。
    #[serde(default)]
    pub labels: Option<serde_json::Map<String, Value>>,
    /// 前台进程（`hc get` 才有，`hc ls` 没有）；终端结束后是 `null`。
    #[serde(default)]
    pub foreground: Option<Foreground>,
    /// `live` / `finished`，`hc get` 才有（PLAN §4.26 V2-be 用它判断终端是不是真的结束了）。
    #[serde(default)]
    pub state: Option<String>,
    /// 结束时的退出码；没结束、或被信号杀掉时是 `null`。
    #[serde(default)]
    pub exit_code: Option<i64>,
    /// 程序自报的状态（OSC 7501；`hc get` 里是对象 `{state, msg…}`）；没报过、或已退出时是 `null`。
    #[serde(default)]
    pub status: Option<Value>,
    /// 状态词上一次变化的时刻（毫秒）：在 working 时就是进入 working 的时刻，`msg` 变化不刷新它
    /// （实测 hc 0.1.21，PLAN §4.38.1）。
    #[serde(default)]
    pub status_ms: Option<i64>,
    /// hc 的轮次：每离开一次 working 加 1（PLAN §4.38.1；已读约定 `herdr.seen` 比的也是它，§4.8）。
    #[serde(default)]
    pub turn: Option<u64>,
}

/// `hc get` 的 `foreground`：前台进程组的组长（unix；原生 Windows 上是 shell 的直接子进程）。
/// `cwd` 是它此刻的目录（随 `cd` 变；`TerminalInfo::cwd` 才是启动目录），`pid` / `argv` 用来核对
/// 前台 `crew run` 的认领还在不在（[`Claim`]）。
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Foreground {
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub pid: Option<i64>,
    #[serde(default)]
    pub argv: Vec<String>,
}

impl TerminalInfo {
    /// 状态词（`working`、`blocked`、`done`…）；没报过、或已退出时为 `None`。
    pub fn status_state(&self) -> Option<&str> {
        let status = self.status.as_ref()?;
        status
            .as_str()
            .or_else(|| status.get("state").and_then(Value::as_str))
            .filter(|s| !s.is_empty())
    }

    pub fn label(&self, key: &str) -> Option<&str> {
        self.labels.as_ref()?.get(key)?.as_str()
    }

    /// 员工名：label `crew.staff`，没有时取 argv 里 env 包装的 `CREW_STAFF=`。
    pub fn staff(&self) -> Option<&str> {
        self.label("crew.staff")
            .filter(|s| !s.is_empty())
            .or_else(|| self.env_var("CREW_STAFF"))
    }

    /// 启动时 env 包装（argv 首项是 `env`，`crew run` 在 unix 上总会这样启动）里的 `KEY=` 值。
    /// 只看包装里 `-` 开头参数和程序名之前的 `K=V`，不会读到 agent 自己的参数。
    pub fn env_var(&self, key: &str) -> Option<&str> {
        let wrapped = self
            .argv
            .first()
            .is_some_and(|p| Path::new(p).file_name() == Some(OsStr::new("env")));
        if !wrapped {
            return None;
        }
        self.argv
            .iter()
            .skip(1)
            .take_while(|a| a.contains('=') && !a.starts_with('-'))
            .find_map(|a| a.strip_prefix(key)?.strip_prefix('='))
    }

    /// 带 `crew.interactive=1`（前台 `crew run` 认领的用户终端，PLAN §3.4）时，返回摘掉它身上
    /// 全部 crew label 的命令。认领它的 `crew run` 被杀、或作业被 Ctrl-Z 挂起时 label 会留着，
    /// 这个终端里的写命令都会被拒；拒绝和 `crew brief` 的提示里给出这条命令，人能自己恢复。
    pub fn foreground_clear_command(&self) -> Option<String> {
        if self.label(INTERACTIVE_LABEL) != Some("1") {
            return None;
        }
        let labels = self.labels.as_ref()?;
        let keys = labels
            .iter()
            .filter(|(key, value)| {
                (key.as_str() == "crew" || key.starts_with("crew."))
                    && value.as_str().is_some_and(|v| !v.is_empty())
            })
            .map(|(key, _)| key.as_str());
        Some(label_clear_command(&self.address, keys))
    }

    /// 终端是不是这个数据目录的员工（PLAN §4.20）：env 包装里有 `CREW_HOME=` 时比它；
    /// 没有（`hc connect` 启动的、或不是经 env 包装启动的）时看员工是否存在于这个数据目录。
    /// 两样都看不出（hc get 失败只剩地址）时算是，宁可多列一条，不丢本 home 的实例。
    pub fn belongs_to(&self, home: &CrewHome) -> bool {
        if let Some(theirs) = self.env_var("CREW_HOME") {
            return same_dir(Path::new(theirs), home.root());
        }
        match self.staff().map(StaffName::parse) {
            Some(Ok(name)) => home.staff(&name).profile_toml().is_file(),
            Some(Err(_)) => false,
            None => true,
        }
    }
}

/// hc label：前台交互认领的用户终端（PLAN §3.4、§4.20）。
pub const INTERACTIVE_LABEL: &str = "crew.interactive";

/// hc label：实例的显示名（左栏、协作图、标签页、`crew brief` 优先显示它；PLAN §4.8）。
/// hc 不能给已存在的终端改名，所以「重命名实例」只是 crew 层的显示名：实例名（`crew dispatch --name`）
/// 与地址不变，`hc send`、`crew accept` 照旧用地址。写这个 label 的只有 `instances::alias`。
pub const ALIAS_LABEL: &str = "crew.alias";

/// 已读标签：人最后看过的轮次（herdr-app `docs/labels.md`，与 herdr-app 等客户端共用，PLAN §4.8）。
pub const SEEN_LABEL: &str = "herdr.seen";

/// 删除 `keys` 这些 label 的 hc 命令（值写空就是删除），给人照抄。
pub fn label_clear_command<'a>(address: &str, keys: impl IntoIterator<Item = &'a str>) -> String {
    let mut line = format!("hc label {address}");
    for key in keys {
        line.push_str(&format!(" {key}="));
    }
    line
}

/// 两边都能 canonicalize 就比真实路径（挡住 `..`、软链），否则比原样。
fn same_dir(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// 一个终端的详情（含已结束的）：`hc get <addr> --json`。
pub fn get_terminal(address: &str) -> Result<TerminalInfo> {
    let hc = install::located_env();
    get_terminal_with(&hc.program, address, &hc.envs())
}

/// 带期限的终端详情（`hc get <addr> --json`）：CLOSE 帧之后只有 serve 会用到，这时 core 可能
/// 正在停止或重启，`hc` 会等它起来，不能把 serve 的线程无限期挂住。
pub fn get_terminal_within(address: &str, deadline: std::time::Duration) -> Result<TerminalInfo> {
    let hc = install::located_env();
    get_terminal_within_with(&hc.program, address, &hc.envs(), deadline)
}

/// 在线（未结束）的本机终端，地址与名字（PLAN §4.33：解析汇报对象、对接人）。
pub fn live_terminals() -> Result<Vec<report::Live>> {
    let hc = install::located_env();
    invoke::live_named_with(&hc.program, &hc.envs())
}

/// 给一个终端发一行消息：`hc send <目标> <文本>`（`crew report-to` 通知被改了汇报对象的实例）。
pub fn send(target: &str, text: &str) -> Result<()> {
    let hc = install::located_env();
    invoke::send_with(&hc.program, target, text, &hc.envs())
}

/// 给终端打 label（已结束的终端也可以）：`hc label <addr> k=v…`。
pub fn set_labels(address: &str, labels: &[(&str, &str)]) -> Result<()> {
    let hc = install::located_env();
    set_labels_with(&hc.program, address, labels, &hc.envs())
}

/// 结束一个终端（网页右键「退出」，DESIGN 第 12 条）：`hc kill <addr> --json`。
/// 只管调用与错误映射；哪些终端允许结束由 [`instances::stop`] 判断。
pub fn kill(address: &str) -> Result<()> {
    let hc = install::located_env();
    kill::kill_with(&hc.program, address, &hc.envs())
}

/// 终端的只读画面快照（DESIGN 第 12 条 M0）：`hc read <addr> --json`。
pub fn screen(address: &str) -> Result<Screen> {
    let hc = install::located_env();
    read::screen_with(&hc.program, address, &hc.envs())
}

/// 终端的实时画面（DESIGN 第 12 条 M1）：`observe: false` 的 `terminal.attach`，终端按 `size` 重排；
/// `history` 是重放多少行滚动历史（0 只要当前屏幕，PLAN §4.26 WB2）。
/// 返回读、写两端和 hc 回复的尺寸。写端发流控回执、尺寸、关闭，以及网页里的键入（M2，鉴权即可输入）。
/// `display` 是这个 viewer 的配色与格子尺寸（PLAN §4.23 第 8a 条），没有时 attach 请求与以前相同。
pub fn attach(
    address: &str,
    size: TermSize,
    history: u32,
    display: Option<&Display>,
) -> Result<Attached> {
    let hc = install::located_env();
    stream::attach_with(&hc.program, address, size, history, display, &hc.envs())
}

/// 连着的其他机器上的终端（`hc ls` 里地址形如 `wsl/t67`）。原生 Windows 和 WSL 是两份数据
/// （DESIGN 第 16 条），远端终端即使带 crew 的 label 也不是本机的在岗实例，实例名也不和它们去重。
pub fn is_remote_address(address: &str) -> bool {
    address.contains('/')
}

/// 单测用：本平台网页 shell 的 argv（[`page_shell_argv`] 按编译目标的规则认；Windows 上用系统自带
/// PowerShell 的路径）。
#[cfg(test)]
pub(crate) fn native_page_shell_argv() -> Vec<String> {
    if cfg!(windows) {
        powershell_command(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe")
    } else {
        shell_command()
    }
}

/// 单测里的假 hc：在 `<target>/examples/`，测试二进制在 `<target>/deps/`。
/// 不用 `env!("CARGO_MANIFEST_DIR")`：测试二进制会被拷到原生 Windows 上运行（PLAN §4.11）。
#[cfg(test)]
pub(crate) fn fake_program() -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    let target = exe.parent().and_then(Path::parent).unwrap();
    target
        .join("examples")
        .join(format!("fake-hc{}", std::env::consts::EXE_SUFFIX))
}

/// 单测用的 [`attach`]：连假 hc 并给它环境变量（serve 的看门狗测试要一条真的 `hc connect`）。
#[cfg(test)]
pub(crate) fn attach_fake(
    address: &str,
    size: TermSize,
    history: u32,
    envs: &[(&str, &OsStr)],
) -> Result<Attached> {
    stream::attach_with(&fake_program(), address, size, history, None, envs)
}

#[cfg(test)]
mod tests;
