//! `tests/common` 按 `current_exe()` 找 crew 与假 hc / 假 agent（PLAN §4.11）。
//! 在 Linux 上与 cargo 给的 `CARGO_BIN_EXE_crew` 对照；原生 Windows 上编译期路径不存在，不比。

mod common;

use std::path::Path;
use std::process::Command;

#[cfg(unix)]
#[test]
fn finds_crew_like_cargo() {
    assert_eq!(
        common::crew_bin(),
        std::path::Path::new(env!("CARGO_BIN_EXE_crew"))
    );
}

#[test]
fn finds_fake_hc_and_agent() {
    assert!(common::fake_hc().is_file());
    assert!(common::fake_agent().is_file());
}

/// 子进程用例的开关与名字：只有 [`sandbox_git_ignores_inherited_git_dir`] 会设置它。
const CHILD_ENV: &str = "CREW_TEST_INHERITED_GIT_DIR_CHILD";
const CHILD_TEST: &str = "sandbox_git_child_under_inherited_git_dir";

/// `git rebase -x` 之类会给子进程导出 `GIT_DIR`；`Sandbox::git` 必须把它挡在外面，
/// 否则测试里的 `git init` / `commit` 会写进调用方的真仓库（W1b 事故）。
///
/// 改测试进程自己的环境变量会波及并行跑的其他测试，所以实际操作放在子进程里：父测试显式
/// 给子进程传 `GIT_DIR`（指向另一个已有提交的沙箱仓库），跑完断言那个仓库一点没变。
#[test]
fn sandbox_git_ignores_inherited_git_dir() {
    let victim = common::Sandbox::new();
    victim.commit_all("base");
    let head_before = victim.git(victim.repo(), &["rev-parse", "HEAD"]);

    let out = Command::new(std::env::current_exe().expect("取测试二进制的路径"))
        .args([CHILD_TEST, "--exact", "--ignored"])
        .env("GIT_DIR", victim.repo().join(".git"))
        .env(CHILD_ENV, "1")
        .output()
        .expect("启动子进程");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "子进程失败\n--- stdout ---\n{stdout}\n--- stderr ---\n{stderr}"
    );
    assert!(
        stdout.contains(CHILD_TEST),
        "子进程没跑到 {CHILD_TEST}\n--- stdout ---\n{stdout}"
    );

    assert_eq!(
        victim.git(victim.repo(), &["rev-parse", "HEAD"]),
        head_before,
        "继承的 GIT_DIR 把提交写进了别的仓库"
    );
    assert_eq!(
        victim.git(victim.repo(), &["status", "--porcelain"]),
        "",
        "别的仓库的工作树被改动了"
    );
}

/// [`sandbox_git_ignores_inherited_git_dir`] 在子进程里跑的用例：带着继承来的 `GIT_DIR`
/// 建沙箱、提交，然后确认 git 落在沙箱仓库里。直接 `cargo test -- --ignored` 跑到时什么也不做。
#[test]
#[ignore = "由 sandbox_git_ignores_inherited_git_dir 在子进程里带着 GIT_DIR 调用"]
fn sandbox_git_child_under_inherited_git_dir() {
    if std::env::var_os(CHILD_ENV).is_none() {
        return;
    }
    assert!(
        std::env::var_os("GIT_DIR").is_some(),
        "子进程应从父测试继承 GIT_DIR"
    );

    let sb = common::Sandbox::new();
    sb.commit_all("first");
    let toplevel = sb.git(sb.repo(), &["rev-parse", "--show-toplevel"]);
    assert_eq!(
        common::canonical(Path::new(toplevel.trim())),
        common::canonical(sb.repo()),
        "git 没落在沙箱仓库里"
    );
    assert_eq!(sb.git(sb.repo(), &["status", "--porcelain"]), "");
    assert_eq!(sb.git(sb.repo(), &["rev-parse", "HEAD"]).trim().len(), 40);
}
