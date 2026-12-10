//! 集成测试的唯一入口：在临时目录里搭好 HOME、CREW_HOME、git 仓库，再启动 `crew`。
//!
//! 用法：在 `tests/cli_<命令>.rs` 顶部写 `mod common;`，然后
//!
//! ```ignore
//! let sb = common::Sandbox::new();
//! sb.add_staff("fe-dev", "name = \"fe-dev\"\nagent = \"pi\"\nscope = \"global\"\n");
//! let out = sb.run(&["staff", "--json"]);
//! out.assert_code(0);
//! ```
//!
//! 子进程 `env_clear()` 后只放回白名单变量（PLAN §5.2），所以即使代码误用了
//! 用户 home，拿到的也是临时目录；hc 指向假 hc，不会碰到真实的 hc core。
//!
//! `crew` 和假 hc / 假 agent 都按测试二进制自己的位置（`current_exe()`）找，不用编译时写死的
//! `env!("CARGO_BIN_EXE_crew")`：测试二进制会被拷到原生 Windows 上运行（`scripts/win-test.sh`），
//! 那时编译期的 Linux 路径都不存在（PLAN §4.11）。

// 每个集成测试文件各自编译一份本模块，只会用到其中一部分辅助函数。
#![expect(dead_code, reason = "共享测试辅助，各测试文件只用其中一部分")]

pub mod connect;
#[cfg(unix)]
pub mod curl;
#[cfg(target_os = "linux")]
pub mod pty;
pub mod serve;
pub mod stdio;

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// 清掉从测试进程继承的全部 `GIT_*` 变量，再套上 [`GIT_ENV`]。
///
/// `git rebase -x` 之类会给子进程导出 `GIT_DIR`（W1b 就是这么逐提交跑测试的）；继承下来后，
/// 测试里的 `git init` / `commit` 会写进调用方的真仓库。这里只逐个 `env_remove` 而不
/// `env_clear()`：PATH、Windows 的 SystemRoot 等等还要留着才能启动进程。
fn scrub_inherited_git_env(cmd: &mut Command) {
    for (key, _) in std::env::vars_os() {
        if is_git_var(&key) {
            cmd.env_remove(&key);
        }
    }
    cmd.envs(GIT_ENV.iter().copied());
}

/// 环境变量名是否属于 git 的 `GIT_*` 家族。Windows 的环境变量名不区分大小写。
fn is_git_var(key: &OsStr) -> bool {
    let key = key.to_string_lossy();
    if cfg!(windows) {
        key.to_ascii_lowercase().starts_with("git_")
    } else {
        key.starts_with("GIT_")
    }
}

/// git 子进程统一使用的隔离环境：不读系统与用户的 git 配置，提交身份固定。
const GIT_ENV: &[(&str, &str)] = &[
    ("GIT_CONFIG_NOSYSTEM", "1"),
    ("GIT_CONFIG_GLOBAL", NULL_DEVICE),
    ("GIT_AUTHOR_NAME", "crew-test"),
    ("GIT_AUTHOR_EMAIL", "crew-test@example.invalid"),
    ("GIT_COMMITTER_NAME", "crew-test"),
    ("GIT_COMMITTER_EMAIL", "crew-test@example.invalid"),
];

#[cfg(windows)]
const NULL_DEVICE: &str = "NUL";
#[cfg(not(windows))]
const NULL_DEVICE: &str = "/dev/null";

/// cargo 的输出目录（`target/<triple>/debug`）：测试二进制在它的 `deps/` 下。
pub fn target_dir() -> PathBuf {
    let exe = std::env::current_exe().expect("取测试二进制的路径");
    exe.parent()
        .and_then(Path::parent)
        .expect("测试二进制位于 <target>/deps/ 下")
        .to_path_buf()
}

/// 被测的 `crew` 可执行文件。
pub fn crew_bin() -> PathBuf {
    target_dir().join(format!("crew{}", std::env::consts::EXE_SUFFIX))
}

/// 假 hc（`tests/fixtures/fake_hc.rs`，example `fake-hc`）。
pub fn fake_hc() -> PathBuf {
    example("fake-hc")
}

