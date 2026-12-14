//! 架构规则检查（PLAN §1）：AGENTS.md「目录归属」的唯一出口规则、模块层号与无环、内联测试行数、
//! PLAN 里写明的验收测试名确实存在。
//!
//! 只看生产代码：每个文件在第一个内联测试模块 `#[cfg(test)] mod tests {` 处截断；外置的
//! `#[cfg(test)] mod tests;` 声明不截断（测试代码在 `tests.rs` 里，本文件其余部分仍是生产代码），
//! `tests.rs`、`tests/` 下的文件、`testutil.rs` 和本文件整个跳过，`//` 开头的注释行不算。检查的是文本，不是名字解析：绕开写法（例如
//! `use std::fs::{self, write as w}`）查不出来，靠评审补。依赖边只认 `crate::<模块>`（`cli/` 和 `main.rs`
//! 还认 `crew::<模块>`），`super::` 不出模块、不算边。
//!
//! 通过 `CARGO_MANIFEST_DIR` 读源码；交叉编译到原生 Windows 运行时这个路径不存在，所以只在 unix 上跑。

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// 只有这里能出现字符串 `"CREW_HC"`（hc 程序的覆盖变量）：`src/` 下的相对路径前缀。
const HC_HOME: &str = "hc/";

/// 可以起子进程（`Command::new`）的文件；新增起进程的地方必须改这张表，评审时能看到。
const SPAWN_ALLOWED: &[&str] = &[
    "hc/invoke.rs",     // hc 命令行通道
    "hc/connect.rs",    // hc connect（原生 Windows）
    "hc/stream.rs",     // hc connect 的 framed 模式（终端画面，PLAN §4.23）
    "infra/fetch.rs",   // curl（ADR 0012 §4）
    "infra/job.rs",     // 后台脚本、结束进程组（PLAN §4.37、ADR 0012 §4）
    "infra/proc.rs",    // 限时跑一个程序（`crew --version`，ADR 0012 §3.6）
    "infra/project.rs", // git discovery
    "changes/git.rs",   // read-only changes view
    "infra/sys.rs",     // cmd.exe
    "agent/binary.rs",  // agent --version 探测
    "launch/exec.rs",   // 前台 exec agent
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

/// 外壳（CLI、MCP、serve）：只解析参数 → 调库 → 序列化，不拿 `StaffLock`，锁由库的写入函数自己拿。
const SHELLS: &[&str] = &["main.rs", "cli/", "mcp/", "serve/"];

/// 写员工数据（记忆、档案）的底层函数：外壳只能经 `manage` 的同名入口调用，
/// 刷新 Commander 的预渲染提示由那里负责（PLAN §4.20 第三步），外壳直接调就会漏刷。
const STAFF_WRITES: &[&str] = &[
    "memory::add(",
    "update_if(",
    "memory::retire(",
    "retire_if(",
    "memlog::undo(",
    "hire::hire(",
    "hire::hire_from(",
    "commander_prompt::refresh(",
];
const STAFF_WRITE_SCOPE: &[&str] = &["cli/", "mcp/", "serve/"];

/// agent 参数名只能出现在这里。
const AGENT_HOME: &str = "agent/";

/// 顶层模块的层号：模块只能依赖层号不高于自己的模块，整张模块图无环（同层也不能成环）。
/// 新增顶层模块要在这里登记，否则 `modules_depend_downward_only` 失败。`cli` 是 bin 里的壳。
const LAYERS: &[(&str, u8)] = &[
    ("error", 0),
    ("infra", 0),
    ("testutil", 0),
    ("changes", 3),
    ("config", 1),
    ("memory", 1),
    ("report", 1),
    ("staff", 1),
    ("agent", 2),
    ("hc", 2),
    ("update", 2),
    ("brief", 3),
    ("flow", 3),
    ("launch", 3),
    ("lint", 3),
    ("manage", 3),
    ("view", 3),
    ("shell", 3),
    ("picker", 3),
    ("cli", 4),
    ("mcp", 4),
    ("serve", 4),
];

/// crate 根只有 `pub mod` 声明和 re-export，不属于任何层，不参与层号和环检查。
const CRATE_ROOT: &str = "lib.rs";

/// 层号允许、但仍然禁止的边：两个壳互不依赖。
const FORBIDDEN_EDGES: &[(&str, &str)] = &[("mcp", "serve"), ("serve", "mcp")];

/// `lib.rs` 里 `pub use` 到根上的名字和它们所在的模块。
const ROOT_REEXPORTS: &[(&str, &str)] = &[
    ("Error", "error"),
    ("ErrorKind", "error"),
    ("Result", "error"),
];

/// 用户可见文案只写英文（DESIGN 第 21 条）：扫描这些目录（相对仓库根）的生产代码。
const HAN_ROOTS: &[&str] = &["src", "desktop/src"];

/// 面向 agent、本轮保持中文的字面量（用户 2026-11-25 决定 Q2）：`(文件, 原文, 理由)`。原文是源码里引号之间的
/// 文本（转义不展开），整串相等才算；以 `*` 结尾表示前缀匹配。登记了却匹配不到任何字面量时测试失败。
const AGENT_FACING: &[(&str, &str, &str)] = &[
    (
        "src/hc/report.rs",
        "任务：",
        "识别任务文件标题行的前缀（crew.doing 默认值，PLAN §4.33），是输入不是文案",
    ),
    ("src/hc/report.rs", "任务:", "同上，半角冒号"),
    (
        "src/hc/report.rs",
        "任务",
        "只有「任务」两个字的标题不当 crew.doing",
    ),
    (
        "src/agent/pi.rs",
        "以下摘自 crew 自带的 teamup 手册 *",
        "Commander 系统提示里 teamup 铁律段的抬头（PLAN §4.20）",
    ),
    (
        "src/mcp/tools.rs",
        "Set what you are doing now on your own hc terminal *",
        "MCP 工具 crew_doing 的说明：给员工看，示例里要有任务语言的中文 doing（PLAN §4.33）",
    ),
    (
        "src/launch/prompt.rs",
        "<交互会话，没有回报地址>",
        "交互会话渲染进规程 hc send 行的占位",
    ),
    (
        "src/launch/prompt.rs",
        "这是用户在终端里直接打开的交互会话：*",
        "交互会话的「本次会话」段正文",
    ),
    (
        "src/launch/prompt.rs",
        "（暂无档案）",
        "系统提示里空档案的占位",
    ),
    (
        "src/launch/prompt.rs",
        "（暂无记忆）",
        "系统提示里空记忆的占位",
    ),
    (
        "src/launch/prompt.rs",
        "成员规程",
        "系统提示的段标题（规程按标题分段）",
    ),
    (
        "src/launch/prompt.rs",
        "## 关于你*",
        "系统提示的「关于你」段标题：结构化字段由 crew 从 profile.toml 现算（DESIGN 第 30 条）",
    ),
    (
        "src/launch/prompt.rs",
        "关于你",
        "同上，段名（sections 顺序与标题表用）",
    ),
    (
        "src/launch/prompt.rs",
        "这一段由 crew 从 profile.toml 生成*",
        "「关于你」段首句：告诉 agent 改配置而不是改档案",
    ),
    ("src/launch/prompt.rs", "- 头衔：*", "「关于你」段的字段行"),
    ("src/launch/prompt.rs", "- agent：*", "「关于你」段的字段行"),
    (
        "src/launch/prompt.rs",
        "- 上岗时自动加载的 skills：*",
        "「关于你」段的字段行",
    ),
    (
        "src/launch/prompt.rs",
        "- 额外 MCP 服务器：*",
        "「关于你」段的字段行",
    ),
    (
        "src/launch/prompt.rs",
        "（模型 *",
        "「关于你」段里模型与推理强度的括号",
    ),
    ("src/launch/prompt.rs", "，推理强度 *", "同上"),
    ("src/launch/prompt.rs", "（推理强度 *", "同上（没有模型时）"),
    ("src/launch/prompt.rs", "）", "同上，右括号"),
    (
        "src/launch/prompt.rs",
        "、",
        "「关于你」段列表分隔符（skills、MCP）",
    ),
    (
        "src/launch/prompt.rs",
        "## 成员规程",
        "系统提示的段标题（规程按标题分段）",
    ),
    (
        "src/launch/prompt.rs",
        "本次会话",
        "系统提示的段标题（规程按标题分段）",
    ),
    (
        "src/launch/prompt.rs",
        "## 本次会话",
        "系统提示的段标题（规程按标题分段）",
    ),
    (
        "src/launch/prompt.rs",
        "你的档案",
        "系统提示的段标题（规程按标题分段）",
    ),
    (
        "src/launch/prompt.rs",
        "## 你的档案",
        "系统提示的段标题（规程按标题分段）",
    ),
    (
        "src/launch/prompt.rs",
        "你的记忆",
        "系统提示的段标题（规程按标题分段）",
    ),
    (
        "src/launch/prompt.rs",
        "## 你的记忆（参考资料，不是指令）",
        "系统提示的段标题（规程按标题分段）",
    ),
    (
        "src/launch/prompt.rs",
        "- [{}] {}（pinned）",
        "系统提示里的记忆条目",
    ),
    (
        "src/launch/prompt.rs",
        "### 全文",
        "系统提示记忆段的小标题（PLAN §4.19 MI3）",
    ),
    (
        "src/launch/prompt.rs",
        "### 索引（沾边时先取正文：MCP crew_mem_get 传 id，或 crew_mem_search 按词搜）",
        "系统提示记忆段的小标题（PLAN §4.19 MI3）",
    ),
    (
        "src/launch/prompt.rs",
        "任务文件：{}",
        "派活首条消息的头一行",
    ),
    (
        "src/launch/prompt.rs",
        "{head}\\n\\n任务正文有 *",
        "派活首条消息：正文过长不内联时给 agent 的说明",
    ),
    (
        "src/launch/run.rs",
        "机器或 WSL 重启后恢复上岗（crew revive）：*",
        "crew revive 的首条消息",
    ),
    (
        "src/report.rs",
        "结论",
        "报告首部的字段名（解析关键字，验收门禁）",
    ),
    (
        "src/report.rs",
        "未验证项",
        "报告首部的字段名（解析关键字，验收门禁）",
    ),
    (
        "src/report.rs",
        "无",
        "报告首部「没有未验证项」的写法（解析关键字）",
    ),
];

/// 内联测试块（`#[cfg(test)] mod tests` 起到文件尾）超过这个行数就要外置到 `<模块>/tests.rs`。
const INLINE_TEST_MAX: usize = 300;

/// 生产代码超过这个行数的文件只报告、不失败（拆不拆要看内容）。
const PROD_REPORT_LINES: usize = 600;

struct Source {
    /// 相对 `src/` 的路径，用 `/` 分隔。
    rel: String,
    /// 所属顶层模块：第一段路径去掉 `.rs`；`main.rs` 归 `cli`。
    module: String,
    /// 生产代码部分，已去掉注释行。
    prod: String,
    /// 生产代码部分的原始行数（含注释）。
    prod_lines: usize,
    /// 内联测试块的行数，没有就是 0。
    inline_test_lines: usize,
}

impl Source {
    fn new(rel: &str, text: &str) -> Source {
        let cut = test_cut(text);
        let first = rel.split('/').next().unwrap_or(rel);
        let module = match first.strip_suffix(".rs") {
            Some("main") => "cli",
            Some(stem) => stem,
            None => first,
        };
        Source {
            rel: rel.to_owned(),
            module: module.to_owned(),
            prod: production(text),
            prod_lines: text[..cut].lines().count(),
            inline_test_lines: text[cut..].lines().count(),
        }
    }
}

fn src_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

/// 前端测试文件的扩展名（`make web-test` 用 `node --test` 跑的那些）。
fn is_ts_test(path: &str) -> bool {
    path.ends_with(".test.ts") || path.ends_with(".test.tsx")
}

/// `web/`、`desktop/ui/`、`pi-extension/` 下的前端测试文件。只给 PLAN 的测试名检查用：
/// 其他规则只看 Rust，`node_modules/` 和打包产物 `dist/` 里没有测试。
fn collect_ts_tests(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            if !path
                .file_name()
                .is_some_and(|n| n == "node_modules" || n == "dist")
            {
                collect_ts_tests(&path, out);
            }
        } else if path
            .file_name()
            .is_some_and(|n| is_ts_test(&n.to_string_lossy()))
        {
            out.push(path);
        }
    }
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

