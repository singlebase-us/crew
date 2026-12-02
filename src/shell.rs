//! 网页新开 shell（DESIGN 第 29 条，PLAN §4.26 WB1）：起点目录校验、起名、审计行。
//!
//! 起的是 hc core 环境里 `$SHELL` 指定的 shell（经 `hc::shell_command` 的包装命令；原生 Windows 上是
//! PowerShell，经 `hc::powershell_command`），不是员工也不是帮手：请求里只有一个目录，
//! 没有程序、参数、环境变量和任务，所以网页不能借它上岗或派活（第 3、12 条）。终端只带
//! `crew.shell=1`、没有父终端；不写任何受管文件。调用 hc 只在 `crate::hc`。
//!
//! 新终端的环境 = hc core 的环境，再加 hc 自己的 `HC_*`、`TERM` 等；`hc run` 调用方（serve）的
//! 环境不传过去。但 core 的环境来自第一个拉起它的进程，可能就是 `crew serve`（DESIGN 第 29 条），
//! 所以程序是服务端写死的包装命令（`hc::shell_command`）：先 unset crew 自己的变量，再 exec
//! `$SHELL`；其它变量照留。是不是网页 shell 看 label 加创建时的 argv（`hc::is_page_shell`）。
//!
//! unix 上起 shell 前先把 shell integration 脚本写到 `<CREW_HOME>/cache/shell-integration/<h>/`
//! （[`prepare_integration`]，PLAN §4.26 V4），包装命令用 v2；写不出来就用 v1（不注入），不拒绝请求。

use crate::error::{Error, Result};
use crate::hc;
use crate::hc::integration;
use crate::infra::fsutil;
use crate::infra::home::CrewHome;
use serde::Serialize;
use std::path::{Path, PathBuf};

/// 起好的 shell：`POST /api/terminals` 的回复。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Opened {
    pub address: String,
    pub name: String,
    /// 实际起点目录（规范化后的绝对路径）。
    pub cwd: String,
}

/// 在 `cwd`（缺省为 `project_root`）起一个 shell。目录不合格、或原生 Windows 上找不到 PowerShell 时
/// 什么都不调。unix 走 `hc run`；原生 Windows 走 `hc connect` 的 `terminal.run`（PLAN §4.26 WB1-Win）。
/// unix 上脚本目录写不出来时 stderr 记一行 `crew: shell integration is off for <地址>: <原因>`。
pub fn open(home: &CrewHome, project_root: &Path, cwd: Option<&str>) -> Result<Opened> {
    let dir = start_dir(project_root, cwd)?;
    let powershell = if cfg!(windows) {
        Some(windows_shell(
            |key| std::env::var(key).ok().filter(|v| !v.is_empty()),
            dir_names,
            |path| std::fs::symlink_metadata(path).is_ok(),
        )?)
    } else {
        None
    };
    let name = next_shell_name(&hc::live_names()?);
    let (started, off) = match &powershell {
        Some(exe) => (hc::run_powershell(exe, &name, &dir)?, None),
        None => {
            let prepared = prepare_integration(&home.cache_dir());
            let integration = prepared.as_deref().ok();
            (hc::run_shell(&name, &dir, integration)?, prepared.err())
        }
    };
    eprintln!("{}", audit_line(&started.address, &dir));
    if let Some(reason) = off {
        eprintln!(
            "crew: shell integration is off for {}: {reason}",
            started.address
        );
    }
    Ok(Opened {
        name: started.name.unwrap_or(name),
        address: started.address,
        cwd: dir.display().to_string(),
    })
}

