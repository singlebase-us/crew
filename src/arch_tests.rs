//! 架构规则检查（AGENTS.md「目录归属」的三条唯一出口规则，PLAN §1）。
//!
//! 只看生产代码：每个文件在第一个 `#[cfg(test)] mod tests` 处截断，`tests.rs`、`tests/` 下的文件、
//! `testutil.rs` 和本文件整个跳过，`//` 开头的注释行不算。检查的是文本，不是名字解析：绕开写法（例如
//! `use std::fs::{self, write as w}`）查不出来，靠评审补。
//!
//! 通过 `CARGO_MANIFEST_DIR` 读源码；交叉编译到原生 Windows 运行时这个路径不存在，所以只在 unix 上跑。

use std::path::{Path, PathBuf};

/// 只有这里能出现字符串 `"CREW_HC"`（hc 程序的覆盖变量）：`src/` 下的相对路径前缀。
const HC_HOME: &str = "hc/";

/// 可以起子进程（`Command::new`）的文件；新增起进程的地方必须改这张表，评审时能看到。
const SPAWN_ALLOWED: &[&str] = &[
    "hc/invoke.rs",     // hc 命令行通道
    "hc/connect.rs",    // hc connect（原生 Windows）
    "infra/project.rs", // git
    "infra/sys.rs",     // cmd.exe
    "agent/binary.rs",  // agent --version 探测
    "launch/exec.rs",   // 前台 exec agent
    "serve/open.rs",    // 打开浏览器
];

/// 受管写入的唯一出口。
const WRITE_HOME: &str = "infra/fsutil.rs";

/// 会写盘的标准库 API（`fs::create_dir` 同时覆盖 `create_dir_all`，`fs::remove_dir` 覆盖 `remove_dir_all`）。
const WRITE_APIS: &[&str] = &[
    "fs::write",
    "fs::rename",
    "fs::remove_file",
    "fs::remove_dir",
    "fs::create_dir",
    "fs::copy",
    "File::create",
    "OpenOptions",
];

/// agent 参数名只能出现在这里。
const AGENT_HOME: &str = "agent/";

struct Source {
    /// 相对 `src/` 的路径，用 `/` 分隔。
    rel: String,
    /// 生产代码部分，已去掉注释行。
    prod: String,
}