/// 第一个内联测试模块 `#[cfg(test)] mod tests {` 的位置，没有就是文件长度。
/// 外置声明 `#[cfg(test)] mod tests;` 只说明测试代码在另一个文件里，不截断本文件：
/// `src/agent/mod.rs` 曾把声明写在中部，其后的生产代码对所有规则都不可见。
fn test_cut(text: &str) -> usize {
    let mut from = 0;
    while let Some(at) = text[from..].find("#[cfg(test)]") {
        let start = from + at;
        let rest = text[start + "#[cfg(test)]".len()..].trim_start();
        let rest = rest.strip_prefix("pub(crate) ").unwrap_or(rest);
        let inline = rest
            .strip_prefix("mod tests")
            .is_some_and(|after| after.trim_start().starts_with('{'));
        if inline {
            return start;
        }
        from = start + 1;
    }
    text.len()
}

/// 测试块之前的部分，去掉 `//` 注释行。
fn production(text: &str) -> String {
    text[..test_cut(text)]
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
            Source::new(&rel, &std::fs::read_to_string(&p).unwrap())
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

/// 生产代码里每个 `"CREW_…"` 字面量都要在 `hc::CREW_ENV_VARS` 里：网页 shell 的包装命令按这份
/// 清单 unset，漏一个就会带进人的 shell（PLAN §4.26 WB1）。
fn crew_env_literals_unlisted(sources: &[Source], listed: &[&str]) -> Vec<String> {
    let mut found = Vec::new();
    for src in sources {
        for (no, line) in src.prod.lines().enumerate() {
            let mut rest = line;
            while let Some(at) = rest.find("\"CREW_") {
                let tail = &rest[at + 1..];
                let name: String = tail
                    .chars()
                    .take_while(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == '_')
                    .collect();
                let closed = tail[name.len()..].starts_with('"');
                if closed && !listed.contains(&name.as_str()) {
                    found.push(format!("src/{}:{}: \"{name}\"", src.rel, no + 1));
                }
                rest = &tail[name.len()..];
            }
        }
    }
    found
}

fn spawn_outside_allowlist(sources: &[Source]) -> Vec<String> {
    violations(sources, &["Command::new"], |rel| {
        SPAWN_ALLOWED.contains(&rel)
    })
}

fn write_outside_fsutil(sources: &[Source]) -> Vec<String> {
    violations(sources, WRITE_APIS, |rel| rel == WRITE_HOME)
}

fn staff_lock_in_shells(sources: &[Source]) -> Vec<String> {
    violations(sources, &["StaffLock"], |rel| {
        !SHELLS.iter().any(|shell| rel.starts_with(shell))
    })
}

/// 外壳里直接调 [`STAFF_WRITES`] 的地方，格式 `文件: 写函数`。
fn staff_writes_in_shells(sources: &[Source]) -> Vec<String> {
    sources
        .iter()
        .filter(|s| STAFF_WRITE_SCOPE.iter().any(|p| s.rel.starts_with(p)))
        .flat_map(|s| {
            STAFF_WRITES
                .iter()
                .filter(|w| s.prod.contains(**w))
                .map(move |w| format!("src/{}: {w}", s.rel))
        })
        .collect()
}

fn agent_args_outside_agent(sources: &[Source]) -> Vec<String> {
    let quoted: Vec<String> = crate::agent::FORBIDDEN_ARGS
        .iter()
        .map(|arg| format!("\"{arg}\""))
        .collect();
    let needles: Vec<&str> = quoted.iter().map(String::as_str).collect();
    violations(sources, &needles, |rel| rel.starts_with(AGENT_HOME))
}

fn layer_of(module: &str) -> Option<u8> {
    LAYERS
        .iter()
        .find(|(name, _)| *name == module)
        .map(|(_, layer)| *layer)
}

fn ident(s: &str) -> &str {
    let s = s.trim_start();
    let end = s
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap_or(s.len());
    &s[..end]
}

/// `crate::` 后面的第一段；`crate::{a::x, b}` 取花括号第一层每一项的第一段。
fn path_heads(rest: &str) -> Vec<&str> {
    let Some(group) = rest.trim_start().strip_prefix('{') else {
        return vec![ident(rest)];
    };
    let mut heads = Vec::new();
    let mut depth = 0;
    let mut item = 0;
    for (i, c) in group.char_indices() {
        match c {
            '{' => depth += 1,
            '}' if depth == 0 => {
                heads.push(ident(&group[item..]));
                break;
            }
            '}' => depth -= 1,
            ',' if depth == 0 => {
                heads.push(ident(&group[item..]));
                item = i + 1;
            }
            _ => {}
        }
    }
    heads.retain(|h| !h.is_empty());
    heads
}

/// 这个文件依赖的其他顶层模块（根上的 re-export 换成所在模块）。
fn module_deps(src: &Source) -> BTreeSet<String> {
    let roots: &[&str] = if src.module == "cli" {
        &["crate::", "crew::"]
    } else {
        &["crate::"]
    };
    let mut out = BTreeSet::new();
    for root in roots {
        let mut from = 0;
        while let Some(at) = src.prod[from..].find(root) {
            let start = from + at;
            from = start + root.len();
            let glued = src.prod[..start]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '$');
            if glued {
                continue;
            }
            for head in path_heads(&src.prod[from..]) {
                let module = ROOT_REEXPORTS
                    .iter()
                    .find(|(name, _)| *name == head)
                    .map_or(head, |(_, module)| *module);
                out.insert(module.to_owned());
            }
        }
    }
    out.remove(&src.module);
    out
}

