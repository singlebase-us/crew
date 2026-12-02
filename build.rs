//! 编译前检查前端产物（PLAN §2「前端构建规则」、§4.14）。
//!
//! `src/serve/` 用 `include_str!` 嵌入 `web/dist/` 下的三个文件；`dist` 不入库，所以要有人先
//! 跑 `make web`。缺文件时 rustc 只会报一句 include_str! 失败，这里改成说清缺哪个、下一步做什么。
//! 产物比源码旧时只发 `cargo:warning`：判新旧靠 mtime，复制、`git stash`、时钟不同步都可能
//! 让它误报，误报不该挡住编译。
//! 只做检查，不生成产物：`cargo build` 不跑 pnpm。

use std::fs;
use std::path::Path;
use std::time::SystemTime;

/// `.cargo/config.toml` 的 `[env]` 给每个 worktree 一个不同的值。
const WORKTREE_ENV: &str = "BUILD_WORKTREE_ROOT";

const ARTIFACTS: &[&str] = &["web/dist/index.html", "web/dist/app.js", "web/dist/app.css"];

/// 前端的输入：改动其中任何一个都可能让产物过期。
const SOURCES: &[&str] = &[
    "web/src",
    "web/index.html",
    "web/vite.config.ts",
    "package.json",
    "pnpm-lock.yaml",
    "tsconfig.json",
];

fn main() {
    let missing: Vec<&str> = ARTIFACTS
        .iter()
        .copied()
        .filter(|path| !Path::new(path).is_file())
        .collect();
    if !missing.is_empty() {
        panic!(
            "missing web artifacts: {}\n\
             the frontend source lives in web/; the build output is not committed.\n\
             hint: run `make web` first (it runs `pnpm install --frozen-lockfile && pnpm build`); \
             it needs Node ≥ 22.12 and pnpm 10, and even a Rust-only change needs it to produce web/dist/.",
            missing.join(", ")
        );
    }

    let newest_source = SOURCES
        .iter()
        .filter_map(|source| newest_mtime(Path::new(source)))
        .max_by_key(|(time, _)| *time);
    let oldest_artifact = ARTIFACTS
        .iter()
        .filter_map(|path| mtime(Path::new(path)).map(|time| (time, *path)))
        .min_by_key(|(time, _)| *time);

    if let Some((newest, newest_path)) = newest_source
        && let Some((artifact_time, artifact_path)) = oldest_artifact
        && newest > artifact_time
    {
        // `cargo:warning` 里的换行会被吞掉，提示只能写在同一行。
        println!(
            "cargo:warning=web artifacts are older than the sources: {newest_path} is newer than \
             {artifact_path}; run `make web` to regenerate web/dist/, otherwise the binary embeds the old page."
        );
    }

    for path in ARTIFACTS.iter().chain(SOURCES.iter()) {
        println!("cargo:rerun-if-changed={path}");
    }
    // 多个 worktree 共用 target 时，换了 worktree 就重编（见 .cargo/config.toml 的注释）。
    println!("cargo:rerun-if-env-changed={WORKTREE_ENV}");
    build_commit();
}

/// `CREW_BUILD_COMMIT`：`git rev-parse --short HEAD`，取不到（不在 git 仓库里、没装 git）写 `unknown`。
/// 只用于 hello / `/api/meta` 的 `build.commit` 提示（PLAN §4.31.3），不参与版本判断。
/// HEAD 与它指向的分支文件变了就重跑，免得增量编译留着旧 commit 误导排查。
fn build_commit() {
    let commit = git(&["rev-parse", "--short", "HEAD"]).unwrap_or_else(|| "unknown".to_owned());
    println!("cargo:rustc-env=CREW_BUILD_COMMIT={commit}");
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

fn mtime(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).ok()?.modified().ok()
}

/// 文件返回自己的 mtime，目录返回其中最新的一层（递归，跳过 `dist` 与 `node_modules`）。
fn newest_mtime(path: &Path) -> Option<(SystemTime, String)> {
    let meta = fs::metadata(path).ok()?;
    if meta.is_file() {
        return meta
            .modified()
            .ok()
            .map(|time| (time, path.display().to_string()));
    }
    let mut newest: Option<(SystemTime, String)> = None;
    for entry in fs::read_dir(path).ok()? {
        // 读不出来的目录项跳过就好：这里只用来提示「产物比源码旧」，漏一个不该让整次
        // 扫描变成「没有源码」而静默失去警告（N3）。
        let Ok(entry) = entry else { continue };
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name == "dist" || name == "node_modules" {
            continue;
        }
        if let Some(found) = newest_mtime(&entry.path())
            && newest.as_ref().is_none_or(|current| found.0 > current.0)
        {
            newest = Some(found);
        }
    }
    newest
}
