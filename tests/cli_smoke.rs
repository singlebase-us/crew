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
            "crew: staff ghost is not available in {} (scope = project)\nhint: run crew staff to list staff available here, or add this path to projects in profile.toml\n",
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

#[cfg(unix)]
#[test]
fn smoke_broken_pipe_exits_quietly() {
    use std::io::Read;
    use std::os::unix::process::ExitStatusExt;
    use std::process::Stdio;

    let sb = Sandbox::new();
    sb.add_staff(
        "fe-dev",
        "name = \"fe-dev\"\nagent = \"pi\"\nscope = \"global\"\n",
    );
    // 日志输出远大于管道缓冲区（64 KiB），crew 一定会阻塞在写 stdout 上，
    // 读端关闭后下一次写必然遇到 EPIPE，不依赖时序。
    let entry = format!(
        "{{\"id\":\"0001\",\"text\":\"{}\",\"project\":null,\"source\":null,\"created\":\"2026-11-22\",\"until\":null,\"pinned\":false}}",
        "字".repeat(300)
    );
    let line = format!(
        "{{\"op\":\"20261122-000000-0001\",\"ts\":\"2026-11-22T00:00:00+08:00\",\"by\":\"human\",\"action\":\"add\",\"id\":\"0001\",\"before\":null,\"after\":{entry},\"undo_of\":null}}\n"
    );
    sb.write_crew_file("staff/fe-dev/memory.log", &line.repeat(400));

    let mut child = sb
        .command()
        .args(["mem", "fe-dev", "log", "-n", "0"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("启动 crew");
    let mut stdout = child.stdout.take().unwrap();
    let mut first = [0u8; 1024];
    stdout.read_exact(&mut first).unwrap();
    drop(stdout);
    let out = child.wait_with_output().unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);

    assert_eq!(stderr, "", "broken pipe 不应输出任何错误");
    assert!(
        out.status.signal() == Some(13) || out.status.code() == Some(0),
        "应被 SIGPIPE 安静终止或正常退出，实际 {:?}",
        out.status
    );
}