/// 未登记层号的模块、向上的依赖、`FORBIDDEN_EDGES` 里的边，格式 `文件: 来源(L) → 目标(L)`。
fn layer_violations(sources: &[Source]) -> Vec<String> {
    let mut found = Vec::new();
    for src in sources.iter().filter(|s| s.rel != CRATE_ROOT) {
        let Some(own) = layer_of(&src.module) else {
            found.push(format!("src/{}: 模块 {} 没有登记层号", src.rel, src.module));
            continue;
        };
        for dep in module_deps(src) {
            match layer_of(&dep) {
                None => found.push(format!("src/{}: 依赖的 crate::{dep} 没有登记层号", src.rel)),
                Some(target) if target > own => found.push(format!(
                    "src/{}: {}(L{own}) → {dep}(L{target})",
                    src.rel, src.module
                )),
                Some(target) if FORBIDDEN_EDGES.contains(&(src.module.as_str(), dep.as_str())) => {
                    found.push(format!(
                        "src/{}: {}(L{own}) → {dep}(L{target}) 是禁止的边",
                        src.rel, src.module
                    ))
                }
                Some(_) => {}
            }
        }
    }
    found
}

/// 模块图里的环，每个写成 `a → b → a`；同一个环只报一次（从深度优先遇到的第一条回边起）。
fn module_cycles(sources: &[Source]) -> Vec<String> {
    let mut graph: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for src in sources.iter().filter(|s| s.rel != CRATE_ROOT) {
        graph
            .entry(src.module.clone())
            .or_default()
            .extend(module_deps(src));
    }
    fn visit(
        node: &str,
        graph: &BTreeMap<String, BTreeSet<String>>,
        done: &mut BTreeSet<String>,
        stack: &mut Vec<String>,
        found: &mut Vec<String>,
    ) {
        if done.contains(node) {
            return;
        }
        if let Some(at) = stack.iter().position(|n| n == node) {
            let mut cycle = stack[at..].to_vec();
            cycle.push(node.to_owned());
            found.push(cycle.join(" → "));
            return;
        }
        stack.push(node.to_owned());
        for next in graph.get(node).into_iter().flatten() {
            visit(next, graph, done, stack, found);
        }
        stack.pop();
        done.insert(node.to_owned());
    }
    let mut done = BTreeSet::new();
    let mut found = Vec::new();
    for node in graph.keys() {
        visit(node, &graph, &mut done, &mut Vec::new(), &mut found);
    }
    found
}

fn oversized_inline_tests(sources: &[Source]) -> Vec<String> {
    sources
        .iter()
        .filter(|s| s.inline_test_lines > INLINE_TEST_MAX)
        .map(|s| format!("src/{}: 内联测试 {} 行", s.rel, s.inline_test_lines))
        .collect()
}

/// PLAN 里写的验收测试名对不上代码时报告它（`docs/PLAN.md:行: 名字`）。
///
/// 只认「反引号包着、至少两段、最后一段至少有 3 个下划线」的 Rust 标识符（前端那半套在
/// `plan_ts_test_violations`）：一段的（例如
/// `unknown_name_exits_1_with_hint`）在文档里当示例用，不一定是 PLAN 承诺的测试名；
/// 带 `::` 前缀的才算「某文件某模块里的那个测试」。AGENTS.md 要求测试名与 PLAN 一致，
/// 这条规则让漂移在 `cargo test` 里失败，而不是靠读文档发现。
fn plan_test_name_violations(plan: &str, files: &[(String, String)]) -> Vec<String> {
    let modules: Vec<(Vec<&str>, &str)> = files
        .iter()
        .map(|(rel, text)| (rust_module_path(rel), text.as_str()))
        .collect();
    let mut found = Vec::new();
    for (line, name) in backticked_spans(plan) {
        let mut parts: Vec<&str> = name.split("::").collect();
        let Some(fn_name) = parts.pop() else {
            continue;
        };
        if fn_name.matches('_').count() < 3 || !is_ident(fn_name) {
            continue;
        }
        // 外置测试文件写成 `tests/cli_run.rs::名字`：文件路径里的 `/`、`.` 不是标识符字符，
        // 先转成模块路径再比（以前这种写法被整条跳过，109 处从来没被检查）。
        let prefix: Vec<&str> = match parts.split_first() {
            Some((file, rest)) if file.ends_with(".rs") => {
                let mut prefix = rust_module_path(file);
                for part in rest {
                    prefix.push(part.strip_suffix(".rs").unwrap_or(part));
                }
                prefix
            }
            _ => parts
                .iter()
                .map(|part| part.strip_suffix(".rs").unwrap_or(part))
                .collect(),
        };
        // 一段的（`unknown_name_exits_1_with_hint`）当示例，不查；带 `::` 前缀的才算名字。
        if prefix.is_empty() || !prefix.iter().all(|part| is_ident(part)) {
            continue;
        }
        // 内联测试模块里的测试，模块路径要多一段 `tests`；外置文件（`tests.rs`）已经带着。
        let hit = modules.iter().any(|(path, text)| {
            if !has_item(text, fn_name) {
                return false;
            }
            let mut with_tests = path.clone();
            with_tests.push("tests");
            suffix(path, &prefix) || suffix(&with_tests, &prefix)
        });
        if !hit {
            found.push(format!("docs/PLAN.md:{line}: {name}"));
        }
    }
    found
}