/// 确保 shell integration 脚本在 `<cache>/shell-integration/<h>/`（[`integration::dir_name`]）：目录
/// 0700；文件已存在且内容相同就不写，否则经 `fsutil` 原子写。返回给包装命令 v2 的目录；做不到时返回
/// 原因（目录名会被 shell 解释、不是包装命令认得的形状、目录不是只归自己、写盘失败），调用方退回 v1。
///
/// 脚本会被用户的 shell 执行，所以已存在的目录也要查（照 ssh 的 StrictModes，评审 R3）：这个功能自己
/// 建的三层（`shell-integration/`、`<h>/`、`<h>/zsh/`，新建时 0700）都得是真目录（不是链接）、属于本
/// 用户、组和其他人不可写；否则别人能在比对之后、shell 读之前换掉脚本。`<cache>` 本身不查：它由别的
/// 功能按 umask 建（umask 002 的发行版上是 0775），查它会让这些用户永远注入不了。
pub fn prepare_integration(cache: &Path) -> std::result::Result<String, String> {
    let dir = cache
        .join(integration::CACHE_SUBDIR)
        .join(integration::dir_name());
    let text = dir
        .to_str()
        .ok_or_else(|| format!("the path {} is not valid UTF-8", dir.display()))?;
    integration::check_dir(text)?;
    if !hc::page_shell_argv(
        crate::infra::project::Platform::Unix,
        &hc::shell_command_with(text),
    ) {
        return Err(format!(
            "the path {text} does not end in cache/{}/<hash>",
            integration::CACHE_SUBDIR
        ));
    }
    fsutil::create_private_dir_all(&dir.join("zsh")).map_err(|e| e.message().to_owned())?;
    for checked in [
        cache.join(integration::CACHE_SUBDIR),
        dir.clone(),
        dir.join("zsh"),
    ] {
        private_dir(&checked)?;
    }
    for (relative, body) in integration::FILES {
        let path = dir.join(relative);
        if std::fs::read(&path).is_ok_and(|old| old == body.as_bytes()) {
            continue;
        }
        fsutil::write_atomic(&path, body.as_bytes()).map_err(|e| e.message().to_owned())?;
    }
    Ok(text.to_owned())
}

/// `dir` 是真目录、属于本用户、组和其他人不可写（[`prepare_integration`]）。
#[cfg(unix)]
fn private_dir(dir: &Path) -> std::result::Result<(), String> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::symlink_metadata(dir)
        .map_err(|e| format!("cannot read {}: {e}", dir.display()))?;
    if !meta.is_dir() {
        return Err(format!("{} is not a directory", dir.display()));
    }
    let me = crate::infra::sys::effective_uid();
    if meta.uid() != me {
        return Err(format!(
            "{} belongs to uid {}, not to this user (uid {me})",
            dir.display(),
            meta.uid()
        ));
    }
    if meta.mode() & 0o022 != 0 {
        return Err(format!(
            "{} is writable by group or others (mode {:o})",
            dir.display(),
            meta.mode() & 0o7777
        ));
    }
    Ok(())
}

/// 原生 Windows 不注入（钩子内联在 `-Command` 里），不走 [`prepare_integration`]。
#[cfg(not(unix))]
fn private_dir(_dir: &Path) -> std::result::Result<(), String> {
    Ok(())
}

/// 起点目录：省了就是项目根；给了必须是已存在目录的绝对路径，返回规范化后的路径
/// （启动和回显都用它，软链、`..` 不会让回显和实际不一致）。
pub fn start_dir(project_root: &Path, cwd: Option<&str>) -> Result<PathBuf> {
    let Some(cwd) = cwd else {
        return Ok(project_root.to_path_buf());
    };
    let hint = || {
        format!(
            "pass an absolute path of an existing directory, or omit cwd to start in {}",
            project_root.display()
        )
    };
    let path = Path::new(cwd);
    if !path.is_absolute() {
        return Err(Error::invalid(
            format!("the shell's starting directory {cwd:?} is not an absolute path"),
            hint(),
        ));
    }
    match path.canonicalize() {
        Ok(dir) if dir.is_dir() => Ok(crate::infra::project::native_root(&dir)),
        Ok(_) => Err(Error::invalid(
            format!("the shell's starting directory {cwd} is not a directory"),
            hint(),
        )),
        Err(_) => Err(Error::invalid(
            format!("the shell's starting directory {cwd} does not exist"),
            hint(),
        )),
    }
}