/// 假 agent（`tests/fixtures/fake_agent.rs`，example `fake-agent`）。
pub fn fake_agent() -> PathBuf {
    example("fake-agent")
}

fn example(name: &str) -> PathBuf {
    let path = target_dir()
        .join("examples")
        .join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    assert!(
        path.is_file(),
        "找不到 {}：不带过滤的 cargo test 会顺带构建 examples；只跑单个测试文件时先 cargo build --examples",
        path.display()
    );
    path
}

/// 规范化路径。Windows 上 `canonicalize` 返回 `\\?\C:\…`，git 和 crew 打印的都是普通写法，去掉前缀。
pub fn canonical(path: &Path) -> PathBuf {
    let path = path.canonicalize().expect("规范化路径");
    if cfg!(windows) {
        let s = path.to_string_lossy();
        if let Some(rest) = s.strip_prefix(r"\\?\")
            && !rest.starts_with("UNC\\")
        {
            return PathBuf::from(rest);
        }
    }
    path
}

/// 一个不存在、与沙箱无关的绝对路径（「别的项目」）。原生 Windows 上 `/elsewhere` 不是绝对路径。
#[cfg(windows)]
pub const ELSEWHERE: &str = "C:/elsewhere";
#[cfg(not(windows))]
pub const ELSEWHERE: &str = "/elsewhere";

/// 写成 TOML 基本字符串（含引号）：Windows 路径里的 `\` 要转义。
pub fn toml_str(value: impl std::fmt::Display) -> String {
    toml::Value::String(value.to_string()).to_string()
}

pub struct Sandbox {
    _tmp: tempfile::TempDir,
    home: PathBuf,
    crew_home: PathBuf,
    repo: PathBuf,
    extra_env: Vec<(OsString, OsString)>,
    /// 不设 `CREW_HC`（[`Sandbox::without_hc`]）。
    no_hc: bool,
    /// 覆盖子进程的 `PATH`（[`Sandbox::path`]）。
    path: Option<OsString>,
}

impl Sandbox {
    /// 建 `<tmp>/home`、`<tmp>/crew`（空的数据目录）、`<tmp>/repo`（已 `git init`，无提交）。
    pub fn new() -> Self {
        let tmp = tempfile::tempdir().expect("创建临时目录");
        // 统一用规范化路径，避免 /tmp 是软链时 crew 打印的路径与测试期望不一致。
        let root = canonical(tmp.path());
        let home = root.join("home");
        let crew_home = root.join("crew");
        let repo = root.join("repo");
        for dir in [&home, &crew_home, &repo] {
            std::fs::create_dir_all(dir).expect("创建沙箱目录");
        }
        let sb = Sandbox {
            _tmp: tmp,
            home,
            crew_home,
            repo,
            extra_env: Vec::new(),
            no_hc: false,
            path: None,
        };
        std::fs::create_dir_all(sb.tmp_dir()).expect("创建沙箱目录");
        sb.git(&sb.repo, &["init", "-q", "-b", "main"]);
        sb
    }

    pub fn root(&self) -> &Path {
        self.home.parent().expect("home 位于临时根目录下")
    }

    /// 子进程的 `HOME`。
    pub fn home(&self) -> &Path {
        &self.home
    }

    /// 子进程的 `CREW_HOME`。
    pub fn crew_home(&self) -> &Path {
        &self.crew_home
    }

    /// 临时 git 仓库，也是 `run` 的默认工作目录。
    pub fn repo(&self) -> &Path {
        &self.repo
    }

    /// 假 hc 记录调用参数的日志（NUL 分隔，见 PLAN §5.3）。
    pub fn hc_log(&self) -> PathBuf {
        self.root().join("hc.log")
    }

    /// 子进程的临时目录（unix 的 `TMPDIR`，Windows 的 `TEMP` / `TMP`）。Windows 上放在沙箱 home
    /// 的默认位置 `AppData\Local\Temp`：在用户目录之下，crew 不会警告（PLAN §3.6）。
    pub fn tmp_dir(&self) -> PathBuf {
        if cfg!(windows) {
            self.home.join("AppData").join("Local").join("Temp")
        } else {
            self.root().join("tmp")
        }
    }

    /// 给之后启动的 `crew` 追加或覆盖一个环境变量（例如 `FAKE_HC_EXIT`、`CREW_PI`）。
    pub fn set_env(&mut self, key: impl AsRef<OsStr>, value: impl AsRef<OsStr>) -> &mut Self {
        let key = key.as_ref().to_owned();
        self.extra_env.retain(|(k, _)| *k != key);
        self.extra_env.push((key, value.as_ref().to_owned()));
        self
    }

    /// 之后启动的 `crew` 不带 `CREW_HC`，按 PATH 与安装目录找 hc（PLAN §4.37 的用例）。
    pub fn without_hc(&mut self) -> &mut Self {
        self.no_hc = true;
        self
    }

    /// 之后启动的 `crew` 用这个 `PATH`，不继承宿主的（宿主 PATH 上可能有开发者自己的 hc）。
    pub fn path(&mut self, path: impl AsRef<OsStr>) -> &mut Self {
        self.path = Some(path.as_ref().to_owned());
        self
    }

    /// 在 `CREW_HOME` 下写文件（相对路径），自动创建父目录。
    pub fn write_crew_file(&self, rel: impl AsRef<Path>, content: &str) -> PathBuf {
        let path = self.crew_home.join(rel);
        write_file(&path, content);
        path
    }

    /// 新建员工目录并写入 `profile.toml`，返回员工目录。
    pub fn add_staff(&self, name: &str, profile_toml: &str) -> PathBuf {
        let path = self.write_crew_file(
            Path::new("staff").join(name).join("profile.toml"),
            profile_toml,
        );
        path.parent().expect("profile.toml 有父目录").to_path_buf()
    }

    /// 在 `dir` 里跑 git（隔离配置与继承的 `GIT_*`），失败就 panic，返回 stdout。
    pub fn git(&self, dir: &Path, args: &[&str]) -> String {
        self.git_with_env(dir, args, &[])
    }

    pub fn git_with_env(&self, dir: &Path, args: &[&str], env: &[(&str, &str)]) -> String {
        let mut cmd = Command::new("git");
        cmd.args(args).current_dir(dir).env("HOME", &self.home);
        scrub_inherited_git_env(&mut cmd);
        cmd.envs(env.iter().copied());
        let out = cmd.output().expect("启动 git");
        assert!(
            out.status.success(),
            "git {args:?} 失败：{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// 在仓库里提交当前所有改动（允许空提交），`git worktree add` 之前需要至少一个提交。
    pub fn commit_all(&self, message: &str) {
        self.git(&self.repo, &["add", "-A"]);
        self.git(
            &self.repo,
            &["commit", "-q", "--allow-empty", "-m", message],
        );
    }

    /// 在 `<tmp>/repo-wt/<name>` 建一个 worktree（新分支 `<name>`），返回其路径。
    pub fn add_worktree(&self, name: &str) -> PathBuf {
        let path = self.root().join("repo-wt").join(name);
        let path_str = path.to_str().expect("UTF-8 路径");
        self.git(&self.repo, &["worktree", "add", "-q", "-b", name, path_str]);
        path
    }

    /// 构造一个已隔离环境的 `crew` 命令，工作目录为仓库根。需要 stdin 等定制时用它。
    ///
    /// `env_clear()` 同时挡掉了继承的 `GIT_*`，所以 crew 内部再调 git 也碰不到调用方的仓库。
    pub fn command(&self) -> Command {
        let mut cmd = Command::new(crew_bin());
        cmd.env_clear()
            .current_dir(&self.repo)
            .env("HOME", &self.home)
            .env("CREW_HOME", &self.crew_home)
            .env("FAKE_HC_LOG", self.hc_log())
            .envs(GIT_ENV.iter().copied());
        if !self.no_hc {
            cmd.env("CREW_HC", fake_hc());
        }
        if let Some(path) = self.path.clone().or_else(|| std::env::var_os("PATH")) {
            cmd.env("PATH", path);
        }
        #[cfg(unix)]
        cmd.env("TMPDIR", self.tmp_dir());
        #[cfg(windows)]
        {
            // 进程启动需要 SystemRoot；PATHEXT 影响 agent 查找（PLAN §4.11 第 6 项）。
            for key in ["SystemRoot", "PATHEXT"] {
                if let Some(value) = std::env::var_os(key) {
                    cmd.env(key, value);
                }
            }
            cmd.env("TEMP", self.tmp_dir())
                .env("TMP", self.tmp_dir())
                .env("USERPROFILE", &self.home);
        }
        cmd.envs(self.extra_env.iter().map(|(k, v)| (k, v)));
        cmd
    }

    /// 在仓库根运行 `crew <args>`。
    pub fn run(&self, args: &[&str]) -> RunOutput {
        self.run_in(&self.repo, args)
    }

    /// 在仓库根运行 `crew <args>`，stdin / stdout 是一个 pty（前台 `crew run` 只在这时认领 hc 终端）。
    /// `stdout` 是从 pty 读到的内容（换行是 `\r\n`）。
    #[cfg(target_os = "linux")]
    pub fn run_tty(&self, args: &[&str]) -> RunOutput {
        let (child, pty) = self.spawn_tty(args, |_| {});
        let reader = pty.drain();
        let out = child.wait_with_output().expect("等 crew 结束");
        drop(pty);
        let stdout = reader.join().expect("读 pty");
        RunOutput {
            code: out.status.code(),
            stdout: String::from_utf8(stdout).expect("stdout 是 UTF-8"),
            stderr: String::from_utf8(out.stderr).expect("stderr 是 UTF-8"),
        }
    }

    /// 在仓库根启动 `crew <args>`，stdin / stdout 接 pty、stderr 走管道，不等它结束；
    /// `configure` 可再改命令（例如放进自己的进程组）。返回的 pty 要活到子进程结束。
    #[cfg(target_os = "linux")]
    pub fn spawn_tty(
        &self,
        args: &[&str],
        configure: impl FnOnce(&mut Command),
    ) -> (std::process::Child, pty::Pty) {
        let pty = pty::Pty::open();
        let mut cmd = self.command();
        cmd.args(args);
        pty.attach(&mut cmd);
        configure(&mut cmd);
        let child = cmd.spawn().expect("启动 crew");
        // cmd 手里还有从端：drop 掉，子进程结束后读主端才会结束。
        drop(cmd);
        (child, pty)
    }

    /// 在指定目录运行 `crew <args>`。
    pub fn run_in(&self, cwd: &Path, args: &[&str]) -> RunOutput {
        let out = self
            .command()
            .current_dir(cwd)
            .args(args)
            .output()
            .expect("启动 crew");
        RunOutput::from(out)
    }
}

/// `crew` 一次运行的结果；`code` 为 `None` 表示被信号终止。
#[derive(Debug)]
pub struct RunOutput {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl From<Output> for RunOutput {
    fn from(out: Output) -> Self {
        RunOutput {
            code: out.status.code(),
            stdout: String::from_utf8(out.stdout).expect("stdout 是 UTF-8"),
            stderr: String::from_utf8(out.stderr).expect("stderr 是 UTF-8"),
        }
    }
}

impl RunOutput {
    /// 断言退出码，失败时把 stdout / stderr 一起打印出来。
    pub fn assert_code(&self, expected: i32) -> &Self {
        assert_eq!(
            self.code,
            Some(expected),
            "退出码不符\n--- stdout ---\n{}\n--- stderr ---\n{}",
            self.stdout,
            self.stderr
        );
        self
    }

    /// 拒绝路径的通用断言：exit 1 且 stderr 里有 `\nhint: `。
    pub fn assert_refused_with_hint(&self) -> &Self {
        self.assert_code(1);
        assert!(
            self.stderr.contains("\nhint: "),
            "stderr 缺少 hint: 行\n{}",
            self.stderr
        );
        self
    }

    /// 把 stdout 解析成 JSON。
    pub fn json(&self) -> serde_json::Value {
        serde_json::from_str(&self.stdout)
            .unwrap_or_else(|e| panic!("stdout 不是 JSON：{e}\n{}", self.stdout))
    }
}

/// 写文件并创建父目录。测试准备数据用，不经过 crew 的写入路径。
pub fn write_file(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("创建父目录");
    }
    std::fs::write(path, content).expect("写测试文件");
}
