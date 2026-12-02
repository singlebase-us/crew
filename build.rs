//! 构建信息：git commit（PLAN §4.31.3），以及共用 target 时的换 worktree 重编。
//!
//! 2026-12-03 起网页打进 crew app（PLAN §4.31），主 crate 不再嵌入 `web/dist/`，`cargo build`
//! 不需要 Node / pnpm；`arch_tests::main_crate_embeds_no_web_assets` 守住这一点。

/// `.cargo/config.toml` 的 `[env]` 给每个 worktree 一个不同的值。
const WORKTREE_ENV: &str = "BUILD_WORKTREE_ROOT";

fn main() {
    // 多个 worktree 共用 target 时，换了 worktree 就重编（见 .cargo/config.toml 的注释）。
    println!("cargo:rerun-if-env-changed={WORKTREE_ENV}");
    build_commit();
}

/// `BUILD_GIT_COMMIT`：`git rev-parse --short HEAD`，取不到（不在 git 仓库里、没装 git）写 `unknown`。
/// 只用于 hello / `/api/meta` 的 `build.commit` 提示（PLAN §4.31.3），不参与版本判断。
/// HEAD 与它指向的分支文件变了就重跑，免得增量编译留着旧 commit 误导排查。
fn build_commit() {
    let commit = git(&["rev-parse", "--short", "HEAD"]).unwrap_or_else(|| "unknown".to_owned());
    println!("cargo:rustc-env=BUILD_GIT_COMMIT={commit}");
    let mut watched = vec![git(&["rev-parse", "--git-path", "HEAD"])];
    if let Some(branch) = git(&["symbolic-ref", "-q", "HEAD"]) {
        watched.push(git(&["rev-parse", "--git-path", &branch]));
        watched.push(git(&["rev-parse", "--git-path", "packed-refs"]));
    }
    for path in watched.into_iter().flatten() {
        println!("cargo:rerun-if-changed={path}");
    }
}

fn git(args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("git").args(args).output().ok()?;
    let text = String::from_utf8(out.stdout).ok()?;
    let text = text.trim();
    (out.status.success() && !text.is_empty()).then(|| text.to_owned())
}