/// 原生 Windows 上起哪个 PowerShell（DESIGN 第 29 条，照 VS Code；不查 PATH）：
/// 1. `%ProgramFiles%\PowerShell\<N>\pwsh.exe`，只认目录名是整数的正式版，取最大的 N；
/// 2. `%LOCALAPPDATA%\Microsoft\WindowsApps\Microsoft.PowerShell_*\pwsh.exe`（应用商店版）；
/// 3. `%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe`（系统自带）。
///
/// 都没有就拒绝（409）。环境变量、列目录、文件是否存在都由参数给，路径按 Windows 写法拼字符串，
/// Linux 上的 `cargo test` 也能测。serve 和 hc core 在同一个系统里（DESIGN 第 14 条），这里找到的
/// 路径就是 core 能起的路径。
pub fn windows_shell(
    env: impl Fn(&str) -> Option<String>,
    list: impl Fn(&str) -> Vec<String>,
    exists: impl Fn(&str) -> bool,
) -> Result<String> {
    let pwsh7 = env("ProgramFiles").and_then(|pf| {
        let base = format!("{pf}\\PowerShell");
        list(&base)
            .into_iter()
            .filter_map(|dir| dir.parse::<u32>().ok().map(|n| (n, dir)))
            .map(|(n, dir)| (n, format!("{base}\\{dir}\\pwsh.exe")))
            .filter(|(_, exe)| exists(exe))
            .max_by_key(|(n, _)| *n)
            .map(|(_, exe)| exe)
    });
    let store = || {
        env("LOCALAPPDATA").and_then(|local| {
            let base = format!("{local}\\Microsoft\\WindowsApps");
            let mut dirs: Vec<String> = list(&base)
                .into_iter()
                .filter(|dir| dir.starts_with("Microsoft.PowerShell_"))
                .collect();
            dirs.sort();
            dirs.into_iter()
                .map(|dir| format!("{base}\\{dir}\\pwsh.exe"))
                .find(|exe| exists(exe))
        })
    };
    let windows = || {
        env("SystemRoot")
            .map(|root| format!("{root}\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"))
            .filter(|exe| exists(exe))
    };
    pwsh7.or_else(store).or_else(windows).ok_or_else(|| {
        Error::refused(
            "cannot open a shell from the page: PowerShell is not installed in any of the places crew looks",
            "install PowerShell (Windows PowerShell ships with Windows under %SystemRoot%\\System32\\WindowsPowerShell), or open a new terminal in herdr",
        )
    })
}

/// 目录下的条目名；读不了（不存在、没权限）就当空，交给下一个位置。
fn dir_names(dir: &str) -> Vec<String> {
    std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(|e| e.ok())
                .filter_map(|e| e.file_name().into_string().ok())
                .collect()
        })
        .unwrap_or_default()
}

/// `shell-<n>`：n 从 1 起，取在线终端名字里没有的最小值。serve 主循环单线程处理请求，
/// 两个请求不会同时拿到同一个名字。
pub fn next_shell_name(live: &[String]) -> String {
    (1_u32..)
        .map(|n| format!("shell-{n}"))
        .find(|name| !live.contains(name))
        .unwrap_or_else(|| "shell".to_owned())
}

