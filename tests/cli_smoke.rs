//! 二进制的最小冒烟测试：参数解析、退出码映射、错误输出格式。

mod common;

use common::Sandbox;

#[test]
fn smoke_version_prints_name() {
    let out = Sandbox::new().run(&["--version"]);
    out.assert_code(0);
    assert_eq!(out.stdout, format!("crew {}\n", env!("CARGO_PKG_VERSION")));
    assert_eq!(out.stderr, "");
}

#[test]
fn smoke_unknown_subcommand_exits_2() {
    let out = Sandbox::new().run(&["no-such-command"]);
    out.assert_code(2);
    assert_eq!(out.stdout, "");
    assert!(out.stderr.contains("no-such-command"), "{}", out.stderr);
}

#[test]
fn smoke_library_error_exits_1_with_hint() {
    let sb = Sandbox::new();
    let out = sb.run(&["staff", "ghost"]);
    out.assert_refused_with_hint();
    assert_eq!(out.stdout, "");
    assert_eq!(
        out.stderr,
        format!(
            "crew: 员工 ghost 在 {} 不可用\n提示：用 crew staff 查看本目录可用的员工，或在 profile.toml 的 projects 里加上这个路径\n",
            sb.repo().display()
        )
    );
}

#[test]
fn smoke_empty_home_lists_nothing() {
    let out = Sandbox::new().run(&["staff"]);
    out.assert_code(0);
    assert_eq!(out.stdout, "");
}

#[test]
fn smoke_sandbox_worktree_helpers_work() {
    let sb = Sandbox::new();
    sb.add_staff(
        "fe-dev",
        "name = \"fe-dev\"\nagent = \"pi\"\nscope = \"global\"\n",
    );
    sb.commit_all("init");
    let wt = sb.add_worktree("feat-x");
    let out = sb.run_in(&wt, &["staff"]);
    out.assert_code(0);
    assert_eq!(out.stdout, "fe-dev\t\tpi\tglobal\t0\n");
}
