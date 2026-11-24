//! 编译前检查前端产物（PLAN §2「前端构建规则」、§4.14）。
//!
//! `src/serve/` 用 `include_str!` 嵌入 `web/dist/` 下的三个文件；`dist` 不入库，所以要有人先
//! 跑 `make web`。缺文件时 rustc 只会报一句 include_str! 失败，这里改成说清缺哪个、下一步做什么。
//! 只做检查，不生成产物：`cargo build` 不跑 pnpm。

use std::path::Path;

const ARTIFACTS: &[&str] = &["web/dist/index.html", "web/dist/app.js", "web/dist/app.css"];

fn main() {
    let missing: Vec<&str> = ARTIFACTS
        .iter()
        .copied()
        .filter(|path| !Path::new(path).is_file())
        .collect();
    if !missing.is_empty() {
        panic!(
            "缺少前端产物：{}\n\
             前端源码在 web/ 下，构建产物不入库。\n\
             提示：先跑 `make web`（等价于 `pnpm install --frozen-lockfile && pnpm build`），\
             需要 Node 24 与 pnpm 10；只改了 Rust 也要它来生成 web/dist/。",
            missing.join("、")
        );
    }
    for path in ARTIFACTS {
        println!("cargo:rerun-if-changed={path}");
    }
    println!("cargo:rerun-if-changed=web/src");
    println!("cargo:rerun-if-changed=web/index.html");
}