/// 每次起 shell 在 stderr 记的一行（审计：网页的写能力都留痕）。
pub fn audit_line(address: &str, cwd: &Path) -> String {
    format!(
        "crew: opened shell {address} in {} (hc run, requested from the page)",
        cwd.display()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 第一次写四个文件（目录 0700）；第二次内容相同，一个都不重写（inode 不变）；被改过的那个
    /// 重写回常量。
    #[cfg(unix)]
    #[test]
    fn integration_scripts_are_written_once_and_reused() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let tmp = tempfile::tempdir().unwrap();
        let cache = tmp.path().join("cache");
        let dir = prepare_integration(&cache).unwrap();
        assert_eq!(
            Path::new(&dir),
            cache
                .join("shell-integration")
                .join(integration::dir_name())
        );
        let inode = |relative: &str| {
            std::fs::metadata(Path::new(&dir).join(relative))
                .unwrap()
                .ino()
        };
        let before: Vec<u64> = integration::FILES.iter().map(|(r, _)| inode(r)).collect();
        for (relative, body) in integration::FILES {
            assert_eq!(
                std::fs::read_to_string(Path::new(&dir).join(relative)).unwrap(),
                body
            );
        }
        for d in [Path::new(&dir).to_path_buf(), Path::new(&dir).join("zsh")] {
            let mode = std::fs::metadata(&d).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o700, "{}", d.display());
        }
        assert_eq!(prepare_integration(&cache).unwrap(), dir);
        let after: Vec<u64> = integration::FILES.iter().map(|(r, _)| inode(r)).collect();
        assert_eq!(before, after, "内容相同不重写");

        let tampered = Path::new(&dir).join("crew.bash");
        std::fs::write(&tampered, "echo hi\n").unwrap();
        prepare_integration(&cache).unwrap();
        assert_eq!(
            std::fs::read_to_string(&tampered).unwrap(),
            integration::FILES[0].1
        );
    }

    /// 已存在的脚本目录别人能写、或被换成了链接：不用它（调用方退回 v1），也不往里写；`cache/` 本身
    /// 是 0775（umask 002 的发行版）不影响（评审 2026-12-01 architect-review-v4 R3）。
    #[cfg(unix)]
    #[test]
    fn integration_dir_that_others_can_write_is_not_used() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let cache = tmp.path().join("cache");
        let dir = PathBuf::from(prepare_integration(&cache).unwrap());
        let chmod = |path: &Path, mode: u32| {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        chmod(&cache, 0o775);
        assert!(prepare_integration(&cache).is_ok(), "cache/ 本身不查");

        let parent = cache.join("shell-integration");
        for (path, mode) in [(&dir, 0o775), (&dir.join("zsh"), 0o720), (&parent, 0o777)] {
            chmod(path, mode);
            let tampered = dir.join("crew.bash");
            assert_eq!(
                prepare_integration(&cache).unwrap_err(),
                format!(
                    "{} is writable by group or others (mode {mode:o})",
                    path.display()
                )
            );
            chmod(path, 0o700);
            assert_eq!(
                std::fs::read_to_string(&tampered).unwrap(),
                integration::FILES[0].1
            );
        }

        // <h> 被换成指向别处（同样 0700、同样内容）的链接：也不用。
        let elsewhere = tmp.path().join("elsewhere");
        std::fs::rename(&dir, &elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, &dir).unwrap();
        assert_eq!(
            prepare_integration(&cache).unwrap_err(),
            format!("{} is not a directory", dir.display())
        );
    }

    /// 数据目录的路径里有 shell 会解释的字符：不写文件、不注入（调用方用 v1）。原生 Windows 不注入，
    /// 不走这条路。
    #[cfg(unix)]
    #[test]
    fn shell_argv_falls_back_to_the_plain_wrapper_when_the_dir_has_unsafe_characters() {
        let tmp = tempfile::tempdir().unwrap();
        for weird in ["a$b", "a\"b", "a`b", "a\\b", "a\nb"] {
            let cache = tmp.path().join(weird).join("cache");
            let reason = prepare_integration(&cache).unwrap_err();
            assert!(
                reason.contains("which the shell would interpret"),
                "{reason}"
            );
            assert!(!cache.exists(), "{weird:?}: nothing is written");
        }
        let reason = prepare_integration(Path::new("relative/cache")).unwrap_err();
        assert_eq!(
            reason,
            format!(
                "\"relative/cache/shell-integration/{}\" is not an absolute path",
                integration::dir_name()
            )
        );
    }

    fn invalid_message(project: &Path, cwd: &str) -> String {
        let err = start_dir(project, Some(cwd)).unwrap_err();
        assert_eq!(err.kind(), crate::error::ErrorKind::Invalid, "{cwd}");
        assert_eq!(
            err.hint(),
            format!(
                "pass an absolute path of an existing directory, or omit cwd to start in {}",
                project.display()
            )
        );
        err.message().to_owned()
    }

    #[test]
    fn open_refuses_a_relative_cwd() {
        let project = Path::new("/w/repo");
        for cwd in ["src", "./src", "", "../x"] {
            assert_eq!(
                invalid_message(project, cwd),
                format!("the shell's starting directory {cwd:?} is not an absolute path")
            );
        }
    }

    #[test]
    fn open_refuses_a_missing_or_non_directory_cwd() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("file.txt");
        std::fs::write(&file, "x").unwrap();
        let missing = dir.path().join("missing");
        let file = file.to_str().unwrap();
        let missing = missing.to_str().unwrap();
        assert_eq!(
            invalid_message(dir.path(), file),
            format!("the shell's starting directory {file} is not a directory")
        );
        assert_eq!(
            invalid_message(dir.path(), missing),
            format!("the shell's starting directory {missing} does not exist")
        );
    }

    #[test]
    fn start_dir_defaults_to_the_project_root_and_canonicalizes() {
        let dir = tempfile::tempdir().unwrap();
        let real = crate::infra::project::native_root(&dir.path().canonicalize().unwrap());
        assert_eq!(start_dir(&real, None).unwrap(), real);
        let sub = real.join("sub");
        std::fs::create_dir(&sub).unwrap();
        let dotted = real.join("sub").join("..").join("sub");
        assert_eq!(
            start_dir(&real, Some(dotted.to_str().unwrap())).unwrap(),
            sub
        );
    }

    /// 假的 Windows 文件系统：`files` 里的路径存在，列目录取其中以 `<dir>\\` 开头的下一级名字。
    fn find(env: &[(&str, &str)], files: &[&str]) -> Result<String> {
        windows_shell(
            |key| {
                env.iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, v)| (*v).to_owned())
            },
            |dir| {
                let prefix = format!("{dir}\\");
                let mut names: Vec<String> = files
                    .iter()
                    .filter_map(|f| f.strip_prefix(&prefix))
                    .filter_map(|rest| rest.split('\\').next())
                    .map(str::to_owned)
                    .collect();
                names.dedup();
                names
            },
            |path| files.contains(&path),
        )
    }

    const ENV: [(&str, &str); 3] = [
        ("ProgramFiles", "C:\\Program Files"),
        ("LOCALAPPDATA", "C:\\Users\\u\\AppData\\Local"),
        ("SystemRoot", "C:\\Windows"),
    ];
    const WINPS: &str = "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe";
    const STORE: &str = "C:\\Users\\u\\AppData\\Local\\Microsoft\\WindowsApps\\Microsoft.PowerShell_8wekyb3d8bbwe\\pwsh.exe";

    #[test]
    fn windows_shell_prefers_pwsh_then_windows_powershell() {
        // 正式版取最大的整数目录；7-preview 不算；目录在但没有 pwsh.exe 的 8 不算。
        let files = [
            "C:\\Program Files\\PowerShell\\6\\pwsh.exe",
            "C:\\Program Files\\PowerShell\\7\\pwsh.exe",
            "C:\\Program Files\\PowerShell\\7-preview\\pwsh.exe",
            "C:\\Program Files\\PowerShell\\8\\README.md",
            STORE,
            WINPS,
        ];
        assert_eq!(
            find(&ENV, &files).unwrap(),
            "C:\\Program Files\\PowerShell\\7\\pwsh.exe"
        );
        // 没有 Program Files 版：应用商店版；预览版的商店包名不算。
        let preview = "C:\\Users\\u\\AppData\\Local\\Microsoft\\WindowsApps\\Microsoft.PowerShellPreview_8wekyb3d8bbwe\\pwsh.exe";
        assert_eq!(find(&ENV, &[preview, STORE, WINPS]).unwrap(), STORE);
        // 只有系统自带的；缺 ProgramFiles、LOCALAPPDATA 变量也照样找到它。
        assert_eq!(find(&ENV, &[preview, WINPS]).unwrap(), WINPS);
        assert_eq!(find(&ENV[2..], &[WINPS]).unwrap(), WINPS);
    }

    #[test]
    fn windows_shell_without_powershell_is_refused() {
        for (env, files) in [(&ENV[..], &[][..]), (&ENV[..2], &[WINPS][..])] {
            let err = find(env, files).unwrap_err();
            assert_eq!(err.kind(), crate::error::ErrorKind::Refused);
            assert_eq!(
                err.message(),
                "cannot open a shell from the page: PowerShell is not installed in any of the places crew looks"
            );
            assert!(
                err.hint().ends_with("or open a new terminal in herdr"),
                "{}",
                err.hint()
            );
        }
    }

    #[test]
    fn next_shell_name_skips_live_names() {
        assert_eq!(next_shell_name(&[]), "shell-1");
        let live = ["shell-1", "shell-3", "fe-dev-repo"].map(String::from);
        assert_eq!(next_shell_name(&live), "shell-2");
        let live = ["shell-1", "shell-2"].map(String::from);
        assert_eq!(next_shell_name(&live), "shell-3");
    }

    #[test]
    fn audit_line_names_the_address_and_directory() {
        assert_eq!(
            audit_line("t9", Path::new("/w/repo")),
            "crew: opened shell t9 in /w/repo (hc run, requested from the page)"
        );
    }
}