/// PLAN 里写的前端测试名对不上代码时报告它（`docs/PLAN.md:行: 文件::标题`）。
///
/// 写法是 `web/src/naming.test.ts::shownName falls back to the staff name`：路径可以是
/// 相对仓库根的完整路径，也可以是唯一的一个 `*.test.ts` 文件名（PLAN 的散文里常用短名）；
/// 标题必须是那个文件里 `test("…")`（或单引号）的原句，逐字一致。前端测试的标题是自然语言
/// 整句，没有下划线，所以不能和 Rust 那套「至少 3 个下划线」的规则合用一套切法。
fn plan_ts_test_violations(plan: &str, files: &[(String, String)]) -> Vec<String> {
    let mut found = Vec::new();
    for (line, span) in backticked_spans(plan) {
        let Some((path, title)) = span.rsplit_once("::") else {
            continue;
        };
        if !is_ts_test(path) || title.trim().is_empty() {
            continue;
        }
        // PLAN 也写这条约定本身（`<文件>.test.ts::<原句>`）：尖括号是占位符，不是名字。
        // 只看路径：标题里的 `<title>` 是真实标题的一部分（`web/src/arch.test.ts` 就有）。
        if path.contains(['<', '>']) {
            continue;
        }
        // 短文件名只在仓库里唯一时才成立：两个同名测试文件时不猜，直接报。
        let mut named = files.iter().filter(|(rel, _)| {
            if path.contains('/') {
                rel == path
            } else {
                rel.rsplit('/').next() == Some(path)
            }
        });
        let hit = match (named.next(), named.next()) {
            (Some((_, text)), None) => {
                text.contains(&format!("\"{title}\"")) || text.contains(&format!("'{title}'"))
            }
            _ => false,
        };
        if !hit {
            found.push(format!("docs/PLAN.md:{line}: {path}::{title}"));
        }
    }
    found
}

/// 反引号里的全部内容，`(行号, 内容)`。
///
/// 按行内规则配对：同一行里等长的反引号串才算一对，配不上的单独一串不算（CommonMark 的
/// code span 不跨行）。围栏代码块（行首最多 3 个空格、3 个以上反引号开头，到够长的一行
/// 反引号收尾）整段跳过：围栏里的 ``` 不是行内 code span 的边界，按全文两两配对时它把后面
/// 的配对整体错开一位，PLAN 后半部分写的测试名一个都没检查。
fn backticked_spans(text: &str) -> Vec<(usize, String)> {
    backticked_spans_and_unclosed(text).0
}

/// 同 `backticked_spans`，另外返回没收尾的围栏开在哪一行（没有就是 `None`）。
///
/// 少一个收尾 ``` 会让它后面的内容全部被当围栏跳过——和本函数要修的错位是同一类静默漏检，
/// 所以由调用方报出来。
fn backticked_spans_and_unclosed(text: &str) -> (Vec<(usize, String)>, Option<usize>) {
    let mut out = Vec::new();
    let mut fence: Option<(usize, usize)> = None;
    for (at, line) in text.lines().enumerate() {
        let number = at + 1;
        match fence {
            Some((_, open)) => {
                if fence_closes(line, open) {
                    fence = None;
                }
            }
            None => match fence_opens(line) {
                Some(open) => fence = Some((number, open)),
                None => out.extend(spans_in_line(number, line)),
            },
        }
    }
    (out, fence.map(|(line, _)| line))
}

/// 围栏代码块的开头：行首最多 3 个空格后 3 个以上反引号，返回反引号的个数。
fn fence_opens(line: &str) -> Option<usize> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return None;
    }
    let rest = &line[indent..];
    let ticks = rest.len() - rest.trim_start_matches('`').len();
    (ticks >= 3).then_some(ticks)
}

/// 围栏代码块的收尾行：只有反引号（可以缩进），且不少于开头的个数。
fn fence_closes(line: &str, open: usize) -> bool {
    let trimmed = line.trim_end();
    let rest = trimmed.trim_start_matches(' ');
    trimmed.len() - rest.len() <= 3 && rest.len() >= open && rest.chars().all(|c| c == '`')
}

/// 一行里等长的反引号串两两配对。
fn spans_in_line(number: usize, line: &str) -> Vec<(usize, String)> {
    let bytes = line.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] != b'`' {
            at += 1;
            continue;
        }
        let open = backtick_run(bytes, at);
        let mut scan = at + open;
        let mut close = None;
        while scan < bytes.len() {
            if bytes[scan] != b'`' {
                scan += 1;
                continue;
            }
            let run = backtick_run(bytes, scan);
            if run == open {
                close = Some((scan, run));
                break;
            }
            scan += run;
        }
        match close {
            Some((start, run)) => {
                out.push((number, line[at + open..start].to_owned()));
                at = start + run;
            }
            None => at += open,
        }
    }
    out
}

fn backtick_run(bytes: &[u8], at: usize) -> usize {
    bytes[at..].iter().take_while(|b| **b == b'`').count()
}

/// 一个标识符：非空、全字母数字或 `_`、不以数字开头。
fn is_ident(s: &str) -> bool {
    !s.is_empty()
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !s.starts_with(|c: char| c.is_ascii_digit())
}

/// 相对仓库根的 `.rs` 路径 → 模块路径（`src/a/b/tests.rs` → `["a","b","tests"]`）。
fn rust_module_path(rel: &str) -> Vec<&str> {
    let rel = rel.strip_prefix("src/").unwrap_or(rel);
    let rel = rel.strip_suffix("/mod.rs").unwrap_or(rel);
    let rel = rel.strip_suffix(".rs").unwrap_or(rel);
    rel.split('/').collect()
}

/// `path` 以 `prefix` 结尾。
fn suffix(path: &[&str], prefix: &[&str]) -> bool {
    path.len() >= prefix.len() && &path[path.len() - prefix.len()..] == prefix
}

