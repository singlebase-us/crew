//! 网页新开 shell（DESIGN 第 29 条，PLAN §4.26 WB1）：起点目录校验、起名、审计行。
//!
//! 起的是 hc core 环境里 `$SHELL` 指定的 shell（经 `hc::shell_command` 的包装命令），不是员工也不是帮手：请求里只有一个目录，
//! 没有程序、参数、环境变量和任务，所以网页不能借它上岗或派活（第 3、12 条）。终端只带
//! `crew.shell=1`、没有父终端；不写任何受管文件。调用 hc 只在 `crate::hc`。
//!
//! 新终端的环境 = hc core 的环境，再加 hc 自己的 `HC_*`、`TERM` 等；`hc run` 调用方（serve）的
//! 环境不传过去。但 core 的环境来自第一个拉起它的进程，可能就是 `crew serve`（DESIGN 第 29 条），
//! 所以程序是服务端写死的包装命令（`hc::shell_command`）：先 unset crew 自己的变量，再 exec
//! `$SHELL`；其它变量照留。是不是网页 shell 看 label 加创建时的 argv（`hc::is_page_shell`）。

use crate::error::{Error, Result};
use crate::hc;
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

/// 在 `cwd`（缺省为 `project_root`）起一个 shell。目录不合格时什么都不调；原生 Windows 上
/// 还没实测 `terminal.run` 不带程序会不会起 shell，先拒绝（PLAN §4.26 WB1 的 Windows 退路）。
pub fn open(project_root: &Path, cwd: Option<&str>) -> Result<Opened> {
    let dir = start_dir(project_root, cwd)?;
    if cfg!(windows) {
        return Err(Error::refused(
            "opening a shell from the page is not available on native Windows yet",
            "open a new terminal in herdr instead; on WSL the page can open shells",
        ));
    }
    let name = next_shell_name(&hc::live_names()?);
    let started = hc::run_shell(&name, &dir)?;
    eprintln!("{}", audit_line(&started.address, &dir));
    Ok(Opened {
        name: started.name.unwrap_or(name),
        address: started.address,
        cwd: dir.display().to_string(),
    })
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