fn src_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n != "tests") {
                collect(&path, out);
            }
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// 第一个 `#[cfg(test)]` 紧跟 `mod tests` / `pub(crate) mod tests` 之前的部分，去掉 `//` 注释行。
fn production(text: &str) -> String {
    let mut cut = text.len();
    let mut from = 0;
    while let Some(at) = text[from..].find("#[cfg(test)]") {
        let start = from + at;
        let rest = text[start + "#[cfg(test)]".len()..].trim_start();
        let rest = rest.strip_prefix("pub(crate) ").unwrap_or(rest);
        if rest.starts_with("mod tests") {
            cut = start;
            break;
        }
        from = start + 1;
    }
    text[..cut]
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn sources() -> Vec<Source> {
    let root = src_dir();
    let mut paths = Vec::new();
    collect(&root, &mut paths);
    let mut out: Vec<Source> = paths
        .into_iter()
        .filter(|p| {
            !p.file_name()
                .is_some_and(|n| n == "tests.rs" || n == "testutil.rs" || n == "arch_tests.rs")
        })
        .map(|p| {
            let rel = p
                .strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            let prod = production(&std::fs::read_to_string(&p).unwrap());
            Source { rel, prod }
        })
        .collect();
    out.sort_by(|a, b| a.rel.cmp(&b.rel));
    assert!(
        out.len() > 20,
        "src/ 下只找到 {} 个文件，路径不对",
        out.len()
    );
    out
}

/// `needle` 出现在 `allowed(rel)` 为假的文件里的每一处，格式 `文件:行: 模式`。
fn violations(sources: &[Source], needles: &[&str], allowed: impl Fn(&str) -> bool) -> Vec<String> {
    let mut found = Vec::new();
    for src in sources.iter().filter(|s| !allowed(&s.rel)) {
        for (no, line) in src.prod.lines().enumerate() {
            for needle in needles {
                if line.contains(needle) {
                    found.push(format!("src/{}:{}: {needle}", src.rel, no + 1));
                }
            }
        }
    }
    found
}

fn crew_hc_outside_hc(sources: &[Source]) -> Vec<String> {
    violations(sources, &["\"CREW_HC\""], |rel| rel.starts_with(HC_HOME))
}

fn spawn_outside_allowlist(sources: &[Source]) -> Vec<String> {
    violations(sources, &["Command::new"], |rel| {
        SPAWN_ALLOWED.contains(&rel)
    })
}

fn write_outside_fsutil(sources: &[Source]) -> Vec<String> {
    violations(sources, WRITE_APIS, |rel| rel == WRITE_HOME)
}

fn agent_args_outside_agent(sources: &[Source]) -> Vec<String> {
    let quoted: Vec<String> = crate::agent::FORBIDDEN_ARGS
        .iter()
        .map(|arg| format!("\"{arg}\""))
        .collect();
    let needles: Vec<&str> = quoted.iter().map(String::as_str).collect();
    violations(sources, &needles, |rel| rel.starts_with(AGENT_HOME))
}

// 行号是去掉注释行之后的行号，只用来缩小范围；按模式 grep 原文件定位。
#[test]
fn only_hc_module_reads_crew_hc() {
    let found = crew_hc_outside_hc(&sources());
    assert!(
        found.is_empty(),
        "{HC_HOME} 之外出现 CREW_HC：\n{}",
        found.join("\n")
    );
}

#[test]
fn only_allowlisted_files_spawn_processes() {
    let found = spawn_outside_allowlist(&sources());
    assert!(
        found.is_empty(),
        "起子进程的文件不在 arch_tests::SPAWN_ALLOWED 里（调 hc 要走 {HC_HOME}）：\n{}",
        found.join("\n")
    );
}

#[test]
fn only_fsutil_writes_files() {
    let found = write_outside_fsutil(&sources());
    assert!(
        found.is_empty(),
        "写盘要走 {WRITE_HOME}：\n{}",
        found.join("\n")
    );
}

#[test]
fn agent_arg_names_stay_in_agent() {
    let found = agent_args_outside_agent(&sources());
    assert!(
        found.is_empty(),
        "agent 参数名只能出现在 src/{AGENT_HOME}：\n{}",
        found.join("\n")
    );
}

/// 规则本身要能失败：每条规则对一份违规样本都报出来，对测试块里的同样代码不报。
#[test]
fn rules_flag_violations_in_production_code_only() {
    let sample = |rel: &str, body: &str| Source {
        rel: rel.to_owned(),
        prod: production(body),
    };
    let bad = [
        sample(
            "lint.rs",
            "fn a() { std::fs::write(p, b\"\").ok(); }\n\
             fn b() { std::env::var(\"CREW_HC\").ok(); }\n\
             fn c() { std::process::Command::new(\"hc\"); }\n\
             fn d() -> &'static str { \"--model\" }\n",
        ),
        sample(
            "memory.rs",
            "// std::fs::write 只是注释\nfn ok() {}\n#[cfg(test)]\nmod tests {\n\
             fn t() { std::fs::write(p, b\"\").unwrap(); let _ = \"--model\"; }\n}\n",
        ),
    ];
    assert_eq!(write_outside_fsutil(&bad), ["src/lint.rs:1: fs::write"]);
    assert_eq!(crew_hc_outside_hc(&bad), ["src/lint.rs:2: \"CREW_HC\""]);
    assert_eq!(
        spawn_outside_allowlist(&bad),
        ["src/lint.rs:3: Command::new"]
    );
    assert_eq!(
        agent_args_outside_agent(&bad),
        ["src/lint.rs:4: \"--model\""]
    );
}