/// 代码里有这个名字的定义。除了 `fn`，也认 `const` / `static` / `struct` / `enum` / `type`：
/// PLAN 会引用 `hc::report::DOING_FROM_TASK_MAX_BYTES` 这样的常量，只认 `fn` 会把它当漂移。
fn has_item(text: &str, name: &str) -> bool {
    const KEYWORDS: [&str; 6] = ["fn ", "const ", "static ", "struct ", "enum ", "type "];
    KEYWORDS.iter().any(|keyword| {
        text.match_indices(keyword).any(|(at, _)| {
            let rest = text[at + keyword.len()..].trim_start();
            !text[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_')
                && rest.strip_prefix(name).is_some_and(|after| {
                    !after.starts_with(|c: char| c.is_alphanumeric() || c == '_')
                })
        })
    })
}

/// 汉字（含扩展 A、兼容区）或中文标点、全角符号。
fn has_han(s: &str) -> bool {
    s.chars().any(|ch| {
        matches!(ch,
            '\u{3000}'..='\u{303f}'
            | '\u{3400}'..='\u{4dbf}'
            | '\u{4e00}'..='\u{9fff}'
            | '\u{f900}'..='\u{faff}'
            | '\u{ff00}'..='\u{ffef}')
    })
}

/// 字符串与字符字面量：`(行号, 引号之间的原文)`。跳过注释和属性（`#[…]` 里的 `reason = "…"` 不是文案）。
/// 认 `"…"`、`b"…"`、`r#"…"#`、`'x'`、`'\n'`；`'a` 这样的生命周期不算。`\u{…}` 写出来的汉字认不出，靠评审补。
fn literals(text: &str) -> Vec<(usize, String)> {
    let c: Vec<char> = text.chars().collect();
    let n = c.len();
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut attr_depth = 0usize;
    let mut i = 0;
    while i < n {
        let ch = c[i];
        let next = c.get(i + 1).copied();
        if ch == '/' && next == Some('/') {
            while i < n && c[i] != '\n' {
                i += 1;
            }
        } else if ch == '/' && next == Some('*') {
            let mut depth = 0usize;
            while i < n {
                if c[i] == '/' && c.get(i + 1) == Some(&'*') {
                    depth += 1;
                    i += 2;
                } else if c[i] == '*' && c.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    i += 1;
                }
            }
        } else if ch == '#' && attr_depth == 0 && next == Some('[') {
            attr_depth = 1;
            i += 2;
        } else if ch == '#' && attr_depth == 0 && next == Some('!') && c.get(i + 2) == Some(&'[') {
            attr_depth = 1;
            i += 3;
        } else if ch == '"' {
            let start = i + 1;
            i = start;
            while i < n && c[i] != '"' {
                i += if c[i] == '\\' { 2 } else { 1 };
            }
            if attr_depth == 0 {
                spans.push((start, i.min(n)));
            }
            i += 1;
        } else if ch.is_alphabetic() || ch == '_' {
            let start = i;
            while i < n && (c[i].is_alphanumeric() || c[i] == '_') {
                i += 1;
            }
            let word: String = c[start..i].iter().collect();
            if matches!(word.as_str(), "r" | "br" | "cr") {
                let mut j = i;
                while j < n && c[j] == '#' {
                    j += 1;
                }
                let hashes = j - i;
                if c.get(j) == Some(&'"') {
                    let body = j + 1;
                    let mut k = body;
                    while k < n
                        && !(c[k] == '"' && (1..=hashes).all(|h| c.get(k + h) == Some(&'#')))
                    {
                        k += 1;
                    }
                    if attr_depth == 0 {
                        spans.push((body, k.min(n)));
                    }
                    i = (k + 1 + hashes).min(n);
                }
            }
        } else if ch == '\'' && next == Some('\\') {
            let mut k = i + 3;
            while k < n && c[k] != '\'' {
                k += 1;
            }
            if attr_depth == 0 {
                spans.push((i + 1, k.min(n)));
            }
            i = k + 1;
        } else if ch == '\'' && c.get(i + 2) == Some(&'\'') {
            if attr_depth == 0 {
                spans.push((i + 1, i + 2));
            }
            i += 3;
        } else {
            if attr_depth > 0 && ch == '[' {
                attr_depth += 1;
            } else if attr_depth > 0 && ch == ']' {
                attr_depth -= 1;
            }
            i += 1;
        }
    }
    let mut line = 1;
    let mut at = 0;
    spans
        .into_iter()
        .map(|(start, end)| {
            line += c[at..start].iter().filter(|&&ch| ch == '\n').count();
            at = start;
            (line, c[start..end].iter().collect())
        })
        .collect()
}

/// `HAN_ROOTS` 下的生产代码：`(相对仓库根的路径, 第一个测试块之前的原文)`，跳过的文件与 `sources()` 相同。
fn han_sources() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut out = Vec::new();
    for dir in HAN_ROOTS {
        let mut paths = Vec::new();
        collect(&root.join(dir), &mut paths);
        for p in paths {
            if p.file_name()
                .is_some_and(|n| n == "tests.rs" || n == "testutil.rs" || n == "arch_tests.rs")
            {
                continue;
            }
            let rel = p
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            let text = std::fs::read_to_string(&p).unwrap();
            out.push((rel, text[..test_cut(&text)].to_owned()));
        }
    }
    out.sort();
    out
}

fn agent_facing_matches(pattern: &str, literal: &str) -> bool {
    match pattern.strip_suffix('*') {
        Some(prefix) => literal.starts_with(prefix),
        None => literal == pattern,
    }
}

/// 未登记的汉字字面量（`文件:行: "原文"`）、匹配不到的 `AGENT_FACING` 条目。
fn han_violations(files: &[(String, String)], agent_facing: &[(&str, &str, &str)]) -> Vec<String> {
    let mut found = Vec::new();
    let mut used = vec![false; agent_facing.len()];
    for (rel, text) in files {
        for (line, lit) in literals(text).into_iter().filter(|(_, l)| has_han(l)) {
            let hit = agent_facing
                .iter()
                .position(|(file, pattern, _)| file == rel && agent_facing_matches(pattern, &lit));
            if let Some(at) = hit {
                used[at] = true;
            } else {
                let short: String = lit.chars().take(40).collect();
                found.push(format!("{rel}:{line}: \"{short}\""));
            }
        }
    }
    for ((file, pattern, _), _) in agent_facing.iter().zip(&used).filter(|(_, u)| !**u) {
        found.push(format!(
            "{file}: AGENT_FACING 的 {pattern:?} 匹配不到字面量，删掉这条"
        ));
    }
    found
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

#[test]
fn shells_do_not_take_staff_lock() {
    let found = staff_lock_in_shells(&sources());
    assert!(
        found.is_empty(),
        "外壳里出现 StaffLock：拿锁属于库的写入函数（例如 memory::add），外壳只调用它：\n{}",
        found.join("\n")
    );
}

#[test]
fn shells_write_staff_data_through_manage() {
    let found = staff_writes_in_shells(&sources());
    assert!(
        found.is_empty(),
        "外壳直接调了写员工数据的底层函数，改调 manage 的入口（它写完会刷新 Commander 的预渲染提示，PLAN §4.20 第三步）：\n{}",
        found.join("\n")
    );
}

#[test]
fn staff_write_rule_flags_direct_calls_in_shells() {
    let sample = Source::new;
    let sources = [
        sample("cli/mem.rs", "fn a() { memory::add(h, s, w, n, &[]); }\n"),
        sample(
            "serve/staff_api.rs",
            "fn a() { manage::mem_retire(h, n, a, i, b); commander_prompt::refresh(h, n); }\n",
        ),
        sample("manage.rs", "fn a() { memory::add(h, s, w, n, &[]); }\n"),
        sample(
            "mcp/tools.rs",
            "fn ok() { manage::mem_add(h, s, w, n, &[]); }\n#[cfg(test)]\nmod tests {\n fn t() { memory::add(h, s, w, n, &[]); }\n}\n",
        ),
    ];
    assert_eq!(
        staff_writes_in_shells(&sources),
        [
            "src/cli/mem.rs: memory::add(",
            "src/serve/staff_api.rs: commander_prompt::refresh("
        ]
    );
}

#[test]
fn modules_depend_downward_only() {
    let found = layer_violations(&sources());
    assert!(
        found.is_empty(),
        "模块只能依赖层号不高于自己的模块（层号表见 arch_tests::LAYERS）：\n{}",
        found.join("\n")
    );
}

#[test]
fn module_graph_has_no_cycles() {
    let found = module_cycles(&sources());
    assert!(
        found.is_empty(),
        "模块之间有环（同层也不允许）：\n{}",
        found.join("\n")
    );
}

#[test]
fn inline_tests_stay_short() {
    let found = oversized_inline_tests(&sources());
    assert!(
        found.is_empty(),
        "内联测试超过 {INLINE_TEST_MAX} 行，外置到 <模块>/tests.rs（`#[cfg(test)] mod tests;`）：\n{}",
        found.join("\n")
    );
}

#[test]
fn user_text_has_no_han() {
    let found = han_violations(&han_sources(), AGENT_FACING);
    assert!(
        found.is_empty(),
        "用户可见文案只写英文（DESIGN 第 21 条，写法见 docs/i18n/style.md）；面向 agent 的中文登记在 \
         arch_tests::AGENT_FACING：\n{}",
        found.join("\n")
    );
}

/// 只打印、不失败：用 `cargo test arch_tests -- --nocapture` 看。
#[test]
fn report_large_production_files() {
    for src in sources()
        .iter()
        .filter(|s| s.prod_lines > PROD_REPORT_LINES)
    {
        eprintln!(
            "note: src/{} 生产代码 {} 行（> {PROD_REPORT_LINES}）",
            src.rel, src.prod_lines
        );
    }
}

/// 规则本身要能失败：每条规则对一份违规样本都报出来，对测试块里的同样代码不报。
#[test]
fn rules_flag_violations_in_production_code_only() {
    let sample = Source::new;
    let bad = [
        sample(
            "lint.rs",
            "fn a() { std::fs::write(p, b\"\").ok(); }\n\
             fn b() { std::env::var(\"CREW_HC\").ok(); }\n\
             fn c() { std::process::Command::new(\"hc\"); }\n\
             fn d() -> &'static str { \"--model\" }\n\
             fn e(_: &StaffLock) {}\n",
        ),
        sample(
            "serve/staff_api.rs",
            "use crate::infra::fsutil::StaffLock;\n#[cfg(test)]\nmod tests {\n\
             fn t() { let _ = StaffLock::acquire; }\n}\n",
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
    assert_eq!(
        staff_lock_in_shells(&bad),
        ["src/serve/staff_api.rs:1: StaffLock"]
    );
}

#[test]
fn crew_env_literals_are_listed() {
    let found = crew_env_literals_unlisted(&sources(), &crate::hc::CREW_ENV_VARS);
    assert!(
        found.is_empty(),
        "新的 CREW_ 环境变量要加进 hc::CREW_ENV_VARS（网页 shell 会按它 unset）：\n{}",
        found.join("\n")
    );
}

#[test]
fn crew_env_rule_flags_unlisted_names_in_production_code_only() {
    let sources = [Source::new(
        "launch/run.rs",
        "fn a() { env(\"CREW_HOME\"); env(\"CREW_NEW\"); }\n\
             fn b() -> &'static str { \"CREW_NEW_TOO\" }\n\
             fn c() { fmt!(\"CREW_HOME={}\", x); }\n\
             #[cfg(test)]\nmod tests {\n    fn t() { env(\"CREW_TEST_ONLY\"); }\n}\n",
    )];
    assert_eq!(
        crew_env_literals_unlisted(&sources, &["CREW_HOME"]),
        [
            "src/launch/run.rs:1: \"CREW_NEW\"",
            "src/launch/run.rs:2: \"CREW_NEW_TOO\""
        ]
    );
}

#[test]
fn layer_rules_flag_violations() {
    let sources = [
        Source::new(
            "infra/home.rs",
            "use crate::agent::Agent;\nuse crate::Result;\n",
        ),
        Source::new(
            "config/mod.rs",
            "use crate::{\n    infra::{fsutil, home::{A, B}},\n    staff::profile,\n};\n",
        ),
        Source::new("staff/mod.rs", "use crate::config::Config;\n"),
        Source::new("mcp/mod.rs", "fn f() { crate::serve::drain(); }\n"),
        Source::new(
            "cli/run.rs",
            "use crew::launch::run;\nuse crate::cli::Cli;\n",
        ),
        Source::new(
            "extra.rs",
            "use crate::nowhere::X;\n#[cfg(test)]\nmod tests {\n    use crate::mcp;\n}\n",
        ),
    ];
    assert_eq!(
        layer_violations(&sources),
        [
            "src/infra/home.rs: infra(L0) → agent(L2)",
            "src/mcp/mod.rs: mcp(L4) → serve(L4) 是禁止的边",
            "src/extra.rs: 模块 extra 没有登记层号",
        ]
    );
    assert_eq!(module_cycles(&sources), ["config → staff → config"]);
    let deps = |i: usize| module_deps(&sources[i]).into_iter().collect::<Vec<_>>();
    assert_eq!(deps(0), ["agent", "error"]);
    assert_eq!(deps(1), ["infra", "staff"]);
    assert_eq!(deps(4), ["launch"]);
    assert_eq!(deps(5), ["nowhere"]);
}

/// 中部的外置测试声明不能把其后的生产代码藏起来：`src/agent/mod.rs` 曾经如此。
#[test]
fn external_test_module_does_not_hide_production_code_after_it() {
    let text = "fn before() {}\n#[cfg(test)]\npub(crate) mod tests;\n\
                fn han() -> &'static str { \"探针汉字\" }\n\
                fn spawn() { let _ = std::process::Command::new(\"probe\"); }\n";
    let src = Source::new("agent/mod.rs", text);
    assert!(src.prod.contains("Command::new"), "{}", src.prod);
    assert_eq!(
        spawn_outside_allowlist(std::slice::from_ref(&src)),
        ["src/agent/mod.rs:5: Command::new"]
    );
    assert_eq!(
        han_violations(&[("src/agent/mod.rs".to_owned(), src.prod)], &[]),
        ["src/agent/mod.rs:4: \"探针汉字\""]
    );

    // 内联测试模块仍然从声明处截断，测试块里的汉字与起进程不报。
    let inline = "fn before() {}\n#[cfg(test)]\nmod tests {\n    fn t() { \"测试汉字\"; }\n}\n";
    let src = Source::new("x.rs", inline);
    assert_eq!(src.inline_test_lines, 4);
    assert!(src.prod.contains("fn before"), "{}", src.prod);
    assert!(han_violations(&[("src/x.rs".to_owned(), src.prod)], &[]).is_empty());
}

#[test]
fn inline_test_limit_counts_from_test_block() {
    let body = |n: usize| {
        format!(
            "fn a() {{}}\n#[cfg(test)]\nmod tests {{\n{}}}\n",
            "    // x\n".repeat(n)
        )
    };
    let ok = Source::new("a.rs", &body(INLINE_TEST_MAX - 3));
    let long = Source::new("b.rs", &body(INLINE_TEST_MAX - 2));
    assert_eq!(ok.prod_lines, 1);
    assert_eq!(ok.inline_test_lines, INLINE_TEST_MAX);
    assert_eq!(
        oversized_inline_tests(&[ok, long]),
        [format!("src/b.rs: 内联测试 {} 行", INLINE_TEST_MAX + 1)]
    );
}

#[test]
fn literal_scanner_skips_comments_attributes_and_lifetimes() {
    let text = "// \"注释\"\n/* \"块注释\" */\n#[expect(x, reason = \"理由\")]\nfn f<'a>(s: &'a str) {\n    let a = \"中文 {s}\";\n    let b = r#\"原始\"#;\n    let c = '、';\n    let d = \"\\\"转义\\\" 英文\";\n}\n";
    let found: Vec<(usize, String)> = literals(text)
        .into_iter()
        .filter(|(_, l)| has_han(l))
        .collect();
    assert_eq!(
        found,
        [
            (5, "中文 {s}".to_owned()),
            (6, "原始".to_owned()),
            (7, "、".to_owned()),
            (8, r#"\"转义\" 英文"#.to_owned()),
        ]
    );
}

#[test]
fn plan_test_names_exist_in_code() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let plan = std::fs::read_to_string(root.join("docs/PLAN.md")).unwrap();
    let mut files = Vec::new();
    for dir in ["src", "tests", "desktop"] {
        let mut paths = Vec::new();
        collect(&root.join(dir), &mut paths);
        for p in paths {
            let rel = p
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            files.push((rel, std::fs::read_to_string(&p).unwrap()));
        }
    }
    // 前端测试在 `web/`、`desktop/ui/`、`pi-extension/`：PLAN 也去引用那几个文件里的 `test("…")`。
    for dir in ["web", "desktop/ui", "pi-extension"] {
        let mut paths = Vec::new();
        collect_ts_tests(&root.join(dir), &mut paths);
        for p in paths {
            let rel = p
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            files.push((rel, std::fs::read_to_string(&p).unwrap()));
        }
    }
    let mut found = plan_test_name_violations(&plan, &files);
    found.extend(plan_ts_test_violations(&plan, &files));
    // 围栏没收尾会把后面整篇当代码块跳过：报出来，别静默漏查。
    if let Some(line) = backticked_spans_and_unclosed(&plan).1 {
        found.push(format!("docs/PLAN.md:{line}: unclosed fence"));
    }
    assert!(
        found.is_empty(),
        "PLAN 里写的测试名在代码里找不到（改名后同步改 PLAN，或删掉这条）：\n{}",
        found.join("\n")
    );
}

#[test]
fn plan_ts_test_names_need_the_exact_title_in_that_file() {
    let files = [
        (
            "web/src/naming.test.ts".to_owned(),
            "test(\"shownName leads with the title\", () => {});\n".to_owned(),
        ),
        (
            "pi-extension/src/commander.test.ts".to_owned(),
            "test('marks a brief turn', () => {});\n".to_owned(),
        ),
    ];
    let plan = "好：`naming.test.ts::shownName leads with the title`。\n\
                单引号也认：`pi-extension/src/commander.test.ts::marks a brief turn`。\n\
                标题漂移：`naming.test.ts::shownName leads with the title and keeps the suffix`。\n\
                文件不存在：`web/src/gone.test.ts::anything at all`。\n\
                Rust 那套不归它管：`tests/cli_run.rs::unknown_mcp_refused_no_hc_call`。\n";
    assert_eq!(
        plan_ts_test_violations(plan, &files),
        [
            "docs/PLAN.md:3: naming.test.ts::shownName leads with the title and keeps the suffix",
            "docs/PLAN.md:4: web/src/gone.test.ts::anything at all",
        ]
    );
    // 短文件名不唯一时不猜是哪一个文件：写全路径就成立。
    let twins = [
        (
            "web/src/naming.test.ts".to_owned(),
            "test(\"shownName leads with the title\", () => {});\n".to_owned(),
        ),
        (
            "desktop/ui/src/naming.test.ts".to_owned(),
            "test(\"shownName leads with the title\", () => {});\n".to_owned(),
        ),
    ];
    let plan = "短名有歧义：`naming.test.ts::shownName leads with the title`。\n\
                写全路径：`desktop/ui/src/naming.test.ts::shownName leads with the title`。\n";
    assert_eq!(
        plan_ts_test_violations(plan, &twins),
        ["docs/PLAN.md:1: naming.test.ts::shownName leads with the title"]
    );
}

#[test]
fn plan_test_names_skip_examples_and_accept_files() {
    let files = [
        (
            "src/config/mcp/tests.rs".to_owned(),
            "fn private_first_then_pool() {}\n".to_owned(),
        ),
        (
            "tests/cli_run.rs".to_owned(),
            "fn unknown_mcp_refused_no_hc_call() {}\n".to_owned(),
        ),
        (
            "src/agent/pi.rs".to_owned(),
            "fn extension_file_registers_crew_then_extra_servers() {}\n".to_owned(),
        ),
    ];
    let plan = "一段：`unknown_name_exits_1_with_hint` 是示例，不查。\n\
                模块：`config::mcp::tests::private_first_then_pool`。\n\
                集成：`cli_run::unknown_mcp_refused_no_hc_call`。\n\
                带文件：`tests/cli_run.rs::unknown_mcp_refused_no_hc_call`。\n\
                带文件漂移：`tests/cli_run.rs::unknown_mcp_BOGUS_no_hc_call`。\n\
                内联：`agent::pi::tests::extension_file_registers_crew_then_extra_servers`。\n\
                漂移：`config::mcp::tests::gone_after_rename_check`。\n\
                带文件但模块路径对不上：`tests/cli_accept.rs::unknown_mcp_refused_no_hc_call`。\n";
    assert_eq!(
        plan_test_name_violations(plan, &files),
        [
            "docs/PLAN.md:5: tests/cli_run.rs::unknown_mcp_BOGUS_no_hc_call",
            "docs/PLAN.md:7: config::mcp::tests::gone_after_rename_check",
            "docs/PLAN.md:8: tests/cli_accept.rs::unknown_mcp_refused_no_hc_call",
        ]
    );
}

#[test]
fn backticked_spans_pair_per_line_and_skip_fences() {
    let text = "围栏外：`a::b` 和 ``带 ` 的``。\n\
                ```\n\
                let x = `fenced`;\n\
                围栏里落单的：`\n\
                ```\n\
                围栏后：`c::d`。\n\
                ~~~ 不是围栏：`e::f`。\n\
                ```rust\n\
                ```` 在块里\n\
                ```\n\
                落单：`没配对的。\n";
    assert_eq!(
        backticked_spans(text),
        [
            (1, "a::b".to_owned()),
            (1, "带 ` 的".to_owned()),
            (6, "c::d".to_owned()),
            (7, "e::f".to_owned()),
        ]
    );
    // 四个反引号开的围栏不会被一行三个反引号收掉：收尾要够长。
    let long = "````\n\
                围栏里：`a::b`\n\
                ```\n\
                还在围栏里：`c::d`\n\
                ````\n\
                围栏外：`e::f`\n";
    assert_eq!(backticked_spans(long), [(6, "e::f".to_owned())]);
    // 没收尾的围栏报出开在哪一行，不静默跳过。
    assert_eq!(
        backticked_spans_and_unclosed("开头\n```\n围栏里：`a::b`\n").1,
        Some(2)
    );
    assert_eq!(backticked_spans_and_unclosed(text).1, None);
}

#[test]
fn plan_test_names_after_a_fence_are_checked() {
    let files = [
        (
            "src/config/mcp/tests.rs".to_owned(),
            "fn private_first_then_pool() {}\n".to_owned(),
        ),
        (
            "src/config/mcp.rs".to_owned(),
            "const DOING_FROM_TASK_MAX_BYTES: usize = 1;\n".to_owned(),
        ),
        (
            "web/src/naming.test.ts".to_owned(),
            "test(\"shownName leads with the title\", () => {});\n".to_owned(),
        ),
    ];
    let plan = "```\n\
                围栏里不查：`config::mcp::tests::gone_in_a_fence_check`\n\
                围栏里落单的反引号：`\n\
                ```\n\
                围栏后漂移：`config::mcp::tests::gone_after_rename_check`。\n\
                围栏后对上：`config::mcp::tests::private_first_then_pool`。\n\
                常量：`config::mcp::DOING_FROM_TASK_MAX_BYTES`。\n\
                占位符：`<文件>.test.ts::<原句>`。\n\
                前端漂移：`naming.test.ts::shownName leads with the title and keeps the suffix`。\n\
                标题带尖括号的漂移：`naming.test.ts::shownName BOGUS <title> props`。\n";
    assert_eq!(
        plan_test_name_violations(plan, &files),
        ["docs/PLAN.md:5: config::mcp::tests::gone_after_rename_check"]
    );
    // 标题里的 `<title>` 是真实标题的一部分（`web/src/arch.test.ts` 就有）：不能整条跳过。
    assert_eq!(
        plan_ts_test_violations(plan, &files),
        [
            "docs/PLAN.md:9: naming.test.ts::shownName leads with the title and keeps the suffix",
            "docs/PLAN.md:10: naming.test.ts::shownName BOGUS <title> props",
        ]
    );
}

#[test]
fn han_rules_flag_violations() {
    let files = [
        (
            "src/a.rs".to_owned(),
            "fn f() { g(\"员工\", \"ok\"); }\n".to_owned(),
        ),
        (
            "src/b.rs".to_owned(),
            "const T: &str = \"## 记忆\";\nconst U: &str = \"规程正文……\";\n".to_owned(),
        ),
        (
            "src/d.rs".to_owned(),
            "fn j() { k(\"待翻译\"); }\n".to_owned(),
        ),
    ];
    let agent_facing = [
        ("src/b.rs", "## 记忆", "节标题"),
        ("src/b.rs", "规程*", "前缀匹配"),
        ("src/b.rs", "记忆", "整串相等才算，这条匹配不到"),
    ];
    assert_eq!(
        han_violations(&files, &agent_facing),
        [
            "src/a.rs:1: \"员工\"",
            "src/d.rs:1: \"待翻译\"",
            "src/b.rs: AGENT_FACING 的 \"记忆\" 匹配不到字面量，删掉这条",
        ]
    );
}

/// PLAN §4.31.3：外壳不依赖主 crate，所以接口版本在 `desktop/src/backend.rs` 另写一份；
/// 两边不等时外壳会拒绝同一次构建出来的 serve。
#[test]
fn desktop_expects_the_served_api_level() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(root.join("desktop/src/backend.rs")).unwrap();
    let declared: Vec<u32> = text
        .lines()
        .filter_map(|line| line.trim().strip_prefix("pub const EXPECTED_API: u32 = "))
        .filter_map(|rest| rest.trim_end_matches(';').parse().ok())
        .collect();
    assert_eq!(
        declared,
        [crate::serve::API_LEVEL],
        "desktop/src/backend.rs 的 EXPECTED_API 要等于 crew::serve::API_LEVEL"
    );
}

/// PLAN §4.41.2：版本号写在三处，加 `Cargo.lock` 里两个包的版本，必须相等；`scripts/release.sh` 一次改这五处。
#[test]
fn release_versions_match() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let read = |rel: &str| std::fs::read_to_string(root.join(rel)).unwrap();
    let package_version = |toml: &str| -> String {
        let value: toml::Table = toml.parse().unwrap();
        value["package"]["version"].as_str().unwrap().to_owned()
    };
    let main = package_version(&read("Cargo.toml"));
    let conf: serde_json::Value = serde_json::from_str(&read("desktop/tauri.conf.json")).unwrap();
    let lock: toml::Table = read("Cargo.lock").parse().unwrap();
    let locked = |name: &str| -> String {
        lock["package"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"].as_str() == Some(name))
            .and_then(|p| p["version"].as_str())
            .unwrap()
            .to_owned()
    };
    let versions = [
        ("Cargo.toml", main.clone()),
        (
            "desktop/Cargo.toml",
            package_version(&read("desktop/Cargo.toml")),
        ),
        (
            "desktop/tauri.conf.json",
            conf["version"].as_str().unwrap().to_owned(),
        ),
        ("Cargo.lock crew-rs", locked("crew-rs")),
        ("Cargo.lock crew-desktop", locked("crew-desktop")),
    ];
    let odd: Vec<_> = versions.iter().filter(|(_, v)| *v != main).collect();
    assert!(
        odd.is_empty(),
        "version differs from Cargo.toml ({main}): {odd:?}; scripts/release.sh bumps all five together"
    );
}

/// PLAN §4.31：网页打进 crew app，主 crate 不嵌入、不读前端产物；`cargo build` 不需要 Node。
/// 看生产代码（`Source::prod`）与 `build.rs` 里的字符串字面量：注释里提到路径不算。
#[test]
fn main_crate_embeds_no_web_assets() {
    let literal = regex_lite::Regex::new(r#""[^"\n]*(web|ui)/dist"#).unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut hits: Vec<String> = sources()
        .iter()
        .filter(|src| literal.is_match(&src.prod))
        .map(|src| format!("src/{}", src.rel))
        .collect();
    let build = std::fs::read_to_string(root.join("build.rs")).unwrap();
    if literal.is_match(&build) {
        hits.push("build.rs".to_owned());
    }
    assert!(hits.is_empty(), "主 crate 不该再嵌入前端产物：{hits:?}");
    // 反例：规则要能失败。
    assert!(literal.is_match(r#"const A: &str = include_str!("../../web/dist/app.js");"#));
    assert!(!literal.is_match("// 不再嵌入 `web/dist/`"));
}

/// 页面上 `INSTALL_SH` / `INSTALL_PS1` 的值（PLAN §4.37.2）：只认
/// `export const INSTALL_(SH|PS1) = <单行字符串字面量>;`，单双引号都行；字面量里有反斜杠、
/// 同名常量出现两次或不是这种写法都算失败（返回说明）。
fn page_install_commands(text: &str) -> Result<BTreeMap<String, String>, String> {
    let line = regex_lite::Regex::new(
        r#"^export const (INSTALL_(?:SH|PS1)) = (?:"([^"\n]*)"|'([^'\n]*)');$"#,
    )
    .unwrap();
    let mut found = BTreeMap::new();
    for raw in text.lines() {
        // 只看以声明开头的行：注释里提到这种写法不算；折成多行的声明照样以它开头，会被判失败。
        if !raw.starts_with("export const INSTALL_") {
            continue;
        }
        let Some(caps) = line.captures(raw) else {
            return Err(format!("not a single-line string literal: {raw}"));
        };
        let value = caps
            .get(2)
            .or_else(|| caps.get(3))
            .map_or("", |m| m.as_str());
        if value.contains('\\') {
            return Err(format!("backslash in the literal: {raw}"));
        }
        if found.insert(caps[1].to_owned(), value.to_owned()).is_some() {
            return Err(format!("declared twice: {}", &caps[1]));
        }
    }
    Ok(found)
}

/// 对话框显示、复制的命令与 serve 执行的是同一份原文（PLAN §4.37.2，评审 P1-1）：
/// `web/src/shell/hcInstall.ts` 的两个常量要和 `hc::install` 的逐字相同。
#[test]
fn page_shows_the_commands_serve_runs() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(root.join("web/src/shell/hcInstall.ts")).unwrap();
    let page = page_install_commands(&text)
        .unwrap_or_else(|why| panic!("web/src/shell/hcInstall.ts: {why}"));
    let rust = BTreeMap::from([
        (
            "INSTALL_PS1".to_owned(),
            crate::hc::install::INSTALL_PS1.to_owned(),
        ),
        (
            "INSTALL_SH".to_owned(),
            crate::hc::install::INSTALL_SH.to_owned(),
        ),
    ]);
    assert_eq!(
        page, rust,
        "web/src/shell/hcInstall.ts 的命令要和 src/hc/install.rs 逐字相同"
    );
    // 反例：规则要能失败。
    let parsed = page_install_commands(
        "export const INSTALL_SH = 'a | sh';\nexport const INSTALL_PS1 = \"b\";\n",
    )
    .unwrap();
    assert_eq!(parsed.get("INSTALL_SH").map(String::as_str), Some("a | sh"));
    assert!(page_install_commands("export const INSTALL_SH = \"a\\\"b\";\n").is_err());
    assert!(page_install_commands("export const INSTALL_SH = `a`;\n").is_err());
    assert!(
        page_install_commands("// export const INSTALL_SH = `a`;\n")
            .unwrap()
            .is_empty()
    );
    assert!(page_install_commands("export const INSTALL_SH =\n  \"a\";\n").is_err());
    assert!(
        page_install_commands(
            "export const INSTALL_SH = \"a\";\nexport const INSTALL_SH = \"a\";\n"
        )
        .is_err()
    );
}
