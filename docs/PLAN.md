# crew-rs 第一版实施计划

依据：`docs/DESIGN.md`（2026-11-20 定稿）。待用户拍板的问题见 `docs/QUESTIONS.md`（下文以 `Q<n>` 引用）；工程约定见根目录 `AGENTS.md`。

已完成阶段的任务拆分、分工、提交表、实测步骤和备选方案对比在 `docs/history/`（索引见 §4.0）；本文只写现行契约。

## 0. 现状与前提

外部工具实测版本：hc 0.1.21、pi 1.6.0、claude 2.1.329、codex-cli 0.169.0、rustc 1.94.1、git 2.43.0。原生 Windows（W0，2026-11-23）：hc.exe 0.1.22；pi、claude、codex 都没装（用户决定不装，§4.11）。骨架阶段的基线测量见 `docs/history/baseline.md`。

影响设计的实测事实：

- **hc**：`hc run [--bg] [--json] [--name] [--cwd] [--label K=V]... [--] <argv...>`。CLI **没有**传环境变量的参数。名字只能是 1–32 个 `a-z 0-9 - _`。codex 必须带 `--no-daemon`。套了 `env` 包装后 hc 不跟踪首条消息（`first_message.sent` 是 `null`），任务只是作为 agent 的位置参数传进去（Q13）。
- **pi**：有 `--append-system-prompt <text>`（可多次；参数是已存在的文件路径时读文件内容）、`--model provider/id[:thinking]`、`--no-skills`、`--skill <path>`、`--` 之后是消息（`@` 开头当文件）。MCP 只读 `~/.pi/agent/mcp.json` 和受信任项目的 `.pi/mcp.json`，**不能按会话传 MCP 配置**（Q11）。
- **claude**：有 `--append-system-prompt <prompt>`、`--append-system-prompt-file <path>`（读取时机未实测，§3.6）、`--model`、`--plugin-dir <path>`（可多次）、`--mcp-config <json或文件>`、`--strict-mcp-config`；**没有**屏蔽用户级 skill 的参数，只有 `--disable-slash-commands`（会把所有 skill 都关掉）。
- **codex**：`-c key=value` 的值先按 TOML 解析，解析失败才当原文；`-m` 指定模型；配置键 `developer_instructions`、`mcp_servers`。
- **Linux**：单个 argv 字符串上限 `MAX_ARG_STRLEN` = 32 × 4096 = 131072 字节，总量 `ARG_MAX` = 2 MiB。只有原生 Windows 上的 pi、claude 把系统提示写成文件（§3.6），其余情况仍走 argv，所以必须设上限（Q3）。
- **原生 Windows**（W0）：整条命令行 32767 个 UTF-16 码元，单参数实测 CLI 32524 字符、`hc connect` 的 `terminal.run` 32648 字符；`hc run` 没有 `--env`，子进程只继承 hc core 的环境，`hc connect` 的 `terminal.run` 能带 `env` 对象；`hc kill` 后 Linux 是 `signal: 1, exit_code: null`，Windows 是 `signal: null, exit_code: 1`；`hc ls --json` 多一个顶层 `machines` 字段，连上 WSL core 后还会列出 `address` 为 `wsl/…` 的远端终端；npm 装的 agent 是 `.cmd` 包装，要经 cmd.exe（命令行 8191 字符、参数不能含换行）；codex 没有读提示文件的参数。
- **Rust**：`std::fs::File::lock` / `try_lock` 在 1.89 稳定，和 `Cargo.toml` 的 `rust-version = "1.89"` 一致，文件锁不需要额外 crate。

## 1. 模块划分

原则（DESIGN 第 1 条）：业务逻辑都放在库 crate（`src/lib.rs`，crate 名 `crew`）。CLI（`src/main.rs` + `src/cli/`）和 MCP 循环只负责解析输入、调用库、格式化输出，不写业务判断。`crew serve`（`src/serve/`，§4.6）是第三层这样的壳；桌面外壳 `desktop/`（§4.12）不依赖库，只拉起 `crew serve`。

> 2026-11-25 起 `src/` 从平铺的 31 个模块改成按领域分的 15 个模块；旧路径 → 新路径的对照表见 `docs/history/modules.md`（`docs/history/` 里的原文仍写旧路径）。

```
src/
  lib.rs             L0  pub mod 声明 + `pub use error::{Error, ErrorKind, Result}`，不放逻辑
  arch_tests.rs          架构规则检查（#[cfg(all(test, unix))]），见下文
  error.rs           L0  Error { kind, message, hint }；ErrorKind → 退出码
  infra/             L0  环境与存储原语，不含业务规则
    home.rs              CrewHome：CREW_HOME 解析、各文件路径、名字校验
    project.rs           Project { cwd, root, key }：git 根、project-key、path_matches()
    fsutil.rs            ★ 受管写入的唯一出口：write_atomic()、append_line()、StaffLock
    secrets.rs           凭据扫描（所有写入都要调用）
    version.rs random.rs sys.rs   内容版本号、随机源、原生 Windows 系统调用
    watch.rs             文件事件（`notify` 的唯一使用处）与挂载点的文件系统类型（§4.35，EV1 新增）
    proc.rs              带期限、有输出上限的子进程（接收调用方建好的 `Command`，自己不 `Command::new`；§4.40 从 `hc/invoke.rs` 搬来，hc 与 git 共用）
    base64.rs            标准 base64（RFC 4648）：§4.40 从 `serve/ws.rs` 搬来，ws 与 changes 共用
    fetch.rs             唯一拼 `curl` argv 的地方：下载清单与安装脚本（§4.41，UP1 从 `hc/install.rs` 提出，hc 与 update 共用）
    job.rs               后台跑脚本：输出写私有临时文件、凭据行隐藏、节流通知、期限到了结束进程组（§4.41，UP1 从 `hc/install/job.rs` 搬来）
  config/            L1  config.toml（mod.rs）、员工 MCP 与 MCP_SERVER_NAME（mcp.rs）、skill 解析（skills.rs）
  staff/             L1  可用员工查询（mod.rs）、profile.toml 模型与校验（profile.rs）、新建 / 导入（hire.rs）、员工数据变化的判定：范围、去抖、指纹（watch.rs，§4.35）
  memory/            L1  memory.toml 模型与额度（mod.rs）、add/update/retire（ops.rs）、memory.log 事务与 undo（log.rs）
  report.rs          L1  成员报告首部（结论、未验证项）的解析与验收门禁规则（§4.18）
  agent/             L2  ★ 唯一出现 pi/claude/codex 参数名的地方：能力表、argv、二进制探测、会话定位
  hc/                L2  ★ 唯一调用 hc 的地方：CLI 通道、Windows hc connect、instances.rs（实例树）、install.rs（找 hc、版本、安装脚本，§4.37）
  update/            L2  crew 自更新（§4.41，ADR 0012）：manifest.rs（发布清单）、plan.rs（能不能替换，纯函数）、mod.rs（检查、跑安装脚本、UpdateView）
  launch/            L3  crew run / revive：run.rs（plan() 纯函数 + 派活）、exec.rs（前台 exec 与提示文件）、cmdline.rs（Windows 命令行预算）、naming.rs、prompt.rs、promptfile.rs、revive.rs
  flow/              L3  协作图（§4.16）
  picker/            L3  光敲 `crew` 的员工选择器（§4.34）：列表、过滤、按键状态、画面的纯函数（mod.rs），最近启动记录 recent.json（recent.rs）
  shell.rs           L3  网页新开 shell（§4.26 WB1）：cwd 校验、起名、审计行、原生 Windows 上找 PowerShell；调用 hc 走 hc/
  changes/           L3  实例 worktree 的未提交改动与本分支历史（§4.40，ADR 0011）：git.rs（这个功能里唯一起 git 的地方，只收 Sub 枚举）、parse.rs、target.rs、worktree_file.rs、image.rs、view.rs
  manage.rs          L3  外壳对员工数据的写入口（记忆、招聘、编辑档案、删除员工），写完刷新 Commander 提示
  lint.rs            L3  全量检查，返回 Vec<Finding>
  view/              L3  壳共用的 --json / HTTP JSON 契约（mod.rs）、Markdown → HTML（markdown.rs）、人读表格对齐（table.rs）
  mcp/               L4  JSON-RPC stdio 壳（mod.rs 循环、tools.rs 工具分发）
  serve/             L4  HTTP 壳（§4.6–§4.9）：校验、路由、序列化，只调库
  main.rs、cli/      L4  bin：clap 定义、退出码映射、各子命令薄壳
web/                员工界面（Vite + React + TS 源码；`make web` 构建进 desktop/ui/dist/、打进 crew app，主 crate 不嵌入，§4.31）
desktop/            Tauri 桌面外壳（D1，§4.12）：独立 crate crew-desktop，不在 default-members
prompts/
  protocol.md       内置成员规程模板（include_str!，见 Q2）
  profile.md        crew hire 生成 PROFILE.md 的模板
tests/
  common/mod.rs     Sandbox：临时 CREW_HOME/HOME/git 仓库、假 hc 注入
  cli_*.rs          各子命令集成测试
  fixtures/         fake_hc.rs、fake_agent.rs（[[example]]，构建为 target/debug/examples/fake-hc 等）、样例员工
scripts/
  e2e-run.sh        真实 hc + 假 agent 联调（T3.5）
  e2e-history.sh    `terminal.attach` 的 `history` 语义实测（WB2，§4.26）
  win-test.sh       交叉编译的测试二进制拷到 Windows 运行（W1a，§4.11）
  win-e2e.sh        真实 hc.exe + 假 agent 联调（W1b，§3.6）
  win-shell-e2e.sh  真实 hc.exe + crew.exe serve：原生 Windows 的网页 shell（WB1-Win，§4.26）
```

层号（只能依赖层号 ≤ 自己的模块，整张模块图无环，同层也不能成环；模块内部文件可以互相依赖）：

| 层 | 模块 | 允许依赖 |
|---|---|---|
| L0 | `error`、`infra` | `infra` → `error` |
| L1 | `config`、`memory`、`report`、`staff` | L0；`staff` 另可依赖 `config`、`memory` |
| L2 | `agent`、`hc`、`update`（§4.41，实现时登记进 `LAYERS`） | `agent`：L0、`config`、`staff`；`hc`：L0；`update`：L0 |
| L3 | `launch`、`flow`、`manage`、`lint`、`view`、`shell`（§4.26 WB1 新增，实现时登记进 `LAYERS`）、`picker`（§4.34）、`changes`（§4.40，实现时登记进 `LAYERS`） | L0–L2；`manage` 另可依赖 `launch`（只用 `prompt::PROFILE_MAX_CHARS` 和 `commander_prompt::refresh`）；`changes` 只依赖 L0 与 `hc` |
| L4 | `mcp`、`serve`、bin 的 `cli` | L0–L3；`mcp` 与 `serve` 互不依赖 |

- agent 种类只有一个枚举 `staff::profile::Agent`（L1，带 `name()`；`agent` 模块原样导出并给它加启动适配的方法）。CLI 的 `AgentArg` 只是 clap 的参数类型。验证：`grep -rn "enum AgentKind" src` 无输出。
- `hc/` 是唯一调用 `hc` 的地方，`agent/` 是唯一知道各 agent 参数名的地方，`infra/fsutil.rs` 是唯一写受管文件的地方。这三条由 `src/arch_tests.rs` 检查（`CREW_HC`、`Command::new` 白名单、写盘 API、`FORBIDDEN_ARGS` 字面量），`cargo test arch_tests` 失败即违规。
- 验收测试名也对得上：PLAN 里写成 `模块::tests::测试名`（或 `cli_run::测试名`、`tests/cli_run.rs::测试名`）的名字，`arch_tests::plan_test_names_exist_in_code` 要求代码里真有这个 `fn`；一段的短名当示例、不查。前端测试同样：写成 `naming.test.ts::shownName leads with the title and keeps the instance suffix`，路径也可以写全成 `web/src/naming.test.ts`（短文件名要求仓库里只有一个同名文件，同名就报），`::` 后半截必须是文件里 `test("…")` 的原句、逐字一致（含空格和标点，单引号也认），同一个 `cargo test arch_tests` 也查它；下面各节的引用都是这个写法。
- 分层也由 `src/arch_tests.rs` 检查：层号表 `LAYERS` 登记全部顶层模块（新增模块要登记），依赖只能指向层号不高于自己的模块，`mcp` 与 `serve` 互不依赖，模块图无环；内联测试超过 300 行失败；生产代码超过 600 行的文件只在 `cargo test arch_tests -- --nocapture` 里打印。依赖只认 `crate::<模块>`（bin 里还认 `crew::<模块>`），口径同上：跳过 `tests.rs`、`tests/` 和测试块。
- 人读输出的表格统一走 `src/view/table.rs`（`Table::push` / `push_with_notes` / `render`；宽度按显示宽度算：CJK 与全角 2 列、组合字符 0 列，列间两个空格，末列不补空格，行尾不留空白）。`crew staff`、`crew agents`、`crew mem list/search/show/log`、`crew run`、`crew revive` 的列表、`crew brief` 和 `crew prompt` 都用它；`--json` 不变。单测：`view::table::tests::render_aligns_mixed_width_columns`、`view::table::tests::render_keeps_empty_columns_in_place`、`view::table::tests::render_does_not_pad_the_last_column`、`infra::width::tests::width_counts_cjk_as_two_and_combining_as_zero`。
- `launch::run::plan()` 是纯函数：输入 profile、cwd、任务、环境，输出完整 argv。所有参数拼接都在这里测试，测试时不启动任何进程。

超过 300 行的内联测试外置为 `<模块>/tests.rs`（`#[cfg(test)] mod tests;`），测试函数名不变。

## 2. 依赖选型

原则：只有标准库做不好、或手写容易出错的功能才引入 crate。主 crate（`crew-rs`）不引入异步运行时；唯一的例外是 `desktop/`（见本节末「桌面外壳的依赖」）。新增依赖必须先改本节再改 `Cargo.toml`。

| crate | 状态 | 用途 / 理由 | 不选的替代 |
|---|---|---|---|
| `clap`（derive） | 已有 | 子命令、帮助、用法错误时 exit 2 | 手写解析：子命令多，帮助文本难维护 |
| `serde`（derive） | 已有 | profile / memory / config 的结构化读写 | — |
| `toml` | 已有，**T1.5 加 `display` feature** | 读写 profile.toml、memory.toml；codex `-c` 值的 TOML 字符串转义 | 手写 TOML：转义规则多，容易出错 |
| ~~`dirs`~~ | **W1a 删除**，改用标准库 `std::env::home_dir` | 未设置 `CREW_HOME` 时定位 home | 删掉 `dirs` 的理由：它在 Windows 上用 `SHGetKnownFolderPath(FOLDERID_Profile)`，不读 `USERPROFILE`，`Sandbox` 设的临时 `USERPROFILE` 不起作用，测试会读到真实 home（W1a 实测）。原来不选 std 的理由（「废弃状态有过反复」）已不成立：`rust-version` 是 1.89，`std::env::home_dir` 在 1.85 修正了 Windows 行为（先读 `USERPROFILE`、不读 `HOME`），此后不再废弃；unix 上仍是先读 `HOME`、再查 passwd，与 `dirs` 相同 |
| `anyhow` | 已有，**只在 bin 里用** | `main.rs` 补上下文；库返回自己的 `crew::Error` | 库里用 anyhow：映射不出退出码和 `hint` |
| `serde_json` | 新增（T1.1） | `--json` 输出、memory.log（JSONL）、解析 hc JSON、MCP JSON-RPC | — |
| `regex-lite` | 新增（T1.6） | 凭据模式（沿用 teamup 的 7 条） | `regex`：体积大，Unicode 表用不到；手写匹配器：7 条模式容易写漏 |
| `chrono`（`default-features = false`，`clock`+`std`） | 新增（T1.5） | 本地日期：`created`、`until` 过期判断、日志时间戳 | `time`：多线程下拿本地偏移会报错；shell 调 `date`：不可测 |
| `tempfile` | 新增，**只做 dev-dependency** | 测试里的临时目录 | 运行时原子写用 std 手写（约 30 行），不引入运行时依赖；系统提示文件（§3.6）同样用 std 的 `temp_dir()` + `OpenOptions::create_new`，名字由 crew 自己定，不需要 `tempfile` 的随机名 |
| ~~`unicode-width`~~ | **不加（2026-11-30）** | 人读表格按显示宽度补空格，宽度表（EastAsianWidth W/F、组合字符、零宽、变体选择器、Hangul 中声）写在 `src/view/table.rs`。不选的理由：只需要“这个字符占几列”，范围表不到 40 行，且不需要 emoji 序列合并（ZWJ 组合按各字符宽度相加，文档里写明）；同时遵守“能手写正确就不加依赖” |
| `tiny_http`（`default-features = false`） | 新增（S1 demo） | `crew serve` 的同步 HTTP/1.1 服务端：请求解析、keep-alive、分块传输。不带 TLS feature，只绑 127.0.0.1。传递依赖 `ascii`、`chunked_transfer`、`httpdate`、`log`，都是无 C 依赖的小 crate | `hyper` / `axum` / `actix-web`：都要 tokio；`rouille`：建在 tiny_http 上，多一层路由宏和十几个依赖，demo 用不到；std `TcpListener` 手写：HTTP 解析（分块、keep-alive、畸形请求）容易写错，属于“手写容易出错” |
| `sha1_smol` | 新增（§4.23 M1） | WebSocket 握手的 `Sec-WebSocket-Accept`：RFC 6455 §4.2.2 要 `base64(sha1(key + GUID))`。它约 200 行、无依赖、无 `unsafe`，比自己写 SHA-1 省一轮位运算评审 | 手写 SHA-1：位运算和填充容易写错，且要自己造测试向量；`sha1`：多 `digest` / `generic-array` 一层；`ring`、`openssl`：带 C 依赖，为一次哈希不值得 |
| `pulldown-cmark`（`default-features = false`，`html`） | 新增（S2） | `crew serve` 在 Rust 侧把 PROFILE.md 渲染成 HTML：CommonMark + GFM 表格 / 任务列表 / 删除线 / 脚注，以及 Obsidian 式 `[[wikilink]]`（`ENABLE_WIKILINKS`）。事件流可以逐个改写，原始 HTML 转成文本、危险链接去掉，都在渲染之前完成。传递依赖 `bitflags`、`memchr`、`unicase`、`pulldown-cmark-escape`，均无 C 依赖；关掉默认的 `getopts`（只给它自带的命令行程序用） | `comrak`：功能最全，但依赖多（`typed-arena`、`entities` 等），AST 方式改写比事件流麻烦；`markdown`（markdown-rs）：体积更大、更慢，过滤 HTML 只有全开/全关；前端 vendoring `marked` + DOMPurify：要在 JS 里再做一遍 XSS 过滤，且任务要求渲染在 Rust 侧；手写：CommonMark 的边界规则（嵌套列表、惰性续行、表格）很容易写错 |
| `crossterm` 0.29（`default-features = false`，开 `events`、`windows`） | 新增（§4.34 TUI，2026-12-03 Commander 批准） | 光敲 `crew` 打开的员工选择器（§4.34）要用的终端原语：raw mode、备用屏、隐藏光标、按键事件（含 Windows 控制台的 `ReadConsoleInput`）、窗口尺寸。只用它，不用 TUI 框架：画面就是「一行过滤框 + 一屏列表 + 一行状态」，渲染写成纯函数 `fn render(state, width, height) -> Vec<String>`（宽度走已有的 `view/table.rs` 显示宽度），单测直接断言行内容，crossterm 只负责把这些行写到屏上、把按键读回来。关掉 `derive-more`（多一个过程宏 crate）和 `bracketed-paste`（过滤框不需要）。传递依赖（全部目标平台合计 27 个 crate，2026-12-03 在空 crate 上用 `cargo tree -e normal --target all` 数）：unix 上 `rustix`、`mio`、`signal-hook`、`signal-hook-mio`、`parking_lot`、`bitflags` 等，Windows 上 `crossterm_winapi`、`winapi`；都无 C 依赖、无异步运行时（验证照旧：`cargo tree -p crew-rs -e normal \| grep tokio` 无输出） | `ratatui`（0.30，底下同样是 crossterm）：布局、组件、双缓冲 diff 对一屏一个列表用不上，传递依赖 76 个（同法数），多出 `darling`、`derive_more`、`strum`、`thiserror`、`time` 等过程宏和 `unicode-segmentation`、`itertools`、`lru`、`compact_str`；手写 ANSI：转义序列好写，但 raw mode 在 unix 要 termios（`tcgetattr`/`tcsetattr`、`SIGWINCH`），原生 Windows 要 `SetConsoleMode`/`ReadConsoleInputW` 和键码翻译，三个平台的按键解码（方向键、Esc 与 Alt 前缀的区分、UTF-8 / IME 输入）正是「手写容易出错」；`dialoguer`（`FuzzySelect`）：列表按它自己的模糊分数重排，做不到「最近用过的排前面」，也不能把不可用的员工置灰、选中时说明原因；`skim`：只支持 unix，原生 Windows 编不过；`termion`：不支持 Windows |
| `notify` 8.2（默认 feature，即 macOS 走 FSEvents；不开 `crossbeam-channel`、`serde`、`macos_kqueue`） | 新增（§4.35 EV1，2026-12-07 用户批准） | `crew serve` 监听 `<CREW_HOME>/staff/` 与 `config.toml` 的变化，主动推「员工变了」（§4.35；用户 2026-12-07 定下只做事件驱动、不轮询）。三个平台各用系统机制：Linux inotify、原生 Windows `ReadDirectoryChangesW`、macOS FSEvents；同步 API，回调跑在它自己的线程上，用 std `mpsc` 交给 crew 的线程，不需要异步运行时。只在 `src/infra/watch.rs` 里用（§4.35.3）。**版本**：选 8.2 不选 9.0——9.0 及其 `notify-types` 2.3 要 Rust 1.91，主 crate 的 `rust-version` 是 1.89；在 `rust-version = "1.89"` 的空 crate 上 `cargo generate-lockfile` 解出 `notify` 8.2.2 + `notify-types` 2.2.0（2026-12-07）。**传递依赖**（2026-12-07 在空 crate 上用 `cargo tree -e normal --target <三元组>` 数，与主 crate 现有依赖逐个比对）：Linux 新增 `notify`、`notify-types`、`inotify`、`inotify-sys`、`walkdir`、`same-file`（`mio`、`libc`、`log`、`bitflags` 已有）；Windows 新增 `notify`、`notify-types`、`walkdir`、`same-file`、`winapi-util`（`windows-sys` 0.61 已有）；macOS 新增 `notify`、`notify-types`、`walkdir`、`same-file`、`objc2-core-foundation`、`objc2-core-services`（调系统框架，没有要编译的 C 代码）。都没有 tokio；`x86_64-pc-windows-gnu` 交叉编译通过。**实测**（同日，空 crate）：WSL2 ext4 上原子写、建目录、改名、移出 `staff/` 都收到事件，读文件与持锁报为 `Access`；原生 Windows（交叉编译的 exe 经 WSL 互操作在宿主上跑）同样都收到，但种类粗（多为 `Modify(Any)`），所以「推不推」不按种类、按指纹定（§4.35.4）；WSL2 的 `/mnt/c`（9p / drvfs）上一条事件都没有（§4.35.5 给警告）。macOS 没有实测。验证：`cargo tree -p crew-rs -e normal \| grep tokio` 无输出；`make check-all` exit 0 | 手写 inotify（`libc` 声明 + 读事件缓冲）：只解决 Linux，原生 Windows 的 `ReadDirectoryChangesW` 要 overlapped IO 与缓冲区解析、macOS 的 FSEvents 要 CoreServices 回调，三套 `unsafe` FFI 加递归监听的「新子目录补监听」正是「手写容易出错」；`notify-debouncer-mini` / `-full`：多一个 crate，而去抖之后仍要按指纹判断（`Access` 自激、Windows 种类粗），它省不掉这一层，`-full` 还要维护文件 id 缓存；serve 内定时比 mtime：本质是轮询，用户否决；写入方通知 serve（CLI / MCP 写完连上 serve 报一声）：stdio 模式的 serve 没有可被找到的地址，要在 `~/.crew` 放会合文件，且旧版本 crew 与手改文件都不会通知；`notify` 的 `macos_kqueue`：要给每个文件开描述符，文件多时撞上限 |

**前端依赖（不是 crate，不进 `Cargo.toml`；pnpm 项目在仓库根，见 §4.14）**：

| 包 | 状态 | 用途 / 理由 | 不选的替代 |
|---|---|---|---|
| `react` 19.3.1、`react-dom` 19.3.1（MIT） | 新增（§4.14） | 网页（`web/`）和桌面选择页（`desktop/ui/`）的视图层。要加 agent 协作图这类多状态的复杂视图，手写 DOM（原来的 `web/app.js`，1700 行）已经维护不动了，这是本次重写的起因 | 手写 DOM：即现状，改一个页面要在几个函数间同步状态；Preact：省几十 KB，但类型定义和生态要多绕一层，三个前端并行开发更认 React；Vue / Svelte：团队没有这套经验积累，且与 `desktop/ui` 复用组件要多配一层 |
| `vite` 8.3.8（MIT，打包器是 `rolldown`）、`@vitejs/plugin-react` 6.3.0（MIT） | 新增 | 两个入口（`web/`、`desktop/ui/`）的构建与 dev server：`/api` 代理到正在运行的 `crew serve`（§4.14），JSX、TS、CSS 一并处理。产物固定文件名、不拆 chunk，供 `include_str!` 嵌入 | 手写 esbuild 脚本：HTML 注入、CSS 提取、dev server 都要自己补，没有 HMR；webpack：配置重、构建慢；Rollup 直连：dev server 和 JSX 还要再接两层 |
| `typescript` 7.0.2（Apache-2.0）、`@types/react` 19.3.0、`@types/react-dom` 19.3.0 | 新增 | `tsc --noEmit` 严格模式检查（`make web-check`、`make check`）。`/api/*` 的响应类型是三个前端并行开发时的契约：谁改了字段，别人的 `tsc` 立刻报错 | 纯 JS + JSDoc：接口类型写不全，改字段名和可选性时不会报错；flow：生态已停 |
| CodeMirror 6：`@codemirror/state` 6.7.6、`view` 6.43.15、`commands` 6.11.1、`language` 6.13.1、`lang-markdown` 6.5.2，`@lezer/markdown` 1.8.1、`@lezer/highlight` 1.2.5、`@lezer/common` 1.5.6（MIT） | 已有，**改为 npm 依赖**（§4.9；原来由 `scripts/vendor-codemirror.sh` 生成 IIFE 单文件，现在随 `app.js` 一起打包） | 网页里 PROFILE.md 的「实时预览」编辑（类 Obsidian：直接在预览上改）。CM6 的文档就是 Markdown 源码本身，实时预览只是叠在源码上的装饰（隐藏标记、部件），保存的永远是源码，能做到字节级保真；Obsidian 的编辑器也是这么做的。只打包上面这些包，不用 `codemirror` 元包；不调用 `markdown()`（它会把 `lang-html` / `lang-css` / `lang-javascript` 一起拉进来，多约 150 KB），改用 `markdownLanguage` 的解析器自己组装。这些包由 Vite 打进 `web/dist/app.js`（单 chunk），不再单独 vendoring | 手写 `contenteditable`：光标、IME、撤销都要自己做，容易出错；ProseMirror / Milkdown / Toast UI 这类所见即所得：内部是文档树，保存时重新生成 Markdown，会改动用户没碰过的格式，破坏字节级保真，冲突差异也会失真；CDN：CSP（`default-src 'self'`）和离线使用都不允许；`codemirror` 元包：带自动补全、lint、搜索等用不到的东西 |
| `@xyflow/react` 13.0.3（MIT；传递依赖 `@xyflow/system`、`zustand`、`classcat`、`d3-zoom` / `d3-drag` / `d3-selection` 等，均为 MIT 或 ISC） | 新增（§4.16 FL3，用户 2026-11-25 拍板） | 协作图的画布：缩放 / 平移、节点端口（`Handle`）、自定义曲线边（`BaseEdge` + 自己算的贝塞尔，§4.16「改版」）、节点可 Tab 聚焦。原来自绘 SVG 的 `FlowCanvas.tsx` 有 749 行，布局与走线没有测试覆盖，用户反馈「太乱」。上游修过严格 CSP 下的内联样式问题（PR #5151 / #5271），节点定位走 React `style`（CSSOM，CSP 不拦），不注入 `<style>`；调研实测 `default-src 'self'` 下 0 违规（`crew-rs-runs/flow-lib/artifacts/csp-results.json`）。只 import `dist/base.css`（结构样式），颜色在 `app.css` 用 `--xy-*` 覆盖成主题 token。代价：`app.js` 约 +86 KB gzip | 继续自绘 SVG：缩放、平移、键盘、标签避让都要自己补，等于重写一个小号 react-flow；`@antv/g6`：+421 KB，源码用 `innerHTML` 注入 `<style>`；`@antv/x6`：实测 2 条 CSP 违规；`cytoscape`：实测注入 `<style>`，被拦后容器退化；`mermaid`：实测 64 条违规、+1.5 MB |
| `@xterm/xterm` 6.0.0（MIT）、`@xterm/addon-fit` 0.11.0（MIT） | 新增（§4.23 M1，用户 2026-11-27 拍板） | 网页里的只读终端画面：VT 转义、光标定位、颜色都由它解析，crew 这边只搬字节。两者都无传递依赖；实测 `app.js` gzip +82 KB（基线 302,674 B → 387,243 B）。`addon-fit` 量面板能放多少格（`proposeDimensions()`），终端就排成这么多行列（M1.5 起，§4.23 第 5 条） | 自绘 VT 解析器：转义序列、宽字符、备用屏都要自己实现，等于重写一个小号终端；`@xterm/headless`：只算屏幕不渲染，还得自己画；`hterm`：无 npm 包、API 是全局单例 |
| `@xterm/addon-webgl` 0.19.0（MIT）、`@xterm/addon-unicode-graphemes` 0.4.0（MIT） | 新增（§4.23 M1.5，Commander 2026-11-27 批准；照 doctly/switchboard 的做法） | 网页终端的渲染质量。`addon-webgl`：字形画进 WebGL 画布，整屏重绘（TUI 刷新、滚动）不再逐格改 DOM；拿不到 WebGL 上下文或上下文丢失时退回 xterm 自带的 DOM 渲染。`addon-unicode-graphemes`：按 Unicode 15 的字素簇算宽度，中文、emoji（含 ZWJ 组合、肤色修饰）占的格数和终端里的程序算的一致，否则 TUI 的边框会错位。两者都无传递依赖，不注入 `<style>`、不用 `eval` / wasm / worker，CSP 指令集不变；实测 `app.js`（`gzip -9`）389,478 → 432,282 B（+42,804 B，含本节的尺寸跟随与 M2 接管输入代码），Commander 2026-11-28 确认体积不作约束 | 只用 DOM 渲染：能用，但整屏重绘时每格一个 `<span>`，大面板上滚动和 TUI 刷新明显卡，字形靠浏览器逐格排版；`@xterm/addon-canvas`：xterm 6 已移除 2D canvas 渲染器，没有与 6.0.0 配套的版本；`@xterm/addon-unicode11`：只到 Unicode 11、不认字素簇，ZWJ emoji 仍算错宽度；不加 unicode 插件：xterm 默认按 Unicode 6 算宽度，较新的 emoji 一律算 1 格 |
| `@xterm/addon-web-links` 0.12.0（MIT） | 新增（§4.23 第 15 项，Commander 2026-12-03 预先同意这一个官方插件） | 认出终端普通文本里的 http(s) 地址：悬停下划线、Ctrl / Cmd+单击打开，规则与 OSC 8 链接共用（`links.ts`）。与 xterm 6.0.0 同一批发布（2025-12-22），无传递依赖，产物约 3 KB，不注入 `<style>`、不用 `eval`，CSP 不变 | 自写正则 + `registerLinkProvider`：要自己处理折行（地址跨行）、结尾标点、括号配对和宽字符的列换算，官方插件已经处理了，几十行插件不值得重写；`linkify-it` 一类通用库：体积大，还得自己接 xterm 的坐标 |
| `@dagrejs/dagre` 3.1.4（MIT；传递依赖 `@dagrejs/graphlib` 4.0.8，MIT） | 新增（§4.16 FL3） | 分层布局：「树」「阶段」两种都由它摆坐标。纯计算、不碰 DOM，`node --test` 直接测；约 +17 KB gzip。只在 `web/src/flow/model.ts` 的 `layoutFlow()` 里调用，换布局库只改这一个函数 | `elkjs`：EPL-2.0（弱 copyleft）且约 450 KB gzip，它的端口约束与绕障走线本图用不上；`d3-dag`：MIT、+30 KB，20 节点规模下分层质量看不出优势，留作备选；libavoid（绕障走线）：LGPL，且要单独的 wasm 资产，破坏单 chunk 嵌入；继续用从 agent-flow 移植的 `shapes.ts`：没有交叉最小化，40+ 节点时边交叉多 |

| `lucide-react` 1.88.0（ISC）+ `@radix-ui/react-{tooltip,dropdown-menu,switch,tabs}`（MIT，1.4.3 / 2.2.3 / 1.4.3 / 1.2.3） | 新增（用户 2026-12-07 批准；调研报告 `~/.crew/reports/ui-lib-research.md`） | 图标与少量交互原语。图标：界面上那十几个 Unicode 字形（`❯ ❏ ◇ ⚙ ▾ ▸ ◐ ▲ ✓`）换成矢量图标，窗口按钮、`PinGlyph`、`FullscreenGlyph` 这类手画的保留，**以后不再手画字形**。例外：`web/src/widgets/agentIcon.tsx` 的 pi / claude / codex 品牌图标（用户 2026-12-08；lucide 没有品牌标志），形状拷自 herdr-app 的 `defaults/icons/`，claude / codex 来自 LobeHub icons、pi 是 pi 项目自己的标志，均 MIT，许可证在 `web/NOTICE-agent-icons.txt`。原语：提示（tooltip）、下拉菜单、开关（switch）、标签页（tabs）用 Radix 的无样式原语，样式仍只写在 `web/src/app.css`，挂 `data-state`。实测（Vite 8.3.8 + React 19.3.1，复刻单 chunk 配置，基线 = 现有手写 DOM 的 gz 67,598 B）：40 个图标 +4.2 KB gzip；四个 radix 包合计 +38.5 KB gzip。**CSP 上这四个包不是一个待遇**：`tooltip` / `tabs` / `switch` 不依赖 `react-remove-scroll`，严格 `style-src 'self'` 页 0 违规、不需要 nonce；`dropdown-menu` 经 `@radix-ui/react-menu` 依赖 `react-remove-scroll` → `react-style-singleton`（`document.createElement("style")` 注入 `overflow: hidden` 规则，nonce 只来自 `get-nonce`，我们没调 `setNonce`），**模态**打开（`DropdownMenu.Root` 的默认 `modal`)时必被 `style-src-elem` 拦；`modal={false}` 走 `MenuRootContentNonModal`，`disableOutsideScroll: false`，不挂 `RemoveScroll`，0 违规（2026-12-07 评审 I1 实测 `react-menu/dist/index.mjs:31,158,230`）。所以规则是「下拉菜单只许 `modal={false}`」（§4.14）。今天页面上还没有 `DropdownMenu`，tree-shake 后它不进产物。由 `web/src/arch.test.ts` 与 verify-crew 的 CSP 检查盯着（§4.14） | 不选：MUI（+84.8 KB 且要 `@emotion/react` + `@emotion/styled` 运行时注 style）、Mantine（+84.3 KB，peer 钉 `react ^19.2.0`）、Chakra（+119.1 KB）、antd（+154.1 KB，46 条加载即违规）、Fluent（+100.5 KB，18 条）、shadcn/ui（价值在 Tailwind 类名串，要第二套样式系统，JS + CSS +56.4 KB）、Base UI（同面 +22.7 KB，Tooltip 无 `role="tooltip"`）、Ark UI（+67.7 KB，只在要 TreeView / Splitter 时才划算）、Ariakit（没有 Switch 导出、Arrow 漫游不生效）、Headless UI（2026-04 起停更）、`@vscode-elements`（Shadow DOM，`app.css` 管不到内部）、`@mui/icons-material`（10 个图标 +28.2 KB）、codicons（字体是第 3 个产物文件 + CC-BY 署名义务）。**Radix 的 `select` / `dialog` / `popover` 不取**：三个包都会拉 `react-remove-scroll`，且没有「非模态」这个出口（select / dialog / popover 都要锁滚动或锁焦点，注 `<style>` 只能靠 nonce 手术），原生 `<select>` 与原生 `<dialog>` 保持现状 |

协作图（§4.16）的画布用 `@xyflow/react`、布局用 `@dagrejs/dagre`（见上表，2026-11-25 起；此前是自绘 SVG + 从 agent-flow 移植的 `web/src/flow/ported/`，已随换库删除）。接口 JSON 用已有的 `serde_json`。布局与模型纯函数的单元测试用 Node 内置的 `node --test`（`make web-test`），类型来自已有的 `@types/node`，不选 vitest（新依赖，而被测的只是纯函数）。

**前端构建规则**（§4.14 有完整流程）：

- pnpm 项目在仓库根：`package.json`、`pnpm-lock.yaml` 入库，`packageManager` 字段锁 pnpm 版本。`node_modules/`、`desktop/ui/dist/` 一律不入库（`.gitignore`），做法同 cc-switch / clash-verge。
- `make web` = `pnpm install --frozen-lockfile && pnpm build`，把选择页和员工界面一起构建进 `desktop/ui/dist/`（2026-12-03 起，§4.31）；`make check`、桌面外壳与安装目标先跑它。**编译 crew 不再需要 Node**：主 crate 不嵌入前端产物（`arch_tests::main_crate_embeds_no_web_assets`），`make cli` / `test` / `clippy` / `install-linux` 只要 cargo；构建 app 需要 Node（≥ 22.12，写进 `package.json` 的 `engines`）和 pnpm 10（`packageManager` 锁定版本）。
- 产物文件名固定：`desktop/ui/dist/index.html` + `chooser.js` / `chooser.css`（选择页），`app.html` + `app.js`（单 chunk）/ `app.css`（员工界面），由 `desktop/tauri.conf.json` 的 `frontendDist` 打进 app。
- **不放宽 CSP**：`build.modulePreload.polyfill = false`、不拆 chunk，产物里没有内联 `<script>`；页面只引用 `module` 脚本；CodeMirror 的样式用 Tauri 注入的 style nonce（`__TAURI_STYLE_NONCE__`）。检查在前端的打包测试里（`make web-bundle-test`，在 `make check` 里），防止升级 Vite 后悄悄带进内联代码。
  - **经批准的例外（用户 2026-12-09 批准，crew-rs#327）**：`desktop/tauri.conf.json` 的 `img-src` 从 `'self'` 改为 `'self' blob:`，只加 `blob:` 这一项。用途：worktree 改动页的 SVG 预览，SVG 字节经 IPC 取来、包成 Blob，以 `<img src="blob:…">` 显示（`<img>` 里的 SVG 不执行脚本、不取外部资源，不内联成 HTML）。位图预览不需要它（`createImageBitmap` 画进 `<canvas>`，见 `web/src/changes/ImageDiff.tsx`）。不加 `data:`、远程地址或 `*`。`web/bundle.test.ts` 断言 `img-src` 恰为 `'self' blob:`，多出或少了都会失败。AGENTS.md 的「CSP 不放宽」规则不变，这一项是其下唯一的例外。
- `cargo test` 不联网、不跑 pnpm，也不读前端产物。`make web` 是唯一访问 npm registry 的地方。
- **许可证随产物一起分发**：打包器会把版权注释删掉，而 React、CodeMirror 等全是 MIT（要求随分发带上声明）。`web/vite.config.ts` 里的 `crew-licenses` 插件在 `generateBundle` 时从模块图取打进产物的包，把各自的 LICENSE 原文写进 `web/LICENSES.txt`（入库，改依赖后 `make web` 自动重写）。前端打包测试（`make web-bundle-test`）确认关键包在里面，防止有人去掉插件后悄悄丢掉声明。不是 npm 包、随源码带入的品牌图标（`web/src/widgets/agentIcon.tsx` 的 pi / claude / codex）原文放在 `web/NOTICE-agent-icons.txt`，同一插件把它接在 `LICENSES.txt` 末尾；`LICENSES.txt` 仍由构建生成，不手改。

**token 随机源不引入 crate**：`crew serve` 的 token 在 unix 上读 `/dev/urandom` 32 字节（内核 CSPRNG，Linux / macOS / WSL 都有）。不选 `getrandom`：当前 crate 只在 unix 上构建（W1 之前不做 Windows 原生移植），为一个函数引入 crate 不划算；不选 `std::hash::RandomState`：文档只承诺“随机种子”，不承诺密码学强度，进程内多个实例的种子还彼此相关。非 unix 平台上 `crew serve` 现在直接报错并给提示；W1a（§4.11）在 Windows 上接 `BCryptGenRandom`（`BCRYPT_USE_SYSTEM_PREFERRED_RNG`），放进下面的 `src/infra/sys.rs`，仍不引入 `getrandom`。

**平台系统调用不引入 crate**（W1 起）：W1 需要的系统调用只有几个，都在 Windows 上——`BCryptGenRandom`、`OpenProcess` + `GetExitCodeProcess` + `CloseHandle`（§3.6 按 pid 判断进程是否还在）、`SetConsoleCtrlHandler`（前台模式等待 agent 时忽略 Ctrl-C）。unix 上前台交互的作业控制（§3.4，2026-11-30）另用 `signal`、`kill`、`getpid`、`waitpid`、`raise`，手写声明集中在 `src/launch/exec/job.rs`（`#[cfg(unix)]`）；测试用的伪终端用 `posix_openpt`、`grantpt`、`unlockpt`、`ptsname_r`（`tests/common/pty.rs`，只在 Linux 测试里）。Windows 的全部手写 `extern` 声明，集中在新模块 `src/infra/sys.rs`（`#[cfg(windows)]`），每个函数注明安全前提并有单元测试；`src/main.rs` 已经这样声明过 `signal`。2026-11-23 用最小 crate 实测：这几个 Windows 函数在 `x86_64-pc-windows-gnu` + mingw 下链接通过（`BCryptGenRandom` 需要 `#[link(name = "bcrypt")]`），拷到 Windows 上运行正确。不选 `libc` / `windows-sys`：每个平台只用到五六个签名稳定的函数（unix 的信号号、`WCONTINUED` 在 Linux / macOS 不同，按 `target_os` 写常量），`windows-sys` 体积大、编译慢；不选 `getrandom`：理由同上一段。系统调用超过十个、或需要结构体布局复杂的 API（例如 ACL）时，再按本节流程评估 `windows-sys`。

**文件版本号不引入 crate**：S2 的并发冲突检测用 64 位 FNV-1a 内容哈希（约 10 行）。它只用来发现“别处改过这个文件”，不是安全边界，碰撞的后果是少报一次冲突；不选 `sha2` / `blake3`：为一个非安全用途的哈希引入 crate 不划算；不选 mtime + size：同一秒内改两次、或者改后长度相同，都会漏报。

明确**不引入**：

- `rmcp` / `tokio`（主 crate）：MCP 只需要一个单线程逐行读写的 stdio 循环，用 `serde_json` 手写约 300 行。引入 rmcp 会带来 tokio、schemars 等几十个依赖，以及异步编译成本。
- `fs4` / `fd-lock`：std 的 `File::lock` 已经够用。
- `thiserror`：错误类型只有一个结构体加一个枚举，手写 `Display` 就够了。
- `assert_cmd` / `insta`：集成测试用 `std::process::Command` 加 `env!("CARGO_BIN_EXE_crew")`，期望值直接写在测试里。
- `git2`：项目根只需要调一次 `git rev-parse`，直接调 git 可执行文件。
- `cargo-dist`、HTTP 客户端（`ureq`、`reqwest`）、`sha2`、`flate2`、`tar`、`zip`（§4.41，ADR 0012 §2.1、§2.5）：没有 CI 后 dist 只剩生成安装脚本与清单，而它的安装脚本只装 CLI、装到 `CARGO_HOME`，Windows 上会多出一份与 app 不同步的 `crew.exe`；下载交给 `curl`（同 §4.37），校验与解包交给安装脚本，crew 只负责下载并运行目标版本的安装脚本，一键安装与自更新是同一条路径。
- 分屏 / 停靠布局库（前端；`react-resizable-panels`、`allotment`、`dockview`）（§4.26，2026-11-30）：前两个用嵌套 DOM，在面板上再拆分会换掉终端组件的父节点、把它卸载重建（WS 重连、闪屏、WebGL 重开）；`dockview` 自带数据模型、标签 UI 和序列化格式，会成为工作区模型本身，内容唯一、停放、按名接回都要绕着它的事件写。分屏树是纯数据 + 纯函数（可 `node --test`），分隔条照 `web/src/shell/AsideHandle.tsx` 的指针捕获写法手写。

**桌面外壳的依赖（只在 `desktop/`，D1 引入）**：

| crate | 状态 | 用途 / 理由 | 不选的替代 |
|---|---|---|---|
| `tauri`（2.12，开 `tray-icon`；构建依赖 `tauri-build` 2.7） | 新增（D1），**只在 `desktop/`** | 窗口、系统 WebView（Windows WebView2 / macOS WKWebView / Linux webkit2gtk）、托盘、子进程管理。带来 tokio，这是「不引入异步运行时」唯一允许的例外 | Electron：自带 Chromium，体积大，还要 node 工具链；直接用 `wry` / `webview` crate：托盘、单实例、更新都要自己写；不做外壳、只用浏览器：做不了选运行位置和子进程生命周期 |
| `tauri-plugin-single-instance`（2.5） | 新增（D1），**只在 `desktop/`** | 第二次启动时把已有窗口拿到前台，而不是再拉起一个 `crew serve` | 自己用锁文件或命名管道实现：三个平台各写一遍 |
| ~~`tauri-plugin-updater`~~ | **不引入**（§4.41，ADR 0012 §2.6） | app 的更新改由外壳运行当版的 `install.ps1`（`desktop/src/update.rs`，System32 的 `curl.exe` 下载，不加 crate） | 不选它的理由：要一对更新签名密钥（私钥丢了就再也推不了更新给已装的用户）；它按自己的方式结束 app 再跑 NSIS，员工的 `crew.exe mcp` 开着时我们的安装包仍会拒绝；只覆盖 Windows（不出 AppImage / macOS app）；带进 HTTP 客户端与签名校验依赖 |
| `toml_edit` 0.25（默认 feature `parse` + `display`；不开 `serde`） | 新增（§4.36 AT1，2026-12-08 批准），**只在 `desktop/`** | 读写 `app.toml` 并保留注释、键顺序与不认识的键：`DocumentMut` 只改被操作的键，其余字节原样；解析错误带字节位置（外壳转成行列）。`Cargo.lock` 已有 0.25.19（经 `proc-macro-crate` 3.5），预计不新增包，实现时以 `cargo tree -p crew-desktop -e normal -i toml_edit@0.25 --depth 1` 核对只有一个 0.25 版本（不带 `@0.25` 会因 tauri 另带的 0.19 / 0.20 报 ambiguous）；主 crate 不用它 | `toml`（serde）往返：丢注释、重排键；`taplo`：面向格式化器与 LSP，依赖多；页面里用 JS 库（`smol-toml` 只解析、写回丢注释，`toml-patch` 保格式但维护少）：外壳为 `[location]` 与首帧本来就要解析，两套解析器会对同一文件给出不同结论（§4.36.3）；手写：TOML 的字符串转义、点分键、表数组规则多 |
| `notify` 8.2（默认 feature；不开 `serde`、`crossbeam-channel`、`macos_kqueue`） | 新增（§4.36 AT2，2026-12-08 批准），**只在 `desktop/`**，与主 crate 同一版本 | 监听 app 配置目录（不递归），手改 `app.toml` 即时生效（§4.36.6）。平台机制与实测同上面主 crate 那一行（§4.35）；外壳不依赖主 crate，借不了 `src/infra/watch.rs`，在 `desktop/src/appwatch.rs` 另写名字过滤与去抖（约 80 行）。`Cargo.lock` 已有 8.2.2 及各平台传递依赖；外壳 `rust-version` 1.90 可用 8.2（9.0 要 1.91，且与主 crate 同版本少一份编译） | 定时比 mtime：轮询；窗口获焦重读：编辑器与 app 并排时看不到变化；`tauri-plugin-fs` 的 watch：要给页面开文件系统权限，内部也是 `notify`；手写三个平台的系统接口：同 §4.35 那一行 |

**安装包工具（不是 crate，不进 `Cargo.toml`；D1 续「自带 crew」引入）**：

| 工具 | 用途 / 理由 | 不选的替代 |
|---|---|---|
| NSIS 的 `makensis`（3.x，Ubuntu 包 `nsis` + `nsis-common` 3.09） | 把交叉编译好的 `crew-desktop.exe`、`crew.exe`、`WebView2Loader.dll` 打成一个按用户安装的 `setup.exe`（`desktop/installer/crew.nsi`，约 100 行）。makensis 是 Linux 原生程序，在 WSL 里直接跑，不需要 Windows 工具链。`scripts/desktop-installer.sh` 先找 `$MAKENSIS` 和 PATH 上的 `makensis`；都没有且有 `apt-get` 时，用 `apt-get download` 把这两个包下载到 `target/tools/nsis/` 并 `dpkg -x` 解开，以 `NSISDIR` 指向解开的数据目录运行，**不需要 sudo、不改系统** | `tauri build` + `bundle.externalBin`：要装 `cargo-tauri`（几百个依赖，编译十几分钟）；Tauri 官方的 Linux→Windows NSIS 交叉构建走 `cargo-xwin` + `x86_64-pc-windows-msvc`，要下载 MSVC CRT / Windows SDK（需接受微软许可），而我们 D1 起一直用 `x86_64-pc-windows-gnu` + mingw，换 target 等于重新验证一遍 Windows 构建；它最后同样调用 makensis，只是多一层生成。WiX / MSI：只能在 Windows 上构建（或要 wine），per-user MSI 写法也更绕。Inno Setup：同样只有 Windows 版 |

**发布工具（不是 crate，不进 `Cargo.toml`；§4.41 引入，只在发布机上需要，`make check` 不需要）**：

| 工具 | 用途 / 理由 | 不选的替代 |
|---|---|---|
| rustup target `x86_64-unknown-linux-musl` | Linux CLI 发布成静态链接的二进制，不挑发行版的 glibc（本机 glibc 2.39 上编的 gnu 二进制在 2.35 的系统上可能起不来）；主 crate 的 normal 依赖没有要编 C 的 crate，只要 rust-std，不要 musl-gcc（2026-12-14 实测：`static-pie linked`，`crew --version`、`crew lint` 正常，附 ADR 0012 附录 B） | `x86_64-unknown-linux-gnu`：受构建机 glibc 版本限制；cargo-zigbuild 的 `gnu.2.17`：多一个 zig，仍是动态链接 |
| `gh`（GitHub CLI，本机 2.106.1） | 闸门之后建草稿 release、上传资产、核对、公开（`gh release create/upload/view/download/edit`）；闸门之前只读（`gh auth status`、`gh repo view`） | 直接调 GitHub REST：要自己处理上传地址、鉴权与重试；cargo-dist / CI：用户决定不做 CI（ADR 0012 §2.1） |
| `zig` + `cargo-zigbuild`（**可选**） | 在 WSL 里交叉编译 macOS CLI；缺了就跳过 macOS，清单与说明写 `missing`。另要 macOS SDK（`SDKROOT`）：主 crate 在 macOS 上链接 CoreFoundation / CoreServices（`iana-time-zone`、`notify`），zig 不带这两个 framework（ADR 0012 附录 B 实测）；SDK 来自 Xcode、受 Xcode 许可约束，用户 2026-12-14 定本轮不放 SDK（ADR 0012 Q3），所以本轮实际跳过 macOS | osxcross：同样要 SDK，还要自己编 cctools 与 clang；cargo-dist：要 macOS 主机或 CI |
| `python3`（本机已有；`scripts/lib/target-dir.sh`、`win-test.sh` 早就在用） | 发布脚本里：写 `crew-release.json` 并核对、解析 Mach-O 的 CPU 与签名、`scripts/release/third-party-licenses.py` 收集 Rust 依赖的许可证文件、解析 `gh --json` 的输出 | `jq`：要另外安装；shell 里手拆 JSON 容易错 |
| `sha256sum`、`script`（coreutils、util-linux） | 发布脚本算校验和；`make release-test` 用 `script` 给闸门测试一个伪终端 | — |

- `desktop/` 是 workspace 成员但**不在 `default-members`**：根 `Cargo.toml` 在 D1 加 `[workspace] members = [".", "desktop"]`、`default-members = ["."]`。根目录的 `cargo fmt --check` / `cargo clippy --all-targets` / `cargo test` 只处理主 crate，不编译 Tauri（Linux 上它要 webkit2gtk 系统库）；外壳有自己的检查命令（§4.12，AGENTS.md）。
- `desktop/` 不依赖主 crate（DESIGN 第 15 条），和 `crew` 只通过子进程的 stdout 与 HTTP 交互。
- workspace 共用一个 `Cargo.lock`，Tauri 的传递依赖会出现在里面；主 crate 是否干净只看 `cargo tree`，不看锁文件。
- 验证（D1 及之后每次改依赖）：
  - `cargo tree -p crew-rs -e normal | grep tokio` 无输出（主 crate 仍不引入 tokio；2026-11-23 在 `7696a66` 上实测为空）。
  - `cargo tree -p crew-desktop -e normal --prefix none --format '{p}' | grep '^crew-rs '` 无输出（外壳不依赖主 crate）。不用 `grep -w crew-rs`：`crew-desktop` 那一行带着它的路径，而仓库目录本身叫 `crew-rs`（或 `crew-rs-wt`），`-w` 把短横线当词边界，会误报（D1 实测）。
  - `cargo metadata --no-deps --format-version 1` 的 `workspace_default_members` 只有主 crate。
  - 在没有 webkit2gtk 开发包的 Linux 上，根目录三条检查命令仍全部 exit 0。

**i18n 不引入依赖**（2026-11-25，DESIGN 第 21 条）：Rust 源码只写英文，没有运行时语言切换，所以 Rust 侧不需要任何 i18n crate；前端的词典、`t()`、复数用手写的 `web/src/i18n/core.ts`（`Intl.PluralRules`、`Intl.DateTimeFormat` 是浏览器内置）；检查工具 `scripts/i18n.mjs` 只用 Node 标准库。不选的替代：

| 方案 | 不选的原因 |
|---|---|
| `rust-i18n` / `fluent`（Rust） | 用户决定 CLI 只要英文，Rust 不做多语言，引入只会多一层查表；`fluent` 还要带 `unic-langid` 等一串依赖 |
| `i18next` / `react-i18next`（前端） | 英文原句写在代码里，中文词典是以英文原句为 key 的扁平对象，`t()` 加复数手写几十行（2026-11-26 起照 Kanzo 的做法）；i18next 的命名空间、后端加载、插件体系用不上，却要整份打进单 chunk |
| 构建时生成多语言产物 | CSP 要求单 chunk、文件名固定（`app.js`），按语言拆产物要改 `include_str!` 和路由，收益只是省十几 KB |

`chrono`、`serde_json`、`tempfile` 已经在本机 cargo 缓存里，离线也能构建。`regex-lite` 需要联网拉取一次。

## 3. 关键实现约定

以下是实现细节，不需要用户拍板，这里直接定下。涉及用户决定的部分标了 `Q<n>`，按 QUESTIONS 的推荐方案先写；用户改了决定，就回头改本节。

### 3.1 退出码与输出

- 退出码：`0` 成功；`1` 校验失败 / 拒绝；`2` 用法错误（clap）；`3` 外部命令失败（hc、git、agent 二进制找不到）。
- stdout 只输出结果；进度、警告、错误写 stderr。列表和查看类命令（`staff`、`mem list`、`mem search`、`mem log`、`agents`、`lint`、`run`）都支持 `--json`。
- 错误格式是 `crew: <问题>` 加一行 `hint: <下一步怎么做>`（2026-11-25 起，原来是 `提示：`；DESIGN 第 21 条）。`Error.hint` 必填，类型上强制，构造函数要求传入 hint。`Error::context` 用 `: ` 拼接；`Error::io` 拼成 `failed to <action> <path>: <err>`（`action` 写英文动词原形）；`Error::toml_parse` 拼成 `<file>: parse error at line <n>: <原因>`，仍不回显源文本。英文写法见 `docs/i18n/style.md`。
- `--json` 和 `/api/*` 里的说明性字段（`message` / `hint` / `note` / `reason` / `error`）只给人看，取值可能随文案调整而变；机器判断只看枚举字段（`kind`、`status`、`level` 等）和结构。
- 内部错误的 hint 分两套措辞：L3 的 `view::INTERNAL_HINT`（`this is an internal crew error; report it with the request or command that triggered it`）给 `launch`、`serve`、`mcp` 等 L3 / L4 模块用；L1 / L2 模块不能依赖 L3 的 `view`（§1 层号表），所以 `memory`、`agent` 各自维护一份措辞稍窄的常量（`memory`：`... report it together with the command that triggered it`；`agent`：`... report it with the command that triggered it`）。改一套不会带上另一套。

### 3.2 数据写入

- **原子写**：`fsutil::write_atomic(path, bytes)`。在同一目录建临时文件 `.<name>.tmp-<pid>-<rand>`，写入后 `sync_all`，`rename` 覆盖，再 fsync 父目录。失败时删掉临时文件。
- **文件锁**：`StaffLock::acquire(home, staff)` 对 `staff/<name>/.lock` 用 `File::lock()` 加独占锁，guard 析构时释放。所有写 `memory.toml`、`memory.log` 的操作都必须持锁，顺序是“拿锁 → 读 → 校验 → 写日志 → 写文件”。拿锁在库的写入函数里（`memory::log::transact`、`manage` 的写操作），CLI、MCP、serve 只调用它们、不出现 `StaffLock`，由 `arch_tests::shells_do_not_take_staff_lock` 检查。读注入（`crew run`）不加锁，因为原子 rename 保证读到的是完整的快照。锁超时：`try_lock` 每 100ms 重试一次，最多 10s，超时报错，提示“另一个 crew 进程正在写 <staff>，稍后重试”。
- **记忆日志**：`memory.log` 是 JSONL，每行一次操作：`{"op":"20261122-215834-ab12","ts":"…+08:00","by":"<staff>|human","action":"add|update|retire|undo","id":"7f3a","before":{…}|null,"after":{…}|null,"undo_of":null}`。写入顺序：先追加日志，再原子替换 `memory.toml`。崩溃时最多留下一条“有日志、没生效”的记录，undo 前会对比当前状态，所以会拒绝这条记录，不会误改。
- **undo**：`crew mem <s> undo [<op>]`，省略 `<op>` 时撤销最近一条还没被撤销的操作。只有当条目的当前内容等于该操作的 `after` 时才执行，否则拒绝，并提示先看 `crew mem <s> log`。undo 本身也写一条日志，可以再撤销。
- **凭据扫描**：`secrets::scan(text) -> Vec<Hit>` 沿用 teamup SPEC §4 的 7 条模式（放过 40 位 git SHA）。所有写入路径都要扫：hire 写 profile / PROFILE.md、mem add / update。lint 也扫已有文件。命中就拒绝写入，不落盘。报错只给行号和模式名，不回显命中的原文。

### 3.3 名字与项目

- 员工名：`^[a-z][a-z0-9_-]{0,15}$`，必须和目录名一致。
- 记忆 id：4 位小写 hex，同一员工内唯一，随机生成，冲突就重新生成。
- project-key 与项目根按 Q1：`git rev-parse --path-format=absolute --git-common-dir` 取主仓库根，所以各 worktree 共用同一个 key（worktree 放在项目根的 `.crew/worktrees/<slug>`，被项目的 `.gitignore` 忽略；DESIGN 第 4 条、AGENTS.md「Git · worktree」）。不在 git 仓库里时用 cwd 本身，并在 stderr 警告。规范化规则：去掉开头的 `/`，每个路径分量里 `[A-Za-z0-9._]` 以外的字符换成 `_`，分量之间用 `-` 连接。（2026-11-27 前交接文件第一行还写项目根，用来发现 key 相撞；交接已取消，§4.22。）
- **原生 Windows 上的规则**（W1a，§4.11 第 9 项）。上面的 unix 规则在 Linux / macOS（含 WSL2）上一字不变；下面只在原生 Windows 上生效。原生 Windows 和 WSL 是两份数据（DESIGN 第 16 条），两边的 key 不需要互通。
  - **项目根的写法**：git 在 Windows 上返回 `C:/Users/u/app`，`canonicalize` 返回 `\\?\C:\Users\u\app`。项目根统一成「去掉 `\\?\` 前缀、分隔符用 `\`」的普通写法：`\\?\C:\…` → `C:\…`，`\\?\UNC\srv\share\…` → `\\srv\share\…`；盘符大写。`--json` 里的 `root` 用这个写法。
  - **project-key**：在上面的写法上按分量计算。盘符记为一个分量（只有字母，`C:` → `c`）；UNC 路径以 `unc`、服务器名、共享名三个分量开头；之后的分量照 unix 规则换字符；`/` 和 `\` 都算分隔符；**整个 key 转成 ASCII 小写**（NTFS 默认不区分大小写，`c:\users\U\App` 与 `C:\Users\u\app` 是同一目录，必须同一个 key）。例：`C:\Users\u\my app` → `c-users-u-my_app`；`D:\` → `d`；`\\srv\share\x` → `unc-srv-share-x`。盘符 key 的第一段是单个字母、UNC 的是 `unc`，两者不会相撞；不同盘的同名目录也不会相撞（unix 规则直接套用会丢掉盘符）。`\\.\` 设备路径不是项目目录，按普通字符处理即可，不专门支持。
  - **路径匹配**（profile 的 `projects`、记忆的 `project`）：两边先按上面的写法规范化（去 `\\?\`、`/` 与 `\` 等价），再逐分量比较，**忽略 ASCII 大小写**；`*` 分量的含义不变。`projects` 里写 `C:/a/*`、`c:\a\*` 都可以；`/a` 这类没有盘符的路径在 Windows 上不是绝对路径，按现有校验拒绝。
  - **与现有 unix key 的兼容**：unix 上的计算和匹配不变，hc label 不受影响。Windows 规则写成平台从参数传入的纯函数，Linux 的 `cargo test` 里也测（`project::tests::windows_key_drive_unc_and_case`、`project::tests::windows_paths_match_ignoring_case_and_separator`、`project::tests::windows_root_strips_verbatim_prefix`）。

### 3.4 上岗参数（`crew dispatch` / `crew run`）

```
crew dispatch <staff> --task <file> [--cwd DIR] [--report-to ADDR] [--name N] [--dry-run] [--json]
crew run <staff> [agent 参数…]      # 前台交互模式：员工名之后的参数全部原样交给 agent
```

- **两个子命令**（2026-12-01 起；用户 2026-11-30 原话：「你直接抛弃run后面所有的参数，run就只有一个功能就是运行agent，你直接把参数位给agent用」，随后「crew run 参数一律原样传给 agent，不拒绝任何参数（含 -r/-c）」；不要 `--`；2026-12-01 确认在最新 main 上重新对齐后合并）：
  - `crew dispatch` 就是原来的 `crew run --task`：参数、`--dry-run`、`--json` 的字段（`staff`、`instance`、`address`、`project_key`、`cwd`、`sent`、`prompt_bytes`、`session`）、人读输出、退出码都不变，只换了子命令名（`src/cli/dispatch.rs`）。`crew revive` 走同一套 `run::plan`，提示里建议的命令改成 `crew dispatch …`。
  - `crew run <staff> [参数…]` 只做一件事：在当前目录、当前终端前台运行该员工的 agent。员工名之后的**所有**参数（含 `--help`、`-r`、`-c`、`--model`）原样接在 agent argv 最后（`profile.args` 之后），crew 不解析、不按黑名单拒绝，和 crew 注入的参数重复或冲突时由 agent 自己处理（`agent::launch` 末尾追加 `Ctx::agent_args`；派活没有这个入口）。`profile.args` 仍按黑名单检查。`crew run --help`（写在员工名前）仍是 crew 自己的帮助。原来前台的 `--cwd`、`--dry-run`、`--json` 删掉：换目录先 `cd`；要看 argv 用 `crew dispatch … --dry-run`（派活的），或把 `CREW_PI` 等指向一个记录参数的程序。
  - **旧用法的判断**（`run::refuse_old_run_flags`）：只看员工名之后的**第一个**参数；它是 `--task`、`--report-to`、`--name`、`--cwd`、`--dry-run`、`--json` 之一（含 `--task=…` 这种写法）时，按用法错误拒绝（exit 2，什么都不启动），hint 写出对应的 `crew dispatch` 用法和「换目录先 cd」。不在第一位的照样透传（`crew run x -v --task y` 把 `-v --task y` 交给 agent）。理由：第一个参数是这些时几乎一定是照旧用法派活，透传给 agent 只会得到 agent 看不懂的报错。

- **前台交互模式**（`crew run`）：校验、系统提示、skill、MCP 注册都和派活模式一样，区别是：不发首条消息（适配层省略末尾的 `-- <msg>`）；在当前目录下启动 `env PATH=… CREW_HOME=… CREW_STAFF=… <agent> <适配层参数…> <profile.args…> <透传参数…>`，员工占用当前终端；系统提示在「成员规程」之后多一段 `## 本次会话`，说明任务由用户在对话里给、结果直接在对话里回复、不执行 `hc send`。**在 hc 终端里**（`$HC_TERMINAL_ID` 非空，DESIGN 第 22 条）**且 stdin、stdout 都是终端**：启动 agent 前先给当前终端打上和派活同一套 label（`crew=1`、`crew.staff=<s>`、`crew.project=<key>`，以及 `--label` 追加的键）再加 `crew.interactive=1` 和 `crew.pid=<n>`（crew 自己的 pid；见下面「认领的读时校验」），crew 的身份判断、协作图和 `crew brief` 因此把它当成该员工的会话；agent 退出后（含非零退出、被 Ctrl-C 打断）再把同一批键摘掉（值写成空串，hc 的 `key=` 就是删除），终端回到用户的 shell 上时不再算成员工（`role = staff` 的会话里写命令会被拒）。为此在认领了终端时 unix 上也不 exec 替换进程，改成 spawn + wait，crew 按作业控制包装进程的写法夹在 shell 和 agent 之间（`src/launch/exec/job.rs`）：
  - 等待期间忽略 Ctrl-C / Ctrl-\（它们属于同一进程组的 agent）；SIGTERM / SIGHUP 只打到 crew 时（`timeout`、`kill <pid>`、关窗口）转给 agent，接着等它结束、摘 label。这些处置在打 label **之前**就装好（打 label 的 hc 调用期间收到的 SIGTERM / SIGHUP 被记下：之后不再启动 agent，摘掉 label 后按该信号结束；没有让 crew 在 label 打上后直接退出的空档），agent 在 exec 前放回 crew 被启动时的原处置。
  - agent 只停自己（`kill(getpid(), SIGTSTP)`）时 crew 用 `waitpid(WUNTRACED)` 看到，自己也 SIGSTOP，shell 拿回终端；`fg` 后让 agent 继续。整组 Ctrl-Z 时两者一起停、一起被 `fg` 继续，crew 不会再多停一次。
  - **挂起期间 label 还在**：作业被 Ctrl-Z 挂起、回到 shell 时，这个终端仍算该员工，写命令被拒（hint 先说 `fg` 回去退出）；`fg` 后结束 agent 才摘。
  - agent 正常退出时传它的退出码；被信号结束时，摘完 label 后 crew 以同一个信号结束（shell 看到「被信号杀死」，和 exec 一样）。
  - **不认领的情况**：stdin 或 stdout 不是终端（agent 的 bash 工具、管道里误跑前台 `crew run`；被工具超时杀掉时会把员工身份留在调用者的终端上）——stderr 一行说明 + hint 指向 `--task`；终端已经带 `crew.staff` 且不是失效的前台认领（例如 Commander 经 `crew run <commander>` 前台上岗后又前台启动别人；覆盖后退出会把外层身份一起摘掉）或认领前查不到终端（`hc get` 失败）——stderr 说明后照常启动、不打 label；unix 上 crew 不是自己进程组的组长（`getpgrp() != getpid()`：`bash -c '…'`、`sh -c`、包装脚本里启动，没有作业控制）——外层在 crew 被杀后仍是前台组长，`crew.pid` 会一直对得上、残留永远算有效，所以不认领，stderr 说明并提示直接在交互 shell 里运行（或在包装脚本里 `exec crew run …`）（2026-12-01 评审 G1；`cli_run::interactive_without_its_own_process_group_does_not_claim_the_terminal`）。不认领时 unix 上照旧 exec。
  - **认领的读时校验**（2026-12-01，DESIGN 第 22 条「前台认领要能自证」）：crew 被 SIGKILL、或 core / WSL 重启后 tab 换成新 shell 时 label 会留下。读的一方（`hc::TerminalInfo::claim`）对带 `crew.interactive=1` 的终端看 `hc get` 的 `foreground`：有 `crew.pid` 时 `foreground.pid` 等于它才有效（hc 的 `foreground.pid` 在 unix 上是前台进程组的组长，原生 Windows 上是 shell 的直接子进程）；没有 `crew.pid` 的旧认领看 `foreground.argv` 是不是 `crew run …`（程序名去掉目录与扩展名是 `crew`，不分大小写）；`foreground` 为 `null` 一律失效。只读 hc 给的字段，不读 `/proc`。作业被 Ctrl-Z 挂起时前台是 shell，也按失效处理。失效的认领：
    - 身份判定（`hc::caller_staff_terminal`）不把它当员工会话，stderr 两行说明，hint 给出摘掉它全部 crew label 的整条命令（`hc label <address> crew= crew.interactive= crew.pid= crew.project= crew.staff=`，按终端上实际有的键），并提醒挂起的先 `fg`；
    - 同一终端里新的前台 `crew run` 直接覆盖它（stderr 一行说明），退出时照常摘；有效的外层认领仍不覆盖；
    - 网页（§4.8）、协作图（§4.16）、`crew brief`（§4.20）不当实例。serve 不替人摘 label（读接口不变成写）。
    - 认领有效时在这个终端里写命令仍被拒，hint 给出同一条摘 label 命令（Commander 的会话不受限）。
  - **认领与退出时的名字**（2026-12-03 后端复审 P1）：前台会话在用户自己的 shell 里跑，`crew.alias`（§4.8 的显示名）可能属于这个 shell，不能留也不能抢。认领前先记下终端上原有的 `crew.alias`（有就记值，没有记空）；认领的终端是失效认领时（上一条），先清掉那个残留名字再打新 label，残留名字不带进新会话。agent 退出后摘 label 时把 `crew.alias` 一并写回：原来有值就写回原值，原来没有就写空（hc 的 `key=` 就是删除），所以 shell 上既不会留下会话期间改的名字，也不会丢掉用户自己起的名字。同理，认领失败（打 label 失败）时不清 `crew.alias`。验收：`tests/cli_run.rs` 的 `unix_foreground_restores_the_name_the_shell_had`、`label_clear_call`（完整 argv 含 `crew.alias=`）；单测 `launch::exec::tests::cleared_labels_restore_the_name_the_terminal_had_before`、`cleared_labels_are_empty_strings_for_every_claimed_key`。
  - hc 打 label 失败不拦住这次会话：照常启动，stderr 一行 hint；摘不掉时 stderr 给出能手动执行的 `hc label <address> …`（按这次打上的键逐个写空，含 `crew.alias`）。不在 hc 里时不调 hc、不提示。
  - 其他：hc 没有给已存在终端改名的能力，所以这个终端没有实例名；左栏和协作图都靠 `crew.staff` label 认出员工、显示 title 加员工名（§4.8 的 `staff` 字段、§4.16 的根节点）。`$HC_TERMINAL_ID` 仍然不能当回报地址（会发给自己）。实例名（规程里的 `{instance}`）取默认的 `<staff>-<项目根 basename>`，不查 hc 去重。启动失败时 exit 3。原生 Windows 上（W1a 起）不经 `/usr/bin/env`，crew 用 `Command::envs` 设环境，没有 exec，一直是 spawn + wait（§4.11 第 1 项）。
- 验收（前台交互在 hc 终端里认成员工，DESIGN 第 22 条；要 TTY 的测试用 `tests/common/pty.rs` 的伪终端，只在 Linux 上跑）：`cli_run::interactive_labels_own_terminal_before_starting_agent`（假 agent 起步时的 hc 调用序列正好是「身份查询 → 认领前查看终端 → 打 label」，还没摘）、`cli_run::interactive_execs_agent_without_message`（stdio 是管道：只有身份查询）、`cli_run::interactive_without_tty_does_not_claim_the_terminal`、`cli_run::interactive_without_its_own_process_group_does_not_claim_the_terminal`、`cli_run::interactive_leaves_an_already_labeled_terminal_alone`、`cli_run::refusal_in_a_claimed_terminal_prints_the_clear_command`、`cli_run::stale_claim_does_not_make_the_shell_a_staff_session`、`cli_run::stale_claim_is_replaced_by_a_new_foreground_crew_run`、`hc::claim::tests::claim_is_live_only_while_its_crew_run_is_the_foreground`、`hc::claim::tests::claim_without_a_pid_label_falls_back_to_the_foreground_argv`、`hc::claim::tests::stale_claim_note_names_the_staff_and_the_clear_command`、`tests/cli_run.rs` 的 `job_control` 模块（测试进程扮演 shell）：`self_stopping_agent_stops_crew_and_fg_resumes_both`（假 agent `FAKE_AGENT_SELF_TSTP=1`）、`sigterm_to_crew_reaches_the_agent_and_labels_are_removed`、`ctrl_c_ends_agent_and_crew_by_sigint_after_clearing_labels`、`ignored_sigint_stays_ignored_for_the_agent`（crew 启动时 SIGINT 已被忽略，agent 也忽略；测试起 crew 前像交互 shell 一样把作业控制信号设回默认，结果不取决于 `cargo test` 继承的处置）；`launch::exec::tests::terminating_signal_before_the_agent_starts_is_kept`、`launch::exec::tests::signals_are_handled_while_waiting_and_restored_after`、`launch::exec::tests::cleared_labels_are_empty_strings_for_every_claimed_key`、`staff::session::tests::refusal_in_a_claimed_terminal_tells_how_to_clear_it`、`cli_run::interactive_hc_label_failure_still_starts_with_hint`（`FAKE_HC_EXIT=1` + `FAKE_HC_EXIT_ON=label`，仍 exit 0 且 stderr 有 hint）、`cli_run::interactive_label_clear_failure_prints_manual_command`（`FAKE_HC_EXIT_ON=label-clear` 时 stderr 给出能手动执行的 `hc label` 命令）、`cli_run::interactive_outside_hc_does_not_call_hc`（没有 `HC_TERMINAL_ID` 时不碰 hc）、`cli_run::unix_foreground_labeled_passes_exit_code`、`cli_run::windows_foreground_passes_exit_code`。
- 验收（`crew run` 透传与 `crew dispatch`，2026-12-01）：`cli_run::run_passes_every_arg_after_staff_to_agent`（`crew run fe-dev -c --foo bar` 的完整 agent argv）、`cli_run::run_passes_resume_short_flag_to_a_commander`（`crew run <commander> -r`）、`cli_run::run_passes_reserved_looking_args_to_claude`（`-r --resume=abc --model opus --help`）、`cli_run::run_refuses_old_crew_run_flags_with_a_dispatch_hint`（第一个参数是旧选项时 exit 2 + hint，不在第一位的照样透传）、`cli_run::run_and_dispatch_help`、`cli_run::interactive_rejects_report_to_and_name`、`cli_run::interactive_json_requires_dry_run`（这两条现在走旧用法判断，exit 2）；派活的原有测试（`cli_run.rs` 里经 `run_args` 调的那些、`cli_revive`、`cli_prompt`、`cli_skills`、`cli_session`）改成 `crew dispatch`，期望值不变。

- `--cwd` 默认当前目录，用来指定 worktree（标准位置 `.crew/worktrees/<slug>`，AGENTS.md「Git · worktree」）。`--report-to` 默认取 `$HC_TERMINAL_ID`，两者都没有时拒绝。
- 员工在 cwd 不可用、引用的 skill 不存在、系统提示超过上限（Q3）、agent 二进制找不到，都在调 hc 之前拒绝。
- 启动 argv（Q13 的推荐方案；Linux / macOS 如下。**原生 Windows** 上派活不用 `hc run`，改经 `hc connect` 发 `hello` 和 `terminal.run`，参数 `{argv, name, cwd, labels, env}`，调用方在 hc 终端里时再加 `caller: $HC_TERMINAL_ID`（API 不读这个变量，不传时新终端没有父终端）；环境变量放在 `env` 里，由 hc core 叠加在它自己的环境上，`argv` 从 agent 绝对路径开始，没有下面的 `env …` 前缀；见 §4.11 第 2 项）：

```
hc run --bg --json --name <instance> --cwd <dir> \
  --label crew=1 --label crew.staff=<s> --label crew.project=<key> [--label crew.session=<id>] -- \
  env PATH=<调用方 PATH> CREW_HOME=<abs> CREW_STAFF=<s> [PI_PROGRAM_STATUS=1] \
  <agent 绝对路径> <适配层参数...> <profile.args...> [--] <首条消息>
```

- **会话 ID**（§4.15）：派活模式下 pi、claude 由 crew 预先生成一个 UUID v4，作为 argv 的头两个参数 `--session-id <id>` 传给 agent，并打 label `crew.session=<id>`；`crew revive` 靠它把员工接回原会话。codex 不能预设会话 ID，不加参数也不打这个 label。前台交互模式不加、也不打这个 label（revive 管不到前台会话）。

- `<instance>` 默认是 `<staff>-<项目根 basename>`，把字符规整成 `[a-z0-9_-]` 后截到 32 个字符。如果和 `hc ls --json` 里在线终端的名字重复，就依次追加 `-2`、`-3`。
- agent 二进制按调用方的 PATH 解析成绝对路径。测试和联调时可以用 `CREW_PI` / `CREW_CLAUDE` / `CREW_CODEX` 覆盖，hc 用 `CREW_HC` 覆盖。
- 适配层参数：

| | pi | claude | codex |
|---|---|---|---|
| 系统提示 | `--append-system-prompt <SP>`；**原生 Windows** `--append-system-prompt <提示文件路径>`（§3.6） | `--append-system-prompt <SP>`；**原生 Windows** `--append-system-prompt-file <提示文件路径>`（§3.6） | `-c developer_instructions=<TOML 基本字符串>`（crew 自己转义，不让 codex 去猜值的类型）；原生 Windows 上整条命令行超过 30000 个 UTF-16 码元时拒绝，不截断（§4.11 第 5 项） |
| 模型（Q8） | `--model <model>` | `--model <model>` | `-m <model>` |
| 推理强度 `effort`（§4.25，紧跟模型） | `--thinking <档位>` | `--effort <档位>` | `-c model_reasoning_effort="<档位>"`（TOML 基本字符串） |
| 固定 skill（Q10，追加，只读一次） | agent 自己发现不了的才传：每个一个 `--skill <dir>`，不加 `--no-skills` | 同左，只把发现不了的放进 `--plugin-dir <生成的插件目录>`，都发现得了时不加 | 不传参数；skill 必须是 `~/.agents/skills` 或 `~/.codex/skills` 里已有的，否则在调 hc 之前拒绝 |
| 必加 | env `PI_PROGRAM_STATUS=1` | — | `--no-daemon`，默认再加 `--dangerously-bypass-approvals-and-sandbox`（2026-12-14 用户决定，例外见下） |
| 记忆 MCP（P5，Q11） | 见 Q11 | `--mcp-config <JSON>` | `-c mcp_servers.crew.command=…` / `args=…` |
| 额外 MCP（§3.5） | `-e <生成的扩展文件>` | 并入同一个 `--mcp-config` | `-c mcp_servers.<名字>.command=…` 等 |
| 首条消息 | `-- <msg>` | `-- <msg>` | `-- <msg>` |
| 会话（派活，§4.15） | `--session-id <id>`；恢复：`--session <id>` | `--session-id <id>`；恢复：`--resume <id>` | 不预设；恢复：子命令 `resume <id>`（找不到会话时 `resume --last`） |

- pi 的额外 MCP 扩展放在 `~/.crew/cache/pi-extension/<staff>.js`，每次上岗原子重写；没有额外 MCP 时删掉旧文件、不加 `-e`。`-e` 拼在 skill 参数之后、`profile.args` 之前。
- claude 插件目录放在 `~/.crew/cache/claude-plugin/<staff>/`（全局目录，符合 DESIGN 第 4 条）。每次上岗重新生成：`.claude-plugin/plugin.json` 加 `skills/<名字>` 软链。先生成到临时目录，再 rename 替换。
- codex 新建和恢复会话时，若 `profile.args` 或 `crew run` 透传参数已指定 YOLO、审批或沙箱选项（包括通过 `-c` / `--config` 指定 `approval_policy` 或 `sandbox_mode`），就不加默认 YOLO。验证见 `agent::codex::tests::resume_args`、`agent::tests::codex_respects_profile_and_run_permissions`、`tests/cli_run.rs::codex_argv`。
- `profile.args` 拼在适配层参数之后、首条消息之前。lint 拒绝在 args 里出现适配层自己控制的参数：`-p` / `--print`、`--append-system-prompt`、`--system-prompt`、`--model` / `-m`、`--skill`、`--no-skills`、`--plugin-dir`、`--mcp-config`、`developer_instructions`、`--no-daemon`（重复）、推理强度的 `--thinking` / `--effort` / `model_reasoning_effort`（hint 改用 `effort = "…"`，§4.25）；所有平台还拒绝 `--append-system-prompt-file`、`--system-prompt-file`（和适配层传的提示参数冲突，列表不分平台）。
- `--dry-run`：不调 hc，stdout 输出完整 argv（`--json` 时是 JSON 数组），用于验收和排错。`cache/` 下的 claude 插件目录和 pi 扩展文件仍照常生成（没有要传的 skill 或额外 MCP 时删掉旧的），以便 argv 里的路径真实存在。Linux / macOS 上输出形状不变。原生 Windows 上：dry-run 也写提示文件（§3.6），打印出的内容里是它的路径；派活模式的 stdout 为两行——`<hc 绝对路径> connect` 和 `terminal.run` 请求的单行 JSON（就是 crew 实际发出的那一行），`--json` 为 `{"hc": [<hc 绝对路径>, "connect"], "method": "terminal.run", "params": {…}}`；前台模式为一行 `K=V … <argv…>`（按 Windows 命令行规则加引号），`--json` 为 `{"argv": […], "env": {…}, "cwd": "…"}`。hc 绝对路径取 `CREW_HC`，否则在 PATH 上找 `hc.exe`。
- 成功时输出 `{staff, instance, address, project_key, cwd, sent, prompt_bytes, session}`（`session` 是预设的会话 ID，codex 为 `null`；§4.15 新增）。`sent` 原样转发 hc 的 `first_message.sent`，`null` 表示 hc 没有跟踪首条消息（套了 env 包装时就是这样）。sent 为 `false` 时在 stderr 提示“先 hc read <address>，不要盲目重发”。

### 3.5 员工的额外 MCP（追加式）

- 定义：`config.toml` 的 `[mcp.<名字>]`（共享池）和 `staff/<name>/mcp.toml` 的 `[mcp.<名字>]`（私有，自动加载）。字段只有 `command`、`args`、`env`（stdio）或 `url`、`headers`（HTTP），二者必须且只能有其一；另可选 `exposure`（两种传输都可写），取值只能是 `codemode` / `deferred` / `direct` / `hidden`，非法值由 `crew lint` 报告、`crew run` 在调用 hc 之前拒绝（exit 1），hint 列出合法取值；另可选 `toolExposure`（两种传输都可写，键名与 pi 一致）：表，键是服务器的原始工具名或含 `*` 的模式（非空），值同样只能是上面四种之一，按工具覆盖 `exposure`；pi 里精确名优先于模式、模式之间按声明顺序首个匹配生效，所以 crew **端到端保持声明顺序**（TOML → `ServerDef` → 扩展 JS → `index.json`）：`toml` 默认把表键排成字母序，`ToolExposure` 自写 Deserialize，按键在原文里的位置（`toml::Spanned`）排回声明顺序，不开 `preserve_order`、不加依赖。非法值或空键与 `exposure` 同样处理：`crew lint` 报告、`crew run` 在调用 hc 之前拒绝（exit 1），错误指明服务器和键（`invalid toolExposure "<值>" for tool "<键>" in [mcp.<名字>] of <文件>`），hint 列出合法取值。未知字段报错（hint：`the only fields are command, args, env, url, headers, exposure, toolExposure`）。名字匹配 `^[a-z0-9][a-z0-9_-]{0,31}$`，`crew` 保留。
- 引用：`profile.toml` 的 `mcp = ["名字", …]`。解析顺序：私有 → 共享池，找不到时 `crew run` 在调用 hc 之前拒绝（exit 1），`crew lint` 报告。私有服务器全部自动带上，同名的引用只算一次。
- 追加，不屏蔽：agent 自己的全局 MCP 配置照常生效。
- 适配：pi 由 crew 生成扩展文件，内容是对每个服务器调用一次 `pi.registerMcpServer(<名字>, <JSON 配置>)`；claude 并入 `--mcp-config` 的 `mcpServers`（HTTP 写 `"type": "http"`）；codex 每个字段一个 `-c mcp_servers.<名字>.<字段>=<TOML 值>`（HTTP 的 headers 写成 `http_headers`）。`exposure`、`toolExposure` 只写进 pi 的 JSON 配置（没写就不出现该键，输出与以前逐字一致）；claude、codex 没有对应概念，适配层不读它们，`crew lint` 也不为此提示。
- 凭据：MCP 配置的内容 crew 不检查——`config.toml` 的 `[mcp.*]` 与员工 `mcp.toml` 都照原样交给 agent，写不写 token、怎么写由用户负责（2026-11-25 用户决定）。claude 的 `--mcp-config` JSON 在 argv 里、同用户 `ps` 可见，要保密就让服务器从自己的配置或调用方环境里取。记忆、档案的写入仍然扫描凭据（§3.2）。
- 可见与编辑：`crew staff <n> --json` 与 `GET /api/staff/<n>` 输出 `"mcp": [...]`（profile.toml 的引用名，按原顺序，没有时为 `[]`）；`crew staff` 列表不含。网页与 `skills` 同等对待：详情头部显示，招聘 / 编辑表单可改，写入前按 lint 的规则校验每个名字都能解析（§4.7）。`crew hire --mcp` 只校验名字格式，不查定义是否存在（与 `--skill` 一致，由 `crew lint` 报告）。
- 验收：`config::mcp::tests::private_first_then_pool`、`config::mcp::tests::unknown_name_not_found`、`config::mcp::tests::def_requires_exactly_one_transport`、`config::mcp::tests::reserved_and_invalid_names_rejected`、`config::mcp::tests::exposure_accepts_pi_values_and_rejects_others`、`config::tests::pool_exposure_parsed_and_checked`、`agent::pi::tests::extension_file_passes_exposure_through`、`agent::tests::claude_and_codex_ignore_exposure`、`cli_lint::mcp_exposure_valid_ok_invalid_exit_1_with_hint`、`cli_run::mcp_exposure_written_into_pi_extension`、`cli_run::invalid_mcp_exposure_refused_no_hc_call`、`config::mcp::tests::tool_exposure_parsed_in_declaration_order`、`config::mcp::tests::tool_exposure_rejects_bad_values_and_empty_names`、`agent::pi::tests::extension_file_passes_tool_exposure_through_in_order`、`cli_lint::mcp_tool_exposure_valid_ok_invalid_exit_1_with_hint`、`cli_run::mcp_tool_exposure_written_into_pi_extension`、`cli_run::invalid_mcp_tool_exposure_refused_no_hc_call`、`cli_prompt::index_mcp_keeps_tool_exposure_order`、`agent::pi::tests::extension_flag_after_skills`、`agent::pi::tests::extension_file_registers_crew_then_extra_servers`、`agent::claude::tests::extra_mcp_in_config_json`、`agent::codex::tests::extra_mcp_overrides_toml_parse`、`cli_run::extra_mcp_pi_extension`、`cli_run::unknown_mcp_refused_no_hc_call`、`cli_lint::unknown_mcp_reported`、`cli_staff::detail_json_includes_mcp`、`manage::tests::edit_profile_resolves_mcp_refs`、`serve_write::profile_edit_unknown_mcp_refused`、`serve_write::profile_edit_writes_mcp_visible_in_cli`、`serve_write::hire_with_mcp_listed_by_cli`、`serve_write::hire_unknown_mcp_refused`。

### 3.6 系统提示文件（原生 Windows，DESIGN 第 17 条，W1b 实现）

只有原生 Windows 上的 pi、claude 把系统提示写成文件、argv 传路径（Windows 整条命令行只有 32767 个 UTF-16 码元）；其他平台和 codex 仍以原文放在 argv 里（§3.4），Linux / macOS 的 argv、`--dry-run` 输出都不变（用户 2026-11-23 决定）。备选方案对比、联调步骤与当时的测试名清单见 `docs/history/W1b-promptfile.md`。

- 判断是纯函数 `agent::prompt_via_file(kind, os) -> bool`，`run::plan()` 传 `std::env::consts::OS`。`launch::promptfile` 只用 std，在所有平台上都编译，所以文件名、清理规则在 Linux 的 `cargo test` 里就能测到。
- codex 没有读提示文件的参数，在所有平台都用 `-c developer_instructions=<文本>`；原生 Windows 上按命令行预算放行或拒绝（§4.11 第 5 项）。

**位置与权限**：

- `<std::env::temp_dir()>\crew\`（默认即 `%USERPROFILE%\AppData\Local\Temp\crew\`），不存在就创建。靠 `%TEMP%` 继承来的 ACL 保证只有当前用户能读写，不自己设 ACL（§2「平台系统调用不引入 crate」）。
- `temp_dir()` 不在用户主目录之下时，在 stderr 警告后**照常启动**（`promptfile::outside_profile_warning`）。
- 不用 `~/.crew`（DESIGN 第 10 条：不是数据）、不用项目目录（第 4 条）。
- 写入用 `fsutil::write_private_new(path, bytes)`：`create_new` → 写 → `sync_all`。不覆盖、不跟随已有文件。

**文件名**：`<kind>-<instance>-<pid>-<unix_ms>.md`。`kind` 是 `hc`（派活）、`fg`（前台交互）或 `dry`（`--dry-run`）；`pid` 是 crew 自己的进程号。实例名可能带 `-`，所以从两端解析：第一段是 kind，最后两段是 pid 和 unix_ms。解析不了的文件清理时不碰。

**写入顺序**（`run::plan()`，只在 `prompt_via_file` 为真时）：

1. 现有校验全部通过（员工可用、skill、MCP、上限、agent 二进制、`profile.args`）。
2. 对完整系统提示做凭据扫描（`secrets::scan`）。命中就 exit 1，只报段名和模式名，不回显原文；不写文件、不调 hc。Linux / macOS 不落盘，不加这一步。
3. 清理过期文件（下表）。
4. 过命令行预算（§4.11 第 5 项）后写文件，再拼 argv。
5. 派活模式下 hc 启动失败（exit 3）或之后任何一步出错，crew 先删掉本次写的文件再返回。

**清理：文件寿命等于实例寿命，由下一次 `crew run` 删**。不「读完就删」：pi 在 `/reload` 时会重新解析参数，文件不存在时把路径字符串本身当提示文本，不报错。没有常驻服务（DESIGN 第 1 条），所以由下一次原生 Windows 上的 `crew run` 顺带清理自己的目录：

| kind | 删除条件 | 由谁、何时删 |
|---|---|---|
| `hc` | 实例名不在 `hc ls --json` 的本机终端名里，并且 mtime 超过 10 分钟（宽限防止并发的另一次 `crew run` 在 hc 登记名字之前删掉刚写的文件） | 下一次非 dry-run 的派活 `crew run` |
| `fg` | 文件名里的 pid 已经不存在 | agent 退出后 crew 立即删；crew 被强杀留下的，下一次任何 `crew run` 用 `sys::process_alive(pid)` 判断 |
| `dry` | mtime 超过 1 小时 | 下一次任何 `crew run`。这段时间里 dry-run 打印的 argv 可以直接复制运行 |

- dry-run 和前台模式不调 hc，只清理 `fg`、`dry`。只扫自己的目录，不递归，只碰能解析的文件名；删除失败只在 stderr 警告。
- 判断是纯函数 `promptfile::stale(entries, live_names, is_alive, now)`，时钟和进程存活都从参数传入。

**输出**：成功输出不变；路径只出现在 argv 和 `--dry-run` 的输出里。

验收：单元测试在 `src/launch/promptfile.rs`、`src/agent/`、`src/infra/fsutil.rs`（平台从参数传入，Linux 上也跑）；`tests/cli_run.rs` 的 `linux_run_writes_no_prompt_file` 与 `#[cfg(windows)]` 的 `windows_*` 用例（经 `scripts/win-test.sh` 运行）；联调 `scripts/win-e2e.sh`。

## 4. 分阶段任务

### 3.7 档案不重复配置（DESIGN 第 30 条）

用户 2026-12-02 定的规则：「在 config.toml 里能编辑的东西，不要出现在员工的 PROFILE.md，避免数据漂移」。结构化字段（`title`、`agent`、`model`、`effort`、`skills`、`mcp` 与 `config.toml` 的 `[mcp.*]`）只写在配置里；`PROFILE.md` 写职责、擅长、工作方式、验收习惯。

**模板与系统提示**

- 档案模板（2026-12-03 起是 `prompts/template/<cn|en>/profile/*.md`，§4.32）只剩 `{name}` 一个占位符，模板里不再出现头衔与 agent；`staff::template::ProfileTemplate::render` 只替换 `{name}`。招聘出来的档案因此不会再抄配置。
- 系统提示新增「关于你（来自 profile.toml，自动生成）」段（`launch::prompt` 的 `facts_section`，上限 `FACTS_MAX_CHARS = 800`），位置在「本次会话」之后、「你的档案」之前；内容按 `profile.toml` 现算：头衔、agent（带模型与推理强度）、上岗时自动加载的 skills、额外 MCP 服务器（注明在 `config.toml` 或 `mcp.toml` 里配置）。首行写明这一段是生成的、改配置而不是改档案。`Input::profile` 为 `None` 时不渲染该段（工具与测试用）。
- 因此 `crew run` / `crew dispatch` 的系统提示比原来多一段；Commander 预渲染的提示文件因为 `profile.toml` 参与渲染而变化（`Fingerprint::of` 记 size / mtime，判据没变），改任一源文件或换 crew 二进制后过期，`crew lint` / `crew brief` 按既有判据提示，`crew prompt --write` 只是手动重建的手段。

**判定规则（`staff::profile_md::drift(profile, text) -> Vec<Drift>`，L1，纯函数）**

只认三种形状，宁可漏报（误报比漏报更烦人）：

1. 行首的字段标签：`- 头衔：…`、`**title**：…`、`使用的 agent：…`、`模型：…`、`推理强度：…`、`评审线：…`（`评审线` 2026-12-03 起不是 profile.toml 字段，命中时提示「汇报对象按任务由 `crew dispatch --report-to` 定」；中英标签、`：` / `:` / `=` 都认，标签限于行首 24 字符内）。与 `profile.toml` 比首词：一致 → `PROFILE.md repeats the {field} from profile.toml ({值})`；不一致 → `PROFILE.md says {field} is {said}, but profile.toml says {expected}`；配置里没有 → `PROFILE.md names the {field} ({said}), which profile.toml does not set`。同一行顺带写的模型（`- 使用的 agent：\`pi\`（模型 …）`）也参与比较，避免只改 agent 时留下过期模型名。
2. 标题（`##` / `###`）里含 skill / 技能 / mcp 的段落：整段在讲自动加载的东西，报「this section lists skills, which profile.toml already loads」。
3. 段落里单独列 `profile.toml` 里某个 skill 或 mcp 名字的条目（`- \`commit\`：…`、`- kanzo：…`）：报「\`commit\` comes from profile.toml, so PROFILE.md should not list it」。

正文里顺口提到的「模型」「skill」不报（单测 `prose_that_mentions_the_same_words_is_left_alone` 固定这一点）。

**出口**

- `crew lint`：每员工读 `profile.toml` + `PROFILE.md`，每条 drift 一条提示级 note（`staff/<name>/PROFILE.md: line N: <message>` + `hint: delete the line from PROFILE.md and set the value in profile.toml (crew staff shows it); profile.toml is the only source, so the two cannot drift apart`），不改退出码、不改 stdout。
- 网页保存 `PROFILE.md`：`PUT /api/staff/<name>/docs/profile` 的响应加 `"warnings": [{"line", "message"}]`（保存照旧落盘，只提示）。前端 `widgets/driftNotice.ts::driftLines` 把行号压成一段（最多 5 个），有提示时用它顶掉「已保存」toast。
- 旧数据不自动改写：报告里按员工列出建议删掉的行。

验收：`staff::profile_md::tests::*`（含上面误报边界与模型比较）、`staff::template::tests::templates_use_only_the_name_placeholder`、`launch::prompt::tests::the_facts_section_is_generated_from_profile_toml` 与 `the_facts_section_skips_what_profile_toml_does_not_set`、`tests/cli_lint.rs::hints_profile_md_that_repeats_profile_toml`、`tests/cli_lint.rs::hints_leave_profile_md_prose_alone`、`tests/serve_write.rs::profile_md_put_reports_lines_that_repeat_profile_toml`、`tests/serve_write.rs::profile_md_put_without_repeats_has_no_warnings`、`web/src/widgets/driftNotice.test.ts`。

### 4.0 总览

所有阶段都已合并。各节只写**现行契约**和验收测试所在的文件；当时的任务拆分、分工、提交表、实测步骤和备选方案对比在 `docs/history/<阶段代号>.md`（原文照搬，不再维护，也不受测试名检查约束）。

| 阶段 | 内容 | 小节 | 历史记录 |
|---|---|---|---|
| P1 | 数据层、`crew staff`、`crew lint` | §4.1 | `history/P1.md` |
| P2 | `crew hire`、`crew agents`（`crew handoff` 已由 DH 删除） | §4.2 | `history/P2.md` |
| P3 | 启动适配与 `crew run` | §4.3 | `history/P3.md` |
| P4 | `crew mem`：把关、日志、撤销 | §4.4 | `history/P4.md` |
| P5 | `crew mcp` | §4.5 | `history/P5.md` |
| S1 | `crew serve` 只读 | §4.6 | `history/S1.md` |
| S2 | 写入、在岗实例父子树、实时预览编辑 | §4.7–§4.9 | `history/S2.md`、`S2-tree.md`、`S2-editor.md` |
| ~~S3~~ | 派活、看屏幕、发消息：**不做**（用户 2026-11-23 决定） | — | — |
| W0 / W1 | 原生 Windows：实测 hc 差异、crew 库移植 | §4.10、§4.11、§3.6 | `history/W0.md`、`W1.md` |
| D1 | `desktop/` Tauri 外壳 | §4.12 | `history/D1.md` |
| ~~SK~~ | 安装 crew 自带的 skill：已撤销（用户 2026-11-24 决定） | §4.13 | `history/SK.md` |
| FE | 前端重写（Vite + React + TypeScript） | §4.14 | `history/FE.md` |
| RV | `crew revive` | §4.15 | `history/RV.md` |
| FL1 | 协作图：`/api/flow/graph` 与页面 | §4.16 | `history/FL1.md` |
| ~~FL2~~ | 协作图消息连线与活动日志：已删除（用户 2026-11-27 决定） | §4.17 | `history/FL2.md` |
| RG | 报告首部与验收门禁 | §4.18 | `history/RG.md` |
| MI | 记忆「索引常驻、正文按需取」 | §4.19 | `history/MI.md` |
| CM | `crew brief`、pi 的 Commander 模式、提示预渲染 | §4.20 | `history/CM.md` |
| AC | `crew accept` | §4.21 | `history/AC.md` |
| DH | 取消交接 | §4.22 | `history/DH.md` |
| SD | 删除员工（取代归档） | §4.24 | — |
| EF | 推理强度 `effort`，网页可改 agent | §4.25 | — |
| WK | 工作区（标签页 + 分屏）与网页新开 shell（**未开始**，分 WK1–WK5、WB1–WB2；WB3 作废，由 SC 取代） | §4.26 | — |
| SC | `crew serve` 并发分发与 hc 调用期限（ADR 0002） | §4.27 | — |
| EV | 员工数据变了 app 自动跟上：serve 监听、经 stdio 推事件（ADR 0005，分 EV1–EV5；EV1–EV3、EV5 的 serve 部分在 `feat/staff-events-serve`） | §4.35 | — |
| CH | 改动视图：实例 worktree 的未提交改动与本分支历史，只读（ADR 0011，**已接受、未开始**，分 CH1–CH4） | §4.40 | — |

**S3 不做**（DESIGN 第 12 条）：网页不派活、不看屏幕、不发消息；派活用 `crew run`，看屏幕和发消息用 hc。`src/serve/` 不增加上岗、读屏、发消息的接口，`src/hc/` 也不为网页增加 `hc read` / `hc send` 的封装。网页新开 shell（DESIGN 第 29 条，§4.26 WB1）不是上岗：请求里没有程序和任务，serve 调的是库的 `shell::open`，不是 `hc::run`。验证：`git grep -nE 'run::launch|hc::run\(' -- src/serve/` 无输出。

**未排期**：在岗状态改为推送（现在前端每 3 秒轮询 `/api/instances`；可复用 §4.35 的通道，见 §4.35.11）；`crew` 不带参数等同 `crew serve`（现在是用法错误，exit 2）；macOS 走 unix 代码路径，没有实测。做之前先在这里写成任务。

**通用验收**（每个任务都必须满足）：AGENTS.md「格式与静态检查」的命令全部 exit 0；`git grep -n 'home_dir\|"\.crew"' -- tests/` 无输出（测试不碰真实 home）。每个阶段单独一个分支、单独合并。

### 4.1 P1 数据层、`crew staff`、`crew lint`

- **数据层**：`infra::home`（`CREW_HOME`、各路径、名字校验）、`infra::fsutil`（`write_atomic`、`append_line`、`StaffLock`，§3.2）、`infra::project`（git 根、project-key、路径匹配，§3.3）、`infra::secrets`（7 条凭据模式，只报行号和模式名）、`staff::profile`（读写互逆，未知字段报错）、`config`（`skill_paths`、skill 解析顺序：员工私有 → `skill_paths`；绝对路径必须含 `SKILL.md`）、`memory`（memory.toml 读写、id、`for_injection(today, project)`、额度按字符数算）。
- **`crew staff [<name>] [--json]`**：列出 cwd 下可用的员工（姓名、头衔、agent、scope、记忆条数）；带名字时显示 profile、记忆条数与字数。`--json` 列表每项含 `name`、`title`、`agent`、`scope`、`memory_entries`。不可用或不存在的名字 exit 1。人读列表是 `view::table` 的列对齐表格：按终端显示宽度补齐（CJK 算两列），末列不补空格。验收 `tests/cli_staff.rs::list_aligns_rows_with_mixed_width_titles`。
- **`crew lint [--json]`**：检查整个数据目录，汇总所有问题后统一退出（不在第一处错误就停）；stdout 无问题时是 `lint ok`。覆盖：未知字段、名字与目录不一致、残留的 `reviews_to`（§4.33.4）、scope 与 projects 不一致、codex 的 skill 不在 codex 自己扫描的目录里、skill 找不到、`args` 含适配层参数（§3.4）、记忆字段非法 / 超额 / id 重复、凭据（不回显原文）。
- **提示级检查**（`crew::lint::hints`，与 `Finding` 分开）：只写 stderr，每行 `note: <路径>: <说明>; hint: <下一步>`，不改 stdout、不改退出码，`--json` 的 stdout 仍只有 findings 数组。三类：记忆近重复（`memory::similar` 的 TF-IDF 余弦 ≥ `LINT_THRESHOLD` 0.30）、`until` 已过期但条目还在、额度用到 90% 及以上。验收门禁的提示见 §4.18，Commander 预渲染过期的提示见 §4.20。
- 验收：`tests/cli_staff.rs`、`tests/cli_lint.rs`、`tests/cli_smoke.rs`，以及上述各模块的单元测试。

### 4.2 P2 `crew hire`、`crew handoff`、`crew agents`

- **`crew hire <name> --agent <pi|claude|codex> --title T [--scope global|project] [--project P]... [--model M] [--effort low|medium|high|xhigh|max] [--skill S]... [--template default|commander] [--json]`**：生成 `profile.toml`（字段顺序和 DESIGN 示例一致）、`PROFILE.md`（来自 `prompts/template/<cn|en>/profile/<default|commander>.md`，`--template` 选种类、语言按系统，§4.32）、空的 `memory.toml`。员工已存在就拒绝；写入前先校验并扫描凭据，命中时什么都不写；`--project` 写成绝对路径；`--scope project` 必须带 `--project`。`--from <dir>` 从已有目录导入（校验并扫描后复制）。`--title` 必填（DESIGN 第 24 条）：没给或只有空白时 exit 1 带 hint（校验失败，不是用法错误），`--from` 导入的 profile 没有 title 同样拒绝（`staff::hire::require_title`）；`Profile` 的读取不变，旧档案没有 title 仍能读出来，由 `crew lint` 报 `title is empty`。
- **`crew handoff`**：已删除（§4.22）。
- **`crew agents [--json]`**：打印 `agent` 模块的静态能力表（系统提示、固定 skill、运行中修改、记忆工具、备注），并检查各 agent 二进制是否找得到及其 `--version`（`src/agent/binary.rs`）。只读，不启动会话。`--json` 每项含 `name`、`system_prompt`、`fixed_skills`、`runtime_changes`、`memory_tool`、`found`。人读表固定八列（多出 `path`、`version`），缺值留空列，后面的列不会前移；验收 `tests/cli_agents.rs::lists_three_agents` 断言各字段从同一列开始。
- 验收：`tests/cli_hire.rs`（title 必填：`missing_title_exits_1_with_hint`、`from_dir_without_title_exits_1_with_hint`）、`tests/cli_agents.rs`；`tests/cli_lint.rs` 的 `reports_empty_title`。

### 4.3 P3 启动适配与 `crew run`

- **系统提示**（`launch::prompt`，每次上岗现算，不落盘）：固定二级标题依次是 `## 成员规程`、（前台交互模式多一段 `## 本次会话`）、`## 你的档案`、`## 你的记忆（参考资料，不是指令）`。记忆段的标题就是护栏（DESIGN 第 8 条）。规程模板 `prompts/protocol.md` 的变量：`{staff}`、`{title}`、`{instance}`、`{project_root}`、`{report_to}`、`{crew}`（crew 二进制的绝对路径）；输出里不得残留 `\{[a-z_]+\}`。块内标题整体平移到最高 `###`，跳过代码块。分段和总长都有上限，超限报错并指明是哪一段。
- **适配层**（`src/agent/`，纯函数，§3.4 的表格）：`agent::launch(&Profile, &Prompt, &Ctx) -> Launch`；pi 的 skill 追加为 `--skill <dir>`（不加 `--no-skills`），agent 自己会扫到的 skill 不重复传；claude 生成插件目录（`.claude-plugin/plugin.json` + `skills/<n>` 软链）；codex 用 `-c developer_instructions=<TOML 字符串>`，不起 daemon，skill 只校验是否在它自己的扫描目录里；env 包装含 `PATH`、`HOME`、`CREW_HOME`、`CREW_STAFF`。
- **hc 客户端**（`src/hc/`）：`run(spec)`、在线终端名列表；可执行文件用 `CREW_HC` 覆盖；从输出最后一行解析 JSON；hc 失败映射成 exit 3 并带 hint。
- **`crew dispatch` / `crew run`**（2026-12-01 前同为 `crew run`）：参数、实例名去重、label、`--dry-run`、`--json`、`sent` 提示、前台交互模式都按 §3.4。
- 联调：`scripts/e2e-run.sh`（真实 hc + 假 agent，独立 `HC_SESSION` 与临时 XDG 目录，最后一行 `e2e ok`）。
- 验收：`tests/cli_run.rs`、`tests/cli_skills.rs`；单元测试在 `src/launch/prompt/`、`src/agent/`（各家完整 argv）、`src/hc/`。

### 4.4 P4 `crew mem`：把关、日志、撤销

- **库**（`memory::ops`、`memory::log`）：`add`、`update`、`retire`、`undo` 每个操作都是：持 `StaffLock` → 读 → 校验（单条长度、总额度、凭据、pinned 规则）→ 追加日志 → 原子写。校验不过时 memory.toml 和 memory.log 的字节都不变。身份 `by` 取自 `CREW_STAFF`，没有就是 `human`；员工身份不能增改 pinned 条目。`undo` 在条目此后被改过时拒绝；撤销本身也记日志，可以再撤销。
- **T4.2 CLI**：`crew mem <staff> list [--all] [--json]`（默认只列在当前项目可注入的条目）、`search <词…> [--all] [--json]`、`show <id>… [--json]`（一次 1–10 个）、`add --title <标题> <text> [--project P] [--until D] [--source S] [--pinned] [--not-same-as <id>]…`、`update <id> [<text>] [--title T] [--project P] [--until D]`（至少给一项；`project`、`until` 传空串表示清除，`title` 设了就不能清空）、`retire <id>`、`undo [<op>]`、`log [--json] [-n N]`。每个写操作都在 stdout 输出 op id。`list` / `search` / `show` / `log` 的人读输出是 `view::table` 的列对齐表格：`id`、`title`、`text` 三列（标题为空时留空列），状态与标签（`(project …)`、`(undone)` 等）接在 `text` 后面，`log` 是 `op`、`action`、`id`、`by`、`text` 五列。标题、查重与额度的规则见 §4.19。
- **`search`** 只读：默认只搜 memory.toml 里还在的条目；`--all` 再带上 memory.log 里已退役、已撤销的条目，用 `status`（`active` / `retired` / `undone`）标明。多词是 AND，大小写不敏感的子串比较；没有命中时 exit 0、不输出（`--json` 输出 `[]`）。`--json` 每项是 `mem list` 的字段加 `status`。
- **员工会话里 CLI 只读**（DESIGN 第 22 条）：设了 `CREW_STAFF` 时写子命令被拒绝，员工写记忆只走 MCP（§4.5）。
- **并发**：8 个进程各 add 10 次，正好写满 `MAX_ENTRIES` = 80；第 81 次被额度拒绝且不写日志，id 不重复，没有残留 `.tmp-` 文件。
- 验收：`tests/cli_mem.rs`、`tests/cli_mem_concurrency.rs`；单元测试在 `src/memory/tests.rs`、`src/memory/search.rs`。

### 4.5 P5 `crew mcp`

- **内核**（`mcp::serve<R: BufRead, W: Write>`）：逐行 JSON-RPC 2.0，支持 `initialize`（客户端请求的协议版本在 `2025-06-18`、`2025-03-26`、`2024-11-05` 之内就原样回复，否则回复 `2025-06-18`）、`notifications/initialized`、`ping`、`tools/list`、`tools/call`。未知方法 `-32601`，格式错误 `-32700`；工具执行失败用 `isError: true` 加文本（含 hint），不算协议层错误。stdout 只写协议消息，日志写 stderr。
- **工具**（`src/mcp/tools.rs`，只调库函数）：`crew_mem_list`、`crew_mem_get`、`crew_mem_search`、`crew_mem_add`、`crew_mem_update`、`crew_mem_retire`、`crew_mem_undo`、`crew_mem_log`、`crew_profile`、`crew_doing`（§4.33，改自己终端的 `crew.doing` 标签）；参数用 JSON Schema 描述，输出与对应命令的 `--json` 同结构。只能读写调用者自己的记忆；员工不能增改 pinned。身份取自 `--staff` 或 `CREW_STAFF`，都没有就启动失败（exit 1）。
- **注册**（`src/agent/`）：claude 用 `--mcp-config '{"mcpServers":{"crew":{"command":"<crew 绝对路径>","args":["mcp","--staff","<s>"]}}}'`；codex 用 `-c mcp_servers.crew.command=…` 和 `-c mcp_servers.crew.args=…`（值能被 `toml` 解析）；pi 由 crew 生成的扩展注册（§3.5）。员工的额外 MCP 见 §3.5。
- 验收：`tests/cli_mcp.rs`；单元测试在 `src/mcp/`、`src/agent/`。

### 4.6 S1 demo：`crew serve`

**命令**：`crew serve --stdio`（桌面 app，§4.31.2）；`crew serve [--port N] [--no-open] [--exit-on-stdin-close]`（HTTP，只给测试和调试）。隐藏，供 app 内部使用：不出现在 `crew --help` 的命令列表里（2026-12-03 用户「从 help 里面删 serve」），`crew serve --help` 照常可看；验收 `tests/cli_serve.rs::serve_is_hidden_from_the_top_level_help`。

- serve 不提供网页（DESIGN 第 25 条，2026-12-03）：桌面 app 用 `--stdio`；下面说的是 HTTP 模式，接口与 `--stdio` 共用同一套路由（`App::dispatch`）。
- 默认端口 7878，`--port 0` 由系统分配；只绑 `127.0.0.1`。端口被占用时 exit 1，提示换 `--port` 或用 `--port 0`。
- 启动时生成 32 字节随机 token（64 位十六进制）。stdout **只打印一行** `http://127.0.0.1:<port>/?token=<token>` 并立即 flush；其余信息写 stderr。
- **没有浏览器入口**：`--open` 与 `src/serve/open.rs` 已删除（2026-12-03）。`GET /` 只回一张纯 HTML 说明页（不要 token、只过 Host 白名单、CSP `default-src 'none'`）：旧版 app 拉起新版 crew 时打开的就是它，写着请更新 crew app。
- `--no-open` 保留但不起作用：旧版 app 靠 `serve --help` 里有没有它来识别 crew，留着它旧版 app 才会打开地址、看到说明页；新版 app 认 `--stdio`（§4.12）。
- 前台运行，Ctrl-C 退出；主循环只做鉴权、说明页与分发，读请求进线程池、写请求进唯一的写线程逐个执行、WebSocket 各一个线程，调用 hc 都带期限（§4.27，ADR 0002；2026-12-02 起取代「请求在单线程里逐个处理」）。「当前项目」= 启动时的 cwd，启动时探测一次。
- `--exit-on-stdin-close`：给拉起 `crew serve` 的父进程（桌面外壳，§4.12）用。父进程持有 stdin 管道的写端、不写任何东西；父进程无论怎么结束，写端都会被关闭。读到 EOF 或读出错时 stderr 写一行原因，停止接收新请求，当前请求做完后 exit 0；当前请求 5 秒内没做完就直接 exit 0。默认不开（`/dev/null` 会立刻 EOF，所以必须是显式开关）。判断与线程在库里（`crew::serve::Server::stop_on_eof`）。

**只读接口**（JSON 结构直接复用对应命令的 `--json` 输出，不另造字段）：

| 路径 | 内容 | 对应命令 |
|---|---|---|
| `/` | 给旧版 app 的说明页（纯 HTML，不要 token） | — |
| `/api/staff` | 员工列表 | `crew staff --json` |
| `/api/staff/<name>` | 单个员工 | `crew staff <name> --json` |
| `/api/staff/<name>/memory` | 全部记忆条目（含 `injected`） | `crew mem <name> list --all --json` |
| `/api/staff/<name>/profile` | PROFILE.md 原文，`text/markdown`；没有该文件时 404 | — |
| `/api/lint` | lint 结果 | `crew lint --json` |
| `/api/instances` | 在岗实例：`hc ls --json --label crew=1` 的原样输出，另加 `tree`（§4.8）；WB1 起另加 `shells`（`crew.shell=1` 的终端，读不到为 `null`，§4.26） | — |
| `/api/config` | `config.toml` 的只读视图：`path`、`exists`、`valid`、`error`（`{message, hint}`）、`servers`（`name`、`command`、`args`、`url`、`exposure`、`tool_exposure`、`env_keys`、`header_keys`）。**`env` / `headers` 的值不出现在响应里**（只给键名，DESIGN 第 13 条）；文件不存在时 `exists: false`、`servers: []`；解析失败时 `valid: false`、`error` 带 `Config::parse` 的 `message` 与 `hint` | —（网页设置页专用，`config::view`） |
| `/api/flow/graph` | 协作图的节点（§4.16） | —（网页专用） |

员工不在当前项目可用时按不存在处理（404）。错误响应统一为 `{"error": "…", "hint": "…"}`，状态码按 `ErrorKind` 映射：`NotFound` 404，`Invalid` / `Usage` 400，`Refused` 409，`External` 502（hc 失败），`Io` / `Busy` 500。

**安全校验**（`serve::guard`，每个请求按顺序；任一不过就返回 4xx，不执行任何库调用）：

1. `Host` 必须是 `127.0.0.1:<port>` 或 `localhost:<port>`，否则 403（防 DNS rebinding）。
2. 带 `Origin` 的请求一律 403（2026-12-03）：serve 不再提供页面，浏览器的跨源请求和 WebSocket 握手都带 `Origin`，所以这一条挡住所有网页；合法客户端（测试、`curl`、联调脚本）不带它。
3. token：只认请求头 `X-Crew-Token`，与启动 token 定长比较，否则 401。地址里的 `?token=`、cookie 都不算（不下发 cookie、没有 302）。
4. 所有响应带 `Cache-Control: no-store`、`X-Content-Type-Options: nosniff`、`Referrer-Policy: no-referrer`、`Content-Security-Policy: default-src 'none'`。

**前端**：见 §4.14（2026-12-03 起打进 crew app，§4.31）。主题暗 / 亮，默认跟随 `prefers-color-scheme`；左栏上为在岗实例（每 3 秒轮询 `/api/instances`），下为「员工档案」（用户 2026-12-08 由「员工」改名；每行左边 title、右边员工名，没有 title 时左边是员工名），左栏与这两块都能折叠（状态存 localStorage）；右侧 tab：档案 / 记忆 / 日志 / 高级（编辑 profile.toml）。顶栏的「设置」（`#settings`，路由 `#settings`）进只读设置页：界面语言、主题、`config.toml` 内容。界面语言和主题只在设置页里改（单选框 `input[name="crew-language"]` / `input[name="crew-theme"]`，`value` 是 `en` / `zh-CN`、`light` / `dark`），顶栏不再有 `#lang` / `#theme` 按钮（用户 2026-11-29）。员工有 lint 问题时详情页顶部显示警告条；顶栏的 lint 徽章只在有问题时出现，`/api/lint` 读取失败时显示 `lint ?`，不静默隐藏。键盘：`j` / `k` 选员工，`/` 聚焦搜索。

**分层**：`src/serve/` 只做请求解析、校验、路由、序列化；业务判断在库里，hc 调用在 `src/hc/`。

验收：`tests/serve_api.rs`（含 `tests/serve_api.rs::root_is_a_notice_for_old_apps`、`tests/serve_api.rs::any_origin_rejected`）、`tests/cli_serve.rs`（`tests/cli_serve.rs::serve_prints_one_address_line_and_exits_on_stdin_close`、`tests/cli_serve.rs::open_is_gone_and_no_open_stays_for_old_apps`、`tests/cli_serve.rs::stdio_conflicts_with_port`）、`tests/serve_stdio.rs`；单元测试在 `src/serve/`（guard、token、stdin EOF）。

### 4.7 S2：`crew serve` 写入

网页操作的 actor 固定是 `human`：记忆日志 `by: "human"`，可以改 pinned 条目。业务逻辑全部在库里（`manage`、`memory`、`view`）；所有写入走 `fsutil`，写某员工的文件前先持有该员工的 `StaffLock`，**先过凭据扫描**，命中返回 409，信息里只有文件、行号和模式名。

**写请求的安全校验**：在 §4.6 的 Host → Origin → token 之后，对 `POST` / `PUT` / `DELETE` 再加两条（按顺序，任一不过就不调库；2026-12-03 起删掉了「必须带同源 Origin」和「必须带 `X-Crew-Request: 1`」——它们防的是带 cookie 的跨站请求，cookie 和浏览器入口都没了；`--stdio` 不过 guard，体积上限照样 256 KiB）：

1. 有请求体时 `Content-Type` 必须是 `application/json`（允许带 `; charset=…`），否则 415。
2. 请求体不超过 256 KiB（按 `Content-Length` 和实际读取双重限制），否则 413。

其他方法一律 405。请求体是 JSON 对象，结构里没有的字段报 400（`deny_unknown_fields`）。

**版本号与冲突（`If-Match`）**：

- 文件版本号 = `"<字节数>-<FNV-1a 64 位十六进制>"`，文件不存在时为 `"absent"`；GET 时放在响应头 `ETag` 和 JSON 的 `version` 字段。
- 库在**持有 `StaffLock` 之后**重新读盘、计算版本号，与 `If-Match` 不同就返回 `ErrorKind::Conflict`，什么都不写。HTTP 映射为 409，错误 JSON 多一个 `"conflict": true`；CLI 退出码为 1。
- 文件类编辑（PROFILE.md、profile.toml）必须带 `If-Match`，缺少返回 428。
- 记忆条目不是文件：`PUT` / `DELETE` 单条记忆时在请求体里带 `base`（读取时看到的条目原文），与当前内容不同就 `Conflict`。

**接口**：

| 方法 | 路径 | 请求体 | 成功 | 说明 |
|---|---|---|---|---|
| GET | `/api/meta` | — | 200 `{project:{root,key}, actor:"human", limits:{memory_entry_chars, memory_title_chars, memory_untitled_chars, memory_inject_chars, memory_entries, profile_md_chars}, agents:["pi","claude","codex"], api, build:{version, commit}}`（`api` / `build` 见 §4.31.3） | 限额以库常量为准 |
| GET | `/api/staff/<n>` | — | 200 + `ETag`（profile.toml 版本） | 与 `crew staff <n> --json` 完全一致 |
| PUT | `/api/staff/<n>` | `{title, agent, model, effort, scope, projects, skills, mcp, args}`（全部必填，`model` / `effort` 可为 `null`） | 200 新的 `crew staff <n> --json` 结构 + `ETag` | `name` 不可改；`agent` 可改（§4.25）。需 `If-Match` |
| POST | `/api/staff` | `{name, agent, title, scope, projects, model?, effort?, skills?, mcp?, args?, template?, ui_lang?}` | 201，与 `crew hire --json` 相同（含 `role`、`template`） | 招聘；`template` 与 `ui_lang` 见 §4.32 |
| DELETE | `/api/staff/<n>` | `{confirm: "<n>"}` | 200，与 `crew delete <n> --confirm <n> --json` 相同 | 删除员工（§4.24）；`confirm` 必须等于员工名，否则 400 |
| GET | `/api/staff/<n>/docs/profile` | — | 200 `{text, html, exists, version}` + `ETag` | PROFILE.md 原文与渲染结果 |
| PUT | `/api/staff/<n>/docs/profile` | `{text}` | 200 `{version, chars}` + `ETag` | 需 `If-Match`；上限 `PROFILE_MAX_CHARS` |
| GET | `/api/staff/<n>/memory/log[?n=N]` | — | 200，与 `crew mem <n> log --json -n N` 相同 | 默认 20，`0` 为全部 |
| POST | `/api/staff/<n>/memory` | 见 §4.19 MI2 | 201 `{op, action, id, entry}` | add |
| PUT | `/api/staff/<n>/memory/<id>` | 见 §4.19 MI2，带 `base` | 200 同上 | update |
| DELETE | `/api/staff/<n>/memory/<id>` | `{base}` | 200 同上（`entry: null`） | retire |
| POST | `/api/staff/<n>/memory/undo` | `{op?}` | 200 同上 | 省略 `op` 时撤销最近一条 |
| POST | `/api/render` | `{text}` | 200 `{html}` | 只渲染，不写盘 |

写请求里引用的 skill / mcp 名字没有定义时返回 400 + hint（不是 404：404 会让前端误以为员工本身不存在）；CLI 行为不变。

**校验规则**：

- title 必填（DESIGN 第 24 条）：`POST /api/staff` 与 `PUT /api/staff/<n>` 的 title 为空或只有空白时返回 400、什么都不写（`tests/serve_write.rs` 的 `hire_and_profile_edit_refuse_an_empty_title`）；招聘弹层和「高级」标签提交前先查一遍（`web/src/widgets/staffTitle.ts`）。
- 招聘：先做 `crew hire` 的全部校验，再加 `crew lint` 会报的几条：`args` 不得含适配层参数、`effort` 不与 pi 的 model 后缀冲突（§4.25）、`skills` 每项都能解析且 codex 能发现（与 `crew run` 同一条）、`mcp` 每个名字都能在员工私有 `mcp.toml` → `config.toml` 的 `[mcp.*]` 里解析。网页上 `projects` 必须是绝对路径。
- 编辑 profile.toml：同上几条（按请求里的 `agent` 校验），再加 `Profile` 自身的校验和凭据扫描。用 `Profile::to_toml()` 重写整个文件，**手写的注释会丢失**。
- PROFILE.md：凭据扫描、字数上限。

**删除员工**：见 §4.24。

**Markdown 渲染**（`view::markdown`，pulldown-cmark：表格、任务列表、删除线、脚注、wikilink）：原始 HTML 一律转义显示；链接和图片只允许 `http`、`https`、相对地址和 `#` 锚点，不允许的链接只留文字，图片显示 alt；`[[员工名]]` / `[[员工名|显示文字]]` 渲染成 `<a class="wikilink" href="#staff/员工名">`，名字不合法时只输出文字。

**前端**：档案编辑见 §4.9。有未保存的改动时标题旁显示圆点，切换员工、关闭页面前确认，不做自动保存。保存失败显示服务端的错误和提示；409 冲突时可以「重新载入」或「查看差异」后「覆盖」。记忆输入框旁显示字数，上限取 `/api/meta` 的 `limits`，最终以服务端为准；日志视图每行带「撤销」。招聘与记忆增改用弹层表单，profile.toml 在员工详情页的「高级」标签里改（常驻面板，切标签不丢未保存内容）；retire 和撤销要二次确认，删除员工要输入员工名。`?` 打开快捷键帮助。

验收：`tests/serve_write.rs`、`tests/serve_api.rs`；单元测试在 `src/manage.rs`、`src/view/`、`src/serve/guard.rs`。

### 4.8 在岗实例的父子树

`/api/instances` 返回 `hc ls --json --label crew=1` 的原样字段（`terminals`、`hidden_finished`），另加 `tree`：

```json
{"terminals": [...], "hidden_finished": 3,
 "tree": [
   {"parent": {"address": "t67", "name": null, "agent": "zsh", "status": null, "state": "live", "where": "eagle_eye / 1", "present": true},
    "children": [{"address": "t10k", "children": [{"address": "t10z", "children": []}]}]},
   {"parent": null, "children": [...]}
 ]}
```

- 节点只放 `address` 和 `children`，详细信息按地址到 `terminals` 里找。
- `terminals[]`、`tree[].parent` 另有 `work`（`{worked_ms, since_ms}` 或 `null`）：按 hc 真实状态计的这次工作，`worked_ms` 是已结束各段之和（受阻不算），`since_ms` 是进行中那一段的起点、不在 working 时为 `null`；规则、数据来源与「不知道就是 `null`」见 §4.38。
- 没有终端名的终端多一个 `staff` 字段（`terminals[]` 和 `tree[].parent` 都是）：前台 `crew run` 给正在跑的终端打 `crew.staff` label，但 hc 不能改终端名，所以那个终端的 `name` 是 `null`，界面靠 `staff` 认出员工、显示 title（§4.16 的根节点同理，DESIGN 第 24 条）。有名字的终端**只有认领有效时**（`hc::Claim::Live`，§3.4「认领的读时校验」）才加这个字段，其余不加：网页新开的 shell 名字是 `shell-<n>`，在里面前台 `crew run` 时它既有名字又有有效认领（用户 2026-12-03：「在新开的 shell 里面用 crew 启动任何员工，新开的员工的名字在侧边栏都会变成这个 shell 的名字」）。这种终端的显示规则（`naming.ts`，在 PLAN 这里写死、不靠界面猜）：按员工行显示，主名照 `alias` > title > 员工名 > 实例名；`shell-<n>` 不是这个员工的实例名，所以**不当实例后缀显示**（`instanceSuffix` 只在名字以 `<员工>-` 开头时取后缀）；小字照旧是 `doing`（§4.33），没有 `doing` 又不带 title 时是员工名；用户给这个 shell 起过显示名的，`alias` 当主名、员工名进小字位置，会话退出后 `alias` 回到 shell 行（认领退出时恢复，§3.4）。`crew brief` 不给左栏画行，它照旧只把终端名放在括号里（`验证样例员工 · alice (shell-1)`），因为 `crew revive` / `hc` 认的是终端名。识别是不是这个员工的实例只看名字前缀，不看 `crew.shell`：两者不必互斥，前台结束、label 摘掉后这个终端自动回到 `shells` 那一行，名字或 `alias` 恢复。`crew.staff` 也给不出来时字段是 `null`。取值走 `hc get <地址> --json`，只问没有名字的地址与被认领的地址，缓存与协作图共用（`hc::LabelCache`）；查不到就下次再问，因为 label 是后来才打上的。纯函数 `hc::instances::with_staff(crew, labels, fetch)`，验收在 `src/hc/instances.rs`（`a_named_terminal_with_a_live_claim_gets_its_staff_too`、`a_named_terminal_with_a_stale_claim_keeps_no_staff`）、`tests/serve_api.rs::a_page_shell_running_a_staff_member_is_listed_as_the_staff`、`web/src/naming.test.ts::a web shell running a staff member is named after the staff, not the shell`。
- 每个 `terminals[]`、`tree[].parent` 与 `shells[]` 都多一个 `alias` 字段（没改名时是 `null`）：用户给实例起的显示名，存成 label `crew.alias`（§4.23 第 17 项）。hc 不能改终端名，所以名字只是显示层。**每轮现问、不进缓存**（2026-12-03 Commander 决定，复审 P2 的 30 秒 TTL 与「为显示名另起一次 `hc get`」一并撤掉）：`crew alias`、网页改名、前台 `crew run` 的认领与退出都会改这个 label，缓存只会让左栏慢一拍；`hc::instances::with_relations` 本来就为 `doing` / `reports_to` 对每个终端现问一次 `hc get`，`alias` 从同一份结果写进 `terminals[]`、`tree[].parent`；`shells[]` 的行不在那棵树里，所以把它的地址并进同一轮（`with_shell_aliases` 写回），不用第二份取法——`page_shells` 的那次 `hc get` 只核对 argv（查到一次就一直有效），拿它当显示名会让 shell 改名停在第一次。`hc::LabelCache` 只剩员工名（`crew.staff`，按认领有效性刷新）与 10 秒的失败负缓存。写的入口是 `hc::instances::alias`（先 `hc get` 确认终端存在，再 `hc label <地址> crew.alias=<名>`，空值删掉 label）；写路由不碰任何缓存，网页改名在下一次轮询（≤ 10 秒）出现。显示优先级：`alias` > title > 员工名 > 实例名（DESIGN 第 24 条），前端统一走 `naming.ts`，所以左栏、协作图、面板标题栏、标签页与 `crew brief` 一起变。前台 `crew run` 退出时把 `crew.alias` 恢复成认领前的值（原来没有就摘掉），用户 shell 上的名字不会被会话留下（§3.4）。验收：`src/hc/instances.rs::tests::named_terminals_get_their_display_name_and_null_without_one`、`src/hc/instances.rs::tests::shells_get_their_display_name_from_the_same_round`、`tests/cli_alias.rs`、`tests/serve_api.rs`（`instances_come_from_fake_hc` 的调用序列：一个终端一轮只问一次 `hc get`）、`tests/cli_run.rs::unix_foreground_restores_the_name_the_shell_had`。
- **完成 / 空闲：已读标签 `herdr.seen`**（用户 2026-12-09：「当 agent 完成的时候，working dot 为完成。如果用户查看了某个已经完成的 agent，则需要把这个 agent 的状态更新为空闲」；用户选定照 herdr-app `docs/labels.md` 的 `herdr.seen=<turn>` 约定做，和 herdr-app 等客户端共用：在任一客户端看过，到处都变空闲，重启 app 不丢）：
  - 数据：`terminals[]`、`tree[].parent` 原样带着 hc 的 `turn`（`hc ls --json` 本来就有：终端每离开一次 working 加 1；没有时按 0）；另加 `seen_turn: number|null`：label `herdr.seen` 的值（十进制非负整数），没有这个 label、或值不是这样的整数时为 `null`。值来自 `with_relations` 同一轮现问的 `hc get`（同 `alias`），不另问、不缓存。`shells[]` 不加（网页 shell 行不画状态）。
  - 显示（纯函数 `web/src/seen.ts` 的 `shownStatus(status, turn, seenTurn)`（放在 `web/src/` 根：`flow/` 与 `shell/` 都要用，`shell/` 已经引 `flow/`，放进任一边都成环）；左栏、面板标题栏、协作图三处都先过它再取图标，所以同一个实例三处一样）：`status` 为 `working` / `blocked` / `error` 照旧；其余非空的 `status`（`idle`、`done`、不认得的）在 `seenTurn` 不为 `null` 时，`turn > seenTurn` 显示「完成」，否则「空闲」；`seenTurn` 为 `null` 时照 hc 的原值（现在的规则；缺 label 不等于 0）。没有 `status`（只有 `state`，不是 agent）的照旧；`shownStatus` 对空状态原样返回，所以「启动中」（`statusIconFor` / 协作图 `isStarting`，#417）先判、优先于完成 / 空闲。`seenTurn` 取 `max(接口的 seen_turn, 本页刚写出去的值)`（§4.26「在看」）。「自己不在工作、下级在工作」（`statusIconWithReports`）在它之后套：显示「等待中」（用户 2026-12-10，见下一条）。
  - 写：谁、何时见 §4.26「在看与已读」；路由与只升不降见 §4.23 第 18 项。
  - 以后（这次不做）：「标为未读」是唯一往下写的一次（`herdr.seen=<turn - 1>`，`turn` 为 0 时没有可标的）。入口放在行菜单（`web/src/shell/rowActions.ts` 的 `rowMenuItems`，与「重命名」同级），路由在第 18 项的请求体里加 `unread: true`（只许写 `turn - 1`），届时 `API_LEVEL` 再升。
- 父也是 crew 实例 → 挂在父节点的 `children` 下，可以多层。父不是 crew 实例（如 Commander 自己的终端）→ 子实例作为一组的根，组头 `parent` 带该终端的地址、名字、agent、状态和 hc 的 `where`，`present: true`。父终端已不在 `hc ls --json --all` 里 → 组头只有地址，`present: false`。没有 `parent` 的实例归入 `parent: null` 的一组；例外是**前台认领有效、自己没有 `parent` 的终端**（前台 `crew run`，通常是 Commander，§3.4）：它自己当组头（`parent` 是它自己的地址、名字、agent、状态、`where`、`present` 与 `staff`），它派出的实例挂在 `children` 下，它本身不再作为节点出现在任何组里，但仍留在 `terminals[]` 里（2026-12-01，DESIGN 第 22 条）。前台认领已失效的终端（§3.4「认领的读时校验」）从 `terminals[]` 去掉，不当实例；挂在它下面的实例照「父不是 crew 实例」分组，组头的 `staff` 为 `null`。要核对的终端：`hc ls --json --label crew.interactive=1`（每次请求多这一次调用，`hc::list_claimed`）里的地址，有没有终端名都算（`hc run --name` 起的终端里也能前台 `crew run`，2026-12-01 评审 G2），再加上没有终端名的地址（这次调用失败时靠它兜底）；认领是否有效每次请求都重新 `hc get`（`hc::LabelCache::refresh`），不用缓存。有终端名的组头不补 `staff`（认领有效的除外，见上条：网页 shell 里前台 `crew run`），界面用名字。
- 防环：沿 crew 父链往上走回到自己就是有环；环上地址最小的节点断开与父的边，放进 `parent: null` 组，节点多一个 `"cycle": true`。
- 组按其第一个根节点在 hc 输出中的顺序排列；组内和 `children` 内保持 hc 的顺序。
- 组头的名字来自第二次调用 `hc ls --json --all`；它失败不影响接口：组头只有地址，`present: null`。第一次调用失败返回 502。
- 只看本机终端：`address` 含 `/` 的远端终端排除（§4.11 第 4 项）。
- 分层：树的组装是纯函数 `hc::instances::tree(crew, all, headers)`（`headers` 是自当组头的地址），`hc::instances::checked(crew, all, claimed, labels, fetch)` 核对前台认领、去掉失效的并求出 `headers`（左栏与协作图共用），`hc::instances::list(&mut LabelCache, …)` 调 hc、组装并补 `staff`，`src/serve/` 只调 `list()` 与 `checked()`。
- 前端：左栏「在岗」按组显示，组头和有子节点的实例可折叠，折叠状态存 `localStorage`，轮询刷新后保持。实例行的名字是员工的 title 加实例后缀（员工名优先取终端上的 `staff`（§4.8），没有时按实例名匹配最长的员工名；title 取自 `/api/staff`，没有 title 时退到员工名、实例名），组头有终端名时显示终端名、没有终端名但有员工时显示 title 加员工名；终端没有名字时行上的小字退到员工名（`web/src/naming.ts` 的 `shownTerminal` / `shownNote`，`naming.test.ts`），所以前台 `crew run` 的实例行是「title + 员工名」；行的顺序是「名称 + 任务 → 状态图标」（用户 2026-11-30）：状态只有行尾一个图标（字形与颜色同协作图，`web/src/shell/instStatus.ts`，`instStatus.test.ts`；hc 的状态词 `error`（API 出错、网络中断）和 `blocked` 一样画受阻的三角形，提示写 error，用户 2026-12-08，照 herdr-app `docs/labels.md`「blocked or error: needs you」），状态文字进图标的 `aria-label` 与悬停提示（§4.14「悬停提示」），图标列在实例行和组头之间右对齐；hc 还没认出刚启动的实例时（`agent` 是 `zsh` 之类的前台程序、`status` 为空、终端 `state` 是 `live`），crew 实例的 agent 图标先按 `/api/staff` 里该员工的 `agent` 画（`agentIcon.ts` 的 `agentIconOf`，hc 认出来之后以 hc 为准），状态显示单独的「启动中」（`statusIconFor`，`.st.s` 用 `--muted`，字形是「…」的 `Ellipsis`，提示写 Starting；不用沙漏，也不用实心圆点（那两样是协作图的「等待中」与「完成」，评审 P0）：它不是在干活，不计入工作时长、也不算「下级在工作」（`statusIconWithReports` 不把 starting 换成等待中），hc 真给出认不出的状态词时仍是问号；判定要求 hc 也没认出 agent（`agentIconName` 为空），hc 认出了 agent 却没给状态的是「无状态可报」，照实画问号、不一直说启动中（评审 P2；用户 2026-12-09）；左栏、面板标题栏（`App.tsx` 的 `instanceStatus`）、标签页左端（`SheetBar.tsx` 的 `startingTerminal`，这一格换成「…」、提示 Starting）三处同一个状态（评审 P0）；**自己不在工作（空闲 / 完成 / 无状态）、汇报树里有后代在 working** 的组头与中间节点显示「等待中」（用户 2026-12-10，取代原来的「工作中（下级在工作）」）：字形是 `StatusGlyph` 的 `waiting`（实心蓝点，用户 2026-12-10「不要用沙漏，直接用蓝点」：与工作中同一个实心圆、同一份蓝色 `.st.w`，只是不动；工作中是同一个点加一圈脉动光环，光环停下的地方（图例、协作图胶囊、减少动态）留一圈静止的环，所以两处不动时也分得开）、提示 waiting，不计时（§4.38.2）；自己受阻 / 出错 / 启动中不覆盖。左栏的行（`Instances.tsx`）与面板标题栏（`App.tsx` 的 `instanceStatus`）调同一个 `instStatus.ts::instanceIcons`（已读、启动中、组头是否员工、最后经 `iconsWithReports` 套 `statusIconWithReports`；评审 P2-2），协作图也吃这同一份快照（`buildFlow` 的 `statuses`，§4.16「三处共用状态快照」），三处同一帧同一结论，由 `web/src/flow/model.test.ts::waiting matches the sidebar and the pane title bar` 与 `web/src/flow/model.test.ts::the flow takes its chips and glow from the one status snapshot the sidebar reads` 盯住；另见 `web/src/shell/instStatus.test.ts::a done or idle lead whose reports work shows waiting, the same glyph and word as the team flow`、`web/src/shell/instStatus.test.ts::the pane title bar gets waiting for leads and middle nodes whose reports work`、`web/src/shell/instStatus.test.ts::the sidebar rows and the pane title bar read one instanceIcons over /api/instances`（对照测试也覆盖「启动中」不被盖成等待中，评审 P2-1）；有 `crew.doing`（§4.33）的实例行和组头把 doing 放到名字下面单独一行、和名字左边对齐，不折行（用户 2026-12-08：先改为折行显示全文，同日改定只留一行；员工自己写的 doing 最多 32 列，第二行通常放得下；派活时取任务标题的那一句不截断，长标题整句照写、放不下由右端渐变淡出（用户 2026-12-09：不要「…」）；行没有悬停提示，全文不另外显示（用户 2026-12-09：内部信息不做提示）；`instanceNote` 仍让 doing 代替实例后缀，箭头和状态图标只占第一行的高度并在这条高度里居中），没有 doing 时仍是名字 + 实例后缀一行；**在岗树里一行的任何文字放不下时都在右端渐变淡出、不用省略号**（用户 2026-12-08，把 #395 只给 doing 行做的淡出推广成一条规则）：名字（主名 + faint 实例后缀 / 说明算一个淡出单元）、doing 行、组头的 agent 小字与「Gone」都套同一个 `Instances.tsx::FadeLine`（一行一次测量，宽度或文本变了用 `ResizeObserver` 重量，放不下才挂 `.faded`，掩码在 `app.css`；淡出只加右端透明度，**字色一律保持原色**（用户 2026-12-09 在真 app 里看到淡出的 doing 变成橙色：标记类曾叫 `over`，撞上 `.faint.over` 的超限色 `--b`，现在这个类名只归超限计数，见 §4.9））；「Shell」组与「员工档案」组、协作图节点不套这一层，仍是省略号；节标题（「在岗」）与第 0 层的行左边对齐（用户 2026-11-30，撤回 2061235 的多缩一级），第 1 层起每层右移 `--tree-step`（`web/src/app.css` 的 `--tree-indent` / `--tree-step`）；地址不进正文，也不做悬停提示（用户 2026-12-09：地址、cwd、完整 doing、汇报对象这类内部信息不弹出，§4.14「悬停提示」；DESIGN 第 24 条；`web/src/naming.ts`，`web/src/naming.test.ts`）。
- 左栏的行可以拖动调序，顺序存 cookie（用户 2026-11-30）：「员工」整列表一个 cookie（`crew-staff-order`），「在岗」树按上级分组、只能在同一上级内调序（`crew-inst-order`）；记的是实例名（没有名字用地址兜底），新出现的实例排在已记录项之后，已不存在的条目在写回时清掉，超过 4 KB 从尾部截断。**顶层组（组头）之间也能调序**（用户 2026-12-08：「侧边栏里面领头的员工实例无法被拖动进行排序」）：顶层组的顺序记在同一份 `crew-inst-order` 的保留键 `@roots` 下（`rowOrder.ts` 的 `ROOT_ORDER_KEY`；hc 的终端名与地址只含 `[a-z0-9_-]`，不会撞上 `@`），项是 `groupKey(parent)`——上级的名字、没有名字用地址、没有上级的组是 `-`；新出现的组保持接口给的顺序排在后面，消失的组忽略（写回时清掉）。两个上级同名时按 `groupKey` 一起排（`arrangeByKey`），不会互相挤掉；`hc list --all` 某次失败时服务端把上级的 `name` 填成 `null`，这时沿用上一次见过的组键（`stableGroupKey`，地址 → 键记在组件里），组头顺序不会抖一轮。cookie 超长截断时 `@roots` 先写，先保住组头的顺序。**不跨层级调序**：组头只能落在别的组头之间，实例行只能落在同一上级的兄弟之间，落点提示（drop-before / drop-after）只在同一层出现；展开着的组头落点是「放到后面」时，那条线画在整个组（含子行）的下边，不画在组头和子行之间；线用绝对定位的 `::after` 画，最后一行被选中时不会被它的背景盖住。正在重命名的行（组头、实例行、Shell 行）临时不可拖，鼠标在输入框里拖选文字不会被拖放抢走。组头也能拖到工作区的面板上，在那儿打开它的上级终端（没有上级终端、上级已经不在的组只参与调序，不带工作区载荷）。纯逻辑在 `web/src/shell/rowOrder.ts`（`rowOrder.test.ts`），读写 cookie 的 hook 在 `useRowOrder.ts`，HTML5 拖放在 `useRowDrag.ts`。键盘等价：行可聚焦，Alt+↑/↓ 调序并用 toast 播报新位置（`aria-keyshortcuts`，组头也一样）。
- 员工行的右键「删除…」打开 `web/src/pages/DeleteDialog.tsx`（与员工页右上「删除…」同一个组件，输入员工名才能提交）：删除成功后左栏与员工列表刷新；当前打开的正是这个员工时主区回到空状态（「从左侧选一个员工。」）；`crew-staff-order` 里这一项顺手去掉（`useRowOrder.ts` 的 `forget`，用户 2026-11-30）。删除被拒（在岗实例、最后一个 Commander）时弹层不关，显示服务端的 message 与 hint。
- 实例行、组头和协作图上的节点的右键菜单都有「退出」（`data-id="stop"`，用户 2026-11-30 追加）：调 `POST /api/terminals/<地址>/kill`（§4.23 第 16 项）结束那个终端。每一行（含组头）点了就退、不弹确认、成功也不弹提示（用户 2026-11-30 12:34 / 追加 B：「退出的时候不用弹出提示，直接退出就好了」；hc 的 `die_with_parent` 会连带结束下级，这是既有语义，不再提示；能看见的变化就是行 / 节点消失、终端页离开）。菜单项由 `web/src/rowActions.ts` 的 `rowMenuItems` 生成一份，左栏和协作图共用（`rowActions.test.ts`）。
- 退出的界面是乐观的（用户 2026-11-30：「先在 UI 上隐藏」）：点下去的同一帧就把这次会结束的地址（`endingWith` / `endingWithParents` 算出的子树，含地址本身）记进 `App` 的「正在结束」集合（`useOptimisticEnds.ts`），左栏和协作图渲染时按集合过滤——实例行、整棵子树、组头被结束的整组、协作图节点与连到它们的边；kill 在后台跑，结束后仍列着这些地址的轮询响应也不画（否则行 / 节点会闪回来）。`/api/instances` 与 `/api/flow/graph` 任一边还列着这些地址就继续藏，两边都不再列出才从集合里移除（并集；协作图页没挂载时只看左栏，挂载着却不列某个地址也不算它结束，见 `pendingEnd.test.ts::a_mounted_flow_graph_that_does_not_list_the_address_keeps_it_hidden`）；过滤与集合运算是纯函数 `web/src/shell/pendingEnd.ts`（同一帧隐藏 `pendingEnd.test.ts::begin_end_hides_the_address_and_its_subtree`、嵌套子树 `pendingEnd.test.ts::a_nested_node_is_pruned_even_when_its_parent_keeps_its_children_count`、失败恢复 `pendingEnd.test.ts::failed_end_restores_the_rows_in_the_same_load`、刷新不复现 `pendingEnd.test.ts::a_refresh_that_still_lists_an_ending_address_does_not_bring_it_back`、两侧确认 `pendingEnd.test.ts::both_sides_must_stop_listing_an_address_before_it_counts_as_ended`）。成功后照旧立刻重读 `/api/instances`（`App` 的 `refreshInstances`，不等 3 秒轮询）、协作图页另外重读一次 `/api/flow/graph`（`useFlow` 的 `refresh`）；正开着被结束的终端页（含被组头连带结束的实例）直接回主区空状态，不留最后画面、不盖「实例已退出」提示层；实例自己退出同样移除（§4.26 交互模型 v2 X1，2026-12-01 取代「实例自己退出时的提示层不变」），只有连接断开还有提示（断开超过 1 秒才出现）。失败（409 已结束 / 404 未知 / 502 hc 失败）：先从集合里移除让行 / 节点恢复，再用常驻错误 toast 显示 message 与 hint。

验收：`src/hc/tests.rs`、`tests/serve_api.rs`；自当组头与失效认领：`hc::instances::tests::interactive_root_becomes_its_own_group_header`、`hc::instances::tests::checked_drops_stale_claims_and_promotes_live_ones`、`hc::labels::tests::refresh_asks_again_for_claimed_terminals_only`、`tests/serve_commander_groups.rs`（`live_foreground_commanders_head_their_own_groups`：完整 JSON 与两次请求的 hc 调用序列；`stale_claimed_terminal_cannot_be_ended_or_read_from_the_page`；`live_commander_and_stale_header_with_children_stay_endable`；`flow_graph_uses_the_same_groups`）。

真实 hc 出错样本回归（#433）：`web/src/shell/instStatus.test.ts::instanceIcons draws a real hc error sample as the blocked triangle` 钉住 pi、claude-code 的 `hc ls` 出错样本对应受阻三角（提示 `error`），`hc::tests::status_state_reads_error_from_hc_get_and_hc_ls_samples` 覆盖 `hc get` 对象形与 `hc ls` 字符串形的状态词解析。`hc-get-status-error.json` 取自 `repro.sh` 的投影，保留 `status` 对象形。协作图见 §4.16。

### 4.9 S2 续：实时预览编辑（CodeMirror 6）

（节号沿用旧编号；S3「派活、看屏幕、发消息」不做，见 §4.0。）PROFILE.md 的编辑区是 CodeMirror 6 实时预览（「和 Obsidian 那样直接在预览上面改」）；记忆仍是输入框。CodeMirror 是 npm 依赖，随 `app.js` 打进单 chunk（§2、§4.14）。

**CSP**：不加 `'unsafe-inline'` / `'unsafe-eval'`。CM6 的样式由 `style-mod` 写进一个 `<style>` 元素；2026-12-03 起页面打进 crew app（§4.31），nonce 由 Tauri 按 `tauri.conf.json` 的 CSP 注入（占位符 `__TAURI_STYLE_NONCE__`，`<meta name="crew-style-nonce">` 名字不变），前端经 `EditorView.cspNonce` 交给 CM6；serve 不再下发页面和 nonce。nonce 不放行行内 style 属性。

**视图**：只有实时预览，没有阅读视图、源码模式、分栏和视图切换。

- 标题行和编辑器作为一整块（`.doc-pane`）在主区域里水平居中，最大宽度 800px；窗口窄时占满。
- 打开时编辑器不自动获取焦点（`/` 仍可用；左栏的 `j` / `k` 2026-12-03 已删除）；`Esc` 让出焦点；编辑区里的按键不触发全局快捷键。
- 文件不存在时显示空编辑器和占位提示，输入后保存即新建（`If-Match: absent`）。
- `/api/render` 保留，前端目前不调用。

**实时预览规则**（光标或选区碰到的语法元素显示原始标记，其余隐藏标记、按渲染样式显示）：标题、粗体、斜体、删除线、行内代码隐藏标记符；`[文字](url)` 只显示文字，`Ctrl/⌘+点击` 打开，只允许 `http` / `https`，新标签页 + `noopener`；`[[员工名]]` / `[[员工名|显示文字]]` 是 wikilink 部件，点击跳到 `#staff/<name>`，名字不合法就按普通文字显示；任务列表是复选框部件，点击直接改源码并进撤销栈；无序列表符号显示成 `•`，`---` 显示成分隔线；光标不在表格里时整块换成表格部件；原始 HTML 一律按源码文本显示。所有部件用 DOM API + `textContent` 构造，不用 `innerHTML`。

**字节级保真**：保存的是 `EditorState.doc` 的原文。全文换行都是 `\r\n` 时 `lineSeparator` 用 `\r\n`，否则用 `\n`（混用时 `\r` 作为普通字符留在行尾），读出的文本和原文逐字节相同。没有改动时不发请求。

**编辑行为**：`Ctrl/⌘+S` 保存、`Ctrl/⌘+B/I`、列表回车续行、Backspace 删除列表标记、Tab / Shift+Tab 缩进、撤销 / 重做、字数与上限、未保存圆点、**切员工 / 删除员工 / 关页面先提示**、409 冲突时「重新载入」/「**查看差异**」/「覆盖」、显示服务端的错误和提示、不自动保存。

验收：前端打包测试（`make web-bundle-test`：页面没有内联脚本和内联属性、保留 nonce 占位符）；网页侧走 verify-crew 的档案旅程（`.claude/skills/verify-crew/references/features/staff.md`）。

### 4.10 W0：实测 Windows 原生 hc

只读摸底（2026-11-23，hc 0.1.22），结论已写进 §0 的「影响设计的实测事实」，W1 的方案见 §3.6、§4.11。要点：`hc run` 没有传环境变量的参数，子进程只继承 hc core 的环境；整条命令行上限 32767 个 UTF-16 码元；npm 生成的 `.cmd` 包装要经 cmd.exe，传不了含换行的参数；`hc kill` 后 Windows 是 `signal: null, exit_code: 1`。摸底清单与证据位置见 `docs/history/W0.md`。

### 4.11 W1：crew 库原生 Windows 移植

目标是 DESIGN 第 16 条的「Windows 原生」：数据在 `%USERPROFILE%\.crew`，hc 是 hc.exe。用户 2026-11-23 / 24 的决定：

- **只在原生 Windows 上改传法**：pi、claude 的系统提示写临时文件（W1b，§3.6），环境变量走 `hc connect`（第 2 项）。Linux、macOS（含 WSL2）的 argv、`--dry-run` 输出、测试期望值都不变。
- codex 在原生 Windows 上按长度放行：超出命令行预算就拒绝，绝不截断（第 5、12 项）。
- 在 WSL 里交叉编译，不在 Windows 上装 MSVC；Windows 上不装 pi / claude / codex，**真实上岗没有验证**。

#### 编译与测试方式

- 工具链：`rustup target add x86_64-pc-windows-gnu` + `gcc-mingw-w64-x86-64`（它就是这个 target 的默认链接器，不需要 `.cargo/config.toml`）。
- 静态检查：`cargo clippy --target x86_64-pc-windows-gnu --all-targets -- -D warnings`（在 `make check-all` 里），覆盖 `cfg(windows)` 的代码。
- 测试：`scripts/win-test.sh`（联调脚本，不进 `cargo test`）交叉构建全部测试二进制，保持 `debug/crew.exe`、`debug/deps/<测试>.exe`、`debug/examples/fake-*.exe` 的相对布局拷到 `%TEMP%\crew-wintest-<时间戳>\`，经 WSL interop 逐个运行并汇总；任一失败 exit 1，结束时只删自己建的目录。
- `env!("CARGO_MANIFEST_DIR")`、`env!("CARGO_BIN_EXE_crew")` 在编译时写死成 Linux 路径，所以 `Sandbox` 运行时按 `std::env::current_exe()` 定位 crew 和假程序（`tests/sandbox_layout.rs` 在 Linux 上断言两种找法结果相同）。
- 联调：`scripts/win-e2e.sh`（真实 hc.exe + 假 agent，自己的 `HC_SESSION`，不调用模型）。

#### 现行约定（编号沿用原改动清单）

1. **前台交互与软链**：unix 上前台模式是 `exec`；Windows 上是 spawn + wait，等待期间用 `SetConsoleCtrlHandler(NULL, TRUE)` 忽略 Ctrl-C，透传 agent 的退出码（拿不到时 exit 3），agent 退出后删提示文件。Windows 上 claude 插件目录里的 skill 是**复制**（符号链接要开发者模式或管理员权限；std 不能创建目录联接）。
2. **环境变量**：`hc run` 没有 `--env`。原生 Windows 上派活用 `hc connect`（stdin / stdout 上逐行 JSON-RPC），发 `hello` 和 `terminal.run`，参数 `{argv, name, cwd, labels, env}`，调用方有 `$HC_TERMINAL_ID` 时再加 `caller`（`terminal.run` 不读这个变量，不传时新终端没有父终端）；`env` 是 `{"PATH", "CREW_HOME", "CREW_STAFF"}`，pi 再加 `"PI_PROGRAM_STATUS": "1"`，叠加在 core 的环境上；`argv` 从 agent 绝对路径开始，没有 `/usr/bin/env` 前缀。前台模式用 `Command::envs`。Linux / macOS 仍是 `hc run … -- /usr/bin/env K=V… <agent>`。两条路径靠 `run::plan()` 的平台参数都在 Linux 的 `cargo test` 里测到。
   - Windows 上的 `--dry-run`：派活模式 stdout 两行——`<hc 绝对路径> connect` 和 `terminal.run` 请求的单行 JSON；`--dry-run --json` 为 `{"hc": [<hc 绝对路径>, "connect"], "method": "terminal.run", "params": {…}}`。前台模式 `--dry-run` 为一行 `K=V … <argv…>`；`--json` 为 `{"argv": […], "env": {…}, "cwd": "…"}`。成功输出在所有平台都不变。
   - 假 hc 的 `connect`：逐行读请求，原样追加到 `FAKE_HC_LOG`，对 `terminal.run` 回 `FAKE_HC_RUN_REPLY`；设了 `FAKE_HC_RUN_ERROR` 时回 JSON-RPC 错误。
3. **kill 语义**：Linux `hc kill` 后是 `signal: 1, exit_code: null`，Windows 是 `signal: null, exit_code: 1`。crew 不调用 `hc kill`、不解析终端的 `signal`；判断实例是否结束只看 `state`。
4. **`machines` 字段与远端终端**：`hc ls --json` 多出的字段能解析。Windows core 连上 WSL core 后会出现 `address` 为 `wsl/…` 的远端终端；原生 Windows 和 WSL 是两份数据（DESIGN 第 16 条），所以在岗实例、实例名去重、删除员工前的在岗检查都只看本机终端：`address` 含 `/` 的排除（所有平台）。
5. **命令行预算**（只在原生 Windows 上，所有 agent；`src/launch/cmdline.rs`）：`windows_cmdline` 按 std 在 Windows 上拼命令行的规则（`CommandLineToArgvW` 的逆过程）拼出 agent 的整条 argv，按 UTF-16 码元计数，超过 **30000**（`WINDOWS_CMDLINE_BUDGET`；W0 实测整条上限 32767，留约 2700 余量）就 exit 1，**绝不截断**。
   - 时机（`run::plan()`）：系统提示组装、凭据扫描之后、查询 `hc ls` 之前，按基础实例名和附属文件将来的路径查一次，超了就不调 hc、不写任何文件；实例名去重后按最终 argv 再查一次。提示文件先定路径（`promptfile::path`）、过了预算再写。`--dry-run` 同样检查。
   - 计入 agent 的全部 argv：路径、模型、skill、MCP 配置、首条消息，codex 还有 `-c developer_instructions=<系统提示>`；pi、claude 的系统提示在文件里，只计入路径。
   - 报错只报各段大小（system prompt / first message / MCP config / other），不回显内容；hint 按 agent 区分（codex：改在 WSL2 下运行或删减记忆、PROFILE.md、任务文件；pi、claude：减 MCP 服务器或 skill、缩短任务文件，或改在 WSL2 下运行）。
   - Linux / macOS 不做这项检查（单参数 128 KiB、总量 2 MiB，各段上限已经管住）。
6. **agent 可执行文件**：Windows 上按 `PATHEXT` 查找，只接受 `.exe`；只找到 `.cmd` / `.bat` 时 exit 1，提示用 `CREW_PI` / `CREW_CLAUDE` / `CREW_CODEX` 指向原生可执行文件。
7. **fsutil**：`sync_dir` 在非 unix 上是空操作（NTFS 的元数据由日志保证）；原子替换靠 std 的 `rename`，目标被其他进程占用时失败并提示关闭占用它的程序。
8. **token 随机源**：非 unix 上用 `sys::random_bytes`（`BCryptGenRandom`，§2）。
9. **project-key 与路径匹配**：Windows 路径的规则见 §3.3。
10. **skill 扫描目录**：`native_skill_dirs` 在 Windows 上按 `%USERPROFILE%` 下的同名路径处理（实际位置未实测）。
11. **测试**：unix 专用测试加 `#[cfg(unix)]`；假 hc、假 agent 是 Rust `[[example]]`，两个平台共用（§5.3）；`Sandbox` 在 Windows 上另设 `TEMP`、`TMP`、`SystemRoot`、`USERPROFILE`、`PATHEXT`，`GIT_CONFIG_GLOBAL=NUL`（§5.2）。
12. **codex 在原生 Windows 上**：招聘不限制；上岗按第 5 项的预算；`crew lint` 不检查预算（超预算在 `crew run` 写文件、调 hc 之前就 exit 1，零副作用；lint 不知道任务正文，算不准）；`crew agents` 的 JSON 结构不变，原生 Windows 上 codex 的 `note` 末尾追加预算说明（`note(os)` 按平台参数返回）。

#### 验收

- Linux：「格式与静态检查」全部 exit 0；`tests/cli_run.rs` 里平台从参数传入的用例在 Linux 上也跑。
- WSL 交叉 clippy exit 0；`bash scripts/win-test.sh` exit 0（`#[cfg(windows)]` 的 `windows_*` 用例在 `tests/cli_run.rs`、`tests/cli_hire.rs`）；`bash scripts/win-e2e.sh` exit 0。
- `cargo tree -p crew-rs -e normal | grep tokio` 无输出。

#### 风险与未验证项

- 真实 agent 在原生 Windows 上从未跑过。npm 装的 pi 通常只有 `.cmd` 包装，第 6 项会拒绝它。
- claude 的 `--append-system-prompt-file` 读取时机未实测；pi 读不到文件时会静默把路径当提示文本（hc core 和 crew 的 `%TEMP%` 不同时员工会没有档案和记忆地上岗，`scripts/win-e2e.sh` 能发现，crew 检测不到）。
- 长期运行的实例可能碰上系统清理临时文件；`%TEMP%` 不在用户目录下时只警告。
- Linux / macOS 上系统提示原文仍在 argv 里，同机其他用户能从 `/proc/<pid>/cmdline` 读到（现状，用户决定不改）。
- `terminal.run` 的行为和预算 30000 都是在 hc 0.1.22 上实测的，hc 升级后可能变。

### 4.12 D1：`desktop/` Tauri 外壳

DESIGN 第 15 条；部署见 [arch/03-deploy.md](arch/03-deploy.md)，启动与退出见 [arch/05-flow-desktop-start.md](arch/05-flow-desktop-start.md)。依赖选型见 §2「桌面外壳的依赖」。

- **位置**：`desktop/` 是独立 crate `crew-desktop`（workspace 成员，不在 `default-members`）。选择页（`index.html`）和员工界面（`app.html`，原 `web/`）都打进 app 的 `frontendDist`（`desktop/ui/dist/`，不入库）；员工界面经外壳的命令和 `crew serve --stdio` 说话（§4.31）。
- **选运行位置**：本机（排第一），或某个 WSL 发行版（`wsl.exe -l -q`，输出按 UTF-16LE 解码）。发行版名字必须在列表里且只含 `[A-Za-z0-9._-]`。选择记在外壳自己的配置里。
- **crew 路径**（用户不填）：不论来源，启动前都用 `<crew> serve --help` 确认它把 `--stdio` 列为选项（§4.31.2），不支持就报错（太旧或不是 crew-rs）。按顺序取第一个（`launch::resolve_crew`）：
  1. 高级里手填并固定的路径（`pinned = true`）：校验失败不再往下找，报错并展开「高级」。
  2. 本机：外壳同目录下的 `crew[.exe]`（`launch::bundled_crew`）。WSL：上次探测到的路径（`found`），help 检查不过就清掉重新探测。
  3. WSL：自动探测，找到就写进 `found`。
  4. 已保存但未固定的手填路径（`pinned = false` 的 `exe`），只作后备。
  5. 都没有：报错并展开「高级」；WSL 下列出探测到但被排除的候选。
- **WSL 自动探测**（`launch::wsl_probe_launch`、`launch::parse_probe`）：
  - 命令 `wsl.exe -d <发行版> --cd ~ --exec /bin/sh -c <WSL_PROBE_SCRIPT>`；脚本是编译进外壳的固定常量，不拼接用户输入。
  - 候选顺序：用户登录 shell 以 `-lic` 执行 `command -v crew` 的结果，然后 `~/.cargo/bin/crew`、`~/.local/bin/crew`、`/usr/local/bin/crew`、`/usr/bin/crew`；每个候选要可执行且 `serve --help` 含 `--no-open`，取第一个通过的。
  - 登录 shell 的输出只取 `@crew-path-begin` / `@crew-path-end` 之间以 `/` 开头的行；脚本对每个候选打印 `@crew-probe ok|no <路径>`，外壳只认这种行。超时：登录 shell 10 秒、每个候选的 help 5 秒，整个 `wsl.exe` 30 秒（`launch::PROBE_TIMEOUT_SECS`）。
  - **登录 shell 的 PATH**：`wsl.exe --exec` 不加载 shell 配置，`crew serve` 会找不到 `~/.local/bin` 等目录里的 hc、agent。探测时同一次 `-lic` 再打印 `@crew-probe path <PATH>`；外壳校验（非空、无控制字符、只留以 `/` 开头的段并去重）后缓存在配置的 `path` 里。`path` 为空时不论 crew 从哪来都探测一次，一次启动最多探测一次；探测失败不挡启动。WSL 下所有调用 crew 的命令在 `--exec` 后加 `/usr/bin/env PATH=<登录 PATH>`（crew 路径含 `=` 时不加）。
- **工作目录**：总是显式传；高级里留空时 WSL 是 `~`，本机是用户主目录（`launch::default_workdir`）。
- **选择页**：默认只有运行位置和「启动」，crew 路径、工作目录收进折叠的「高级」；错误带 `open_advanced` 时自动展开。只在没有记住运行位置（首次）、读配置失败、或设置页 / 失败屏「切换 WSL 环境…」（带 `?choose=1`）时出现；点「启动」后外壳立刻打开 `crew` 窗口，这页在 `crew` 窗口画出首帧后关掉，没有「正在启动」进度（下一条）。
- **启动**（2026-12-03 用户：「在启动时 windows 上需要连接到 wsl 的时候，应该直接跳到主页面里面的骨架屏里面来，不要另外维护界面」）：有上次的位置时（`main` 窗口 `create: false`）、或选择页点「启动」后，外壳**立刻**打开 `crew` 窗口（`main.rs::launch`），后台连 serve（预热、解析 crew、hello、版本核对都在后台线程）。页面首帧就是主界面的骨架屏（`web/src/shell/Skeleton.tsx`：左栏、标签栏、内容区的占位，布局 class 与真界面相同，左栏宽度 / 折叠照存下的值，颜色走主题变量；占位块晚 150 ms 淡入，serve 已在跑、百毫秒内就绪时不闪灰块），内容区写「正在连接 crew serve（<位置>）…」；窗口仍等 `page_ready` 才显示，骨架就是首帧。页面经 `get_backend` 取 `connecting` / `ready` / `failed`（`page::backend_view`），外壳每次可能变化时向 `crew` 窗口发 `backend-state`（无载荷，页面收到后再问，晚到的事件带不来旧状态）。`ready` 后挂真界面拉数据；`failed`（找不到 crew、版本不符、WSL 起不来、serve 退出且不再重启）在同一屏的内容区显示原因、提示、stderr 与「重试」（`retry_start`：按保存的位置在同一窗口重新启动）、「切换 WSL 环境…」（`switch_location`，选择页带上同一个错误、需要时展开「高级」），不再跳回选择页。W5 重启期间真界面留着、顶部一条「crew serve 停了，正在重新连接…」；重启放弃才换成失败屏，重试连上后终端会话立即重连。启动中切换运行位置（`stop()` 清掉 `starting`）时后台拿到的 serve 直接结束。页面判断是纯函数 `web/src/shell/boot.ts`。验证：`page::tests::backend_view_is_ready_connecting_or_failed`、`web/src/shell/boot.test.ts::a cold start shows the skeleton until serve is ready, then the app`、`web/src/shell/boot.test.ts::a serve restart keeps the app on screen with a reconnecting note`、`web/src/api/desktop.test.ts::parseBackend reads the three phases and refuses other shapes`；mock 模式 `app.html?mockBoot=hold|fail|<毫秒>` 截骨架与失败屏。
- **启动的命令行**（测试断言完整 argv）：本机 `<crew> serve --stdio`，cwd = 工作目录，环境里带上外壳自己的 `HC_SESSION`（见下条 W8）；WSL `wsl.exe -d <发行版> --cd <工作目录> --exec /usr/bin/env PATH=<登录 PATH> [HC_SESSION=<会话>] <crew> serve --stdio`。stdin / stdout 是帧通道（§4.31.2），外壳一直持有 stdin 的写端。
- **握手**：跳过 `CREW-STDIO/1` 之前的输出（记 stderr，最多 64 KiB），读 hello 帧；10 秒内（`launch::HELLO_TIMEOUT_SECS`）没拿到、格式不对或子进程退出，显示错误和 stderr 的最后几行。hello 的 `api` 不等于 `backend::EXPECTED_API` 时结束子进程，`crew` 窗口的失败屏说明哪一边旧了、怎么更新（`launch::check_api`，§4.31.3）。验证：`launch::tests::check_api_wants_equal_levels_and_says_who_to_update`、`backend::tests::a_serve_without_hello_is_refused`。
- **WebView 权限**：两个窗口都只加载 app 自带的页面，没有 `remote`。`desktop/build.rs` 声明全部命令；`desktop/capabilities/main.json` 只把 `get_state`、`start`、`set_tray_texts` 给选择页 `main`；`crew.json` 给员工界面 `crew` 它自己的命令（§4.31.1）、`core:event:allow-listen` / `allow-unlisten`（收 `backend-restarted`、`backend-state`）和下面的窗口控制六项，不给选择页的命令、不给文件系统 / shell / opener 权限。
  - **窗口控制**（2026-12-02 用户拍板「去掉 Windows 默认边框，改用 crew 自己的 React 标题栏」）：`crew` 窗口要能拖动、最小化、最大化/还原、关闭，所以 `crew.json` 带六项 `core:window:allow-start-dragging`、`core:window:allow-internal-toggle-maximize`、`core:window:allow-minimize`、`core:window:allow-toggle-maximize`、`core:window:allow-is-maximized`、`core:window:allow-close`。页面从 `get_desktop` 的 `frame = "custom"` 判断要不要画按钮。最大化按钮在窗口已最大化时换成「还原」图标与文字：每次 `resize` 调一次 `isMaximized()`（最大化也可能来自双击拖动区、Win+↑、贴靠，所以不自己记状态），只认最后一次的回答；按钮的 IPC 失败只记控制台。关闭按钮调 `getCurrentWindow().close()`，落到现有的 `CloseRequested`（有托盘就隐藏、没有托盘才真退出），行为与系统关闭按钮一致。验证：`tests::capabilities_grant_the_windows_the_least_they_need`（两个文件逐项比对，均无 `remote`）、`tests::the_crew_window_leaves_html5_drag_and_drop_to_the_page`（同一段 `open_crew_window` 源码里断言 `.decorations(false)`）、`web/src/shell/windowButtons.test.ts`。
  - **两个窗口**：选择页是 `main`；开始启动时就开窗口 `crew` 加载 `app.html`，它画出首帧后关掉 `main`（上条「启动」）。切换运行位置时结束子进程、重新打开 `main`、关掉 `crew`；`crew serve` 退出且不再重启时 `crew` 窗口留着、显示失败屏（没有 `crew` 窗口时才回选择页）；`crew` 窗口销毁时外壳关掉它的全部终端流。
- **设置页的 WSL 环境**（2026-11-29 用户决定：托盘不放「切换运行位置」，改在设置里配；2026-12-09 用户：标题一律叫「WSL 环境」，WSL 下值只写发行版名、本机写「不使用（本机）」；`web/src/pages/RunLocationSection.tsx`）：页面调 `get_desktop` 取 `location`，「切换 WSL 环境…」调 `switch_location`：外壳另起线程在 `windows` 锁下 `stop()` 并带 `?choose=1` 打开选择页、关掉 `crew` 窗口（§4.31.1，取代原来的初始化脚本 `window.__CREW_DESKTOP__` 与保留路径导航）。验证：`web/src/api/desktop.test.ts`。连接中的骨架屏没有设置页；连不上时失败屏有同一个「切换 WSL 环境…」。
- **外部链接**（2026-11-30，`desktop/src/page.rs`、`desktop/src/browser.rs`）：`crew` 窗口里只加载 app 自己的来源（`tauri://localhost`、Windows 上 `http://tauri.localhost`；`page::is_app`）。`on_navigation`（`page::navigation`）：app 来源照常加载；别的 `http` / `https` 地址取消导航、交给系统默认浏览器；其它协议（`file:`、`javascript:`、`data:`、自定义协议）取消、什么都不做。`on_new_window`（`window.open`、`target="_blank"`；`page::new_window`）：一律不建应用内窗口（`NewWindowResponse::Deny`），`http` / `https` 交给系统浏览器。打开浏览器只用标准库起进程、不经 shell，URL 是单独一个参数：Windows `%SystemRoot%\System32\rundll32.exe url.dll,FileProtocolHandler <url>`（不用 `cmd /c start`，`&` 会被当成命令分隔），macOS `/usr/bin/open`，Linux `xdg-open`；起不来只在 stderr 记一行（只写来源，不写查询串）。不加 opener 插件。验证：`page::tests::only_the_app_origin_loads_and_only_http_goes_to_the_browser`、`page::tests::new_windows_go_to_the_browser_only_for_http`、`browser::tests::the_url_is_a_single_argument_with_no_shell`（交叉编译到 Windows 原生也跑）。
- **托盘与界面语言**（DESIGN 第 21 条，`desktop/src/tray.rs`）：托盘两项（`open`、`quit`）跟员工界面的语言；Rust 只带英文缺省，中文来自 `desktop/ui/src/i18n/zh-CN.ts`。选择页每次打开调 `set_tray_texts(lang, texts)` 把整张表给齐；校验（`tray::validate`）：1–8 种语言、每条 1–40 个字符、无控制字符、不认识的字段拒绝（含旧的 `choose`：选择页和外壳一起打包，带它的表只能是 bug），任何一条不合格整张表拒绝。员工界面换语言时调 `set_ui_lang(lang)`（`tray::check_lang` 只收 2–16 个字母数字或 `-`），与当前语言不同就改菜单文字，并把它记进 `cache.json` 的 `ui_lang_seen`（§4.36.2；取代原来读 cookie `crew-lang`）。选择页语言：`get_state` 的 `ui_lang`（`app.toml` 的 `ui.lang`，没有时 `ui_lang_seen`，`appfile::first_frame`）> `navigator.languages` > `en`。验证：`tray::tests::set_ui_lang_takes_only_well_formed_tags`。
- **外壳配置**（§4.36，AT1 起）：Tauri `app_config_dir()`（标识符 `dev.herdrcrew.desktop`；开发版可用 `CREW_DEV_APP_DIR` 换目录）下两个文件。`app.toml` 的 `[location]` 是用户的选择：`last`（`"native"` / `"wsl:<发行版>"`）和每个位置的 `crew`、`pinned`、`workdir`（`desktop/src/appfile.rs` 的 `location_from` / `remember_ops`）；`cache.json` 是外壳自己探测到的：每个位置的 `found`、`path` 与页面上次生效的 `ui_theme_seen`、`ui_lang_seen`（`launch::Cache`）。内存里仍是同一个 `launch::Config`（`Spot` 带 `{exe, pinned, found, path, workdir}`），启动时由两个文件拼起来。点「启动」时高级里的 crew 路径非空就写进 `crew` 并 `pinned = true`，空就去掉 `pinned`、`crew` 保留作后备；不论成败都保存：`[location]` 只按键改写（`last` 和这个位置的三个键，回到默认的键删掉），`found` / `path` 写 `cache.json`；W2 后台刷新登录 PATH 只写 `cache.json`。旧版的 `config.json`（含只有 `{exe, workdir}` 的 D1 版）在启动时迁移一次，之后改名为 `config.json.bak`（§4.36.7，`desktop/src/migrate.rs`）。`app.toml` 读不出时 `[location]` 当作没有、打开选择页并显示错误，点「启动」照常启动、只是不保存。
- **Windows 本机模式**：默认用安装包自带的 `crew.exe`，cwd 默认 `%USERPROFILE%`。手填路径的规则（`launch::Os`，Linux 上也测）：绝对路径指盘符、UNC 或 `\\?\` 路径；去掉首尾空白和一对包住整条路径的双引号；没有扩展名而 `<路径>.exe` 是文件时补上，补全后仍不以 `.exe` 结尾就拒绝。子进程带 `CREATE_NO_WINDOW`；`decode_console` 只在奇数位出现 0 字节时才按 UTF-16LE 解码。
- **关窗缩到托盘**（`tray::on_close`、`tray::reopen`，纯函数，单测 `close_hides_only_with_tray`、`reopen_prefers_crew_window_then_chooser`）：
  - 托盘图标建成功（`Shell.has_tray`，在 `setup_tray` 返回 `Ok` 后才置位）时，任一窗口（`main`、`crew`）的关闭按钮都只隐藏窗口（`CloseRequested` → `prevent_close` + `hide`），托盘图标和 `crew serve` 继续运行；只有托盘「退出」真正退出。`has_tray` 用单独的 `AtomicBool` 而不是 `Tray` 的锁：关闭事件在主线程，持有 `Tray` 锁的线程可能正等主线程改菜单文字。
  - 没有托盘（`setup_tray` 失败，例如没有 StatusNotifier 宿主）时关闭按钮照旧：最后一个窗口关掉、外壳退出、收掉子进程，不留看不见的进程。
  - 恢复窗口：托盘「打开窗口」、Windows / macOS 上左键单击托盘图标（`show_menu_on_left_click(false)`，右键出菜单；Linux 托盘只有菜单）、再次启动外壳（single-instance）都走 `reopen_window`：有 `crew` 窗口就显示它，否则显示 `main`，两个都没有（按保存的选择启动、还在头 1 秒）就打开选择页显示进度。
  - 隐藏期间 `crew serve` 中途退出，`crew` 窗口（仍隐藏）换成失败屏，用户从托盘打开时看到原因与「重试」。
  - 已知局限：Linux 上托盘图标建成功但桌面没有托盘宿主（WSLg、未装扩展的 GNOME）时，关窗后看不到托盘；再次启动外壳会把窗口带回来（single-instance）。
  - 出错提示 `REOPEN_HINT`（选择页 `asProblem` 同句）是「从托盘菜单退出 crew（没有托盘图标时关闭窗口），再重新打开」，因为有托盘时关窗不再退出。
- **退出**：托盘「退出」、没有托盘时关闭窗口、切换运行位置时 `Running::stop()` 先告诉页面的终端流 `closed 1012 backend-stopped`、关 stdin，再 kill 子进程并 wait（WSL 模式下结束 `wsl.exe` 后发行版里的 `crew serve` 随之退出）。外壳被强杀时 stdin 随之关闭，`crew serve --stdio` 读到 EOF 退出（§4.31.2）。不用 Job Object。
- **WSL 网络**（W7，2026-12-03 起不再适用）：外壳经 `wsl.exe` 的 stdio 与 serve 通信（§4.31），不再依赖 WSL2 把 localhost 转发到 Windows，`launch::forward_hint` 已删除。
- **WSL 保活**（W1，2026-12-02，用户拍板「退出外壳不停」）：WSL 方式启动成功后，外壳保证发行版里有一个常驻客户端 `wsl.exe -d <发行版> --exec sh -c "while :; do sleep 3600; done" crew-keep-awake`。`$0` 参数 `crew-keep-awake` 是标记：每次启动先跑 `launch.rs` 的 `KEEP_AWAKE_STATUS_SCRIPT`（`ps -eo pid=,args=` 只认 argv **以该标记结尾**的进程），有一个就不再起第二个；脚本自己那行 `sh -c` 与用户开的其它 WSL 客户端都不匹配，不会被碰到。它**不随外壳退出而停止**——这正是它存在的理由：`instanceIdleTimeout` 默认 15000 ms，没有客户端时发行版连同 hc core 与员工终端一起被关掉。切到本机模式启动时用 `launch.rs` 的 `KEEP_AWAKE_KILL_SCRIPT` 停掉（同样只认带标记的进程）。保活进程不调用 hc，不违反 DESIGN 第 15 条。起不来只记 stderr 一行，不挡启动。验证：`launch::tests::keep_awake_launch_is_one_wsl_client_marked_in_its_argv`、`keep_awake_scripts_match_only_a_trailing_marker`、`parse_keep_awake_pids_reads_only_the_marked_lines`；实机见 verify-crew 的 `desk-wsl-keepawake`。
- **WSL 冷启动预热**（W3）：WSL 方式在解析 crew 之前先 `wsl.exe -d <发行版> --exec true`（`child::prewarm`，上限 `launch::PREWARM_TIMEOUT_SECS` = 60 秒），成功后才开始算 10 秒的 hello 期限（`HELLO_TIMEOUT_SECS`）；系统启动时 `systemd` 与发行版自带的等待都在这段时间里，不必再点一次「启动」。失败报「发行版没有完成启动」并建议 `wsl --shutdown` 后重试。这段时间 `crew` 窗口显示骨架屏（上条「启动」）；Rust 侧不写用户可见的中文，界面文案走页面的 `t()`。验证：`launch::tests::prewarm_has_its_own_budget_before_the_address_deadline`。
- **登录 PATH 后台刷新**（W2）：启动时先用缓存的 `path`（不耽误启动），同时在后台用 `child::probe_wsl` 重探一次登录 shell；探到的 PATH 与缓存不同且非空时写进配置（**下次启动**生效）并在 stderr 记一行 `the login shell PATH in <发行版> changed; the next start will use it`。探不通不写、不报错。验证：`launch::tests::login_path_changed_only_for_a_new_non_empty_path`。
- **`wsl.exe -l -q` 有超时**（W4）：`child::list_distros_within` 走 `output_within`（`LIST_TIMEOUT_SECS` = 10 秒）；超时或失败时把「WSL 没有响应」放进 `get_state` 的 `error`（选择页错误框），不再让选择页一直加载。`explain_wsl` 复用同一个结果。验证：先 `wsl --shutdown` 立刻打开外壳的实机检查（verify-crew `desk-wsl-coldstart`）。
- **serve 退出后自动重启**（W5）：WSL 方式把解析结果（crew、工作目录、登录 PATH、会话）记在 `Inner.restart`；`watch` 发现子进程退出后，先告诉页面的终端流 `closed 1012`（还会重试时 `backend-restarted`，否则 `backend-stopped`），按 1 秒、2 秒、5 秒（`restart_delay`）重试 3 次；新 serve 通过 hello 校验就继续看住它，并向 `crew` 窗口发 `backend-restarted`（窗口不重开，页面重新拉数据、重开终端；重启期间 `api` 回 503 `backend: restarting`）。hello 的 `api` 变了算失败。重启期间外壳向 `crew` 窗口发 `backend-state`（`connecting`、`restart: true`），页面留着真界面、顶部显示正在重新连接。3 次都失败时 `crew` 窗口换成失败屏显示退出码与 stderr（「重试」从头启动）；中途用户点了「重试」/切换位置则这次重启作废。稳定运行满 60 秒（`RESTART_STABLE`）后重试计数清零，之后再崩仍从 1 秒重试。本机模式不自动重启，serve 退出直接显示失败屏。验证：`tests::restart_delay_grows_to_five_seconds_and_stops_after_three`、`tests::a_serve_that_kept_running_earns_its_retries_back`、`backend::tests::a_serve_that_goes_away_answers_waiting_calls_and_new_streams`；实机见 `desk-wsl-restart`。
- **传 `HC_SESSION`**（W8）：外壳进程自己有非空的 `HC_SESSION` 时（`launch::usable_session`：非空、≤128 字节、无控制字符与 `=`）显式带给 serve：WSL 模式下作为 `/usr/bin/env` 的额外参数（`Launch.env` 为空），本机模式作为子进程环境。`serve --help` 探测不带它，argv 与原来一致。验证：`launch::tests::wsl_serve_carries_the_session_through_env`、`native_serve_gets_the_session_as_an_environment_variable`、`help_and_probe_argv_carry_no_session`、`usable_session_rejects_what_would_break_the_environment`。
- **不做**：不读写 `~/.crew`，不走 `\\wsl.localhost`（DESIGN 第 14 条）；不依赖主 crate；不调用 hc。代码签名、MSVC 构建、macOS / Linux 的 app 安装包不做（用户 2026-12-14 定，ADR 0012 Q3–Q5）；app 的更新见 §4.41（外壳只运行当版的 `install.ps1`，不解析清单）。
- **Windows 构建**：在 WSL 里交叉编译 `x86_64-pc-windows-gnu`（需要 mingw-w64 的 gcc 和 windres），`crew-desktop.exe` 要和 `WebView2Loader.dll` 放在一起。
- **安装包**（Windows，NSIS）：`make desktop-installer` → `scripts/desktop-installer.sh`，用 `desktop/installer/crew.nsi` + `makensis` 打包交叉编译的 release 产物（理由见 §2「安装包工具」），输出 `target/installer/crew-<版本>-x64-setup.exe`。按用户安装到 `%LOCALAPPDATA%\Programs\crew\`（`crew-desktop.exe`、`crew.exe`、`WebView2Loader.dll`、`uninstall.exe`），开始菜单 `crew.lnk`，卸载信息在 `HKCU\…\Uninstall\dev.herdrcrew.desktop`，支持 `/S`。卸载不删外壳配置、WebView2 缓存和 `%USERPROFILE%\.crew`。安装目录里的程序正在运行时提示先退出，不替用户杀进程。不内置 WebView2 运行时，缺失时提示去哪装。装到本机用 `make install`（WSL 里两边都装；只装一边用 `make install-linux` / `make install-windows`）：Windows 这边由 `scripts/install-windows.sh` 取 `%TEMP%`、`%LOCALAPPDATA%` 与注册表里的安装位置，Windows 上有 `crew.exe` / `crew-desktop.exe` 在运行时 exit 1、不结束进程，把安装包复制到 `%TEMP%` 下的临时目录运行 `/S`，装完比对安装目录与 `stage/` 的 sha256 并删掉临时目录；`--dry-run` 只探测、打印步骤，不构建不安装。
- **检查命令**：`cargo fmt --check -p crew-desktop && cargo clippy -p crew-desktop --all-targets -- -D warnings && cargo test -p crew-desktop`。
- 验收：`desktop/src/` 各模块的单元测试（完整 argv、探测输出解析、路径规则、capabilities 只给 `main` 与 `crew` 各自需要的那几项）；`git grep -nE '~/\.crew\b|"\.crew"|wsl\.localhost|\\\\wsl\$' -- desktop/ | grep -vE '^[^:]+:[0-9]+:[[:space:]]*(//|#|;)'` 无输出（只认路径字面量 `~/.crew`、`".crew"`（`join(".crew")` 这类拼路径）、`wsl.localhost`、`\\wsl$`，去掉注释行；旧写法 `'\.crew'` 会误中 `r.crew` 这类字段与注释）；实机旅程见 verify-crew 的 `references/features/desktop.md`。

### 4.13 SK：安装 crew 自带的 skill（已撤销）

已撤销（用户 2026-11-24 决定）：crew 不安装、不管理 skill，`skills/teamup/` 由用户自行安装（DESIGN 第 18 条）。原方案与删除清单见 `docs/history/SK.md`。

### 4.14 前端重写：构建、骨架与第 1 阶段分工

网页（`web/`）和桌面选择页（`desktop/ui/`）用 React + TypeScript + Vite，pnpm 管理（用户 2026-11-24 决定）；不引成套带样式的组件库，组件库只按包引入 headless 原语（Radix，用户 2026-12-07），样式仍只写在 `web/src/app.css`。依赖理由与构建规则见 §2。当时的三人分工见 `docs/history/FE.md`。

**结构**：仓库根是单一 pnpm 项目（`package.json`、`pnpm-lock.yaml`、`tsconfig.json`：strict + noEmit，覆盖 `web/src` 与 `desktop/ui/src`），两个入口各一份 `vite.config.ts`。`web/src/`：`main.tsx`、`app.css`、`api/`（`client.ts`、`types.ts`、`endpoints.ts`）、`shell/`（顶栏（没有语言 / 主题按钮，这两项在设置页）、左栏（`Aside.tsx` 把在岗实例与员工两节和右键菜单拼在一起；`Instances.tsx`、`StaffList.tsx` 是两节的行；自定义右键菜单 `widgets/ContextMenu.tsx`（`shell/` 里不再有它），`nativeMenu.ts` 决定哪些元素仍用系统菜单（输入框、CodeMirror），纯函数带 `nativeMenu.test.ts`；终端的右键菜单是 `term/menu.ts`（项）+ `term/clipboard.ts`（剪贴板），2026-12-03；`rowOrder.ts` + `useRowOrder.ts` + `useRowDrag.ts` 是拖动调序与 cookie，§4.8；`ToastProvider.tsx` 是 toast 的持有者（`main.tsx` 里包住 `App`：`App` 自己也弹「结束失败」，组件读不到自己返回值里提供的 context，WK4 评审 I1）、`platform.ts` 只给文案判平台（空状态里的快捷键），`useEndTerminal.ts` 是两节的行和协作图节点共用的「退出」动作，`pendingEnd.ts` + `useOptimisticEnds.ts` 是它的乐观隐藏：点下去先藏、失败恢复、数据确认后才放出来；顶栏的次要按钮（设置、协作图、lint、帮助）只有 `NavButtons.tsx` 一份，挂在左栏底部的 `AsideFoot.tsx` 里（搜索框 `#search` 也在那里；用户 2026-12-01：左栏收起时图标行跟着收起，不挪到顶栏））、主题、toast、对话框、lint 徽章，以及 `collapse.ts`：左栏与「在岗」「员工」两栏共用的折叠状态，存 localStorage；`asideWidth.ts` + `AsideHandle.tsx`：左栏与主区域之间的拖动条，宽度 180 px 到视口一半、默认 280 px，双击恢复默认，方向键每次 16 px（Shift 64 px）、Home / End 到最小 / 最大、Enter 复位，`role="separator"` 带 `aria-valuenow` / `aria-valuemin` / `aria-valuemax`，拖动用指针捕获、不选字、不把鼠标事件漏给终端；外观与分屏拖动条共用 `.sash`（§4.26），指针按下不显示键盘焦点、只有键盘操作才显示；宽度存 cookie `crew-aside-w`（只存非默认值；桌面外壳换端口 localStorage 会丢），收起再展开仍是拖过的宽度，用户 2026-11-29）、`pages/`（含 `SettingsPage.tsx` 设置页，§4.6；`AdvancedTab.tsx` 员工页「高级」标签里的 profile.toml 表单，§4.7）、`editor/`（CodeMirror 封装 + nonce）、`flow/`（协作图，§4.16）、`term/`（终端页、终端设置与配色，§4.23）、`i18n/`，以及 `naming.ts`（给人看的名字怎么取：title → 员工名 → 实例名，不返回地址；DESIGN 第 24 条）、`rowActions.ts`（行菜单项与「结束一个终端会连带结束哪些」的纯函数：左栏与协作图共用，`rowActions.test.ts`）。`web/dist/` 不入库，由 `include_str!` 嵌入；`web/LICENSES.txt` 由 `make web` 生成、入库。`make web` = `pnpm install --frozen-lockfile && pnpm build`（两个入口都构建），`make web-check` = `pnpm exec tsc --noEmit`。

#### 约定

- 路由用 hash（`#staff/<name>`），不引路由库；状态用 `useState` / `useEffect` 加几个小 hook，不引状态库。
- 样式只写在 `web/src/app.css`：不引成套带样式的组件库、不引 CSS-in-JS；新颜色先进 `:root` 变量，组件取主题也走这些变量。React 的 `style={{…}}` 走 CSSOM，CSP 不拦，但只允许传 CSS 变量这种算出来的值；第三方库内部写的 `style` 同理，首页的 nonce CSP 下要实测 0 违规（§4.16 FL3）。
- **组件非必要不新建，先复用 Radix**（用户 2026-12-07）：菜单、下拉、提示、开关、标签、折叠这类交互部件，先用已引入的 `@radix-ui/react-*` 原语（`widgets/Tooltip.tsx` 是提示的统一入口，`data-state` 挂样式）；已引入的包里没有、确实要新包时，先在 §2 写清理由再引；只有 Radix 做不到的领域部件（终端、分屏、协作图这类）才手写，并在报告里写明理由。图标一律用 `lucide-react`，不再手画字形（窗口按钮、`PinGlyph`、`FullscreenGlyph` 这类报告 §六.1 列出的保留项，以及 `widgets/agentIcon.tsx` 里 pi / claude / codex 的品牌图标除外：用户 2026-12-08 要求，lucide 没有品牌标志，形状拷自 herdr-app 的 `defaults/icons/`（LobeHub icons 的 ClaudeCode / Codex 与 pi 项目，MIT），声明见 `web/NOTICE-agent-icons.txt`；还有 `widgets/CrewLogo.tsx` 的 crew logo：用户 2026-12-09 把 ui-designer 方向稿 A「雁阵提示符」定为项目 logo，源文件 `desktop/icons/crew-logo.svg`，应用图标、安装包图标由同目录的 `render.py` 从它生成（逐尺寸渲染，不用 `tauri icon`：它从一张大图缩小，16 / 24 px 会糊；生成时写下源 SVG 的 sha256，`crewLogo.test.ts::desktop/icons was rendered from the current crew-logo.svg` 在 SVG 改了没重跑时失败），左栏的块坐标抄在 `widgets/crewLogo.ts`，两边一致由 `crewLogo.test.ts::the sidebar logo draws the same blocks as desktop/icons/crew-logo.svg` 检查；我们自己的作品，不进第三方许可证）。这条规则要能失败：`arch.test.ts` 要求 `web/src` 下出现 `<svg>` 的 `.tsx` 必须在登记名单里（窗口按钮 `shell/Topbar.tsx`、`workspace/view/PinGlyph.tsx`、`flow/view/FullscreenGlyph.tsx`、`flow/view/FlowCanvas.tsx` 的图例 swatch，最后一项不是图标；以及 `widgets/agentIcon.tsx` 的品牌图标、`widgets/CrewLogo.tsx` 的 crew logo），名单只许删不许加，文件不再画 `<svg>` 时报过期例外。
- **悬停提示**（用户 2026-12-09：「鼠标放上弹提示……对于所有的组件都是如此，我们要有自己的 tooltip 组件」，实现选「基于 Radix Tooltip 重做统一组件」）：界面上所有悬停提示只经 `web/src/widgets/Tooltip.tsx` 的 `Hint`，不写原生 `title` 属性（Windows 上约 1 秒才出、样式跟不了主题）。
  - **哪些元素有提示**：① 图标按钮，说明按钮干什么（窗口按钮、收起 / 展开侧栏、设置、协作图、lint、快捷键、新标签页、标签的关闭 / 取消固定、分屏 / 关闭、协作图全屏与缩放、提示条关闭、安装 hc 的复制、列表折叠）；② 状态图标与标记，说明记号的意思（实例 / 面板状态图标、agent 图标、员工 lint 标记、未保存圆点、环标记、记忆用量与超限计数、终端配色色块）；③ 拖动条，说明怎么用（左栏宽度、分屏分隔条）；④ 不在 React 树里的链接提示（终端里的链接、档案编辑器里的链接与员工链接），说明怎么打开。**不做提示**的：地址、cwd、完整 doing、汇报对象、模型、节点详情这类内部信息（左栏行 / 组头 / shell 行、面板标题栏、协作图节点都没有提示）。标签名例外：名字被省略号截断时（`whenClipped`，`scrollWidth > clientWidth`）提示全名——它是界面上本来就显示的名字，截断后同前缀的标签分不出来，不是内部信息；放得下时不出。对话框标题（`<Modal title=…>`）不是提示。
  - **写法**：`<Hint label={t("…")} keys="Ctrl+Shift+T"><button aria-label={t("…")}>…</button></Hint>`。文案英文为源、经 `t()`（中文进 `web/src/i18n/zh-CN.ts`），`label` 传翻译好的字符串；`keys` 是键位原文、不翻译，与帮助弹层同一种写法，显示成 `<kbd>`（有快捷键的按钮都带上：新标签页、协作图、快捷键、分屏）。图标按钮、状态图标的可访问名称一律写在触发元素的 `aria-label` 上，提示是视觉补充；提示开着时 Radix 给触发元素挂 `aria-describedby`，所以提示文字要么与名字相同，要么是值得在名字后面念的补充（拖动条）；与名字相同时读屏会把同一句当描述再念一遍（Chromium 不去重），这是已接受的代价（评审 P2-3）。名字里不写键位：键位走 `aria-keyshortcuts`（`#help` 的名字是「Keyboard shortcuts」+ `aria-keyshortcuts="?"`）。xterm 画布里的链接调 `widgets/pointerHint.ts` 的 `pointerHints.show(label, pointRect(x, y))`，CodeMirror 造的 DOM 写 `data-hint`，都由 `Tooltip.tsx` 的 `HintHost` 画成同一个气泡；React 代码不写 `data-hint`。
  - **行为与数值**：悬停 400 ms 出（`HINT_OPEN_DELAY`），一个提示关掉后 300 ms 内移到下一个触发元素立即出（`HINT_SKIP_DELAY`）；指针离开即关（`disableHoverableContent`），120 ms 淡入、关闭不做动画立即卸载（淡出时 Radix 要等 `animationend` 才卸载，期间照样吞 Esc，评审 P2-5；`prefers-reduced-motion` 时也不淡入）；默认在下方、放不下翻到对侧并离视口边 8 px，距触发元素 6 px；键盘 Tab 聚焦（`:focus-visible`）立即出、Esc 关，鼠标点按与脚本挪焦点不出。**提示开着时 Esc 只关提示**（Radix 的 DismissableLayer 先 `preventDefault`，弹层的 cancel、`keys/` 的 `escape` 命令都收不到，WCAG 1.4.13 要提示能不挪指针就关掉）；触发元素本身就是「按 Esc 退出」的东西时把动作传给 `Hint` 的 `onEscape`，同一下 Esc 既关提示也执行它（协作图全屏按钮传 `exitFullscreen`）。**弹层的初始焦点不放在带提示的触发元素上**（聚焦即出提示，第一次 Esc 关不掉弹层）：`Modal` 的 `initialFocus` 指到主操作（安装 hc 对话框给 `.dlg-actions .btn.primary`）。评审 P1-1；触屏点按不出（Radix 不理会 `pointerType === "touch"`，`data-hint` 在手指按下后 1 s 内不认补发的鼠标事件）；触发元素在原生 `<dialog>` 里时气泡挂进同一个 `<dialog>`（顶层，否则被盖住）。样式只在 `app.css` 的 `.tooltip`，颜色全取主题变量。
  - 这条规则要能失败：`web/src/arch.test.ts` 的 `nativeTitles` 扫 `web/src` 与 `desktop/ui/src`（不含测试与 `web/dev/`）：小写 JSX 标签（DOM 元素）上的 `title=` 由 `domTitleAttr` 逐字符扫（跟踪 `{}` 深度与引号，属性值里的比较运算符、TS 泛型、JSX 值都不会让标签提前结束，评审 P1-2）；`setAttribute("title", …)`；`createElement(…)` 语句里、`attributes: {…}` 里、与 `class:` 同在一个对象里的 `title` 键；`editor/`、`term/` 下任何 `title` 键（简写、带引号都算；这两处手工造 DOM，现在一个也没有）；`widgets/Tooltip.tsx` 以外 import `@radix-ui/react-tooltip`；`editor/` 与 `Tooltip.tsx` 以外的 `data-hint`。组件的 `title` prop 与 SVG 的 `<title>` 元素不算；不在检查范围内的写法：`el.title = …`（和数据对象的 `patch.title = …` 分不开）、`Object.assign(el, { title })`、`setAttribute(变量, …)`。没有例外表：要加例外先改这一条并取得 Commander 同意。验收：`arch.test.ts::native title hints and bypasses of the Hint component are reported; component title props and svg <title> are not`（每种写法一条反例）、`arch.test.ts::web/src and desktop/ui/src show hover hints only through the Hint component, never a native title (PLAN §4.14)`、`pointerHint.test.ts::pointer hint waits for the delay before it shows, and hiding first cancels it`。
- 这条规则要能失败：`web/src/arch.test.ts` 禁止 `web/src` 里手写 `role="tooltip"` / `switch` / `tablist` / `tab` / `menu` / `menuitem`（双引号、单引号、模板串、`{…}` 包裹、`createElement({ role: … })` 都算，选择器里的 `[role='tab']` 不算；条件表达式这种静态正则认不得的写法不在检查范围内），例外表只有 `widgets/ContextMenu.tsx`（只许删不许加，代码里没这条 role 时测试会报过期例外），并禁止 `package.json` 出现成套组件库与 `@radix-ui/react-select` / `dialog` / `popover`、`react-remove-scroll`；verify-crew 里另有一条「打开 tooltip、下拉菜单、切开关、切标签后 `securitypolicyviolation` 为 0」（`.claude/skills/verify-crew/references/features/csp.md`）。
- **下拉菜单只许非模态**（用户 2026-12-07，评审 I1）：`DropdownMenu.Root` 一律带 `modal={false}`。`@radix-ui/react-dropdown-menu` 经 `@radix-ui/react-menu` 依赖 `react-remove-scroll`，默认的模态打开会往页面注入 `<style>`（`react-style-singleton`），严格 `style-src 'self'` 下被拦；非模态不挂 `RemoveScroll`（§2 那一行有实测出处）。代价是非模态菜单不锁页面滚动、点外面关它的行为交给 Radix 的 dismissable layer，够用。`arch.test.ts` 查两件事：`web/src` 里引 `@radix-ui/react-dropdown-menu` 一律写成 `import * as DropdownMenu`（实名导入或别的命名空间名会让检查看不见根节点，`import type` 不算），且每个 `<DropdownMenu.Root>`（或 `<Menu.Root>`）必须在同一个标签上带 `modal={false}`，否则失败（`modal` 只属于 `Root`，`Content` 上没有）。
- 类型集中在 `web/src/api/types.ts`，页面里不写 `any`；`/api/*` 字段变化先改 `types.ts` 让 `tsc` 报错。
- 不用 `innerHTML`；不写内联脚本、不引 CDN、不用动态 `import()`（会拆出第二个 chunk）。
- **稳定句柄不能换**：verify-crew 和自动化依赖的选择器（`#staff .row[data-name]`、`#search`、`#hire`、`#lint-badge`、`dialog[open]`、`.cm-content`、`#save-btn`、`#toast-msg`、`#instances` 等），表在 `.claude/skills/verify-crew/SKILL.md`。

**开发调试**：2026-12-03 起页面只在 crew app 里跑（§4.31，经 Tauri IPC），浏览器打不开；开发时用 Tauri 的 `devUrl` 让 app 加载 Vite（热更新照常，IPC 可用），具体做法见 senior-fe 的 `crew-rs-work/reports/2026-12-03-senior-fe-app-ipc.md`。HTTP 模式的 `crew serve` 只给 `curl` 与集成测试用。

验收：`make web`、`pnpm exec tsc --noEmit`、`make web-test`、`make web-bundle-test`。

**界面主题**（ADR 0009；S1 起）：颜色全部来自主题。`web/src/theme/schemes/crew.json`（Zed 主题 JSON，内置 crew Dark / crew Light）给 13 个颜色变量（`--bg` `--panel` `--panel2` `--line` `--line2` `--fg` `--muted` `--faint` `--accent` `--w` `--b` `--d` `--shadow`，键名见 `theme/tokens.ts`），`shell/theme.ts` 的 `watchTheme`（`main.tsx` 在挂 React 之前启动，骨架屏期间也在跑）按 `ui.theme` 与系统明暗选主题，用 CSSOM 写到 `<html>` 上，同时写 `<html data-theme>` = 所选主题的 `appearance`（跟随系统时也写），并告诉外壳（`set_ui_theme`）；`app.css` 不再有颜色定义块与 `@media (prefers-color-scheme)`，`[data-theme]` 只剩两行 `color-scheme`（不含颜色）。`color-scheme` 不用内联 `style.colorScheme` 写（ADR 0009 §3.11）：正式构建（lightningcss）把 `light-dark()` 降级成 `var(--lightningcss-light, …)`，那两个变量只在 CSS 里声明 `color-scheme` 的规则旁生成；xyflow 的 base.css 也靠 `[data-theme=dark] .react-flow` 跟界面明暗。换主题时 `theme/apply.ts` 挂 `data-theme-switching` 两帧（`app.css` 里它下面 `transition: none`），带过渡的元素不拖尾。ADR 写成后 main 上新增的 4 个按明暗变的变量（2026-12-10 Commander 定）：`--chrome`、`--chrome-line`、`--tab-edge` 留作 `app.css` 的组件变量，用 `light-dark()` 按所选主题的 `appearance` 选公式（`--chrome` 深色里的 `#000` 换成 `var(--shadow)`），不加 token；`--logo-lead` 删掉，logo 强调色是品牌色（用户 2026-12-09 定的项目 logo），直接写在 `.crew-logo .lead` 的 `light-dark(#2F6FD6, #6AA3FF)`，进颜色字面量的例外表（S2 的检查用）；`--i` 在 S6 并入 `--faint` 之前临时留在 `:root`（`light-dark(var(--faint), #8B949E)`，例外表里标临时、S6 删）。验收：`web/src/theme/resolve.test.ts::the built-in themes keep the colours app.css had before the move`、`web/src/theme/resolve.test.ts::crew.json has a dark and a light theme with all 13 interface keys, 16 ANSI colours and a selection`、`web/src/theme/apply.test.ts::a changed theme sets data-theme-switching and takes it off two frames later`、`web/src/theme/apply.test.ts::an unchanged theme writes nothing and sets no attribute`、`web/src/shell/theme.test.ts::watchTheme applies once at start, follows a system change while set to system, and tells the shell`、`reveal::tests::backgrounds_match_the_page_stylesheets`（员工界面那一半读 `crew.json` 的 `editor.background`）；`web/bundle.test.ts::app.css declares color-scheme per data-theme so lowered light-dark() works`（产物里降级过的 `light-dark()` 要有 `:root[data-theme=dark|light]` 的 `color-scheme` 规则，dev 测不出这条）；Playwright 截图按 ADR 0009 §3.16「迁移不改外观」的口径与改前比较（计算样式 0 处不同，像素每通道差 > 2/255 的为 0）。

### 4.15 RV：`crew revive`（机器 / WSL 重启后接回原会话）

Windows 或 WSL 重启会结束 hc core 下的全部进程，终端变成 `reason: stopped_by_restart`，但 agent 的对话记录还在磁盘上。`crew revive` 把这些员工用原员工、原 cwd、原实例名重新上岗，并接回原来的会话。

**hc 的事实**（0.1.21 实测）：已结束终端的 `hc get <t> --json` 保留 `argv`、`cwd`、`name`、`created_ms`、`labels`；`hc ls --all --json` 只有 `reason`；已结束终端可以打 label、不占名字。

**会话 ID** 存在 hc 的 label `crew.session=<id>` 上（`crew run` 打，§3.4），不写 `~/.crew`、不写项目仓库；label 缺失时从 argv 的 `--session-id <id>` 取（只在 `src/agent/` 里认参数名）。

| | 上岗（`crew run` 派活） | 会话文件（revive 检查是否存在） | 恢复 |
|---|---|---|---|
| pi | `--session-id <uuid>` | `~/.pi/agent/sessions/*/<时间>_<id>.jsonl` | `--session <id>` |
| claude | `--session-id <uuid>` | `~/.claude/projects/*/<id>.jsonl` | `--resume <id>` |
| codex | 不能预设，不加参数、不打 label | revive 时找：`~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl` 首行 `session_meta` 的 `cwd` 等于原 cwd、`timestamp` 落在 `[created_ms − 5 s, created_ms + 10 min]` 里的最早一个 | `resume <id>`；找不到时 `resume --last`，输出里注明 |

- UUID v4 由 crew 自己生成（`infra::random`），不引入 uuid crate。`crew dispatch --json` 有 `session` 字段（codex 为 `null`）；前台交互模式不加会话参数。
- `profile.args` 禁止 `--session-id`、`--session`、`--resume`、`--continue`、`--no-session`，lint 一并报告。
- 已知限制：不跟随 `PI_CODING_AGENT_SESSION_DIR`、`CLAUDE_CONFIG_DIR`、`CODEX_HOME` 等目录覆盖变量。

**命令**：`crew revive [<实例名或地址>...] [--all] [--report-to ADDR] [--dry-run] [--json]`

1. **发现**：`hc ls --json --all` 取 `reason == stopped_by_restart` 且不是远端地址的终端，逐个 `hc get`。员工名取 label `crew.staff`，没有时取 argv 里的 `CREW_STAFF=<名字>`；都没有的忽略。带 `crew.revived` 的忽略。不属于当前 `CREW_HOME` 的（`TerminalInfo::belongs_to`，§4.20）不列出、不接回。同一实例名只取 `created_ms` 最大的。
2. **判定**：`live`（hc 里已有同名在线终端，跳过）；`no_session`（pi、claude 没有会话 ID 或会话文件不存在）；`project_changed`（旧终端有 `crew.project`，但按原 cwd 现在算出的 project key 不同，接回会让提示、记忆对到错的项目）；`ready`（codex 找不到会话文件时也是 `ready`，`session` 为 `null`、`resume` 为 `last`）。
3. **不带 `--all`、也不带名字**：只列出，按实例名排序，总是 exit 0；人读格式每行 `<旧地址>  <实例名>  <员工>  <agent>  <状态>  <cwd>`（`view::table`，列按显示宽度对齐，`cwd` 是末列不补空格），不能恢复的原因写 stderr。
4. **`--all` 或指定名字**：对选中的 `ready` 候选逐个上岗。名字不在候选里 exit 1；点名的是别的 home 的旧终端时 exit 1 并说明它属于哪个 home。上岗走 `crew run` 的同一套 `run::plan`：原员工、原 cwd、原实例名，系统提示**重新生成**（回报地址取 `--report-to`，否则 `$HC_TERMINAL_ID`，都没有就拒绝），首条消息是固定的恢复说明；argv 把会话参数换成恢复参数。新终端照常打 `crew`、`crew.staff`、`crew.project`、`crew.session`，之后带上旧终端其余 `crew.` 前缀、值为字符串的 label，按键排序（`revive::carried_labels`；不带 `crew.revived` 和非 `crew.` 前缀的）。
5. **防重复**：上岗成功后 `hc label <旧地址> crew.revived=<新地址>`；不 `hc rm` 旧终端。打 label 失败只警告。
6. 一个候选失败不影响其他候选；最后有任何失败 exit 1（hc 失败时 exit 3），`live` 跳过不算失败。`--dry-run` 照常发现和判定，打印每个候选的 argv，不启动、不打 label。

`--json`（列出与上岗共用）：

```json
{"terminals": [{"address": "t10n", "instance": "scout-gui", "staff": "scout", "agent": "pi",
  "cwd": "/home/u/repo", "session": "<id 或 null>", "resume": "id|last|null",
  "status": "ready|live|no_session|project_changed|started|failed",
  "new_address": "t12 或 null", "error": "失败原因或 null"}]}
```

`--dry-run --json` 每项另有 `argv`。

假 hc：`get <addr>` 输出 `$FAKE_HC_GET_DIR/<addr>.json`；`ls` 带 `--all` 时才输出 `$FAKE_HC_LS_ALL_REPLY`。

验收：`tests/cli_revive.rs`；单元测试在 `src/launch/revive.rs`、`src/agent/`、`src/infra/random.rs`。未验证：真实 claude、codex 的恢复（只用假 agent 断言 argv）；codex `resume --last -- <msg>` 里的消息是否被当成提示。

### 4.16 FL1：协作图第一期（专用接口 `/api/flow/graph` + 页面）

网页里看「谁派给谁、谁在干活」（DESIGN 第 20 条）。节点字段由一个专用接口一次给齐，不逐个请求 `/api/staff/<name>`，也不改 `crew staff --json`。节点集合由 `flow::node_set` 从 `/api/instances` 的树算出。分工、移植代码的历史与当时的测试名清单见 `docs/history/FL1.md`。

#### 接口：`GET /api/flow/graph`

FL1a 是这个接口，FL1b / FL1c 是页面，FL3 是换用 React Flow + dagre。无参数，先过 `serve::guard`。网页专用，没有对应的 CLI 命令；结构变化按接口变更处理。

```json
{
  "generated_ms": 1764036000000,
  "nodes": [
    {"address": "t12j", "kind": "root", "parent": null, "present": true, "cycle": false,
     "name": null, "where": "crew-rs / Leader", "agent": "pi", "state": "live", "status": "done",
     "staff": null, "title": null, "model": null},
    {"address": "t14m", "kind": "staff", "parent": "t12j", "present": true, "cycle": false,
     "name": "architect-agent-flow", "where": "crew-rs / 2", "agent": "pi", "state": "live", "status": "working",
     "staff": "architect", "title": "架构师", "model": "claude-opus-5-5"}
  ],
  "others": [
    {"address": "t20a", "parent": "t14m", "kind": "terminal", "name": "dev-server", "agent": null, "state": "live", "where": "crew-rs / 3"},
    {"address": "t21b", "parent": "t14m", "kind": "agent_not_crew", "name": null, "agent": "claude", "state": "live", "where": "crew-rs / 4"}
  ]
}
```

- **`nodes`** 由 `/api/instances` 的同一份数据展平而来，父子、组头、`present`、防环都复用 §4.8 的树。节点字段另有 `alias`（`crew.alias` label，没改名时 `null`，§4.8），前端用它当主名（§4.23 第 17 项）；值来自 `instances::with_relations` 每轮现问的 `hc get`（写在终端对象上，和左栏同一份结果），协作图不另问一次。`kind = "staff"` 是每个 crew 实例；`kind = "root"` 是地址非空的组头（如 Commander 的终端；前台认领有效、自当组头的 Commander 也是 root，§4.8），有终端名时 `staff`、`title`、`model` 为 `null`，`present: false` 时除 `address` 外的终端字段都是 `null`。
- `name`、`where`、`agent`、`state`、`status` 是 hc 的原样值；`status` 不做归一，前端把 `working`、`blocked`、`done`、`idle` 以外的值和 `null` 按 `idle` 画。唯一例外是「启动中」（`web/src/flow/model.ts` 的 `isStarting`，用户 2026-12-09）：crew 实例（`kind = staff`，或带 `crew.staff` 的根节点）、`state = live`、hc 又没给 `status`、也没认出 agent（`knownAgent`，与 `agentIconName` 同一套名字）的节点画成 `starting`（同左栏 `statusIconFor`，字形「…」，`.st.s` / `.node[data-status="starting"]` 用 `--muted`），它不点亮工作路径、不参与「下级在工作」；判定条件与左栏一致由 `model.test.ts` 的对照测试盯住（`model.ts` 只能 `import type`，两边各写一份）。
- `work`：从终端对象照抄（§4.8、§4.38），节点上的工作时长只按它与 hc 原样的 `status` 算，不按 `lit`（下级在工作时上级亮起）算。
- `staff` 取自 hc label `crew.staff`（`hc get`），不按实例名推断；按地址缓存在 `crew serve` 进程内存里（`LabelCache`，`/api/instances` 也用它，§4.8），终端消失后删除，`hc get` 失败或没有 `crew.staff` 的不缓存（label 可能是后来才打上的，下次再问）。要问的节点是 `NodeRef::wants_staff()`：员工节点，以及**没有终端名**的根节点——前台 `crew run` 给正在跑的终端打 label，但 hc 不能改终端名，靠 `staff` + `title` 才显示得出员工（DESIGN 第 24 条）。网页新开的 shell 里前台 `crew run` 时根节点**有**终端名（`shell-<n>`），员工名由 `instances::checked` 对认领地址的 `refresh` 补上（§4.8），`node_json` 只在认领仍然有效（`hc::Claim::Live`）时用它，失效后回到终端名：`src/flow/tests.rs::graph_root_shows_the_staff_while_a_shell_is_claimed`。
- `title`、`model` 按员工名查 profile，**不按当前项目的 scope 过滤**；profile 里没写模型或员工已删除时 `model` 为 `null`。profile 每次请求重新读。
- **`others`**：`hc ls --json --all` 里 `parent` 是某个节点且 `state = live` 的终端。`kind = "agent_not_crew"`：hc 的 `agent` 能识别为 pi、claude、codex 但没有 `crew=1`——员工一律经 `crew run` 上岗（DESIGN 第 3 条），所以这是**违规提示**，界面标「非 crew 启动」；其余是 `kind = "terminal"`。只看直接子终端。
- 前端从 2026-12-08 起不再展示 `others`（用户要求去掉「其他终端」停靠栏）；字段先留着，等 Commander 决定是否连同后端一并删。
- `hc ls --json --all` 失败时 `others` 为 `null`、组头的 `present` 为 `null`，`nodes` 照常返回；`hc ls --json --label crew=1` 失败时返回 502。
- `/api/instances`、`/api/staff`、`crew staff --json` 都不变；左栏仍轮询 `/api/instances`。
- 代码归属：hc 的 agent 名识别只在 `src/agent/`；`src/flow/`（`nodes.rs`、`graph.rs`）纯组装，不调 hc；`src/serve/` 调 hc 并补齐 `LabelCache`，只做路由。

#### 页面

- 路由 `#flow`，顶栏有入口。只在 `#flow` 页且 `document.visibilityState = "visible"` 时每 3 秒请求一次，请求在途时跳过下一次。
- 节点是 `nodes` 的每一项，画布铺满表头、图例以外的全部面板空间（用户 2026-12-08），`others` 不进图、前端不读。点 `staff` 节点跳到 `#staff/<staff>`。节点文字（DESIGN 第 24 条；纯函数在 `web/src/flow/label.ts`）：员工节点第一行是 title（没有就退到员工名、实例名）加实例后缀，第二行是员工名 · 模型；根节点有终端名时第一行是终端名加「根」标记、第二行是 `where`，没有终端名而有 `crew.staff` 时退到员工节点那条规则（title 或员工名，第二行是员工名或 `where`）；`aria-label` 用同一个名字。地址不进节点正文，只在 `data-address` 里；节点本身没有悬停提示（用户 2026-12-09，§4.14「悬停提示」），只有 `↺ 环` 标记有。右下角缩放按钮是自绘的三个 lucide 图标按钮（`FlowCanvas.tsx` 的 `ZoomButtons`，不用 `@xyflow/react` 的 `Controls`：它把同一句同时写进 `aria-label` 和原生 `title`）。
- **布局**（纯计算，同样的输入得到同样的输出）：唯一入口是 `web/src/flow/model.ts` 的 `layoutFlow()`。**树**：`@dagrejs/dagre` 从左到右分层，只按父子边排层。**环形**：`web/src/flow/layouts.ts`，见下文「改版」。父子线一律是曲线（下文「改版」）。布局选择存 `localStorage` 键 `crew.flow.layout`（`tree` / `radial`，默认树；存着已删的 `stages` / `organic` 读出来按树）。
- **高亮**：从 `status = working` 的节点所在的根到它自己的整条父链加 `lit` 类；多个节点在工作时取并集。
- 节点可 Tab 聚焦；`prefers-reduced-motion: reduce` 时去掉过渡。
- 右键 / 菜单键（Shift+F10）节点弹的是左栏同一个自定义菜单（§4.8，用户 2026-11-30 追加）：员工节点「打开档案」「退出」，根节点只有「退出」，已经不在的节点不可结束。菜单项由 `web/src/rowActions.ts` 生成；`FlowCanvas` 只把节点与坐标传给页面（`onMenu`），菜单本体和接口调用在 `FlowPage`；退出后立刻重读一次 `/api/flow/graph`（`useFlow` 的 `refresh`）。
- 画布始终铺满面板（用户 2026-12-08）：表头、图例以外的宽高都归画布，只有一个节点时也撑到底；节点少时居中且不放大，多时缩小适配，可缩放、平移。画布四边留同样的间距（`#flow.body` 的 `--flow-pad`，全屏 16px、普通 28px），底边与左右一致（用户同日追加：协作图与底部要有 margin）。面板矮到放不下表头、图例和最小画布时由 `#flow` 自己滚动，不裁画布底部和缩放按钮。普通视图与全屏共用一套视口规则（`fillViewport`），窗口与分屏改变时重算；滚轮缩放、拖动平移，页面本身不再滚动。全屏只在页面内用 fixed 铺满视口，不用 Fullscreen API。

#### 前端代码结构

- `web/src/pages/FlowPage.tsx`（骨架）、`web/src/flow/useFlow.ts`（轮询并合并成 `FlowGraph`）、`web/src/flow/model.ts`（纯计算；`FlowGraph` 是数据层和视觉层之间唯一的契约）、`web/src/flow/view/*.tsx`（视觉层）、`web/src/app.css` 的 flow 段与 `--flow-*` 变量。
- **依赖方向**：`view/*` 只接收 props，不发请求、不 import `useFlow`；`model.ts` 不 import React、`@xyflow/react`，不碰 DOM。检查：`git grep -nE "from \"(react|@xyflow|\.\./view)" -- web/src/flow/model.ts` 与 `git grep -n useFlow -- web/src/flow/view/` 都无输出。
- **给 `node --test` 的约束**：`model.ts` 与测试互相 import 时写 `.ts` 后缀；从 `web/src/flow/` 以外只能 `import type`；只用可擦除的类型语法。违反时 `make web-test` 在加载模块时失败。
- **CSP 不放宽**：节点坐标由 React Flow 经 CSSOM 写入；自己的代码只用 `style` 传 CSS 变量；只 import `@xyflow/react/dist/base.css`。状态色一定和字形一起出现，暗、亮两套主题都要有。
- 依赖：`@xyflow/react`、`@dagrejs/dagre`（§2）；前端打包测试（`make web-bundle-test`）断言 `web/LICENSES.txt` 含这两个包。

#### 改版（#296，用户 2026-12-09 定）

用户要求节点展示 coding agent 标志、在干什么（`crew.doing`）、title，加分项是动画；方向按 magpie 调研（`~/.crew/reports/magpie-flow.md`）定为「A 的信息卡节点 + B 的边动画（只给工作中的链路）」。经三轮 demo 定下：拖过的节点一直记住、边动画强度与节点 288×58 不变、只剩树和环形、只画曲线、重置按钮常驻。

- 数据：节点状态与左栏同一套——`seen.ts` 的 `shownStatus`（`turn` / `seen_turn`，§4.8「完成 / 空闲」）与 `model.ts` 的 `isStarting`（启动中，#417）；`FlowNode.shown` 留着过了已读轮次的 hc 原词（`error` 不归成受阻），工作时长按它显示（§4.38.5）。`work` 照 §4.38.4，旧 serve 没有这个键按 `null`。启动中的节点标志按档案里的 agent 画（`agentIconOf`，App 把 `staffAgents` 传进来，同左栏）。
- 三处共用状态快照（用户 2026-12-10「蓝和绿没同步切换」）：左栏 / 面板标题栏走 `/api/instances`，协作图走 `/api/flow/graph`，两个 3 秒轮询相位不同，同一个 agent 曾一边已绿、一边还蓝，最多差 3 秒。现在 `App.tsx` 的 `instanceStatus`（`shell/instStatus.ts::instanceIcons`，三处本来就共用的一份）经 `panes/deps.ts` 交给协作图，`buildFlow(graph, written, receivedMs, statuses)` 按地址覆盖 `status` / `shown`，并把图标名与词条存进 `FlowNode.stateName` / `stateLabel`（胶囊照它画，逐字同左栏）；`lit` 与 `waiting` 也按覆盖后的状态算，所以卡片、连线、胶囊、左栏、标题栏同一帧切换。快照里的「等待中」由左栏那棵树算（`statusIconWithReports`），图沿用它的结论；**按地址逐个回退**——快照里没有这个地址（`/api/instances` 还没回来、`App` 传 `null`、图上有而左栏没有的地址）时按图自己的父链推（评审 P0-1：只信快照会出现「空闲 / 完成的卡片在亮着的链路上却不是等待中」）。协作图不 import `shell/`（会成环，见依赖方向），所以 `model.ts` 里只写结构类型 `SnapshotIcon`。接口不变。检查：`web/src/flow/model.test.ts::the flow takes its chips and glow from the one status snapshot the sidebar reads`、`web/src/flow/model.test.ts::a snapshot that is empty or forks from the graph never leaves an idle card looking lit`；mock 的 `?mockSkew=1500` 让两个轮询人为错相 1.5 秒、carol 每 6 秒翻一次状态，修好前后逐帧采样对比。

- 节点 288×58：左边 agent 标志（`widgets/agentIcon.tsx`；启动中按档案里的 agent），标志框只在工作中上色（用户 2026-12-10「只有工作中的 agent 才要给 agent logo 标记颜色」：等待中、完成、空闲的标志框都是中性边框，状态只看右上角胶囊，免得注意力被不干活的节点分走；受阻的橙色留在卡片描边与胶囊上，那是要人动手的信号），本身不动，工作中有一段蓝色高光沿边框里侧顺时针绕圈（锥形渐变层只转它自己，框 `overflow: hidden`）；第一行名字·实例后缀·状态胶囊（图标 + 字，`error` 照写「出错」）；第二行 doing（放不下右端淡出，同左栏 `.fade`）+ 工作时长（§4.38.5，按节点自己的 `shown`；静止的时长也接在节点 `aria-label` 后面，走秒的不念）。
- 等待中：自己空闲 / 完成、下面有人真在 working 的节点显示蓝色「等待中」（静止的蓝点，同左栏、面板标题栏的 `StatusGlyph` 的 `waiting`，§4.8），**不显示时长**（`workTime.ts` 的 `nodeWork`）；受阻、出错、启动中照旧。**卡片本身不围蓝**（用户 2026-12-10「不要用蓝色包围整个 card，但仍要显示等待中且蓝色」）：整圈蓝只挂在 `.node.lit[data-status="working"]` 上，等待中、空闲、完成的上级即便在亮着的链路上也不围（否则「绿胶囊 + 蓝圈」会回来，评审 P0-1），蓝只在右上角胶囊里；受阻的上级在亮着的链路上同样不围蓝，只留橙色描边与橙色胶囊（用户 2026-12-10 由 Commander 拍板，第四轮复核）；`lit` 类照留（连线、拖拽句柄用它）。下级一停，上级就照自己的状态显示，与左栏 `statusIconWithReports` 同一结论（评审 P2-1）。规则在 `model.ts` 的 `FlowNode.waiting`。
- 边：只有曲线（树是 S 形贝塞尔，借 magpie 的 curve；环形按两个盒子的相对位置画）。亮的链路虚线朝下级流动（CSS `stroke-dashoffset`），其余静止；减少动态时改成实线透明度呼吸、标志框停在整圈静止高亮。图上没人在工作时这一页没有任何动画（图例的心跳也关掉）。
- 视图：树、环形（`web/src/flow/layouts.ts`；做法参考 Agent Flow mod 的 radial，TS 重写）。树的间距（用户 2026-12-10「tree view 排版下 agent 之间的距离太窄了，稍微弄宽一点」）：同一列上下 21px、相邻两层 104px（`model.ts` 的 `NODE_GAP` / `RANK_GAP`，原来 14 / 80），环形与拖过的位置不受影响。环形 = 领头的在中间、每层一圈、角度按下面的人数分，再推开重叠；同样输入同样坐标。「阶段」「有机」已删。
- 页面不再有「协作图」大标题（标签页、面板标题栏已各有一次），图例放在页头左边。
- 拖动：节点可拖，位置按视图分别记在 `crew.flow.pins.<视图>`，直到点页头常驻的重置图标（`aria-label` 与统一提示 `Hint` 都是「复位位置」，§4.14）；不在图上的地址不再占位；拖完那一下的 click 不开终端。视口按「布局 + 松手后的位置」的范围铺（`model.ts` 的 `boundsWithPins` / `fitBounds`），拖到布局外的节点刷新后也在视野里（评审 P1-1）；但只在 `refitKey` 变了时重铺——容器尺寸、布局、布局范围变了，或位置表被整张换掉（换到另一种布局、复位拖过的位置；再点已选的布局、没拖过时点复位都不重铺）——松手不重铺，视口（连同用户缩放、平移过的）保持不变（#436，用户 2026-12-10：松手瞬间视角跳了）。验证：`web/src/flow/model.test.ts::releasing a dragged node does not refit the view, but a resize, a new layout or a reset does`；web-mock 逐帧采样拖动前、中、松手后 1.2 s 的 `.react-flow__viewport` transform 不变。已知限制（评审 P2-4，要不要做留给用户）：键盘不能挪节点（复位按钮能用键盘按到）；新上岗的节点按布局摆，可能压在拖过的节点上；位置表按页面的 origin 存，WSL / Windows 用同一个 origin 时共用。
- 铺满（全屏）时 `#flow.full` 的 `z-index: 10`：原来没有，左栏拖动条（`.aside-handle`，z-index 5）的竖线和拖动热区会透到协作图上。
- 防闪与防跳：节点离开 working 的那一帧，光带、标志框着色、卡片描边、连线与状态胶囊一起换（用户 2026-12-10：曾有 `holdLit` 的 4 秒滞留，看着像两个来源不同步，已删；同日又说「完成一瞬间还有蓝色的工作动画」，那是 `.node` 上 `border-color` 的 120ms 过渡与 `.flow-rf .edge.tree` 上 `stroke` 的 120ms 过渡——过渡按变化后的样式挑属性，只要规则里写了描边 / 阴影 / `stroke`，`lit` 进 / 出就都先闪一下蓝，所以卡片描边与连线的 `stroke` 都不再过渡（卡片底色、透明度照旧过渡），悬停的描边直接换；`buildFlow` 一次回复算一次，卡片与胶囊同源）。实例增减引起重排时节点在 260 ms 里滑到新位置（`model.ts` 的 `glideShape`，边每帧跟着算），减少动态时直接到位。
- mock：`make web-mock` 后地址栏加 `?mockFlow=1|live|10|30|idle30`（`web/dev/mock/flow.ts`）；加 `&mockSkew=1500` 让 `/api/instances` 晚回 1.5 秒（`web/dev/mock/install.ts`、`backend.ts`），`carol` 每 6 秒翻一次状态，用来验三处同一帧切换。
- 验收（`make web-test`）：`web/src/flow/model.test.ts::a node that stops working lets its path go in the same reply, as its chip says done`、`web/src/flow/model.test.ts::glideShape slides the nodes that stay and puts new ones straight in place`、`web/src/flow/model.test.ts::a layout where nothing moved, or a switch of layout, does not glide`、`web/src/flow/model.test.ts::a node that is idle or done while someone below it works is waiting, and the working one is not`、`web/src/flow/model.test.ts::the tree layout leaves room between neighbours and between layers`、`web/src/flow/model.test.ts::the flow takes its chips and glow from the one status snapshot the sidebar reads`、`web/src/flow/model.test.ts::a snapshot that is empty or forks from the graph never leaves an idle card looking lit`、`web/src/flow/workTime.test.ts::a node the shared snapshot says is not working shows no time, even if the graph reply still has a segment`、`web/src/flow/model.test.ts::the view covers nodes dragged outside the layout`、`web/src/flow/model.test.ts::the radial layout places every node, overlaps none, and repeats exactly`、`web/src/flow/model.test.ts::the radial layout puts the root in the middle of its ring`、`web/src/flow/model.test.ts::curves leave and enter the ports horizontally, free curves start on the box borders`、`web/src/flow/model.test.ts::stored positions keep only finite numbers and survive bad data`、`web/src/flow/shapes.test.ts::tree_lines_do_not_cross_nodes_with_45_nodes`（曲线版），时长见 §4.38.6；状态色只落在胶囊与连线、等待中的卡片不整圈变蓝、光环只停不摘、完成那一帧描边与连线即中性：`web/src/arch.test.ts::only a working node colours its agent logo, and no working glow surrounds a waiting card`、`web/src/arch.test.ts::working keeps a ring around the dot while waiting is a plain dot (PLAN §4.8)`、`web/src/arch.test.ts::a card border goes neutral in the same frame the chip leaves working (PLAN §4.16)`；浏览器里的步骤在 `.claude/skills/verify-crew/references/features/flow.md`。

#### 规则落地

员工一律经 `crew run` 上岗（重启后用 `crew revive`），不用 `hc run` 直接起 pi / claude / codex；`hc run --bg` 只用于非 agent 的后台命令。这条写在 `prompts/protocol.md`、`prompts/profile.md` 和 `skills/teamup/SKILL.md` 里。

验收：`tests/serve_flow.rs`、`src/flow/tests.rs`、`web/src/flow/*.test.ts`（`make web-test`）、`web/src/flow/model.test.ts::a real hc error sample is blocked in the flow, both with and without the snapshot`、`make web-bundle-test`；稳定句柄（`#flow`、`#flow .node[data-address]`、`.node.lit`、`#flow-layout` 等）在 `.claude/skills/verify-crew/SKILL.md`。`others` 里的「非 crew 启动」标记曾有的误报（前台运行 `crew run <staff>` 没有 crew label）随停靠栏一并从界面消失，接口字段仍在。

### 4.17 FL2：已删除（协作图不再读 agent 会话文件）

`/api/flow/activity`、消息连线与活动日志在 2026-11-27 按用户决定删除（DESIGN 第 20 条；此前的契约见 `docs/history/FL2.md`）：它要按三种私有格式解析会话文件，agent 一升级就失效，维护成本和误报都高，而图上的父子关系已经够用。本节号保留，其他文档里指向 §4.17 的地方表示「这项已不存在」。

删掉的东西：`src/agent/transcript/`、`src/flow/{activity,reader,locate,resolve}.rs`、`src/serve/` 的活动接口、`web/src/flow/view/FlowLog.tsx` 与 `FlowMessages.tsx`、测试夹具 `tests/fixtures/sessions/`。`/api/flow/graph`（§4.16）不变。

### 4.18 RG：报告首部与验收门禁

报告开头固定两个字段，未验证项非空就不算 PASS；`crew accept`（§4.21）用它。

格式（跳过开头的空行和一级标题 `# …` 后，前两个非空行；冒号半角、全角都行）：

```text
结论: PASS            # PASS / ISSUES / BLOCKED，大写
未验证项: 无           # 或：冒号后留空，下面紧跟 `- ` 列表，到空行或非列表行为止
```

- 库：`src/report.rs`（L1）。`report::parse(&str) -> Result<Report>`；`verdict()` 在声明 PASS 且未验证项非空时返回 ISSUES，`is_pass()` 只在 verdict 为 PASS 时为真。字段名常量 `CONCLUSION_KEY`、`UNVERIFIED_KEY`、`NONE_VALUE`。
- 格式错误一律 `ErrorKind::Invalid`，message 带行号，hint 给出两行的标准写法。只认开头，正文里的同名字段不算；`## 结论` 这类标题写法会被拒。
- 成员规程（`prompts/protocol.md`）写首部两行的写法；`launch::prompt` 的测试断言规程里的写法由上面的常量拼成并能被 `parse` 读成 PASS，改字段名时两边一起失败。

验收：`src/report.rs` 的单元测试、`src/launch/prompt/` 的测试。

### 4.19 MI：记忆「索引常驻、正文按需取」

依据：DESIGN 第 8、22 条，QUESTIONS Q5、Q12，[ADR 0001](adr/0001-memory-index.md)。用户 2026-11-26 拍板。当时的上线顺序、各子任务的分工与测试名清单见 `docs/history/MI.md`。

**兼容**：`Entry`、`Memory`、`Snapshot` 都有 `deny_unknown_fields`，加 `title` 之前的二进制读不了带 `title` 的 `memory.toml`；没有标题的条目写日志时不带 `title` 键，旧日志行照常解析和 undo，所以**旧会话照常工作**的前提是先装只读兼容的版本、再装会写 `title` 的版本（已完成）。以后给这三个结构加字段要走同样的两步。

**额度与常量**（`src/memory/mod.rs`、`src/memory/similar.rs`）：`MAX_ENTRIES = 80`、`TITLE_MAX_CHARS = 60`、`ENTRY_MAX_CHARS = 800`（有标题的条目的正文）、`UNTITLED_MAX_CHARS = 300`、`INJECT_MAX_CHARS = 6000`。注入成本：有标题且没有置顶的条目按标题字数算，其余按正文字数算，对全部条目求和。相似度阈值：`CANDIDATE_THRESHOLD = 0.15`（写入时拒绝）、`LINT_THRESHOLD = 0.30`（lint 提示）、`MAX_CANDIDATES = 3`（被拒时一轮列几个候选）。

**相似库**（`memory::similar`，纯函数）：ASCII 按词切并转小写，汉字按相邻两字切，在本员工全部有效条目和候选新条目上算 TF-IDF 余弦；比较的文本是 `title` 与 `text` 拼在一起。换算法或调阈值只改这一个文件，写入路径和 lint 同时生效。

**MI2 写入路径**：

- 库：`memory::add` 返回 `AddOutcome::Added | Similar(Vec<Candidate>)`。相似检测在持锁时做。`not_same_as` 必须覆盖**全部** ≥ 阈值的候选才放行；漏了任何一个都返回还没核对的前 `MAX_CANDIDATES` 个（所以候选多于 3 个时是多轮）。被拒时什么都不写，也不写日志；`not_same_as` 不落盘。
- `add` 必须带 `title`：非空、单行、不超过上限。`update_if` 可以改 `text`、`title`、`project`、`until`，至少改一项；`project`、`until` 传空串表示清除，`title` 设了就不能清空；只改正文时提醒核对标题。`memory::get(ids)` 一次 1–10 个，有一个不存在就整体 not found。
- 凭据扫描覆盖 `title`、`text`、`source`；lint 同样覆盖 `title`。
- MCP：`crew_mem_add` 必填 `title`、可选 `not_same_as: [id]`，遇到相似条目返回 `isError`，正文逐行列出 `[id] 标题 (分数)`；`crew_mem_update` 的 `text` 可选，另有 `title`、`project`、`until`；`crew_mem_get {ids}` 返回完整条目（含 `injected`）。工具描述用英文，阈值和候选数由常量 `format!` 生成。
- CLI：见 §4.4 T4.2。`add` 不带 `--title` 时 exit 2；遇到相似条目 exit 1，stderr 列出候选并带 hint。`update` 一项都不给时 exit 2。`show` 只读，员工会话里也能用。
- serve：`POST …/memory` 的请求体 `{title, text, project?, until?, source?, pinned?, not_same_as?}`，缺 `title` 返回 400；遇到相似条目返回 **409** `{error, hint, similar:[{id,title,score}]}`（版本冲突的 409 带的是 `"conflict": true`）。`PUT …/memory/<id>` 的请求体 `{base, text?, title?, project?, until?}`。
- lint：每个员工有没有标题的条目时报一条提示（只报条数）；worktree 提示建议 `crew mem <s> update <id> --project <主仓库根>`。

**MI3 注入索引**：系统提示的记忆段（`launch::prompt`）分成两组，小标题是固定的中文字面量（登记在 `arch_tests` 的 `AGENT_FACING`）：`### 全文`（置顶的和没有标题的条目）和 `### 索引（沾边时先取正文：MCP crew_mem_get 传 id，或 crew_mem_search 按词搜）`（每行 `- [id] 标题`）。只有一组时也写它的小标题。记忆段字数按注入成本算，小标题和 `- [id] ` 前缀不计。成员规程（`prompts/protocol.md`，内置版不超过 1536 字节）写明 `crew_mem_add` 必带一行标题、被提示相似时先 `crew_mem_update`。

**MI4 网页**：记忆页有可编辑的标题列；新增表单的标题输入框带字数计数；后端返回带 `similar` 的 409 时列出候选，每个候选有「更新这条」，另有「仍然新增」（把全部候选 id 作为 `not_same_as` 重新提交）；用量显示「条数 / 注入成本」。纯函数在 `web/src/pages/memoryForm.ts`。

验收：`tests/cli_mem.rs`、`tests/cli_mcp.rs`、`tests/serve_write.rs`、`tests/cli_lint.rs`、`tests/cli_run.rs`（有标题的记忆按索引注入的完整 argv）；单元测试在 `src/memory/`、`src/mcp/`、`src/launch/prompt/`；`web/src/pages/memoryForm.test.ts`、`web/src/api/client.test.ts`。

风险：员工会不会真的去取正文没有系统验证过；阈值只用一份真实日志回放来定，改写幅度大的重复条目会漏掉；`not_same_as` 不落盘，声明过不同的一对条目仍可能出现在 lint 的近重复提示里。

### 4.20 CM：`crew brief` 与 pi 的 Commander 模式

依据：DESIGN 第 22 条（Commander 走 skill + CLI，pi 上另有 crew 自带的扩展增强）。要解决的问题：Commander 会话压缩后丢掉规则、档案和当前状态。不做工具拦截（用户决定推迟，做之前回报 Commander）。扩展和 `crew brief` 都不读任何任务工具，只读 crew 自己的数据和 hc label。各步的备选对比、提交表、实测步骤与当时的测试名清单见 `docs/history/CM.md`。

**`crew brief [--all] [--json]`**（只读；`src/brief.rs`）

- `collect(home, all)` 先 `hc ls --json --label crew=1`，再对每个终端 `hc get` 取 label；`assemble` 是纯函数。跳过远端地址和不属于当前数据目录的终端；员工名取 label `crew.staff`，缺了取 argv 里的 `CREW_STAFF=`；单个 `get` 失败只丢 label，不丢这一行。`ls` 失败是 exit 3。
- 默认只列**调用者自己派出去的**实例：调用者终端取 `HC_TERMINAL_ID`，没有就沿祖先进程找（`hc::caller_terminal`）；实例的 `parent` 等于调用者地址时列。`parent` 是另一个还在线的终端时不列，计入 `hidden`。`parent` 为空或已不在线的实例是**孤儿**，照列并标 `orphan: true`（Commander 轮换会话后靠它接手旧员工）。调用者不在任何 hc 终端里时退回列全部，stderr 写一行说明。`--all` 跳过派活过滤。
- 前台会话（`crew run`，PLAN §3.4）的两个例外：调用者**自己的终端**不列（它带 `crew=1`，但那一行就是调用者本身），也计入 `hidden`，这样首行的 `--all shows N` 与 `--all` 的条数一致；它带 `crew.interactive=1` 时 stderr 说明：认领有效时只说为什么不列（提示 `--all`，不教人摘）；认领失效时给出摘 label 的整条命令（§3.4「认领的读时校验」）。前台认领已失效的终端不是实例：不列、不计入 `hidden`。带 label `crew.interactive=1`、认领有效的实例**照常按 parent 过滤**（parent 是另一个在线终端时归那边看、计入 `hidden`），但永远不是孤儿（它不是谁派出去的，没有谁需要接手），`orphan` 为 `false`、人读行尾标 `[interactive]`。
- 归属判据（`hc::TerminalInfo::belongs_to`，`crew revive` 同用）：argv 是 env 包装且有 `CREW_HOME=` 时，与当前 `CREW_HOME` 比 canonicalize 后的路径；没有时看员工是否有 `<CREW_HOME>/staff/<名字>/profile.toml`；`get` 失败或连员工名都没有时照列。
- 字段：`address`、`instance`、`alias`（显示名，label `crew.alias`，没改名时是 `null`，§4.8）、`staff`、`title`（员工 profile 的 title；为空或员工不在本数据目录时是 `null`）、`status`、`cwd`、`task` / `report` / `branch`（label `crew.task` / `crew.report` / `crew.branch`，由 Commander 用 `hc label` 打）、`orphan`、`interactive`（布尔，前台会话为 `true`，2026-11-30 新增）、`report_waiting`（布尔，见下条）；缺的是 `null`。另有 `dispatched_by` 与 `hidden`。人读格式首行 `on duty: N (dispatched by t12j; --all shows N)` 或 `on duty: N (all instances)`，每个实例一行：`<显示名> · [<title> · ]<员工> (<实例名>)  <状态>  <cwd>  [orphan]  [interactive]  [report waiting]  <地址>`（显示名与 title 都没有时以员工名开头；实例名始终在括号里，`crew revive` 要用；前台会话是 `[interactive]` 而不是 `[orphan]`）；五列按显示宽度对齐（`view::table`），标记都在第 4 列（依次是 `[orphan]`、`[interactive]`、`[report waiting]`，有才写，用两个空格隔开），缺值的列留空但占位，所以各行的状态、地址仍从同一列开始；地址总在行尾（DESIGN 第 24 条：显示名与 title 给人看，地址留给 `hc send`、`crew accept`），下面缩进列 branch / task / report（跟在各自那一行下面，不参与对齐）。验收：`brief::tests::render_lists_paths_under_each_instance`（整行）、`brief::tests::render_puts_the_display_name_first_and_keeps_the_instance_name`、`brief::tests::interactive_session_is_not_an_orphan_and_the_callers_own_terminal_is_skipped`、`brief::tests::interactive_label_decides_which_parentless_session_is_an_orphan`、`brief::tests::interactive_sessions_follow_the_parent_filter_but_are_never_orphans`、`brief::tests::own_claimed_terminal_gets_a_clear_command_note`、`brief::tests::stale_foreground_claims_are_not_listed`、`tests/cli_brief.rs`（`brief_marks_foreground_session_interactive_and_skips_the_callers_own_terminal`、`brief_notes_a_claimed_own_terminal_with_the_clear_command`、`brief_shows_the_display_name_first_and_keeps_the_instance_name`）。
- **待验收的报告**（`report_waiting` / `[report waiting]`，`brief::mark_report_waiting`）：要解决的是回报丢失——Commander 开着提问对话框时它的终端是 `blocked`，员工的 `hc send` 被拒（exit 9，`kind: blocked`），员工按规程不加 `--force`，消息就没了。所以不靠消息，靠 Commander 每轮必跑的 `crew brief`：状态是 `done` / `idle`、有 `crew.report` label（相对路径按实例 cwd 解析）、报告文件存在，且没有 `crew.accepted_at` 或报告修改时间晚于它（按整秒比，`accepted_at` 只精确到秒；解析不了按没验收算）时为 `true`。`working` / `blocked` 不标（报告可能只写了一半）。验收时间取自同一次 `hc get`，不多查 hc。验收：`brief::report_tests::settled_instance_with_unaccepted_report_is_waiting`、`brief::report_tests::working_blocked_missing_or_accepted_reports_are_not_waiting`、`brief::report_tests::render_marks_waiting_reports_before_the_address`、`tests/cli_brief.rs` 的 `brief_flags_reports_waiting_for_acceptance`。
- **员工侧的重发**（`prompts/protocol.md`「回报」行）：被拒为 blocked 时不 `--force`，每 30 秒重发、最多 10 次（约 5 分钟），仍失败就停，报告文件即交付（由上一条兜底）。不用 `hc wait <回报地址>` 等对方离开 blocked：hc 0.1.21 实测（私有 `HC_SESSION`，假程序发 OSC 7501 `state=blocked:kind=question` 25 秒后转 `idle`），`hc wait <t>` 对 blocked 终端立即返回 `{"ended":true,"reason":"status","status":"blocked"}`、exit 0，等不到解除；`hc send --if idle` 同样 exit 9；按 10 秒间隔重发，第 4 次（blocked 解除后）exit 0 且对方收到原文。
**pi 扩展 `pi-extension/`**（pi package `crew-pi-commander`）

- 纯函数在 `src/commander.ts`（不引 pi 的包，`make web-test` 跑 `src/commander.test.ts`）；pi 胶水在 `src/index.ts`；`src/pi-shim.d.ts` 只放用到的 pi 类型。
- 开关：`--commander` flag 和 `/commander [on|off|status]`，默认关；状态存进 session，resume 后恢复。开机顺序：flag > session 里的状态 > `CREW_STAFF` 的员工 `role = "commander"`。`CREW_STAFF` 指向 role 不是 commander 的员工时一律拒绝开启。
- 状态栏：`session_start` 与 `agent_settled` 时跑 `crew brief --json`，显示 `Commander · N on duty`（只在界面上）。在岗状态不进上下文，压缩用 pi 默认摘要；Commander 需要时自己跑 `crew brief`。
- **安装：用户自己装**（2026-11-27 用户决定，取代 2026-11-26 的「自动加载」）。`pi install <crew 仓库>/pi-extension` 写进用户的 pi 设置，或临时 `pi -e <crew 仓库>/pi-extension`；crew **不再**把扩展副本写到 `<CREW_HOME>/cache/pi-commander/`，也不再追加 `-e`（`COMMANDER_FILES`、`write_commander` 已删）。`role = "commander"` 的 pi 员工经 `crew run` 上岗时（派活、前台交互、`crew revive`）只加 `CREW_BIN=<current_exe>`，扩展优先用它调 crew；claude / codex、`role = staff` 的 argv 不变。代价：没装扩展的机器上 `crew run commander` 没有 Commander 模式（铁律段也不注入）。
- 重复加载：同一进程里只有第一份生效，入口先 `claimOnce(globalThis)`，已有副本认领就什么都不注册，`session_shutdown` 时释放。装过扩展又手工 `-e` 一次、或 pi 从全局和项目设置各读一份时仍靠它，两份都注册 `--commander` 会让 pi 报 flag 冲突并退出。

**第二步：teamup 铁律注入**

- 来源只有一份：`skills/teamup/SKILL.md` 里 `<!-- crew:teamup-brief:begin -->` / `<!-- crew:teamup-brief:end -->` 之间的原文（「压缩后先重读本手册」段和 `## 铁律`），编进二进制，前面加一行带手册 `version` 的抬头。标记缺失或中间为空时报错。
- 落盘与传递：`<CREW_HOME>/cache/pi-commander/teamup.md`（预渲染写）；扩展一律从 `<CREW_HOME>/cache/pi-commander/` 读它，`crew run` 不传路径（2026-11-27 删掉 env `CREW_TEAMUP_BRIEF`：env 包装总会带 `CREW_HOME`，同一个目录只有一种找法）。
- 注入：扩展在 `before_agent_start` 里把内容放进 `systemPromptOptions.sections.crew_teamup`（不放 `preamble`，不返回 `systemPrompt`）；Commander 关着时删掉。读不到时提示一次、不注入。内容静态，不破坏缓存前缀。

**第三步：直接 `pi --commander` 的完整上下文**（用户实际的用法；扩展来自用户 pi 设置里装的包，`crew run` 也不写副本，只带 `CREW_BIN` 与预渲染）

- 用户 2026-11-27 的决定：扩展**不在运行时调用 crew 命令**取系统提示，只读 crew 预渲染的文件；**扩展不判断过期**，过期只由 crew 侧判断并提示；直接模式的写操作记成人（没有 `crew.staff` label）。
- **拼装只有一份**：`launch::run::Sources::load` / `render` 由 `crew run` 与预渲染共用。`role = "commander"` 时提示只有「你的档案 → 你的记忆」两段，不含成员规程和「本次会话」（规程是给员工的，Commander 的规则在 `crew_teamup` 段）；`crew run commander` 同样如此。
- **文件布局**（`<CREW_HOME>/cache/pi-commander/prompts/`）：`index.json`（扩展只读这一个入口）、`<员工名>/_.md`（不带项目，`scope = global` 才有）、`<员工名>/<project-key>.md`（每个项目一份）、`.lock`。

  ```json
  {"format": 1,
   "crew_exe": {"path": "…", "size": 12345678, "mtime_ns": "…"},
   "teamup": {"file": "../teamup.md", "version": "…"},
   "commanders": [
     {"staff": "commander",
      "prompts": [
        {"root": null, "file": "commander/_.md", "chars": 2493, "valid_until": null, "sources": [{"path": "…", "size": 512, "mtime_ns": "…"}]},
        {"root": "/home/u/big", "file": null, "error": "…"}],
      "mcp": [{"name": "kanzo", "config": {"url": "…", "exposure": "direct"}}]}]}
  ```

  `sources` 是渲染时读过的文件（`profile.toml`、`PROFILE.md`、`memory.toml`、员工私有 `mcp.toml`，档案 `mcp` 非空时再加 `config.toml`；不存在时 `size` / `mtime_ns` 为 `null`）。`valid_until` 是注入的记忆里最早的 `until`。`sources`、`valid_until`、`crew_exe` 只给 crew 侧判过期用。`mtime_ns` 是字符串。`format` 不认识时扩展提示更新并不注入。
- 选哪几个项目：未过期记忆的 `project` ∪ `scope = "project"` 时 profile 的 `projects`，按项目根去重，目录不存在的跳过。
- **按 cwd 选文件**（扩展的纯函数 `pickPrompt(index, cwd, platform)`）：候选员工是有一条 `root` 等于 cwd 或是 cwd 上级目录（按路径分量比较；Windows 不区分大小写和斜杠方向）、或有 `root = null` 条目的员工。恰好一个：取 `root` 最长的那条，没有就用 `root = null`；多于一个或一个都没有：不注入并提示；命中的条目渲染失败：提示它的 `error`。只做前缀匹配，所以放在主仓库根 `.crew/worktrees/` 下的 worktree 命中主仓库那个条目（`root` 是它的上级）；旧的外置 worktree（`../<项目>-wt/x`）不在任何条目的前缀里，退回 `_.md`。
- **什么时候渲染**（`launch::commander_prompt`）：`refresh(home, staff)` 在 `prompts/.lock` 下渲染该员工的每个项目、原子写文件、最后写 `index.json` 和 `teamup.md`；员工已不是 commander 时删掉它的目录和条目。**从不返回 Err**：渲染失败写成带 `error` 的条目，IO 失败收集成警告，调用方只写 stderr，原来的写入照常成功。
  - 调用点（写入成功、锁已释放之后）：记忆的 add / update / retire / undo，档案的保存、编辑、招聘、删除员工，以及 `crew run` 一个 commander 时。只对 `role = "commander"` 的员工做事。
  - 防漏：刷新由 `manage` 的入口负责（`mem_add` / `mem_update` / `mem_retire` / `mem_undo`、`hire` / `hire_from` / `hire_checked`、`save_profile_md`、`edit_profile`、`delete`），警告由它写 stderr；外壳不直接调底层写函数。`arch_tests::shells_write_staff_data_through_manage` 检查 `src/cli`、`src/mcp`、`src/serve` 里不出现 `memory::add(`、`update_if(`、`retire_if(`、`memlog::undo(`、`hire::hire(`、`commander_prompt::refresh(` 这些调用。
  - 过期判据只在 Rust 侧（`commander_prompt::stale`）：`sources` 里任一文件的 `size` / `mtime_ns` 变了（含不存在 ↔ 存在），或今天晚于 `valid_until`，或 `crew_exe` 变了。`crew brief` 过期时 stderr 一行 `crew: the pre-rendered Commander prompt is stale (<原因>)` + `hint: run crew prompt --write, then /reload in pi`，不改 JSON 和退出码，也不顺手重渲染；`crew lint` 用同一判据报一条提示。
- **`crew prompt [--write] [--json]`**：不带 `--write` 只读，列出每份文件的员工、项目根、字数、是否过期及原因（`--json` 是 `{"prompts": [{"staff", "root", "file", "chars", "error", "stale": [<原因>]}]}`）。`--write` 对全部 commander 员工刷新，员工会话里拒绝。有条目渲染失败时 exit 1。
- **注入**（扩展）：`CREW_STAFF` 非空（经 `crew run` 上岗）时只注入 `crew_teamup`，不读 `prompts/`（同一份提示已在系统提示参数里）；为空时走本步。数据目录取 `CREW_HOME`，否则 `~/.crew`。`session_start` 清空缓存；Commander 开着时第一次 `before_agent_start` 同步读 `index.json`、选文件、读 `teamup.md`，由 `applyCommanderSections` 设或删 `sections.crew_commander`、`sections.crew_teamup`。任何一步读不出：提示一次 `Commander context not injected (<原因>)`，其余功能照常。会话中途改了记忆或档案，下一次 `session_start` 才进系统提示。
- 大小上限与 `crew run` 共用（`TOTAL_MAX_CHARS = 24000`）。

**第四步：直接 `pi --commander` 也注册额外 MCP 服务器**

- 数据：刷新时在 `index.json` 的 commander 条目里写 `mcp: [{name, config}]`，解析方式与顺序同 `run::plan`（§3.5），`config` 与 `crew run` 注册的逐字段相同；没有服务器时不写这个键。解析失败写 `mcp_error`、`mcp` 为空并在 stderr 警告，提示照常渲染，退出码不变。
- 不注册 `crew` 记忆服务器：直接模式的身份是人，人用 CLI 读写记忆。
- 扩展：Commander 开着且没有 `CREW_STAFF` 时，把按 cwd 选出的那个 commander 的 `mcp` 逐个 `pi.registerMcpServer`（它的提示渲染失败也照样注册）；`CREW_STAFF` 非空时不注册。同步时机：`session_start`、`/commander on`、每次 `before_agent_start`；关掉时注销本扩展注册过的。判定是纯函数 `commanderServers` 与 `planMcp`。注册抛错提示一次，不重试。

验收：`tests/cli_brief.rs`、`tests/cli_prompt.rs`、`tests/cli_run.rs`（Commander 的 `CREW_BIN`、不写扩展副本与缓存文件）、`tests/cli_lint.rs`；单元测试在 `src/brief.rs`、`src/launch/commander_prompt/`、`src/agent/pi/tests.rs`、`src/arch_tests.rs`；`pi-extension/src/commander.test.ts`。

### 4.21 AC：`crew accept`（验收打 label，不下岗）

任务完成后不假定员工以后不会再被派活（用户 2026-11-26 决定），所以验收只打 label，实例原地待命。原方案里存交接的部分已由 §4.22 取消，原文见 `docs/history/AC.md`。

```text
crew accept <hc 地址> --report <报告文件> [--json]
```

1. 读报告，`report::parse` 解析首部（§4.18）；格式错 exit 1 + hint，什么都不做。
2. 远端地址拒绝；`hc get <addr> --json` 取 label `crew.staff`（缺失、为空或名字非法 → exit 1，提示手动打 label）。不按 cwd 算项目，worktree 已删也能验收。
3. 取验收时间，`hc label <addr> crew.report=<报告绝对路径> crew.verdict=<结论> crew.accepted_at=<时间> crew.liaison=`（最后一项摘掉对接人；`crew.doing` 不动，验收的人回来还要看它上一次在做什么，用户 2026-12-09，§4.33）。失败 exit 3；crew 自己什么都没写，直接重跑即可。

- label 常量在 `src/launch/accept.rs`。`crew.verdict` 是门禁算出的结论（PASS + 非空未验证项 → `ISSUES`）；`crew.accepted_at` 是 RFC 3339、精确到秒、带本地时区。
- **不 kill**。结论不是 PASS 时照样打 label，但 exit 1，stdout 的结论后带 `(NOT PASS, do not merge as PASS)`，stderr 说明原因 + hint。
- `--json`：`{address, staff, cwd, report, declared, verdict, pass, unverified, accepted_at, labels}`；非 PASS 时 JSON 照常打印、退出码仍为 1。员工会话里和其他写命令一样被拒。

验收：`tests/cli_accept.rs`；单元测试在 `src/launch/accept/tests.rs`。

### 4.22 DH：取消交接（handoff）

依据：DESIGN 第 23 条（用户 2026-11-27 决定）。crew 不再保存、注入、解析交接：`handoff` 模块、`crew handoff`、MCP 工具 `crew_handoff_write`、系统提示的「上次交接」段、网页交接页、`/api/staff/<name>/handoff` 与 `/docs/handoff`、lint 的交接检查都已删除；`crew accept` 不存交接（§4.21）。方案对比、删除清单、兼容矩阵与提交表见 `docs/history/DH.md`。

现行约定：

- 报告写什么由任务定，crew 只解析首部两行（§4.18）；成员规程不要求任何固定的节。
- 用户的 `<CREW_HOME>/staff/*/handoffs/` 是旧数据：crew 不读、不写、不删，`crew lint` 忽略它（不报错、不提示）；删除员工时随整个目录一起删掉。
- `crew lint` 不调 hc。
- 不跟着改的：`TOTAL_MAX_CHARS`、`TOTAL_MAX_BYTES`（是保护上限，不是预算）；label `crew.project`（`crew revive`、`crew brief` 在用）；project-key 的算法（§3.3）。
- Commander 的长期知识写进自己的记忆。

检查：`git grep -nIiE 'handoff|交接' -- src prompts web/src pi-extension scripts` 无输出；`git grep -lIiE 'handoff|交接' -- tests` 只有 `tests/cli_lint.rs`（残留 `handoffs/` 目录被忽略的用例）。

### 4.23 Term：网页终端（M0 快照、M1 实时画面跟随面板尺寸、M2 键入、终端设置）

依据：DESIGN 第 12、13、19 条（用户 2026-11-27 拍板选项，选型报告在 `crew-rs-runs/term-deps/report.md`；2026-11-28 拍板：网页按面板尺寸接入、本轮做 M2；同日第三轮：点实例直接开终端、终端主题与字体设置、去掉接管 / 释放）。三档：M0 只读快照、M1 实时画面（终端跟着网页面板的尺寸排版）、M2 在网页里键入（打开终端页就能输入，没有接管 / 释放这一步，用户 2026-11-28 第三轮）。

接口（都是网页专用，没有对应的 CLI 命令）：

```text
GET /api/terminals/<address>/screen            → {complete, how, text}   # = hc read --json
GET /api/terminals/<address>/ws?cols=<c>&rows=<r> → 101 Switching Protocols # WebSocket
POST /api/terminals/<address>/kill             → {address}               # hc kill（第 16 项）
POST /api/terminals/<address>/alias            → {address, alias}       # hc label crew.alias（第 17 项）
POST /api/terminals/<address>/seen             → {address, seen_turn, written} # hc label herdr.seen（第 18 项）
GET /api/terminals/<address>/cwd               → {address, cwd, source}  # hc get 的 foreground.cwd（§4.26 WK4-cwd）
```

1. 地址里可能有 `/`（远端终端 `wsl/t67`），路由按前缀 `/api/terminals/` 切、再按最后一段认子路径（`src/serve/term.rs` 的 `split`）。未知子路径 404，已知子路径的非 GET 405（先过 §4.7 的写请求校验，和其它路径一致）。
2. `/screen` 就是 `hc read <addr> --json`（`src/hc/read.rs`），字段原样透出。hc 把错误当 JSON（`{"error":{kind,message,hint}}`）打出来并 exit 3：hc 0.1.21 写在 **stderr**，更早的版本写在 stdout，两边都读（`src/hc/invoke.rs` 的 `hc_error`，2026-12-02 实测 `read`、`kill`、`get`、`label`、`rm`、`ls`、`run` 都是 stderr）并映射：`kind = not_found`（含被 `hc rm` 删掉的终端）→ 404，其它 → 502，message 和 hint 用 hc 给的。走 `invoke` 的其它子命令同样：`not_found` 是 NotFound（CLI 退出码 1，例如 `crew accept` 给了不存在的地址），其余 External（退出码 3）带 hc 的 message 和 hint；hc 没打 JSON 时照旧带 stderr 的最后一行。验收：`hc::read::tests::json_error_on_stderr_maps_not_found_to_404`、`hc::tests::hc_json_errors_are_read_from_stderr_and_from_stdout`、`hc::tests::hc_failure_without_a_json_error_keeps_the_stderr_line`（假 hc 的 `FAKE_HC_ERROR_STREAM`、`FAKE_HC_JSON_ERROR`）。
3. HTTP 模式的 `/ws` 与其它请求一样过 `serve::guard`：带 `Origin` 一律 403（浏览器握手必带，挡住跨站 WebSocket）、token 只认 `X-Crew-Token` 头（不进 URL，DESIGN 第 13 条，2026-12-03 改）。app 不走 WS：同一套 attach（`term::open_terminal`）与帧解析经 `crew serve --stdio` 的 `TERM_*` 帧转发（§4.31.2）。`Sec-WebSocket-Version` 必须是 13，缺 `Sec-WebSocket-Key` 400；缺 `cols` / `rows` 或越界（cols 20–500、rows 5–300）400，且不去 attach；可选的 `history` 不是 0–5000 的整数也 400（§4.26 WB2）。
4. 握手与帧编解码在 `src/serve/ws.rs`（RFC 6455 子集：服务端只发文本/二进制/关闭/ping、不加掩码；客户端帧只读不超过 1024 字节的，超了断开），SHA-1 用 `sha1_smol`，base64 12 行手写。验收用 RFC 6455 §1.3 的向量：`dGhlIHNhbXBsZSBub25jZQ==` → `s3pPLMBiTxaQ9kYGzzhZRbK+xOo=`。
5. 画面来源是 `hc connect` 的 framed 模式（`src/hc/stream.rs`）：hello 带 `framed: true`，之后 `terminal.attach{terminal, cols, rows, observe: false, history, resize_notifications: false}`（`history` 取握手的 `?history=`，缺省 0；§4.26 WB2，用户 2026-11-30 要求切回标签页保留滚动历史）；帧 = `[channel u32 LE][kind u8][len u32 LE][payload]`，kind 0 数据、1 流控回执、2 关闭、3 改尺寸（payload = cols u16 LE + rows u16 LE）。服务端发给页面的第一帧是文本 `{"cols":…,"rows":…}`（hc 实际给的尺寸），之后是二进制的屏幕字节。attach 失败时在 101 之前回带 hint 的 HTTP 错误（地址不存在 404，其余 502）；**例外**（2026-12-02）：attach 失败（hc 说没有这个终端的 404 除外）后 `hc get` 一次（同 V2-be 的 2 秒期限），终端已经 `finished` 就照样升级，第一帧就是关闭码 `4000`、reason `{"exit_code":<n或null>}`（§4.26 V2-be），不发尺寸帧和画面；`get` 失败或终端不是 `finished` 仍回原来的 HTTP 错误。为的是从 `#term/<地址>` 打开、不在 `/api/instances` 里的终端退出后，前端也有确定的退出依据。
    - **hc 协议小修（D，2026-12-02，依据 `crew-rs-work/reports/2026-12-02-senior-be-herdr-compare.md` §5 第 3–6 条）**：
      - **读 CLOSE 的 payload**：hc 0.1.21 的 CLOSE 帧带 `{"exit_code","finished_ms","reason","signal"}`（实测 `crew-rs-work/evidence/2026-12-02-hc-protocol-d/close-payload.log`）。`reason` 是 `exited` 或 `killed`（带 `--keep` 的终端也一样，实测）时直接用它的 `exit_code` 发 4000，不再 `hc get`；读不出 payload、或原因是别的（`holder_lost`、`stopped_by_restart`、`server_stop`…，kept 终端可能换上新 shell 继续在）时照旧 `hc get` 一次（V2-be 的 2 秒期限）。`hc::Ended`、`Payload::Closed(Option<Ended>)`。
      - **核对 hello**（`src/hc/hello.rs`）：`generation` 等于 1、`methods` 含要用的方法（attach 要 `terminal.attach`，原生 Windows 派活要 `terminal.run`）、`features` 含 `framed` 与 `attach`（attach 时）。缺了是 hc 太旧：502 / exit 3，message `hc <版本> is too old for crew: its hc connect lacks …`，hint `update hc so that it matches herdr-core (hc update), then retry`；代数更高是 crew 太旧，hint 叫人更新 crew。
      - **保留 `hc connect` 的 stderr**：一直有线程读到 EOF（不读会让 hc 卡在写上），前 64 KiB 留着；握手失败时 stderr 上有 hc 的 JSON 错误就换成它的 message 和 hint（`hc connect failed: …`），只有文字时把最后一行接在原 message 后面；地址不存在（404）不动。原生 Windows 的 `terminal.run` 同样。
      - **写线程**：`TermWriter` 写 `hc connect` 的 stdin 交给专门的写线程，调用方只排队、从不阻塞；`hc connect` 不读了时看门狗（拿着锁）也不会被拖住。写失败在下一次调用时报出；丢掉写端时照旧先发 CLOSE、等它退出，等不到就结束它。
      - 验收：`hc::stream::tests::close_payload_says_whether_the_program_ended`、`hc::hello::tests::hello_needs_the_generation_methods_and_features`、`hc::tests::connect_run_refuses_an_hc_without_terminal_run`、`hc::tests::attach_failure_carries_the_last_stderr_line`、`hc::tests::connect_run_failure_uses_the_json_error_on_stderr`、`hc::stream::tests::writer_never_blocks_on_an_hc_connect_that_stopped_reading`、`tests/serve_term.rs::stream_close_payload_gives_4000_without_asking_hc_get`、`tests/serve_term.rs::stream_close_payload_with_another_reason_still_asks_hc_get`、`tests/serve_term.rs::stream_refuses_an_hc_whose_hello_lacks_attach`、`tests/serve_term.rs::stream_shows_the_error_hc_connect_printed_on_stderr`；假 hc：`FAKE_HC_CLOSE_PAYLOAD`、`FAKE_HC_HELLO_REPLY`（hello 默认照 hc 0.1.21 的 result）、`FAKE_HC_JSON_ERROR` 配 `FAKE_HC_EXIT_ON=connect`。
6. **尺寸跟随**：页面用 `FitAddon.proposeDimensions()` 量面板能放多少格，握手时放进 `?cols=&rows=`，之后面板变化（ResizeObserver，停 80 ms 再量）发文本帧 `{"cols":…,"rows":…}`，服务端转成 RESIZE 帧。不做 CSS 缩放：字体、字号、行高、字间距改的是 xterm 的选项，改完重新量面板、发尺寸（见第 12、13 条）。同一终端有多个非 observe 的 viewer 时**最后发尺寸的说了算**，hc 不通知其它 viewer；页面在重新获得焦点或变为可见时把自己的尺寸再发一次。
7. **已知代价**（用户 2026-11-28 接受）：网页打开期间，herdr 窗口里的同一个终端也按网页面板的尺寸排版；关掉网页（通道上发 CLOSE）后回到其它 viewer 的尺寸，没有 viewer 时回到终端默认尺寸。`observe: false` 只影响尺寸，不抢输入：herdr 窗口里的键入照常到达。WS 连接数不设上限：只有过了 cookie + 同源 Origin 的客户端能开，暂不限制（senior-be 2026-11-28 评审，P2 不修）。工作区（§4.26）里每个**可见**的终端面板各开一条 WS、各按自己的面板尺寸排版；停放（看不见的标签页）的面板关掉 WS，尺寸还给其它 viewer。
8. **键入（M2）**：同一条 WS 上，客户端→服务端只认三种帧，别的一律丢弃——文本 `{"cols":<n>,"rows":<n>}`（尺寸）；文本 `{"display":{…}}`（配色与格子尺寸，见第 8a 条）；二进制（按键字节，去掉 `0x1c` 后转成通道上的 DATA 帧）。没有接管 / 释放这一步，`{"claim":…}` 不是协议的一部分（用户 2026-11-28：「终端就是要用来输入的」）：过了握手（`Host` 白名单、同源 `Origin`、只认 cookie）的连接就能输入，和一个写请求同等。问询间隔 15 ms，键入的回显不等 100 ms。`0x1c`（Ctrl+\）照旧丢：`hc attach` 在客户端把它当「离开」键拦下，终端里的程序平时收不到，转发过去会变成 SIGQUIT；前端也不发。带修饰键的回车（Shift / Alt / Ctrl+Enter）照 hc 自己的按键编码发（`web/src/term/keyboard.ts`，用户 2026-11-30：Shift+Enter 要换行）：xterm.js 6 不实现 kitty 键盘协议，带修饰的回车一律发 `\r`，程序分不出换行和提交。终端里的程序开了 kitty 键盘协议时发 `CSI 13 ; <修饰> u`（Shift+Enter = `ESC [ 13 ; 2 u`），没开时发 modifyOtherKeys 写法 `CSI 27 ; <修饰> ; 13 ~`（只按 Alt 且没开 modifyOtherKeys 时 `ESC CR`）；程序的模式由 hc 转给页面（attach 时先给 `CSI = flags ; 1 u` 和 `CSI > 4 ; n m`，之后程序的 set / push / pop 原样转来），前端用 `parser.registerCsiHandler` 只记不拦。不针对某个 agent。
8a. **配色与格子尺寸告诉 hc（display / FACTS，2026-12-02 C；依据 `crew-rs-work/reports/2026-12-02-senior-be-herdr-compare.md` §3.2）**：程序查询前景色、背景色、光标色（OSC 10 / 11 / 12）和格子、窗口的像素尺寸（`CSI 16 t` / `CSI 14 t`）时由 hc 回答，hc 按 viewer 报来的 `display` 答；不报就用它自己的默认值（深色背景 `#282c34`、10×20 像素的格子），浅色主题下程序会按深色挑颜色（实测见该报告 `exp4`）。契约：
    - **握手**（`GET /api/terminals/<address>/ws?cols=&rows=&history=` 之外，**都可省**）：`fg`、`bg`、`cursor` 是 `#rrggbb`（6 位十六进制，大小写都认，服务端转成小写；`#` 在 query 里写成 `%23`，前端用 `URLSearchParams` 就会这样编码）；`cell` 是 `<宽>x<高>`，**设备像素**的格子尺寸（CSS 像素 × `devicePixelRatio`，四舍五入，各自 1–1000 的整数）。给了的就放进 attach 的 `display`（只放给了的键）；**一个都没给时 attach 请求与今天逐字相同**（没有 `display` 键）。给了但格式不对 → 400、不 attach（和 `cols` / `rows` 同一处校验，在 101 之前），hint 写正确格式。
    - **之后变化**：文本帧 `{"display":{"fg":"#rrggbb","bg":"#rrggbb","cursor":"#rrggbb","cell":[<宽>,<高>]}}`，四个键都可省、至少一个、不许有别的键；格式同上（`cell` 是两个 1–1000 的整数）。服务端校验后转成通道上的 FACTS 帧（kind 5，payload 是规范化后的 `{"fg",…,"cell"}` JSON，只含给了的键）；格式不对、有多余的键、整帧超过 1024 字节的，整帧丢弃（同尺寸帧），不断开。
    - hc 侧语义（`hc schema` 的 `Display`：「the viewer's own colors and cell size, used to answer display queries」）：每个 viewer 各报各的；FACTS **按键合并**——只带的那几个键改成新值，没带的保持这个 viewer 之前报的（2026-12-02 实测 hc 0.1.21，`crew-rs-work/evidence/2026-12-02-term-display/facts-semantics.log`：只发 `cell` 时 fg / bg 不变，只发 `bg` 时 fg / cell 不变），立刻生效。前端每次把全部已知的键一起发也可以（两种语义下都对）；转不成 `#rrggbb` 的颜色握手和帧里都不带，hc 对那一项用它自己的默认值。
    - 服务端实现：`src/serve/term.rs`（`initial_display` 解析 query、`parse_display` 认客户端文本帧）、`src/hc/stream.rs`（`Display`、`attach_request` 带可选 `display`、`TermWriter::facts`）。前端发送时机见 §4.26「C 终端配色告诉 hc」。
    - hc 的行为（2026-12-02 实测）：viewer 断开后，hc 仍用它最后报的值回答查询，直到别的 viewer 报来新值（网页关掉后，程序看到的还是网页的配色；herdr 窗口 attach 时会报它自己的）。
9. 多个网页连接都能键入，和两个 herdr viewer 同时键入一样，按字节到达的顺序交错，各自不丢不乱。
10. 升级后的连接不占 HTTP 线程：`Request::upgrade` 之后由 `crew-term` 线程搬字节，主循环继续收请求。`Request::upgrade` 的流拆不成读写两半，所以同一个线程轮流做两件事：hc 的字节写给页面并按写出字节数回 CREDIT；每个问询间隔发一个带序号的 ping、读客户端帧直到对应的 pong。按键和尺寸消息都在这一条读路上，按客户端发出的顺序处理。hc 那头结束时先放掉 `hc connect`（CLOSE、等它退出），再给页面发 WS 关闭帧，页面重连时旧连接已经不占终端尺寸。**SIGPIPE**：`src/main.rs` 对所有子命令恢复 SIGPIPE 的默认处置（`crew … | head` 安静退出），只有 `crew serve` 在起线程之前改回忽略——它要往 `hc connect` 子进程的 stdin 写帧，子进程意外退出时默认处置会杀掉整个 serve、断掉所有网页连接；忽略后写断管道得到 `EPIPE`，只结束那一条连接，网页走断开提示（第 11 条）。
   **看门狗**：读是阻塞的，升级后的流又拿不到底层 `TcpStream`（设不了读超时、也不能 shutdown），客户端连接半开或卡死时问询线程会一直卡在读上。所以 hc 写端放在 `Watchdog` 里由问询线程和 `crew-term-watchdog` 线程共管：每收到一个 pong 记一次时间，**超过 30 秒（`PONG_TIMEOUT`）没收到 pong**，看门狗把写端丢掉——drop 里发 CLOSE、结束 `hc connect`，终端尺寸回到其它 viewer 的或默认尺寸，herdr 窗口不再被卡在网页面板的尺寸上。卡住的问询线程等客户端真正断开（或内核重传超时）才回来，那时它已经不持有 hc 的任何东西，之后的 CREDIT / RESIZE / 输入一律当作 hc 已断开、退出。正常客户端每个问询间隔都回 pong（后台标签页由浏览器网络栈照回），碰不到这条线。
11. 前端：`web/src/term/TerminalView.tsx`（xterm + WS；WebGL 渲染，拿不到上下文或上下文丢失时退回 DOM 渲染；Unicode 15 字素簇算宽度；`scrollback` 5000；`.term-host` 上的 `data-renderer` / `data-cols` / `data-rows` 给验证用）、`web/src/term/size.ts`（尺寸消息）、`web/src/term/input.ts`（按键编码与 1024 字节切块）、`web/src/term/writeBatch.ts`（按动画帧合并写入）、`web/src/term/noncePatch.ts`（`@xterm` 会插无 nonce 的 `<style>`，终端页挂载期间给 `document.createElement` 补 nonce、卸载还原，引用计数防严格模式双重挂载；CSP 指令集不变）、路由 `#term/<地址>`（`web/src/hooks.ts`）。入口（用户 2026-11-28 第三轮）：左栏「在岗」的实例行整行点开终端（`Instances.tsx` 的 `.inst-open` 按钮，键盘可达）；组头的上级终端（不是 crew 实例，通常是 Commander）同样点开终端，展开 / 收起只由行首箭头负责；协作图上在场的节点（员工与根节点）点开终端。员工档案从左栏「员工」一节进（用户 2026-11-30 去掉了实例行尾的 ⓘ；行的顺序是名称 + 任务 → 状态图标）；右键实例行或组头弹出「打开档案」（认得出员工时）/「退出」，右键员工行弹「编辑档案 / 删除…」，协作图上的节点也是同一个菜单（自定义右键菜单，§4.8；退出见第 16 项）。**工作区（§4.26，2026-11-30）改写本项的入口与外框**：点实例行 = 切到这个终端（已开着就聚焦，否则在聚焦面板里替换）；每个面板上方有标题栏（取代下面「终端页没有顶栏」）；`TerminalView.tsx` 拆成 `term/session/`（会话服务）与 `TermPane.tsx`（视图）。下面的提示层、重连、换实例不闪等规则不变，按面板各自生效。以下是工作区之前的原文：**终端页没有顶栏**（用户 2026-11-29）：右侧只有终端，连接正常时不显示任何状态；原顶栏的入口各有替代——档案从左栏「员工」进，终端设置用全局顶栏「设置」的「终端」一节，返回用左栏或全局顶栏，字号用热键（第 13 条）。连接状态只作为 `.term-stage[data-state]`（`connecting` / `live` / `idle`）给验证用。断开、连不上或实例已退出时，在终端区域上方盖一层提示 `.term-notice`（绝对定位、不占布局、终端行列不变；恢复后自动消失），用实例给人看的名字（DESIGN 第 24 条；实例退出后左栏不再列出它，沿用最后知道的名字）。断开后先读一次 `/screen` 判断原因：读得到 → 终端还在，提示「实时画面断开了 / 正在重新连接…」并在 300 ms 后重连，保留刚才的实时画面；重连握手失败而 `/screen` 读得到 → 实例已退出，换上它最后的快照并提示（`role="alert"`）〔2026-12-01 起由 §4.26 交互模型 v2 X1 取代：改为移除它所在的格子，不留快照、不提示；2026-12-02 起（V2 评审 P2）这条猜测也去掉了：握手被拒而 `/screen` 读得到按断线处理，静默重连（见下文「连上不到 3 s 又断」的取代说明），不删格子；「终端结束了」只认确认过的依据：关闭码 4000、`/api/instances` 不再列出、断开后 `/screen` 404（见 §4.26 X1 一行）〕；连上不到 3 s 又断、连续 3 次 → 不再自动重连，换上快照〔2026-12-02 起（V2 评审 P2）取代：断线一律静默重连、不放弃，握手被拒或连上不到 3 s 又断时 300 ms 起翻倍、最多 10 s，不换快照〕；`/screen` 也连不上（serve 关了）→ 提示「连不上 crew serve」，1 s 起翻倍、最多 10 s 退避重试；其它错误（cookie 失效、终端不存在）照原样显示错误和 hint，不自动重试。除自动重连中以外，提示里都有「重新连接」按钮。**切换实例不闪**（用户 2026-11-29）：`TerminalView` 只在挂载时建一个 xterm（和一个 WebGL 上下文），换地址只换 WS 连接；新连接的第一批字节写成「RIS `ESC c` + `ESC[?2026h` + 数据 + `ESC[?2026l`」一次写入，旧画面在新画面到达的同一帧被换掉，背景一直是主题色、行列不跳；新连接 400 ms 没有字节才清掉旧画面。卸载时对 WebGL 上下文调 `WEBGL_lose_context.loseContext()`（`@xterm/addon-webgl` 0.19 的 dispose 只移走 canvas，不释放上下文）。拖左栏宽度时终端靠自己的 ResizeObserver（停 80 ms 再量）重新排版，拖动中不逐像素发 RESIZE；重新量放在普通计时器里、不用 rAF——xterm 的重画本身排到下一帧，resize 若也发生在 rAF 回调里就会多出一帧空白，收起 / 展开左栏时终端会闪（2026-12-08 逐帧录屏确认修法与证据见当次报告）。
12. **终端设置**（参考 VS Code 的 `terminal.integrated.*`）：`fontFamily`（2026-12-03 起：从本机装了的**等宽**字体里选一个，可搜索、不能自由输入，`""` = 默认；用的时候自动接上默认等宽回退栈。旧版存的整串 font-family 在读到字体表后迁移成第一个装了的族名，都没装回到默认，见下面「界面字体与缩放」）、`fontSize`（6–100）、`lineHeight`（1–3）、`letterSpacing`（-5–20）、`fontWeight` / `fontWeightBold`、`cursorStyle`（block / line / underline）、`cursorBlink`、`gpuAcceleration`（auto / on / off，照 VS Code `terminal.integrated.gpuAcceleration`，2026-12-08 起，见 §4.26「WebGL 字形图集合并后重传贴图、渲染器开关」）、配色。配色照 VS Code：预装主题放在 `web/src/term/themes/`，一个主题一个 VS Code 颜色主题格式的 JSON（`name`、`type`、`colors` 里的 `terminal.background` / `terminal.foreground` / `terminalCursor.*` / `terminal.selectionBackground` / `terminal.ansi*` 16 色），每个文件带 `$source`（固定到 commit 的上游 URL）与 `license`，出处和许可证全文在同目录 `README.md`（`web/LICENSES.txt` 由 npm 模块图生成，管不到这些文件）；`web/src/term/themes.ts` 静态 import（打进单 chunk，不在运行时 fetch），纯函数 `toXtermTheme` 转成 xterm 配色，缺键按 VS Code 的回退顺序（`panel.background` → `editor.background`、光标 → 前景、`editor.selectionBackground`）再回退到 VS Code 默认值。预装 crew Dark / crew Light（16 色取 VS Code 默认终端色，前景 / 背景是界面的 `--fg` / `--bg`）、Rosé Pine / Moon / Dawn、Tango Dark、Atom Dark、Solarized Dark / Light、Dracula。选择照 VS Code：`colorTheme`（`workbench.colorTheme`）按主题名选；`autoDetectColorScheme` 打开时（默认）跟随界面明暗，分别用 `preferredDarkColorTheme` / `preferredLightColorTheme`（默认 crew Dark / crew Light）；下拉框选中即生效。不做 `workbench.colorCustomizations` 式的逐色覆盖和用户自定义主题文件（cookie 约 4 KB 上限）。设置在设置页「终端」一节（全局顶栏「设置」进设置页；`#settings/terminal` 直接跳到这一节），改了立刻作用到开着的终端。存 app.toml 的 `terminal.*` 键（§4.36.2；旧版存 cookie `crew-term`，只存和默认不同的项，启动时迁移一次，见 §4.36.7）。不新增服务端接口、不写 `~/.crew`。
13. **热键缩放**（终端页内）：Ctrl+`=` / Ctrl+`+` 放大、Ctrl+`-` 缩小、Ctrl+`0` 复位、Ctrl+滚轮（macOS 用 Cmd），步长 1、范围与字号相同；缩放量另存（`zoom`），复位回到设置里的字号，改设置里的字号会清掉缩放。监听挂在 `window` 的捕获阶段并 `preventDefault` + `stopPropagation`：WebView2 / Chromium 的整页缩放不响应，这些组合键也不发给终端；滚轮监听 `passive: false`，不按 Ctrl 的滚轮照常滚屏。
14. 主 crate 仍然没有异步运行时：`cargo tree -p crew-rs -e normal | grep tokio` 无输出。
15. **终端里的链接**（2026-11-30，`web/src/term/links.ts`）：程序用 OSC 8 输出的超链接，悬停有下划线和手形指针（xterm 自带），按 VS Code 终端的习惯 Ctrl+单击（macOS Cmd+单击）直接打开，不再弹 xterm 默认的「Do you want to navigate to …」确认框；不带修饰键的单击留给选字，多按 Alt / Shift 不算；悬停时在指针下方提示「打开链接（Ctrl + 单击）」（统一提示组件的 `pointerHints`，§4.14「悬停提示」；2026-12-09 前是 `.term-host` 的原生 `title`）。只开 `http` / `https` 的绝对地址，用 `window.open(url, "_blank", "noopener,noreferrer")`：浏览器里是新标签页，桌面外壳交给系统浏览器（§4.12「外部链接」）。**纯文本网址**（2026-12-03 用户报「终端里面的 URL 链接无法点击」）：程序没用 OSC 8 包起来的 http(s) 地址由 `@xterm/addon-web-links` 认出来，悬停同样有下划线、手形指针和提示，打开规则同上（`links.ts` 的 `linkToOpen`，OSC 8 与纯文本共用）。WSL 里的 `localhost` 地址照样交给 Windows 的浏览器（WSL2 转发 localhost）。实测 2026-12-03：真 app 里页面 `window.open(url, "_blank", "noopener,noreferrer")` 会被外壳拦下、由系统默认浏览器打开（`desktop/src/page.rs` 的 `new_window`），方案 C 之后仍然可靠，所以没有另加 `open_url` 外壳命令。验收：`links.test.ts::linkToOpen opens only a modifier click on an http(s) link`。
16. **右键「退出」**（用户 2026-11-30，#249；DESIGN 第 12 条）：`POST /api/terminals/<address>/kill`，没有请求体（`Content-Length: 0`；带体时同 §4.7 必须是 JSON，内容忽略），先过 §4.7 的写请求校验（同源 `Origin` + `X-Crew-Request: 1`，缺了 403）；`GET` 405。成功 200 `{"address":"<address>"}`。直接 `hc kill <address> --json`（hc 先挂断、不退再升级信号，实测对不理 SIGHUP 的程序约 0.5 s），不先让 agent 正常退出（前端不弹确认，直接结束，用户 2026-11-30 12:34）。判断在库里（`crate::hc::instances::stop`），只结束**网页左栏列得出的本机终端**，按顺序：
    - 地址带 `/`（远端机器）→ 409，不调 hc；
    - `hc ls --json --label crew=1` 里的本机终端（员工实例），或这些终端的 `parent`（组头的上级终端，通常是 Commander）→ 调 `hc kill`；其中没人挂在下面的实例先 `hc get` 一次，前台认领已失效的（§3.4「认领的读时校验」，左栏不列）按下一条处理；`hc get` 失败时照左栏的做法放行（2026-12-01）；
    - 否则查 `hc ls --json --all`：没有这个地址 → 404；有（用户自己的 shell、只是远端实例的父等）→ 409（`Refused`，不带 `conflict`），都带 hint，不调 `hc kill`。
    - 判断用此刻的在线列表：已经结束的实例不再在左栏里，再点一次得 409（hc 自己对已结束终端的 `hc kill` 是 exit 0，但走不到那一步）；组头只在它下面还有在线实例时才算数。
    - **结束组头会连带结束它下面的实例**（实测 hc 0.1.22）：`hc run` 默认 `die_with_parent`，`crew run` 没加 `--outlive-parent`，父终端的程序结束时子终端也被结束。这是 hc 的既有语义，这里不改；前端也不弹确认（用户 2026-11-30 12:34），但会在菜单项里算出这次一起结束的地址，正开着这些终端页时直接回空状态（§4.8）。
    - 只认地址（`t7`），不认名字：名字不在左栏的地址集合里，按上一条得 404。`hc ls` / `hc kill` 失败 → 502（`hc kill` 的 `{"error":{kind:"not_found"}}` → 404，同第 2 项）。
    - 开着这个终端的 WS：hc 结束终端后 attach 通道关闭，`pump` 照第 10 项收尾（先放掉 `hc connect`、再发 WS 关闭帧），页面走断开提示；serve 主循环不受影响。`hc kill` 在 HTTP 线程里同步执行，最长等 hc 升级信号的时间（同上，亚秒级）。
    - 每次结束在 stderr 记一行 `crew: ending terminal <address> (hc kill, requested from the page)`。没有对应的 CLI：Commander 用 `hc kill`。前端菜单项另派（不在本项）。
    验收：`tests/serve_term.rs` 的 `kill_ends_a_staff_instance_with_hc_kill`、`kill_ends_the_parent_terminal_of_a_group`（两条都断言完整的 hc 调用序列）、`kill_refuses_a_terminal_the_page_does_not_list`、`kill_refuses_a_remote_address_without_calling_hc`、`kill_unknown_address_is_404_with_hint`、`kill_needs_x_crew_request_and_same_origin`、`kill_maps_an_hc_failure_to_502`；单测 `src/hc/instances.rs::tests::stoppable_matches_the_rows_the_page_lists`、`src/hc/tests.rs` 的 `kill_argv_is_exact` 与 `kill_maps_the_hc_json_error`、`src/serve/term/tests.rs` 的 `split_accepts_every_sub_path`。

17. **左栏 / 组头 / Shell 行的「重命名」**（用户 2026-12-02：「我需要能重命名员工的实例」）：hc 不能给已存在的终端改名（只有 `terminal.run` 的 `name` 参数），所以这是 crew 层的显示名，存成 label `crew.alias`；实例名与地址不变，`hc send` / `crew accept` 仍用地址。`POST /api/terminals/<address>/alias`，请求体 `{"alias": "<名>" | null}`（`null` 或不带 `alias` 表示清空、回到实例名），成功 200 `{"address":"<address>","alias":"<名>" | null}`。先过 §4.7 的写请求校验；放行判定与「退出」相同（`hc::instances::sidebar_terminal(address, Access::Alias)`：左栏列得出的本机实例、它们的组头上级、网页 shell），远端地址 409 不调 hc，左栏不列的地址 409（`hc ls --all` 里也没有则 404），都带 hint。值的规则在库里（`hc::instances::alias`）：去首尾空白，空白等于清空，超过 `ALIAS_MAX_CHARS`（40，与标签页标题上限一致）、含控制字符（`char::is_control`，Cc）、含不可见字符（Cf：零宽、双向覆盖、行/段分隔符 U+2028 / U+2029 等，`hc::instances::is_invisible`——`crew brief` 原样打印，它们能把后面的状态与地址显示颠倒）、命中凭据扫描（`infra::secrets::check`）都 400/409 且不回显原文；写路由不碰缓存，下一次轮询的 `with_relations` 现问 label 就看到了。hc 失败 → 502（`hc label` 的 `not_found` → 404）。CLI 同一个库函数：`crew alias <address> [<name>] [--clear] [--json]`（两者都不给或都给 → 用法错误 exit 2，员工会话里被 `session::check_write` 拒绝）。**子命令不叫 `rename`**：员工改名已经用掉 `crew rename <旧员工名> <新员工名>`（另一条分支在做），同一条命令不能有两种含义。
    - 前端：右键实例行 / 组头 / Shell 行的菜单多一项「重命名」（`rowActions.ts` 的 `rowMenuItems`，`data-id="rename"`，排在「退出」之前），双击名字也进编辑；输入框和标签页重命名同一套交互（回车提交、Esc 取消、清空回默认名字、失焦也算提交，句柄 `input[data-rename]`），提交走 `api.terminal.setAlias`，成功后 `App` 立刻重读 `/api/instances`；失败用常驻错误 toast（`aliasFailure`：`没能重命名实例：<message>（提示：<hint>）`）。**进编辑时行的布局不动**（用户 2026-12-08：「双击重命名一个员工实例的时候，样式突然对不上」）：输入框占名字那一行的位置和宽度、字号跟随名字（实例行、组头、Shell 行共用 `.inst-rename` 一套样式，Shell 行还跟着名字用等宽字），高度是 `--row-line`；有 doing 的实例行与组头仍然留两行，doing 留在输入框下面，行高与进编辑前一致；组头的名字不折行（§4.26），进编辑时输入框直接顶替名字那一行，窄左栏下双击也不会让整行矮一截（名字那一行放不下时右端渐变淡出，进编辑前后都一样）。
    - 三处交互细节（2026-12-03 前端复审 R-1/R-2/R-3 后补，都写在 `web/src/shell/alias.ts::aliasChange` 与 `Instances.tsx` 里）：
      - 输入框初值是**已有显示名**或空，`placeholder` 是现在显示的名字（实例名 / 员工名），不是把实例名当值填进去；打开后没改就回车或点别处 = 取消（`aliasChange` 返回 `keep`，不发请求），清空才删 label。否则双击改名时一次误提交就会把实例名写进 `crew.alias`，之后左栏只剩实例名、丢了员工名（复审实测 `label t14m crew.alias=alice-crew-rs`）。
      - 双击进编辑要等指针对这次点击的收尾跑完：两下 click 会先调 `onTerminal`，主分支的左栏焦点逻辑在指针点击后用 `requestAnimationFrame` 把焦点送进终端，输入框若先挂上就会被抢走焦点、`onBlur` 立刻提交（复审实测 P0）。所以 `startRenameAfterClicks` 用两轮 `requestAnimationFrame` 再挂输入框；输入框一挂上就是可输入控件，终端接上 WS 时也会让一步（`term/session/focusPolicy.ts::typingElsewhere`）。
      - 组头与 Shell 行走同一个 `renameInput`：组头在 `renaming === parent.address` 时把名字换成输入框（不再只画 `openButton`），三处 `onDoubleClick` 都调 `startRenameAfterClicks`。
    - 验收测试（`make web-test`）：`web/src/shell/alias.test.ts::aliasChange keeps a box that was opened and left alone from writing anything`、`web/src/shell/alias.test.ts::aliasChange writes a new name and clears only an existing one`、`web/src/rowActions.test.ts::row_menu_items_offers_alias_before_stop_when_the_sidebar_asks`；真实双击与组头出框用隔离 `crew-verify` + Playwright 实测（步骤写进 `.claude/skills/verify-crew/references/features/workspace.md` 的 `ws-alias`）。
    - 显示：`alias` 排在最前（显示名 > title > 员工名 > 实例名，DESIGN 第 24 条），左栏实例行 / 组头 / Shell 行、协作图节点、面板标题栏、标签页都跟着变；没自定义过名字的标签页跟着新名字，自定义过的保持自定义（§4.26 标签页两类）。
    - 验收：`tests/serve_term.rs` 的 `alias_writes_the_label_and_returns_it`、`alias_clears_the_label_when_the_name_is_empty`、`alias_refuses_a_terminal_the_page_does_not_list`、`alias_refuses_a_remote_address_without_calling_hc`、`alias_unknown_address_is_404_with_hint`、`alias_refuses_a_name_that_is_too_long_or_has_control_characters`、`alias_refuses_a_name_that_looks_like_a_secret`、`alias_rejects_unknown_fields_and_other_methods`、`alias_maps_an_hc_failure_to_502`；`tests/cli_alias.rs` 的 `alias_writes_the_label_after_checking_the_terminal` 等、`tests/cli_brief.rs::brief_shows_the_display_name_first_and_keeps_the_instance_name`；单测 `src/hc/instances.rs::tests::a_display_name_is_trimmed_and_blank_clears_it`、`src/hc/instances.rs::tests::a_display_name_with_invisible_characters_is_refused`、`src/serve/term/tests.rs::split_accepts_every_sub_path`；前端 `web/src/naming.test.ts::shownTerminal lets a renamed instance lead with its display name`、`web/src/shell/alias.test.ts::aliasDraft trims the name and treats a blank box as clearing it`、`web/src/rowActions.test.ts::row_menu_items_offers_alias_before_stop_when_the_sidebar_asks`、`tests/serve_shell.rs::alias_works_for_a_shell_opened_from_the_page`。

18. **已读 `herdr.seen`**（§4.8「完成 / 空闲」；用户 2026-12-09）：`POST /api/terminals/<address>/seen`，请求体 `{"turn": <非负整数>}`（必填，结构里没有的字段 400），成功 200 `{"address":"<address>","seen_turn":<写后 label 的值>,"written":<这次写了没有>}`。先过 §4.7 的写请求校验；放行同「退出」（`hc::instances::sidebar_terminal(address, Access::Seen)`：远端地址 409 不调 hc，左栏不列的 409，`hc ls --all` 里也没有则 404，都带 hint）。规则在库里（`hc::instances::seen_from_page`）：
    - `hc get` 取这个终端此刻的 `turn` 与 `herdr.seen`（放行判定已经 `hc get` 过的不再问）。
    - 请求的 `turn` 大于 hc 的 `turn` → 400，什么都不写（没人看过还没发生的一轮；写大了会把以后几轮的「完成」都吞掉）；hint 让页面重新读 `/api/instances`。
    - 只往上写：已有 label 且值 `>=` 请求的 `turn` → 不写，`written: false`，`seen_turn` 回现值；label 缺或不是整数 → 写（别处起的终端由此加入约定）。
    - 写：`hc label <address> herdr.seen=<turn>`（经 `hc::set_labels`，只写这一个键）。读与写之间别的客户端写了，按 herdr 约定后写的赢，不加锁。hc 失败 502（`not_found` 404）。
    - 没有 CLI 命令：「看」只发生在界面里。
    - 验收：`tests/serve_term.rs::seen_writes_the_label_with_the_full_argv`（完整 hc 调用序列）、`tests/serve_term.rs::seen_never_lowers_the_label`、`tests/serve_term.rs::seen_writes_when_the_label_is_missing_or_not_a_number`、`tests/serve_term.rs::seen_refuses_a_turn_hc_has_not_reached`、`tests/serve_term.rs::seen_refuses_a_terminal_the_page_does_not_list`（HTTP 状态码与 hint）、`tests/serve_term.rs::seen_maps_an_hc_failure_to_502`；`src/hc/instances.rs::tests::seen_turn_comes_from_the_same_round_and_is_null_without_a_number`、`src/hc/instances.rs::tests::seen_decision_only_raises_and_refuses_a_future_turn`。

验收：`tests/serve_term.rs`（快照、非 GET 405、未知地址 404 带 hint、远端地址、握手拒绝路径：没有头里的 token / 只有 `?token=` 或 cookie、带任何 Origin、缺或越界尺寸；握手 + 转发 + 流控回执；attach 参数完整 JSON；尺寸消息 → RESIZE 整帧字节；越界尺寸和非消息帧被丢弃；`stream_forwards_keys_to_hc_right_after_the_handshake`、`stream_without_a_valid_token_is_a_401_and_never_attaches`、`stream_refuses_any_origin_and_accepts_the_token_header`、`serve_survives_hc_connect_dying_and_keeps_answering`；其它子命令写关闭的管道仍被 SIGPIPE 终止由 `tests/cli_smoke.rs` 覆盖）；单测 `src/serve/term.rs::tests::poll_drops_every_frame_that_is_not_a_size_or_keys`、`src/serve/term.rs::tests::poll_forwards_keys_and_sizes_in_the_order_they_were_sent`、`src/serve/term.rs::tests::parse_size_accepts_only_the_documented_shape`、`src/serve/term.rs::tests::pump_detaches_from_hc_when_the_client_stops_answering_pings`（客户端不回 pong → 超时后假 hc 记下完整的 attach 记录和 `close`）、`src/serve/term.rs::tests::pump_keeps_hc_while_the_client_answers_pings`、`src/serve/ws.rs::tests::accept_key_matches_the_rfc_example`、`src/hc/stream.rs::tests::read_frame_round_trips_every_kind`、`src/hc/stream.rs::tests::resize_frame_is_kind_3_with_cols_then_rows_little_endian`；前端 `web/src/term/settings.test.ts`（旧 cookie 读成今天的设置 `settings.test.ts::the legacy crew-term cookie still reads into today's settings`、坏 cookie 回默认 `settings.test.ts::missing or broken cookies give the defaults`、只修坏字段 `settings.test.ts::sanitize replaces only the bad fields`、app.toml 的值与设置对象来回翻译 `settings.test.ts::terminalOf reads every field out of the app.toml values`、`settings.test.ts::termChanges names only the terminal keys that changed and never the zoom`、缩放夹取与步进 `settings.test.ts::zoom steps by 1 and stops at the limits; reset goes back to the set size`、滚轮累积 `bindings.test.ts::wheelZoom makes one step per notch and carries trackpad remainders`）、`web/src/term/themes.test.ts`（目录里每个主题都已登记且带 `$source` / `license` `themes.test.ts::every file in themes/ is preinstalled once, with name, type, $source and license`、每套 16 色齐全 `themes.test.ts::every preinstalled theme resolves all 16 ANSI colours plus the base colours`、`toXtermTheme` 的完整拷贝 `themes.test.ts::toXtermTheme copies every terminal key of a complete theme`、VS Code 回退顺序 `themes.test.ts::toXtermTheme falls back like VS Code: panel/editor background, foreground cursor, editor selection`、缺键回退默认值 `themes.test.ts::toXtermTheme fills missing keys with VS Code's defaults for the theme type`、非颜色值忽略 `themes.test.ts::toXtermTheme ignores values that are not colours`、跟随明暗与首选暗 / 亮主题 `themes.test.ts::following the interface picks the preferred dark or light theme`）、`web/src/term/size.test.ts`（`size.test.ts::history asks for the scrollback but never more than MAX_HISTORY` 等 9 条）、`web/src/term/input.test.ts`、`web/src/term/keyboard.test.ts`（带修饰回车在 kitty 模式的完整字节 `keyboard.test.ts::modified Enter uses CSI u while the program has the kitty keyboard protocol on`、传统模式 `keyboard.test.ts::modified Enter falls back to the modifyOtherKeys form without the kitty protocol`、kitty 模式栈的 set / push / pop / reset `keyboard.test.ts::KeyboardMode follows set, push, pop and reset like the kitty protocol stack`）、`web/src/term/writeBatch.test.ts`（新连接的整段重放包在一次同步更新里，hc 重放开头的复位前导之后重新打开 `writeBatch.test.ts::the whole replay of a new connection is one synchronized update, reopened after hc's reset preamble`）、`web/src/shell/asideWidth.test.ts`（左栏宽度夹取 `asideWidth.test.ts::width is clamped between 180 px and half the viewport`、cookie 往返 `asideWidth.test.ts::the cookie keeps only plain integers and drops the default`、键盘步进 `asideWidth.test.ts::arrow keys step by 16 px, 64 px with Shift, and stay in range`）、`web/src/term/links.test.ts`（只开 http / https `links.test.ts::openableUrl keeps only absolute http and https links`、修饰键按平台 `links.test.ts::opensLink follows VS Code: Ctrl+click, Cmd+click on macOS, a plain click selects`）。假 hc 的 `connect` framed 模式在 `tests/fixtures/fake_hc.rs`。真实环境的步骤（点实例开终端、面板尺寸、WebGL / DOM 回退、键入、终端设置与热键缩放）在 `.claude/skills/verify-crew/` 的终端页一节。

### 4.24 SD：删除员工（取代归档）

依据：DESIGN 第 26 条（用户 2026-11-30 逐条确认）。「归档」整个废弃：库的 `manage::archive`、`CrewHome::archive_staff_root`、接口返回的 `archived_to`、网页的 `ArchiveDialog` 都删掉，换成真删除。

```text
crew delete <staff> --confirm <staff> [--json]
DELETE /api/staff/<staff>  {confirm: "<staff>"}
```

- 输出：人读一行 `deleted staff <name> (<目录>)`；`--json` 与接口相同：`{"name": "<员工名>", "dir": "<已删除的员工目录绝对路径>"}`。
- **库**（`manage::delete(home, staff, confirm)`，外壳只解析参数和序列化）。顺序：
  1. `confirm` 不等于员工名 → `invalid`（exit 1 / 400），什么都不碰。
  2. `staff/<name>` 本身是符号链接（Windows 上含 junction，按 `symlink_metadata` 判断）→ `refused`，hint 让手工处理链接和它的目标。在加锁之前判断：员工锁会把 `.lock` 建进链接目标，而改名和删除只动链接本身，会报「已删除」但数据还在。
  2a. 持 `<CREW_HOME>/cache/staff-set.lock`（`FileLock`，删除、改名、招聘串行；2026-12-02 前是只给删除用的 `delete.lock`，§4.28）→ 持该员工的 `StaffLock`（员工不存在时 `not_found`，exit 1 / 404）。全局锁是为了第 5 步：两个进程同时删最后两个 commander 时，只按员工锁各自都会看到「还有另一个」。
  3. `hc ls --json --label crew.staff=<name>` 有在岗实例 → `refused`（exit 1 / 409，hint 让先下岗）；hc 失败 → 原样报 `External`（exit 3 / 502）。其他机器上的终端不算（同 `hc::list_staff_instances`）。
  4a. 第 4、5 步的员工身份一律按**目录名**（`Profile::load_all` 返回路径的上级目录名），不按 profile 里的 `name`：两者不符时 lint 会报错，但删除不能因此绕过「至少留一个 commander」。
  5. 它的 profile 是 `role = "commander"`，且全部能读出的 profile 里只有它一个 commander → `refused`（hint：先把另一个员工的 role 改成 commander）。自己的 profile 读不出时按非 commander 处理：读不出的档案本来就上不了岗。
  6. 员工目录取绝对路径，核对 `parent() == <CREW_HOME>/staff` 的绝对路径、文件名等于员工名；不符 → `refused`，什么都不删。名字本身由 `StaffName::parse` 拒绝 `..`、`/` 等，这一步是第二道防线。
  7. 改名到 `<CREW_HOME>/cache/deleting/<name>-<pid>-<纳秒>`（`fsutil::rename`），再 `fsutil::remove_dir_all`。改名失败什么都没变；删除失败时员工已经不在 `staff/` 下，返回 io 错误（exit 1），message 说明「员工已删除」，hint 给出残余路径、让手工删掉它即可、不必重试（重试只会得到 `not_found`）。Windows 不能改名含已打开文件的目录，锁文件就在员工目录里，所以 Windows 上改名前先放员工锁（全局锁仍持有），放锁后有写入方抢到锁也只会让改名失败、什么都不丢；其他平台持锁改名。
  8. 成功、或删到一半失败（员工目录已不在 `staff/`）时，放锁后刷新 Commander 预渲染提示（`commander_prompt::refresh` 发现 profile 已不在，就删掉该员工的那份）。
- 不清理该员工在 `cache/` 下的其他生成物（claude 插件目录、pi 扩展文件）：每次上岗都会重建，同名员工以后再招聘也会覆盖。
- **旧的 `<CREW_HOME>/archive/`**：crew 不读、不写、不删，`crew lint` 不报错不提示（与 §4.22 的 `handoffs/` 相同）。
- CLI 的确认用必填参数，不做交互提问：调用方多是 agent，非终端里没人能答；`--confirm` 缺省是用法错误（exit 2）。员工会话里拒绝（`session::check_write`）。不按当前目录的 scope 过滤：删除按名字指定、又要再写一遍名字，和 `crew hire` 一样不看 scope；网页的路由沿用 `staff::find`（只能删当前项目可见的员工）。
- 网页：`web/src/pages/DeleteDialog.tsx`（输入员工名才能提交），接口封装 `api.staff.remove(name, confirm)`（`web/src/api/endpoints.ts`）；员工页右上「删除…」和左栏员工行的右键菜单（§4.8）都调这个组件。
- MCP 没有删除工具（员工不能删员工）。

验收：`tests/cli_delete.rs` 的 `delete_removes_the_staff_dir`、`delete_refuses_with_live_instance`、`delete_refuses_the_last_commander`、`delete_one_of_two_commanders`、`delete_refuses_a_wrong_confirmation`、`delete_refuses_a_bad_name`、`delete_json_shape`、`delete_ignores_old_archive_dir`、`delete_refuses_the_last_commander_with_mismatched_name`、`delete_refuses_a_symlinked_staff_dir`、`delete_leftover_failure_says_no_retry_and_refreshes_prompt`（后两个只在 unix）；`tests/serve_write.rs` 的 `delete_*`；`src/manage/tests.rs` 的单测 `delete_refuses_a_dir_outside_staff_root`。检查：`git grep -nIi 'archive' -- src web/src` 无输出。

### 4.25 EF：推理强度 `effort`，网页可改 agent

依据：DESIGN 第 27 条（用户 2026-11-30）。前端（员工页设置、招聘对话框）由 senior-fe 按本节的接口另做，不在本节。

- **数据**：`profile.toml` 可选字段 `effort`，取值 `low | medium | high | xhigh | max`（`staff::profile::Effort`），写在 `model` 之后、`scope` 之前；缺省不写、不传参数。其他取值是 profile 解析错误（`crew lint` 报、`crew run` 拒绝）。
- **适配**（只在 `src/agent/`，紧跟模型参数）：pi `--thinking <档位>`；claude `--effort <档位>`；codex `-c model_reasoning_effort="<档位>"`。
- **档位核对**（2026-11-30 本机）：

  | agent | 版本 | 依据 | 接受的档位 | crew 放行 |
  |---|---|---|---|---|
  | pi | 1.6 | `pi --help`：`--thinking <level>  off, minimal, low, medium, high, xhigh, max`；`--model` 也认 `:<thinking>` 后缀 | off..max | 五档 |
  | claude | Claude Code 2.1 | `claude --help`：`--effort <level>  (low, medium, high, xhigh, max)` | low..max | 五档 |
  | codex | codex-cli 0.169.0 | `--help` 只有通用的 `-c key=value`；二进制内置模型目录的 `supported_reasoning_efforts`：12 个模型里 11 个含 low..max（多数还有 `ultra`），**`gpt-5.5` 只到 xhigh** | 依模型，low..max | 五档（Commander 2026-11-30 同意；某个模型不支持时由 codex 自己报错，crew 不知道 codex 最终用哪个模型） |

  三家都接受五档，所以没有「某 agent 不支持某档」的拒绝；以后有了，在 `agent::effort_conflict` 里按 agent 加。
- **一处定档**：`args` 里的 `--thinking`、`--effort`、`model_reasoning_effort` 进 `FORBIDDEN_ARGS`（三家共用一张表），hint 为 `remove <参数> and its value from args in profile.toml and set effort = "<low|medium|high|xhigh|max>" instead`；pi 的 `model` 以 `:<pi thinking 档位>` 结尾且写了 `effort` 时 `agent::effort_conflict` 报冲突（claude、codex 不认这个后缀，不报）。`crew lint` 报告、`crew run` 拒绝（exit 1 + hint，不调 hc）、网页招聘与改档案拒绝（400，什么都不写）。`crew hire`（CLI）和以前一样不查适配层参数，由 lint 报。
- **CLI**：`crew hire --effort <low|medium|high|xhigh|max>`（取值错误 exit 2；不能和 `--from` 同用）；`crew staff <name>` 人读输出多一行 `effort: <档位>`（没写时不显示）；`crew staff <name> --json` 与 `GET /api/staff/<n>` 多键 `effort`（字符串或 `null`）。`crew hire --json` 不变。
- **serve**（§4.7 表）：`POST /api/staff` 可选 `effort`；`PUT /api/staff/<n>` 加必填 `agent` 和 `effort`（可为 `null`，`null` 即删掉这一行）。换 agent 后按新 agent 校验：codex 发现不了的 skill 拒绝（与 `crew run` 同一条）、适配层参数与 effort 冲突照上；`role` 仍只能手改。
- **迁移**：已有员工 `args` 里的 `--thinking` / `--effort` 合并后会被 lint 报、run 拒绝，由人手改成 `effort = "…"`（crew 不自动迁移数据）。

验收：`agent::tests::effort_maps_to_each_agent_flag`（三家完整 argv + 五档）、`agent::tests::effort_conflict_only_for_pi_model_suffix`、`agent::tests::effort_args_hint_points_to_effort_field`、`agent::tests::forbidden_args_match_exact_and_equals_forms`、`staff::profile::tests::effort_accepts_five_levels_only`、`manage::tests::edit_profile_changes_agent_and_effort`、`manage::tests::edit_profile_rejects_effort_conflicts`、`cli_lint::reports_effort_args_and_model_suffix_conflict`、`cli_run::effort_args_refused_no_hc_call`、`cli_run::effort_conflict_refused_no_hc_call`、`cli_run::effort_reaches_dry_run_argv`、`cli_hire::effort_written_and_shown`、`cli_staff::detail_reports_memory`（键集合含 `effort`）、`serve_write::profile_edit_changes_agent_and_effort`、`serve_write::profile_edit_effort_conflicts_refused`、`serve_write::hire_with_effort_listed_by_cli`。

### 4.26 WK：工作区（标签页 + 分屏）与网页新开 shell

依据：DESIGN 第 28、29 条（用户 2026-11-30 逐条拍板，原话见 DESIGN）；方案对比与可行性分析在 `crew-rs-work/reports/2026-11-30-architect-term-workspace.md`（仓库外）。本节是现行契约；前提是左栏占满高度的 FS（`feat/full-height-sidebar`），前端各期为 WK1–WK5，后端为 WB1–WB3。本节写的验收测试名都是**尚未实现**的短名（只写函数名，不写 `模块::tests::` 前缀，`arch_tests::plan_test_names_exist_in_code` 不查）；实现时改成 `模块::tests::名字` 或 `tests/文件.rs::名字` 的完整写法，让检查生效。

#### 界面与行为

- **外框（前提 FS，用户 2026-11-30）**：左栏占满窗口整个高度（像 herdr），crew 标识与折叠按钮 `#aside-toggle` 在左栏顶部；顶栏只在主区上方。这一步由 senior-fe 在 `feat/full-height-sidebar` 先做、先合并（见「里程碑」的 FS 行），它的结构、样式与左栏折叠后展开按钮的位置以那个分支为准；本节只依赖两点：顶栏只覆盖主区，左栏顶部放标识和折叠按钮。收起前（左栏顶部的 `.aside-head`）与收起后（顶栏的 `.tb-left`）是同一个 `#aside-toggle`，两处坐标必须逐像素一致：左端都按 12px（顶栏自己 8px，`.tb-left` 补 4px；用户 2026-12-08 报告「展开和收起后按钮位置有偏差」，验收测 `getBoundingClientRect` 差 0px，深色 / 浅色都测）。
- **主区上方一行顶栏**：`[标签…] [+] ……… [＋ 招聘]`——标签栏并进这一行，行宽只是主区的宽度。员工搜索框 `#search` 移到左栏**底部**（用户 2026-11-30 对话框；id 不变，`/` 照旧聚焦它），把顶栏的宽度留给标签；设置、协作图、lint、帮助四个图标也在左栏底部（视觉稿 2026-12-01，见下面「视觉稿」一条），左栏收起时跟着收起，顶栏只剩展开按钮、标签、招聘（用户 2026-12-01：收起后连 `crew` 标识也不留，标识只在左栏顶部的 `.aside-head`）。
- **视觉稿**（2026-12-01，界面设计师出稿、用户拍板）：顶栏与左栏顶部同高 40px（原 48px），标签 26px 贴顶栏下沿（2026-12-09 起 32px，见下一条「内嵌标签」）；标签左端是种类图标（员工实例终端用 `Bot`、网页新开的 shell 与其它终端用 `SquareTerminal`，员工页 / 协作图 / 设置各一个 lucide 图标；不用颜色区分种类。员工实例的判定是 `shell/agents.ts::agentAddresses`，只认 `/api/instances` 的 `terminals` 里带 `agent` / `staff` 的地址，Commander 与网页 shell 里前台 `crew run` 的都在内；实例数据没到时先画 `SquareTerminal`，数据到了再换。唯一例外是「启动中」（§4.8，用户 2026-12-09）：`App.tsx` 的 `startingTerminal` 说这一页是刚启动、hc 还没认出的实例时，左端换成同一个 `StatusGlyph` 的「…」、提示写 Starting，hc 报出状态后回到种类图标。2026-12-08 用户报告「agent tab 里面显示是 cli 的图标 icon 而不是机器人图标」。验收：`web/src/shell/agents.test.ts::agent terminals are the ones carrying an agent or staff label`、`web/src/shell/agents.test.ts::a web shell running a staff member in the foreground counts as an agent terminal`、`web/src/shell/agents.test.ts::no instance data yet leaves every terminal as a plain terminal`），右端一个槽位——常规是 `×`，有未保存修改时是强调色圆点，悬停 / 选中让位给 `×`；选中用 `--panel2` 底 + 下沿 2px 强调边（与左栏行、格子标题栏同一套，`--rail`；2026-12-09 被下一条「内嵌标签」取代）；`+` 在滚动区之外，标签宽按名字在 `--tab-min`–`--tab-max` 之间、不压缩（`flex: 0 0 auto`），总宽超出标签条就横向滚动、两端 `mask` 渐隐。尺寸 2026-12-10 放宽（用户「tab 的固定的宽度太少了」）：`--tab-min` 88 → 120px、`--tab-max` 200 → 240px，并删掉 `.sheet-tab-name` 自己写死的 `max-width: 132px`（原来标签再宽名字也在 132px 处省略，这才是觉得「宽度太少」的原因）；取值参照 VS Code 的 `TAB_WIDTH = { compact: 38, shrink: 80, fit: 120 }`（fit 模式最小 120px，与之对齐）与 Obsidian 社区常用的 130–200px，上限比 Obsidian 宽一档，让 40 字上限的长名字多显示一截；名字占满标签内可用宽度（字形 12px + 间距 6px + 右端槽位 20px + 左右内边距 10px），重命名输入框同样跟着标签宽（`max-width: none`，输入框默认宽度把标签撑到 `--tab-max`）。左栏底部是 30px 搜索框（聚焦换强调色边框）+ 26px 图标行，lint 槽位三态同宽（警告图标 + n / 勾图标 / 警告图标 + `?`，图标是 lucide，2026-12-07）。只新增布局令牌（`--topbar-h`、`--tab-h`、`--tab-min`、`--tab-max`、`--tab-slot`、`--rail`、`--icon`），没有一个新颜色；稿子与令牌在 `/home/p3g4s/crew-rs-runs/wk3-visual/`。
- **内嵌标签**（用户 2026-12-09「顶部的 tab 要改成像 obsidian 那样内嵌进去的，且 smooth」；参照 Obsidian 的 `.workspace-tab-header` 与公开的 `--tab-curve` / `--tab-radius` / `--tab-divider-color` 变量，参照截图与做法比较在 `~/.crew/reports/obsidian-tabs.md`）：选中标签和下面紧挨着的内容同一个底色 `--tab-on`（分屏页 = 格子标题栏的 `--panel`——所有格子标题栏同色，见下面「面板标题栏」；整页标签页 = 页面的 `--bg`，由 `.sheet-tabs[data-page]` 切换），顶部 6px 圆角，底部两侧 6px 反向圆角（`.sheet-tab::after` 两块 radial-gradient）盖住顶栏下边线——下边线仍是 `header` 的 `border-bottom`（内容区 39px，与 `.aside-head` 一致，`#aside-toggle` 收起前后逐像素不动），标签条 `margin-bottom: -1px` 伸进这条线，选中标签与两只脚盖在线上；`.aside-head` 的高度与下边线位置不变、底色随 `--chrome`；没有强调色下沿（`.sheet-tab.on::after` 不再是 2px 强调线）；选中标签不再加粗（加粗会改宽度、把后面的标签挤动）。顶栏底色照 Obsidian（用户 2026-12-09 #411）：顶栏与 `.aside-head` 用比下面内容（标题栏 `--panel`、整页 `--bg`）都深一档的 `--chrome`，两栏共用一条下边线 `--chrome-line`；选中标签取内容色并带 1px 描边 `--tab-edge`（上、左、右三边由选中标签的 `::before` 画，反向圆角的弧线由 `::after` 的 radial-gradient 接到顶栏下边线）。浅色：`--chrome` = `color-mix(panel2 55%, line2)`、线与描边 `--line2`；暗色：`--chrome` = `color-mix(bg 55%, #000)`、线与描边 `--line`（暗色的整页 `--bg` 已是最深的主题色，标签栏只能再暗一档）。固定组分界与拖放落点线画在标签的竖线那层 background 上（不用 inset 阴影，阴影会顺着顶部圆角弯）。其余标签透明，悬停时浮出内缩圆角底（`::before`），标签之间 1px × 14px 竖线，选中 / 悬停标签两侧的竖线隐藏。标签高 32px；`+` 不跟标签走，按下一条「顶栏一行的对齐」在顶栏里居中。动画：选中态（底色、文字、描边、反向圆角）不过渡，和内容区同一帧换（同 VS Code / Obsidian；用户 2026-12-10「切换 tab 时旧 tab 闪一下」：描边与悬停底共用 `::before`，过渡时旧标签先闪出一块悬停底再淡掉，新标签头几帧没有描边），只有未选中标签的悬停底（`::before` 的 background-color）120ms 淡入淡出，选中的 `::before` 底色与它静止时相同、并且 `transition: none`，换选中不触发它（验收：`web/src/arch.test.ts::switching tabs changes the selected tab in one frame, only the hover background fades`）；新开、关闭、拖动 / 右键 / `Alt+←/→` 换位置、改名换宽度之后，各标签从旧位置滑到新位置（FLIP，Web Animations，180ms），新标签从下面浮上来淡入，标签条宽度跟着补间、滚动区外的 `+` 不跳；补间中重渲染不改终点时原样接着跑、不从头再来（`continuesStrip`），溢出量算（`data-over` / `data-shift`）与「当前标签滚进视野」等补间结束再做（`whenStripSettles`，半路宽度会被当成溢出）；滚进视野用平滑滚动；拖左栏、缩窗口不起动画；页面刚打开、实例与员工数据到之前只记位置不动画（名字从地址换成正式叫法那次换宽，`SheetBar` 的 `motion`）；`prefers-reduced-motion: reduce` 时一个都不起。实现 `web/src/workspace/view/tabMotion.ts`（不写 `style` 属性，CSP 不放宽）。验收：`web/src/workspace/view/tabMotion.test.ts::closing a tab slides the tabs after it from their old places and shrinks the strip`、`web/src/workspace/view/tabMotion.test.ts::reordering slides both swapped tabs by their offsets`、`web/src/workspace/view/tabMotion.test.ts::the first snapshot plans no motion, so tabs do not all float in on page load`、`web/src/workspace/view/tabMotion.test.ts::a strip that only got wider or narrower because the window or sidebar changed snaps without motion`、`web/src/workspace/view/tabMotion.test.ts::a re-render that keeps the strip's target width carries the running animation on instead of restarting it`；mock 下逐帧截图（暂停 `document.getAnimations()` 后按 0/40/80/120/180ms 取帧），以及不暂停、逐 `requestAnimationFrame` 采样 `data-over` / `data-shift` / `scrollLeft` / 标签条宽度，新开标签全程不出现假溢出。
- **顶栏一行的对齐**（crew-rs#440，用户 2026-12-10「让『+』按钮对齐另外两个，而不是让其他两个对齐他」「记住左右侧边栏的按钮都要在这个中线上，包括 logo 也是」）：顶栏这一行分三段——左栏顶部 `.aside-head`、主区顶栏 `header`、右栏顶部 `.rail-head`，三段同高 40px、同一条 1px 下边线。段里的东西都在各自那一段的内容区（39px）里垂直居中，中线是同一条（离顶 19.5px）：左栏的 `#aside-toggle`、crew logo 与字标（`.brand`），主区的 `+`（`#new-tab`）、收起左栏后的 `#aside-toggle`（`.tb-left`）、收起右栏后的 `#rail-toggle`（`.tb-right`），右栏的标题（`.rail-title`）、`#rail-branch`、`#rail-toggle`；桌面 app 的窗口按钮从段顶铺到下边线，中线也在这里。唯一贴底的是内嵌标签本身（上一条，`.sheet-tabs` 往下伸 1px 盖住下边线），其他东西不跟标签的中线（离顶 24px）走：#435 第一版把按钮行压到标签中线，所有按钮一起贴着下边线，被用户否掉。段和按钮行不加上下内边距，单个元素不加上下外边距、不改 `align-self`，不用 `transform` / `position` 挪位置。**口径是看到的字形**（Commander 2026-12-10 定，crew-rs#440 评审）：每样东西的墨迹中线（实际画出来的像素的上下边的中点）与按钮图标的墨迹中线比——全大写的右栏标题看大写字高，小写的「crew」字标看 x-height，图标与 logo 看 svg 的墨迹；容差以 DPR 1（Windows 100% 缩放，用户的实际环境）为准 ≤ 0.5px，DPR 2 ≤ 1px。盒子居中不等于字形居中：标题的大写字形比行盒中线高约 1.5px（DPR 1，英文；中文「改动」高 0.5px），所以 `.rail-head .rail-title` 加 2px 上内边距、字形下移 1px，两种语言都在容差内（英文 −0.5、中文 +0.5）。检查分两层：`web/src/arch.test.ts::everything on the topbar row is vertically centred in it, on one midline` 按 CSS 一层层算出上面每样东西的盒子离段上下边的距离（logo 用 `<svg height>`，其余没写高度的按两种高度各算一遍；中线差 > 0.5px 或上下留白差 > 1px 就红；反例覆盖「+」贴标签、整行贴底、只有 logo / 标题 / `.brand` 偏了），只防 #435 那类改 CSS 盒子的回归，看不见后代选择器覆盖、`transform`、`position` 与字形；字形以浏览器实测为准：verify-crew `references/features/workspace.md`「ws-topbar-align」用 `references/topbar-ink/` 的脚本截图找墨迹，超出容差退出 1。Windows 上的字体（Segoe UI 等）度量不同，正式 app 要按同一步骤在真机上复测。
- **标签页两类**：
  - 分屏标签页：一棵分屏树，叶子是**面板**，面板内容是终端或协作图。向右 / 向下任意嵌套拆分；分隔条可拖，双击回到对半；面板最小 20 列 × 5 行（与 §4.23 第 3 条的下限一致）。
  - 整页标签页：员工页（每个员工一个，交互模型 v2 O2）、设置（一个），不分屏、没有面板标题栏（标签本身就是标题）。
- **内容唯一**：内容键 `term:<地址>`、`flow`、`staff:<名字>`、`settings` 在整个工作区里各最多一个。打开已存在的内容 = 切到它所在的标签页并聚焦那一格，不新建；不存在 = 新开标签页（交互模型 v2 O1，不替换）。
- **面板标题栏**（每个分屏面板都有）：名字（DESIGN 第 24 条：title 为主名、实例名区分，地址不显示（用户 2026-12-09）；shell 显示 shell 名）· cwd（`/api/instances` 的 `cwd`）· 状态图标（同左栏 `statusIconFor`，含「启动中」；自己不在工作、下级在工作时是「等待中」，`iconsWithReports`，§4.8）· 「向右分屏」「向下分屏」· 关闭按钮。整页标签页（员工页、设置）没有标题栏，标签就是标题（用户 2026-11-30 对话框确认）。分屏按钮在新面板里新开一个 shell，起点目录是本面板终端的 cwd（协作图面板用项目根）。标题栏右键：向右 / 向下分屏打开协作图、移到新标签页、关闭面板、退出（终端面板，同 §4.23 第 16 项）。**聚焦格**（用户 2026-12-02）：不画整条强调色线（原来的 `inset 0 2px 0 var(--accent)` 已删），靠标题文字——聚焦格的名字更亮、加粗（`.pane-title.focused .pane-name`），非聚焦格的名字淡（`.pane-name { color: var(--faint) }`）；所有格子的标题栏同一个底色 `--panel`（用户 2026-12-09 #411 选方案 (a)，取代 12-02 的「聚焦格 `background: var(--panel2)`」：顶部的选中标签要和它正下方那格接成一块，而那格不一定是聚焦格）；选中哪个标签页由标签自己表示（2026-12-09 起是「内嵌标签」，不再是下沿 2px 强调线），那是「选中哪个标签页」不是「哪一格在收键盘」。
- **在看与已读**（§4.8「完成 / 空闲」、§4.23 第 18 项；herdr-app `docs/labels.md`：人真的在看才算，被别的格子盖住、停放的不算，一屏没人看的屏幕不该清掉所有人的「完成」）：
  - 判定是纯函数 `web/src/seen.ts` 的 `lookingAt(ctx)`：窗口可见且在前台（`document.visibilityState === "visible"` 且 `document.hasFocus()`）时，当前标签页里每个终端格的地址；窗口不在前台时为空。分屏树的格子互不重叠，所以「被盖住」只有一种：所在标签页不是当前标签页（停放，`PaneHost.visible === false`）。铺满的协作图（`flow/fullscreen.ts`）盖住整页，这时谁都不算在看；弹层（招聘、帮助等）不算盖住。左栏的行、协作图的节点不算「在看」：看的是那个终端。
  - `seenWrites(looking, terminals, looked, written)`（同文件，纯函数）决定这一刻要写哪些：只看有 `status` 的终端（agent）；每个在看的地址记 `looked[地址] = turn`，离开屏幕就删，同一轮在屏幕上只处理一次（别的客户端「标为未读」后不会被一块没人看的屏幕立刻改回去）；`max(seen_turn, written[地址]) >= turn` 不写；其余发 §4.23 第 18 项。
  - 何时算：`/api/instances` 每次轮询的结果到达、当前标签页或格子变了、窗口 `focus` / `blur` / `visibilitychange`。发出去时在本页记 `written[地址] = turn`，显示立刻按它算（不等下一次轮询，同 herdr-app 的 `written_seen`）；写失败删掉这一项的 `written` 与 `looked`，下次再试；轮询回来的 `seen_turn >= written` 或地址不在了就删。`written` 表在 `web/src/seenStore.ts` 一份（只有 `shell/useSeen.ts` 写），左栏、面板标题栏、协作图共用。
  - 验收（`make web-test`）：`web/src/seen.test.ts::shownStatus shows done until the turn is seen, then idle`、`web/src/seen.test.ts::shownStatus keeps working, blocked and error whatever the seen turn`、`web/src/seen.test.ts::shownStatus without a seen label keeps hc's word; a missing label is not 0`、`web/src/seen.test.ts::lookingAt is every terminal in the current tab while the window is in front`、`web/src/seen.test.ts::lookingAt is empty when the window is hidden, in the background or has no tab`、`web/src/seen.test.ts::seenWrites writes once per turn for agents on screen, also when the label is missing`、`web/src/seen.test.ts::seenWrites never writes a turn that is already seen and writes again after the next turn`、`web/src/seen.test.ts::settleWritten drops what the poll brought back and terminals that are gone`、`web/src/flow/model.test.ts::seen_done_node_drawn_idle_like_the_sidebar`；web-mock 演示截图见实现报告。
  - 新起的终端打 `herdr.seen=0`（herdr 约定「客户端起的终端」）：`crew dispatch` / `crew run` / `crew revive` 与网页 shell 在 `hc run` 时一并打（以后可加，要改 `src/launch/`、`src/shell.rs`；2026-12-09 未做）。不打也不变差：这些终端在第一次被看之前照 hc 原值显示，被看一次就写上 label、加入约定。
- **两种格子、两种关闭**（用户 2026-11-30 对话框：网页新开的 shell 关掉它所在格子时一起结束）：
  - **shell 格**：内容是 `crew.shell=1` 的终端（按 `/api/instances` 的 `shells` 判断，不管是哪次打开的），并且**此刻没在前台跑员工**。网页 shell 里前台 `crew run` 期间，终端带着员工 label、在 `/api/instances` 的 `terminals` 里，左栏画成员工行（Shell 组里不再列），这时它是查看格：关这一个格子只断开，标题栏是「×」与「终端继续运行」；agent 退出、label 摘掉后回到 shell 格（用户 2026-12-03）。判定只有一处：`shell/shells.ts::shellsEndingOnClose`（`shells` 减去 `onDutyAddresses(terminals)`），左栏 `shellRows` 用同一个在岗集合。验收：`shells.test.ts::the sidebar and the close rule use the same on-duty set`。右键「退出」不变：它 `hc kill` 整个终端，员工和 shell 一起结束（2026-12-03 用户定：维持结束整个终端，不做「只结束 agent、shell 回到提示符」）。关闭 = 结束这个 shell：面板立刻移除，后台走 `POST /api/terminals/<地址>/kill`（§4.23 第 16 项，WB1 已放行 shell）。
  - **查看格**：员工实例、组头上级、其它终端、协作图。关闭 = 只断开查看（WS 关闭），终端照常运行、左栏照常列出；要结束只有右键「退出」。
  - **含员工的标签页**（用户 2026-12-04，取代「关标签页时其中的 shell 一起结束」）：标签页里至少有一个**员工格**（查看格里是在岗员工实例，包括网页 shell 里前台 `crew run` 的那种）时，关闭这个标签页**一个 shell 都不结束**——只断开，shell 继续运行、留在左栏「Shell」组里，可以再打开。没有员工的标签页照旧结束其中的 shell。员工格的判定是 `shell/shells.ts::sheetHasStaff`，与左栏用同一个在岗集合（`onDutyAddresses(terminals)`），不另写一套。这条对标签上的 ×、Ctrl+Shift+W、右键「关闭 / 关闭其他 / 关闭全部」一致生效，逐个标签页判断；单独关闭某个 shell 格不受影响，仍然结束它。验收：`shells.test.ts::a tab with a staff member keeps every shell in it on close`、`shells.test.ts::closing all tabs decides per tab whether its shells end`。
  - **看得出区别**：shell 格的标题栏名字前有「shell」标签（`.pane-kind`），关闭按钮是「结束」图标（电源符号），悬浮提示与 `aria-label` 为「关闭并结束这个 shell」；查看格的关闭按钮是「×」，提示「关闭（终端继续运行）」。按钮带 `data-closes="end"` / `"detach"` 给验证用。Ctrl+Shift+W 关闭聚焦格子所在的整个标签页（不再跟随格子类型），帮助弹层写这一条。
  - **确认**：都不确认（交互模型 v2 C2、C3，2026-12-01 取代「关含 shell 的标签页先确认」）：关一个 shell 格（按钮、右键）不确认，与右键「退出」一致（用户 2026-11-30 12:34）；关标签页（×、Ctrl+Shift+W、右键）同样直接关。
  - 只有「关闭」才结束 shell：把格子移到别的标签页、停放，都不结束（v2 起单击不再替换格子内容）。shell 自己退出时格子已经被移除（交互模型 v2 X1），不会再调 kill。
- **左栏**：点实例行或组头 = 已开着就切过去并聚焦那一格，否则新开一个标签页（交互模型 v2 O1，取代「在聚焦面板里替换」）。组头就是根节点（`tree.map(groupHeader)` 只画最上层）：显示「title · 目录名」（用户 2026-12-02，2026-12-02 更正：只取 cwd 的最后一段，不显示整条路径、也不用 `~` 缩写——`/home/u/pcxx/ezjoin-platform` → 「项目经理 · ezjoin-platform」，家目录 `/home/p3g4s` → `p3g4s`，根 `/` → `/`；左栏组头和员工行一样一行显示、放不下时右端渐变淡出、不用省略号（用户 2026-12-08，撤回同日 #380 的「整段折行」；同日在岗树里所有文字统一按这条走，见 §4.8），所以组头的目录不再在文字层面中间省略、显示完整的最后一段（`naming.ts::dirName` / `rootLabel` 的 `elide` 参数，左栏传 `false`；协作图节点仍按 40 列中间省略），组头自己的 `crew.doing` 放在名字下面单独一行、不折行（放不下同样淡出）；组头右侧不显示子员工数量，折叠后的 `+N` 也去掉了（用户 2026-12-08）），目录由 `shell/useRootDirs.ts` 每 30 秒读一次 `/api/terminals/<地址>/cwd`（`/api/instances` 的上级只有 `where`、没有 `cwd`），还没读到时只显示 title；根节点下面的员工行格式不变。协作图的根节点用同一个 `naming.ts::rootLabel`。右键实例行 / 组头 / Shell 行多四项：新标签页打开、向右分屏打开、向下分屏打开、重命名（双击名字也进编辑，§4.23 第 17 项）。在岗树下新增「Shell」一组，列出 `crew.shell=1` 的终端（名字 · cwd），点击、右键同实例行。已在工作区开着的行带「已打开」标记。点员工行 = 打开 / 切到这个员工的标签页（O2）；左栏的 `j` / `k` 键盘导航已删除（O3，2026-12-03）；员工行仍可用 Tab 聚焦，行拿到焦点时 `Enter` / 空格等于点一下（WCAG 2.1.1，与在岗实例行一致，`StaffList` 行自己的 `onKeyDown`），不经应用层快捷键。**选中框跟随焦点**（用户 2026-12-02：「当我点实例或者 shell 的时候却没有被圈住。这个圈也不会在 tab/pane 更换 focus」）：左栏圈的那一行由工作区当前聚焦的格子决定——员工页圈员工行，终端（实例、组头、网页 shell）圈那个地址的行，协作图与设置没有对应的行就不圈；切标签、切分屏格子、关掉聚焦格后焦点转移都跟着变，行藏在折叠起来的组里时先把父项展开再 `scrollIntoView({block:"nearest"})` 滚进视野（用户手动收起后不再抢回来）。规则照 VS Code 资源管理器的 `explorer.autoReveal`（默认开：打开编辑器时在资源管理器里选中对应文件并滚进视野）。判断在 `web/src/shell/focusRow.ts`（纯函数 `sidebarRows` / `termPlace` / `focusRow` / `addressSelector` / `rowSelector` / `revealKeys`，`focusRow.test.ts` 测）。
- **左栏滚动条出现时行内元素不位移，行高亮铺满到右沿**（用户 2026-12-09 两次报告：「当侧边栏的 scroll 出现的时候，scroll 的宽度会把旁边的元素挤到左边一点点，导致 layout break」；随后「左侧侧边栏的 focus 没有完全延伸到侧边栏的右侧，这个问题可能是因为 scroll bar 的 width 造成的」）：`.aside-body` 藏掉原生滚动条（`scrollbar-width: none` + `::-webkit-scrollbar { display: none }`，不占宽度），由 `web/src/widgets/OverlayScrollbar.tsx` 在右沿画一条 10px 的覆盖式细条（6px 滑块，形状与颜色沿用全局细滚动条与 `--scroll-thumb`；强制配色下用 `CanvasText` / `Highlight`），几何是 `widgets/overlayScroll.ts` 的纯函数。细条是 `.aside-body` 的最后一个子元素，挂在零高度的 `position: sticky; bottom: 0` 锚点上：放在滚动容器里，滚轮 / 触控板停在细条上也照常滚（放在容器外时滚不动，评审 2026-12-09 P1-1）。细条只接「拖滑块」和「点轨道翻一页（视口的 87.5%）」，滚轮、触控板、键盘滚动都是容器原生的；细条 `aria-hidden`；尺寸写成 CSS 变量（CSSOM，不违反 CSP）；**自动隐藏**（用户 2026-12-09：「左侧栏的 scroll bar，要求要自动隐藏」，照 macOS / VS Code 的覆盖式滚动条）：平时 `opacity: 0` 且 `pointer-events: none`（不挡行、点不到）；滚动（滚轮、触控板、键盘、`scrollIntoView`、拖滑块都会让容器派发 `scroll`）、指针在左栏里（`pointerenter` / `pointerleave` 挂在整条 `aside` 上，顶栏底栏也算）、拖滑块时露出，停下约 1 s 后按 200 ms 淡出；内容放得下时 `data-state="hidden"` 整条 `display: none`，永远不出现；reduced-motion 时过渡取消、直接显示 / 隐藏；强制配色下照样按 `data-shown` 露出。出现状态与计时是 `widgets/overlayScroll.ts` 的纯函数（`REVEAL_HOLD_MS`、`REVEAL_IDLE`、`revealOnScroll` / `revealOnHover` / `revealOnDrag`、`revealShown`、`revealHideDelay`），组件只写 `data-shown` 并排一个 `setTimeout`，不逐帧计时、不让左栏重渲染；拖行排序（HTML5 拖放）期间细条不接指针（`data-dnd`，dragend / drop / 之后第一次 pointerover 清掉）；指针停在细条上时下面那一行没有悬停底色，与原生滚动条相同。取代第一次报告时的 `scrollbar-gutter: stable`（#403）：常驻槽在滚动视口外，行的悬停 / 选中底色、焦点框、拖放落点线都画不进去，右端止于槽前 10px，就是第二次报告的现象。没选的路：WebView2 启动参数 `--enable-features=OverlayScrollbar`（改 `desktop/`、全局生效、只管 Windows）；高亮层画在滚动容器外按行位置同步（选中、悬停、焦点、两种落点线各要一套同步，比一条细条复杂）；Radix `ScrollArea`（新依赖，且 Viewport 渲染内联 `<style>`，严格 CSP 下被拦）。验证：`widgets/overlayScroll.test.ts`（滑块长度 / 位置、拖动换算、翻页）；行为用浏览器探针（vite mock，左栏 280px，视口高 1100 与 380，深浅色）逐条判定：① 两种高度下 `.aside-body` 的 `offsetWidth − clientWidth` 为 0，行右沿等于侧栏右沿，行尾状态图标离右沿的距离相同；② 内容放得下时 `.ovsb` 为 `data-state="hidden"`，溢出时为 `visible`；③ 滚轮停在细条轨道上、停在滑块上，`scrollTop` 都会变；④ 拖滑块与点轨道后 `scrollTop` 变、`document.activeElement` 不变；⑤ 拖行期间细条位置的 `elementFromPoint` 是行（不是 `.ovsb*`），拖完后恢复；⑥ 强制配色下滑块背景与侧栏背景不同；⑦ 自动隐藏：刚打开时 `.ovsb` 没有 `data-shown`、计算样式 `opacity: 0`、`pointer-events: none`；滚一下后出现（`opacity: 1`），停 1 s 内还在、超过 1 s 淡出；指针移入左栏立即出现，移出后按 200 ms 淡出（离开时距上次滚动还不到 1 s 的，按滚动计时继续显示）；按住滑块期间一直显示，松开后按「刚滚过」算、1 s 淡出；内容放得下时 `display: none`；⑧ 用 `elementFromPoint` 在细条位置（藏着时）拿到的是行，不是 `.ovsb`。出现状态与计时由 `web/src/widgets/overlayScroll.test.ts::the bar stays hidden until something reveals it`、`web/src/widgets/overlayScroll.test.ts::a fresh scroll extends the reveal`、`web/src/widgets/overlayScroll.test.ts::hover and dragging pin the bar open, and leaving fades it after the hold`、`web/src/widgets/overlayScroll.test.ts::the hide delay only schedules while the hold is running`、`web/src/widgets/overlayScroll.test.ts::a custom hold changes both the reveal window and the delay` 覆盖。主区 `main` 的同类位移本次未改（终端格不该被细条遮住）；设置页、选择终端对话框里的滚动容器同理未处理。
- **全局只圈一行**（用户 2026-12-02：「focus同一时间只能有一个，不要出现同时勾选员工实例和员工档案，也不要出现同时勾选shell和员工实例。如果员工实例来自shell，则把focus放到员工实例」）：同一地址同时出现在几节里时按 `termPlace` 的 `instance > group > shell` 只圈一行（员工实例来自 shell 时圈实例行，不圈那一栏的 shell / 组头，除非它自己就是被聚焦的那个终端）；员工行的 `.sel` 与终端行的 `.sel` 由内容种类二选一。
- **焦点进内容**（用户 2026-12-02：「换focus的时候，橙色的focus圈还是在员工档案上面」）：照 VS Code，打开内容后 DOM 焦点进入内容区，左栏只保留选中样式、没有 `:focus-visible` 的圈。终端格聚焦 xterm 的输入框（`.pane[data-focused="true"] .xterm-helper-textarea`），整页（员工页 / 设置 / 协作图）聚焦 `#main`（`tabIndex={-1}`、`#main:focus{outline:none}`）；点左栏行、键盘切标签 / 切格子、点主区域里接不了焦点的位置（面板标题栏）都把焦点从左栏移走。用户点名新开的内容是例外（复审第 2 轮 P2，2026-12-03）：`Ctrl+Shift+T`、「+」、分屏新开的 shell 自己拿焦点，哪怕快捷键是在左栏行上按的——它和「切到已有内容」不是一回事，照 VS Code 新终端拿到焦点；标记是 `App.tsx` 的 `freshContent`（记内容键，只对这一次更换生效），判断是 `sidebarFocusAfterChange` 的 `openedContent` 分支。**换到已有内容时，只有指针触发的更换才把焦点送进内容**（复审 2-2）：键盘（`Ctrl+Tab`）换内容时焦点留在左栏跟随焦点的那一行上，Tab 还能继续走——送进 xterm 的话 `Tab` 会作为 0x09 发给程序，只用键盘的人出不来（WCAG 2.1.2）。**焦点原本不在左栏的行上时一概不动**（复审 2-1）：终端退出、hash 变化这类非用户操作引起的更换，不能把正在搜索框 / 按钮上打字的焦点抢走。判断是纯函数 `shell/focusRow.ts::sidebarFocusAfterChange`，行选择器 `rowSelector` 带 `place`（同一地址只命中被圈住的那一节）；「这次是键盘还是指针」存在 `keys/inputModality.ts`，指针由 `keys/useInputModality.ts` 记，键盘由 `keys/useKeyDispatch.ts` 的捕获处理记（`Ctrl+Tab` 这类应用快捷键在它那里就 `stopPropagation` 了，挂在别处的 keydown 监听收不到，复审 2-4）。终端的自聚焦也要让一步（复审 2-2 实测）：标签页卸下再挂上会新建会话，WS 接上时才按「工作区要它聚焦」抢一次焦点，比 `App` 的 effect 晚，所以 `TermSessions.takeFocus` 在输入框正在用、或焦点在左栏行上（`#aside .row`）时不抢——否则键盘换到终端标签后焦点又被送进 xterm，`Tab` 照样出不来。判定是纯函数 `term/session/focusPolicy.ts::mayTakeFocus`（`focusPolicy.test.ts`）。
- **「+」与 Ctrl+Shift+T**：新建一个分屏标签页，里面是一个新 shell（起点目录 = 聚焦终端的 cwd，没有时省略、由服务端用项目根），新 shell 自己拿焦点（`openedContent`，见上条；键盘在左栏行上按也一样）。
- **关闭**：查看格只断开、shell 格一起结束（见上条）；标签页里有员工格时不结束里面的 shell（见上条）。都不确认。关闭员工标签页前走未保存检查。
- **标签栏右键**（用户 2026-12-02）：标签右键菜单加「关闭」「关闭其他」「关闭全部」（菜单顺序：关闭三项、固定 / 取消固定、重命名、左移 / 右移）（`sheetsToClose(ws, "close"|"close-others"|"close-all", id)`，只有一个标签页时「关闭其他」置灰）。语义与单个关闭完全一致：逐个标签页照「关闭只断开、shell 例外」走，不确认；「关闭其他」「关闭全部」跳过未保存的员工页（`paneCanClose`），留着那一页；含网页 shell 的标签页按上条：有员工格时只断开，没有时照旧结束其中的 shell（逐个标签页判断）。句柄：菜单项 `#ctx-menu [data-id="close-tab"|"close-other-tabs"|"close-all-tabs"|"rename-tab"]`。
- **标签固定**（用户 2026-12-02「再给 tab 加个 pin 的功能」，照 VS Code 的固定标签，默认 `pinnedTabSizing: normal`，出处 <https://github.com/microsoft/vscode/blob/main/src/vs/workbench/browser/parts/editor/editorTabsControl.ts> 与设置项 `workbench.editor.pinnedTabSizing`）：右键标签「固定 / 取消固定」（`#ctx-menu [data-id="pin-tab"|"unpin-tab"]`）；固定页排到标签栏最左一组、组内可以拖动或右键重排，非固定页拖不到固定组前面（`sheets.ts::setPinned`、`canMoveSheet`，`moveSheet` 对越界拖动返回原对象）；固定页宽度不变，右端槽位换成图钉（`web/src/workspace/view/PinGlyph.tsx`，点它 = 取消固定）而不是 ×；「关闭其他」「关闭全部」跳过固定页，标签上的 × 与 `Ctrl+Shift+W` 对固定页不生效（`canCloseSheet`，要先取消固定），含网页 shell 的固定页同样受保护；固定状态存在布局 cookie 的 `p` 键（只在固定时写，旧 cookie 没有该键 → 没固定）。
- **预览标签**（用户 2026-12-02 原话：「把tab做成像vscode那样的，如果没有的编辑 (员工档案)，如果没有键盘input (员工实例)，那么就弄成斜体预览。然后下一次在开新tab的之前，如果有active的预览，则换掉这个预览的位置而不是新开tab」；照 VS Code 的 `workbench.editor.enablePreview`，出处 <https://github.com/microsoft/vscode/blob/main/src/vs/workbench/contrib/files/browser/editors/fileEditorInput.ts> 与设置项 `workbench.editor.enablePreview`）：单击左栏行、协作图节点、地址栏 hash 打开的员工页 / 终端实例先当预览（标签名斜体，`data-preview="1"`）；再打开别的内容时，有预览标签就换掉它的内容（同一个标签页位置、`sheets.ts::open` 先查内容键、再查 `previewSheet`），没有预览才新开；全局最多一个预览（cookie 恢复时多出来的第二个按常驻）。转常驻的时机：员工页有任何编辑（档案 / 记忆 / 高级设置里输入或改动，`PageSheet` 的 `onInput` / `onChange`）、**用户真的按了键 / 粘贴 / 输入法上屏**（`TermSessions.onTyped`，纯快捷键与 `Ctrl+\` 不算）、协作图与设置被点一下（`panes` 的 `onPointerDown`）、双击标签、固定、重命名、拖动重排、在分屏里拆格（模型里这些动作都走 `commitPreview` / `preview: false`）。xterm 的 `onData` 也带它替终端程序回的话（DA、`ESC[6n` 的光标位置、OSC 10/11 颜色、DECSET 1004 的焦点报告 `ESC[I` / `ESC[O`、DECRQM），真实 agent 一接上就查终端，这些应答不算键盘输入：`term/userInput.ts::InputWindow` 只认用户动作开的那段窗口里发出的数据（按键走 `attachCustomKeyEventHandler` 的 keydown / keypress，粘贴与 `input` / `compositionend` 在 `term.element` 捕获阶段；窗口长度按事件类型定，见 `gestureSpan`）。看字节分不出来：用户按方向键发的也是 `ESC[` 开头的序列。窗口长度两种：按键、粘贴是同步发数据，`queueMicrotask` 关；输入法上屏（`compositionend`）与输入法开着时打的标点（keydown 的 `keyCode === 229`）xterm 在 `setTimeout(0)` 里才发（`CompositionHelper._finalizeComposition` / `_handleAnyTextareaChanges`，定时器排在我们之后注册），窗口要等两轮宏任务；大写字母（Shift+字母、CapsLock）xterm 6 从 `keypress` 发（`CoreBrowserTerminal._keyDown` 的 macOS IME HACK 先 return），所以 keypress 也算。早到期的短窗口不会关掉还没到期的长窗口。网页 shell（`+`、`Ctrl+Shift+T`、分屏新开的 shell、左栏「Shell」组点开）、行菜单的「在新标签页打开」、分屏 / 拆格一律常驻：`open` 只在 `intent.preview === true` 时占用预览位，常驻打开另起一页、原来的预览留着等下一次单击替换（评审 P2-1/P2-2/P2-3）。被换掉的预览若是终端只断开查看、不结束终端（`dispose` 不变）。预览状态存在布局 cookie 的 `pv` 键（只在预览时写，旧 cookie 没有该键 → 一律常驻）。句柄：`.sheet-tab[data-preview="0"|"1"]`。
- **标签栏滚轮**（用户 2026-12-02「当tab过多的时候，鼠标滚轮要能左右滚动」）：标签栏溢出时，竖向的 `deltaY`（鼠标滚轮）与横向的 `deltaX`（触控板）都让标签栏左右滚；`Ctrl` / `⌘+滚轮` 仍是终端缩放、不被抢；切到或新开标签时自动滚到可见（已有）。判断是纯函数 `keys/bindings.ts::tabStripScroll`，监听在 `keys/useTabStripWheel.ts`（AGENTS 规定 wheel 监听只写在 `keys/`；`passive: false` 才能 `preventDefault` 不让整页跟着竖滚）。参照 VS Code 的标签栏：`ScrollableElement` 配 `vertical: ScrollbarVisibility.Hidden`，竖滚没有纵向可滚的量、整个落到横向（`src/vs/base/browser/ui/scrollbar/scrollableElement.ts`）。
- **标签重命名**（用户 2026-12-02，照 herdr app 的标签重命名）：双击标签名或右键「重命名」进入行内输入框（`#sheet-tabs input[data-rename]`，初始值是自定义名或空、`placeholder` 是自动名、聚焦即全选）；回车提交、Esc 取消、失焦提交；提交时换行 / 制表压成空格、`trim`、空串 = 恢复自动名、按码点截到 40 个字符（`sheets.ts::cleanTitle`）。自定义名优先于自动名（自动名取自 §4.23 第 17 项的显示名，所以实例改名后没自定义名的标签跟着变、自定义过的保持不动），也不再拼分屏的「+n」（`sheetName`），存在布局 cookie 的标签页 `t` 键里（`{"id","f","n","t"}`），旧 cookie 没有该键 → 没有自定义名。
- **退出即移除**（§4.8 的乐观退出，2026-12-01 扩展到所有退出，交互模型 v2 X1–X5）：被结束的地址（含组头连带结束的下级）、自己退出的终端所在面板直接移除，兄弟面板补位；标签页空了就关；全部关完回空状态（提示「从左栏选一个终端，或按 Ctrl+Shift+T 新开 shell」）。不再有「已退出」提示层；退出码非零时右下角弹自动消失的提示（X1；网页新开的 shell 自己退出时不弹，用户 2026-12-09；`shells` 读不到时按上一次读到的集合算，评审 P2-1）。
- **未保存检查**只在两处：员工标签页里换员工、关闭员工标签页。切标签页、开终端、去协作图、去设置都不再问（员工页常驻，不卸载）。
- **路由**：hash 表示「当前聚焦的内容」——`#term/<地址>`、`#flow`、`#staff/<名字>`、`#settings`、`#settings/terminal`，格式不变（`web/src/hooks.ts` 的 `parseHash` / `routeHash` 不改）。外部改 hash（直达链接、verify-crew）= 对该内容发一次「打开」意图。
- **快捷键**：工作区的组合键在 `window` 捕获阶段拦下、`preventDefault`，不发给终端里的程序；其余按键照旧。例外是终端的复制粘贴键（`Ctrl+C` / `Ctrl+V` 等，用户 2026-12-04）：在 xterm 的 `attachCustomKeyEventHandler` 里放行、不 `preventDefault`，让浏览器自己的 copy / paste 事件落到 xterm 的处理器上（见下面复制粘贴的小表与「终端冲突的取舍」）。

  键位、作用范围与「终端聚焦时拦不拦」只写在命令表一处：`web/src/keymap/commands.ts`，说明见 §4.39.2（KB1 起取代原来这里的快捷键表；帮助弹层、按钮提示、分发都查它）。复制粘贴的键不是命令（§4.39.2 的固定行），按平台的行为（`term/clipboardKeys.ts`）：

  | 按键（macOS） | 做什么 | 终端聚焦时 |
  |---|---|---|
  | Ctrl+C（Cmd+C） | 复制终端里的选区，复制后清掉选区（VS Code 同款；用户 2026-12-04） | Windows：有选区时拦下——浏览器原生 copy 事件，xterm 把选区写进剪贴板；没选区照旧发 `^C`。Linux：不拦，Ctrl+C 仍发 `^C`，复制用 Ctrl+Shift+C（浏览器不认这个组合，自己发一次 copy 事件）。macOS：Cmd+C，Ctrl+C 仍发给程序 |
  | Ctrl+V（Cmd+V） | 粘贴，走 xterm 的括号粘贴（用户 2026-12-04） | Windows：拦下——浏览器原生 paste 事件交给 xterm，不读剪贴板权限，桌面 app 里也能用。Linux：不拦，Ctrl+V 仍发 `^V`（readline 的引用下一个字符），粘贴用 Ctrl+Shift+V。macOS：Cmd+V。代价：Windows 上 `^V` 发不出去了（同上游 VS Code） |

  拦下的键终端收不到：传统编码里 `Ctrl+Shift+T` / `Ctrl+Shift+G` / `Ctrl+Shift+W` 与不带 Shift 的是同一个字节，不带 Shift 的照常发给程序；`Ctrl+\` 是 0x1c（serve 本来就不发，§4.23 第 8 条）；`Ctrl+Tab` 与 `Tab` 无区别；`Ctrl+S` 不拦、发给程序。

  分屏的键位照 VS Code 的默认键位：`workbench.action.splitEditor`（Ctrl+`\`）、`splitEditorOrthogonal`（Ctrl+K Ctrl+`\`）、`focusFirst…EighthEditorGroup`（Ctrl+1…8）、`focusLeft/Right/Above/BelowGroup`（Ctrl+K Ctrl+方向键）、`moveEditorToPrevious/NextGroup`（Ctrl+Alt+←/→）。四处差异：上游的「向下拆」与四个 `splitEditorLeft/Right/Up/Down` 都写在同一个 `Ctrl+K Ctrl+\` 上（默认只有「向下」真的生效），crew 只绑「向下」；VS Code 在 macOS 上把「移动格子」绑成 Cmd+Ctrl+方向键，crew 统一用 `mod+Alt`（与 Windows/Linux 的 Ctrl+Alt 对齐），因为 Cmd+Ctrl+方向键在 macOS 上被任务控制占用；「移动」只有左右两组默认键，crew 给四个方向（每格只有一个内容，搬到那一侧就是与邻格换位置，`sheets.ts::shiftPane`）；关闭沿用 Ctrl+Shift+W（上游是 Ctrl+W / Ctrl+K W）。第 N 格按 `tree.ts::leaves` 的顺序数（先左后右、先上后下，`leafAt`），不做「重排编号」。**Ctrl+K 是带超时的组合键前缀**（`bindings.ts::chordStep`、`CHORD_TIMEOUT_MS = 1000`）：按下后 1 秒内没有第二个键就作废，作废时已吞掉的 Ctrl+K 不补发（补发会让终端多收一个 readline 的杀行键）；前缀只在有聚焦格子、没有弹层时开始等，没有聚焦格子时 Ctrl+K 照常发给终端；组合键里的 Esc 取消并吞掉（放进去会关掉终端里正在跑的程序，上游同样把 Esc 排除在 chord 之外）。等第二个键时，单独的修饰键按下（松开 Ctrl 再按下、按住时的自动重复）不算第二个键、不取消等待；**第二个键带不带 Ctrl 都算**（用户 2026-12-03 真机手测：按完 Ctrl+K 先松开 Ctrl、再单按方向键，原来单按的方向键被当成「不是续键」作废、漏给终端；VS Code 只认 Ctrl+K Ctrl+方向键，这里按用户的按法放宽），带 Shift / Alt（macOS 上带 Ctrl）的不算。**按物理键（`code`）认键，`key` 只作后备**（用户 2026-12-03：「两步组合键按不出来」，Windows 上开着手心输入法、英文状态）：输入法开着时 Chromium 可能把经过输入法的键报成 `key: "Process"`（keyCode 229），这时只有 `code` 还是物理键；原来方向键（`arrowSide`）、修饰键（`isModifierKey`）、Esc 只看 `key`，被报成 `Process` 时组合键就被当成「不是续键」作废了。小键盘在 NumLock 关着时 `code` 是 `Numpad4` 一类、`key` 才是 `ArrowLeft`，所以方向键先看 `code` 再看 `key`。验收：`bindings.test.ts::Ctrl+K then Ctrl+arrow works in two steps, Ctrl released and pressed again in between`、`bindings.test.ts::after Ctrl+K the second key works with Ctrl released: a bare arrow or backslash`、`bindings.test.ts::with an IME on, keys reported as Process still match by their physical code`、`bindings.test.ts::keypad arrows with NumLock off still count, keypad digits do not`、`bindings.test.ts::Ctrl+Shift+G opens the team flow, also from a terminal and with no pane`。

  终端冲突的取舍：VS Code 的终端默认把「拆编辑器 / 聚焦第 N 组」之外的键留给工作台（`terminal.integrated.allowChords` 默认 true，`allowChords` 的说明就写了 Ctrl+K；`focusFirst…EighthEditorGroup` 在 `terminal.integrated.commandsToSkipShell` 的默认清单里，拆分与聚焦左右组的命令不在清单里，靠键位本身优先）。crew 照这个取舍一律在捕获阶段拦下（§4.26 首句的约定），代价是终端里的 Ctrl+`\` 不再发 SIGQUIT、Ctrl+Alt+方向键不再发字面序列；要发字面字节仍可用 Ctrl+V 前缀，与上游一致（Linux 与 macOS；Windows 上 Ctrl+V 改成粘贴，没有这个前缀了，与上游相同）。Ctrl+1…8 也有同样的代价：xterm 里 Ctrl+2…8 本来会发 `0x00` / `0x1b`–`0x1f` / `0x7f`（vim 用户拿 Ctrl+3 当 Esc、Ctrl+4 当 Ctrl+\ 的替代），现在被拦；这是照上游（`focusFirst…EighthEditorGroup` 默认在 `commandsToSkipShell` 里，VS Code 终端同样收不到）。
- **布局持久化**：cookie `crew-ws-<项目根的 FNV-1a 32 位十六进制>`（`Path=/; SameSite=Strict; Max-Age=31536000`，同 `crew-term` 的写法；按项目根分开，本机与 WSL 里的 crew 不串地址）。内容：`{"v":1, "active", "sheets":[…]}`，分屏节点 `{"d":"r"|"c","r":<0.1–0.9>,"a":…,"b":…}`，叶子 `{"id","c":"t","addr","name"}` 或 `{"id","c":"flow"}`，整页 `{"id","c":"staff","name"}` / `{"id","c":"settings"}`，标签页 `{"id","f","n","t","p","pv"}`（`t` 是用户起的标签名、`p: true` 是固定、`pv: true` 是预览，没有就不写对应的键）。每页 8 个面板；标签页在内存里不设上限，cookie 只存最近用过的 12 个（交互模型 v2 S2，取代「上限 12、满了关最旧的」）；序列化超过 3000 字节时从最久没看的标签页起不存（内存里照常）。`v` 不认识或解析失败 → 空工作区，不报错；以后改格式写 `migrate(v1 → v2)` 纯函数。恢复时地址不在在岗列表（实例、组头上级、Shell）里、但有同名在线终端（`crew revive` 用原实例名接回）→ 换成新地址；都没有 → 直接去掉这一格，不去握手（交互模型 v2 X3，取代「这个终端已经不在了」占位）。

#### 交互模型 v2（2026-12-01）

依据：用户 2026-12-01 使用后的反馈（第 1、3、6 条及补充，原话见 DESIGN 第 28 条）与对架构师方案的拍板（Commander 转述对话框原文：三条总则「同意，但关 shell 格子仍结束 shell」；Q1 不设上限、刷新后恢复最近 12 个；Q2 非零退出码时右下角自动消失的提示；Q3 `j` / `k` 只移高亮（2026-12-03 已删除）；Q4 照 VS Code 注入 shell integration）；方案、VS Code 出处与界面实测在 `crew-rs-work/reports/2026-12-01-architect-interaction-v2.md`（仓库外）。本小节是现行契约，上面「界面与行为」里与它冲突的条目已改成同一说法。前提：每个前台 Commander 在左栏自当组头（`fix/commander-groups`，用户已确认）。

**三条总则**：①**打开不替换**：已开着就跳过去，没开就新开标签页；②**关闭只断开，shell 例外**：员工 / 实例 / 组头 / 其它终端 / 协作图的格子与标签关闭只断开查看，网页 shell 的格子（及含它的标签页）关闭时结束 shell；**一律不弹确认**（只保留员工页的未保存检查）；③**退出即移除**：终端没了，格子就没了。

| # | 场景 | 规则 | VS Code 对照（`microsoft/vscode@4027af6a`） |
|---|---|---|---|
| O1 | 点左栏实例行、组头、Shell 行；协作图节点；地址栏 hash | 内容键查到 → 切到那个标签页并聚焦那一格（在分屏里也一样）；查不到 → 先当**预览标签**（见「预览标签」）：已有预览就换掉它的内容，没有才新开一个只有这一格的标签页。永不替换非预览的格子 | `workbench.editor.revealIfOpen` 取 true、`enablePreview` 取 true（用户 2026-12-02 要求 VS Code 式预览） |
| O2 | 员工行、搜索框回车、招聘成功、lint 弹层、员工页里点别的员工 | 同 O1；**每个员工一个标签页**（内容键 `staff:<名字>`） | 一个文件一个编辑器标签 |
| O3 | 左栏 `j` / `k` | **已删除**（2026-12-03 用户：按 j / k 会带出 legacy 的空心焦点框）；员工行只用鼠标点击打开，行有焦点时 `Enter` / 空格也打开（WCAG 2.1.1） | — |
| O4 | 协作图、设置 | 全工作区各一个，同 O1 | 设置编辑器单例 |
| O5 | 「＋」、Ctrl+Shift+T、标题栏分屏按钮 | 新开 shell（不变）；起点目录 = 那个终端此刻的目录（`/cwd`） | `terminal.integrated.splitCwd` = `inherited` |
| O6 | 右键「向右 / 向下打开」、拖到格子边上 | 没开着就照位置拆一格；**右键**已开着就把那一格搬到目标格的那一侧（`OpenIntent.move`，不复制；搬空的那页照 C1 关掉；满 8 格、整页标签页、拆到自己身上时退回跳过去）；**拖到格子边上**已开着仍是跳过去（`fix/open-right`，2026-12-03 用户报「焦点在 A、右键 B 向右打开却只是跳过去」） | 强制位置时 VS Code 会开第二份；crew 不能（两个 viewer 抢 hc 尺寸，§4.23 第 6 条），所以右键按 `moveEditorToRightGroup` 搬、不复制；拖拽落点暂不改 |
| C1 | 查看格的 ×、右键「关闭面板」 | 只断开查看；兄弟补位；标签页空了就关 | 终端面板「隐藏」不结束终端 |
| C2 | shell 格的电源按钮、右键「关闭面板」 | 移除格子 + 后台 `kill`（不变）；**不确认** | 编辑器区的终端标签关闭即结束（`terminalEditorInput.ts` L168-174） |
| C3 | 标签上的 ×、Ctrl+Shift+W | 里面每一格按 C1 / C2；页里至少有一个员工格时一个 shell 都不结束（用户 2026-12-04）；**不确认**（取代「含 shell 先确认」）；员工页有未保存修改时走未保存检查 | 关闭编辑器只在未保存时问 |
| X1 | 程序自己退出（`exit`、agent 退出、别处 `hc kill`） | 格子直接移除，不留最后画面、不盖提示层；「退出了」只认确认过的依据：WebSocket 关闭码 4000（V2-be；`fix/attach-finished-4000` 起握手时 attach 失败而 `hc get` 是 finished 也回 4000）、`/api/instances` 不再列出（X4）、断开后读 `/screen` 得到 404（hc 的 `not_found`，给不在左栏里、用 `#term/<地址>` 打开的终端一个终点），不按「握手被拒而画面读得到」去猜（2026-12-02 V2 评审 P2 与第二轮 P2）；**退出码非零**时右下角弹一条约 5 秒后自动消失的提示「<名字> 退出了（退出码 n）」（不是常驻 toast，不抢焦点）；退出码 0 或不知道退出码时什么都不弹。网页新开的 shell（`/api/instances` 的 `shells[]`）自己退出不弹（用户 2026-12-09）；在它里面前台 `crew run` 的员工崩掉算员工实例、照弹（地址此刻在在岗集合 `onDuty` 里）。判定写成纯函数 `shells.ts::exitsAsPageShell(shells, onDuty, address)`，`App` 的 `sessionEnded` 调它；`shells` 用跨轮询的 `shells.ts::keptShells`：`/api/instances` 的 `shells` 读不到（`null` / 没有这个键）时沿用上一次读到的、并上这次页面里刚开出来的，读得到才换，否则读不到的那一刻 shell 自己退出会被当成员工实例弹提示（评审 P2-1，口径同 X4）；一次都没读到过的地址无从判断，按非 shell 处理。在岗判定取最近一次轮询的快照，最多滞后一轮（约 3 秒）：`exec … crew run` 后 3 秒内崩掉可能仍按 shell 不弹，前台 `crew run` 刚结束的 3 秒内 `exit 3` 可能仍按员工弹（评审 P2-2，不改代码） | `_onProcessExit` → `dispose`（`terminalInstance.ts` L1736-1815）；非零码通知同 `showExitAlert`（L1803） |
| X2 | crew 右键「退出」 | 同 X1，不弹退出码提示（用户自己结束的） | Kill Terminal |
| X3 | 恢复布局时按名也接不回 | 直接去掉这一格（取代「这个终端已经不在了」占位） | — |
| X4 | 停放的标签页里的终端退出 | `/api/instances` 一次**成功**的轮询里，一个曾经列出过的地址（实例、组头、Shell 都算，只看地址、不看在哪一组）不见了 → 同 X1（拿不到退出码，不弹提示） | — |
| X5 | 实时连接断了、终端还在（含握手被拒而画面读得到） | 不是退出：静默重连、从不放弃（握手被拒、连上不到 3 s 又断时 300 ms 起翻倍、最多 10 s；取代「连续 3 次就不再重连、换上快照」，2026-12-02 V2 评审 P2）；等退避时用户聚焦或点一下这个格子（含已经聚焦着的）或在里面按键 = 立刻重连一次、跳过剩下的等待（两次尝试至少隔 300 ms），不设「立即重连」按钮（Commander 2026-12-02）；1 秒内恢复什么都不显示，超过 1 秒才显示「正在重新连接」；serve 连不上照旧提示 | pty host 重连 |
| S1 | 分屏标签页的名字 | 左上第一格的名字，分屏时加 `+n`（不再跟着聚焦变） | 一个标签一个编辑器，名字不随焦点变 |
| S2 | 标签页数量 | 内存里不设上限（取代「满 12 个关最久没看的」）；cookie 只存最近用过的 12 个（3000 字节预算照旧） | `workbench.editor.limit.enabled` 默认 false |

**与旧决定的替换关系**（都已在本节与 DESIGN 第 28、29 条改写）：

| 旧规则 | 新规则 | 出处 |
|---|---|---|
| DESIGN 28 / 本节「左栏」：没开着就在聚焦面板里替换 | O1、O2 | 用户反馈第 6 条与补充（2026-12-01） |
| DESIGN 28、29 / 本节「确认」：关含 shell 的标签页先确认 | C3 不确认；关 shell 格仍结束 shell（C2） | 用户 2026-12-01「同意，但关 shell 格子仍结束 shell」；反馈第 1 条「不需要提示」 |
| 本节「标签页两类」「内容唯一」：员工页全工作区一个 | 每个员工一个（O2） | 反馈第 6 条 |
| §4.23 第 11 条 / §4.8：实例自己退出 → 最后快照 + 提示层 | X1 | 反馈第 1 条；Q2 |
| 本节「布局持久化」：接不回 → 「这个终端已经不在了」占位；上限 12、满了关最旧的 | X3；S2 | 反馈第 1 条；Q1 |
| 本节 WK4-cwd 前端：聚焦换人读一次、其余 10 秒 | V3（OSC 直读 + 回车触发 + 聚焦格 2 秒） | 反馈第 3 条；Q4 |
| DESIGN 29 包装命令 `exec "$SHELL"` | V4 shell integration（旧包装命令仍认） | Q4 |

**分期**（每期单独验收；测试名都是尚未实现的短名，实现时改成完整写法）：

| 期 | 内容 | 主要文件 | 验收 | 派谁 / 估算 |
|---|---|---|---|---|
| V2 关闭与退出（前端） | C1–C3、X1–X5；`App` 的四个来源（X1 会话结束、X2 右键「退出」成功、X3 接不回、X4 轮询消失）合成一条 `terminalsGone`；`closeTab` 去掉确认框；`TermPane` 去掉 `exited` 提示层与「关闭面板」；`panes/term.tsx` 去掉 gone 占位（`deps.term.state` 换成 `ready`），订阅 `TermSessions.onEnded` 交给 `deps.term.ended`；`sessionState.afterDrop` 的「握手失败而画面读得到」改成结束事件（`{ ended: true }`；2026-12-02 评审 P2 又改成静默退避重连、不再判定结束，见 X1、X5 两行），`lost` 断开满 1 秒才显示（`noticeDelayMs`）；关闭码 4000 的 reason 解析写成纯函数（`exitOf`）；X4 的判定写成纯函数（`web/src/shell/gone.ts`，组头 `present === false` 不算列出，`shells` 读不到时 shell 那一组沿用上一次）；退出码提示的文案判断写成纯函数（`web/src/shell/exitNotice.ts`），经现有右下角 toast 弹出（`ToastMessage.ms` = 5000，非错误、不抢焦点） | `App.tsx`、`term/TermPane.tsx`、`term/session/sessionState.ts`、`term/session/TermSessions.ts`、`panes/term.tsx`、`panes/deps.ts`、`shell/shells.ts`、新 `shell/gone.ts`、新 `shell/exitNotice.ts`、`shell/Toast.tsx`（可选停留时长）、`shell/HelpDialog.tsx`、`i18n/zh-CN.ts`、`app.css`（删 `.term-notice.exited`） | 单测 `sessionState.test.ts::a refused handshake while the screen is readable reconnects quietly and never ends the session`、`sessionState.test.ts::dropping right after connecting again and again keeps reconnecting with a growing delay`、`sessionState.test.ts::focusing or typing in a pane that waits to reconnect reconnects at once, at most every 300 ms`、`sessionState.test.ts::a terminal hc no longer knows ends the session when the screen read says 404`、`pendingEnd.test.ts::an address that is already ending is not ended a second time`、`sessionState.test.ts::a drop shows no notice until it has lasted 1 s`、`sessionState.test.ts::close code 4000 ends the session and carries the exit code from the reason`；`gone.test.ts::an address listed before and missing from a successful poll is gone`、`gone.test.ts::a failed poll ends nothing`、`gone.test.ts::a shell opened from the page is not gone before it was ever listed`、`gone.test.ts::a commander group head that moves to another group is not gone`、`gone.test.ts::a group head whose own terminal is gone counts as not listed`、`gone.test.ts::an unreadable shell list keeps the shells it listed before instead of counting them as gone`（评审 P1：`shells: null` / 没有这个键是「不知道」，沿用上一次的 shell）；`shells.test.ts::closing a tab with shells asks nothing and ends exactly those shells`；`exitNotice.test.ts::a non-zero exit code gives a notice and zero or unknown gives none`、`exitNotice.test.ts::a page shell that exits non-zero gets no notice`、`shells.test.ts::a page shell still counts as a shell when the shell list is unreadable`、`shells.test.ts::a page shell exiting is not announced, but one with a staff member on duty is`；verify-crew（真实 hc，隔离 `HC_SESSION`）：shell 里 `exit` 后 1 秒内 `.pane[data-pane]` 少一个，过程中 MutationObserver 没记到 `.term-notice`；`exit 3` 后不出现退出码提示（网页 shell 不弹，用户 2026-12-09）；关含两个 shell 的标签不出现 `[role=dialog]`，两个 shell 都从 `hc ls --label crew.shell=1` 里消失；`git grep -n 'Close and end them' web/src` 无输出 | senior-fe，1 人日 |
| V2-be 退出码随流关闭带回 | hc 关闭通道（CLOSE 帧，不是 `hc connect` 自己死掉）时：CLOSE 的 payload 说明程序已经结束（`exited` / `killed`）就直接用它的退出码（2026-12-02 D，§4.23 第 5 条），否则 serve 先 `hc get` 一次：`state = finished` → WebSocket 关闭码 `4000`，reason 是 `{"exit_code":<n或null>}`；其余情况仍是 `1000`。**第二个触发点**（2026-12-02，`fix/attach-finished-4000`）：WS 握手时 attach 失败（not_found 除外，不再查）、`hc get` 是 `finished` → 照样升级，立刻用同一个 4000 关闭（§4.23 第 5 项）；`get` 失败或不是 `finished` 仍回 attach 的 HTTP 错误。前端收到 4000 直接走 X1，不再绕「重连 → 握手失败」，并用 `exit_code` 决定提示 | `src/hc/stream.rs`（`next_payload` 返回 `Payload::{Data, Closed, Eof}`）、`src/hc/mod.rs`（`TerminalInfo` 加 `state` / `exit_code`）、`src/hc/invoke.rs`（带期限的 `hc get`）、`src/serve/term.rs`（`pump` 末尾按 `End` 决定关闭码） | `stream_of_a_finished_terminal_closes_with_4000_and_the_exit_code`、`stream_closed_by_the_client_still_closes_with_1000`、`stream_closed_by_hc_while_the_terminal_still_runs_closes_with_1000`、`stream_closed_by_hc_when_hc_get_fails_closes_with_1000`、`stream_closed_by_hc_waits_no_longer_than_the_lookup_deadline`、`stream_of_a_terminal_whose_hc_connect_died_closes_with_1000`、`close_frame_and_eof_are_told_apart`、`tests/serve_term.rs::stream_of_a_terminal_that_ended_before_attaching_closes_with_4000`、`tests/serve_term.rs::stream_attach_failure_keeps_the_http_error_unless_the_terminal_finished`（假 hc 的 `FAKE_HC_ATTACH_ERROR` 让 attach 被拒）；假 hc：`FAKE_HC_CLOSE` 发 CLOSE 帧（`FAKE_HC_EOF_AFTER_SCREEN` 只让 `hc connect` 死掉），之后 `get` 回 `FAKE_HC_GET_REPLY` 的 `finished`（`FAKE_HC_GET_SLEEP_MS` 让这次查询睡住，用来测 2 秒期限）；CLOSE 帧之后这次 `hc get` 有 2 秒期限（`LOOKUP_DEADLINE`），到期杀掉 hc 并按 1000 关闭 | senior-be，0.5 人日（可与 V2 并行；V2 先按「没有 4000」写，收到 4000 时更快） |
| V1 打开规则 | O1–O6、S1、S2；`contentKey` 的员工改 `staff:<名字>`；`open` 去掉 `replace`（`where` 只剩 `tab` 与四个方向）；`newSheet` 不再关最旧的；员工详情与档案 / 记忆 / 日志的小标签改为每个员工页自己持有（`App` 不再只拉一个 `detail`）；左栏的 `j` / `k` 键盘导航已删除（2026-12-03）；hash 与单击同一条规则；cookie 仍是 v1（员工叶子本来就是 `{"c":"staff","name"}`，现在可以出现多个；旧版 crew 读到多个时按旧内容键去重、留第一个） | `workspace/model/sheets.ts`、`serialize.ts`、`App.tsx`、`panes/staff.tsx`、`pages/StaffPage.tsx`、`workspace/view/SheetBar.tsx`（S1）、`shell/StaffList.tsx`、`keys/bindings.ts` | `sheets.test.ts::opening content that is open nowhere adds a tab and never replaces a pane`、`sheets.test.ts::opening content open in a split focuses that pane on its tab`、`sheets.test.ts::each staff member gets their own tab and reopening one jumps to it`、`sheets.test.ts::opening beside a pane jumps when the content is already open`、`sheets.test.ts::a thirteenth tab closes nothing`；`serialize.test.ts::only the twelve most recently used tabs are stored`、`serialize.test.ts::two staff tabs round-trip in v1`；`bindings.test.ts::j, k and Enter no longer reach the staff list from the app level`；`sheetName.test.ts::a split tab is named after its top-left pane with +n`（`workspace/view/sheetName.ts`，`SheetBar` 用它）；V1 评审修复：`dirty.test.ts::asking about one staff member ignores the others' changes and says whose they are`（关员工页、删除员工只问这个员工的未保存修改）；verify-crew：重放架构师报告 §3 的点击序列（t15a → t16b → alice → bob → t18d），标签数依次 1、2、3、4、5，再点 t15a 回到它的标签、标签数不变 | senior-fe（V2 之后），1.5 人日 |
| V3 目录实时（前端） | Engine 在 xterm 上注册 OSC 633（只认 `P;Cwd=`，按 VS Code 的转义还原）与 OSC 7（只认 `file://`，取 path、忽略 host）处理器，解析写成纯函数（`web/src/term/osc.ts` 的 `cwdFromOsc633` / `cwdFromOsc7` / `cwdFromOsc`），返回 `false` 不吞序列；还原之后含 C0 / DEL 控制字符或超过 `CWD_MAX_LENGTH`（4096）的一律当没报（`usable`，评审 2026-12-02 R4）；读到的目录只用于标题栏显示，新 shell 的起点仍现读 `/cwd`；`onData` 里见到 `\r` 发「提交了一行」事件（`Session.submit` → `TermSessions.onSubmitted`），`panes/term.tsx` 订阅 `onCwd` / `onSubmitted` / `onAttached` 后经 `deps.term`（`cwdReported` / `lineSubmitted` / `reattached`）交给 `useLiveCwd`：最后一次回车 150 ms 后读一次 `/cwd`（`dueSubmits`），在飞时记下「还要再读」（`requestCwd` / `settleCwd`）；一轮之内以终端自报为准：从一次回车到下一次回车之间报过 OSC 时，`/cwd` 的答复一律不用（`replyUseful` / `reportedSinceSubmit`）——ssh 到远端时 `hc` 看到的前台目录是本地的，拿它会把标题栏从远端目录拉回本地，选一边就不会来回跳（评审 R2）；只轮询当前标签页里的终端（`activeTerminals`，停放的标签页标题栏没人看，读了只是白起 `hc` 进程），刚变可见的格子各读一次（评审 R3）；员工实例（agent，`/api/instances` 里带 `agent` / `staff`）的格子不在回车时读，只留轮询（`submitReadWanted`，评审 R6）；订阅表不按地址清（`forget` 只删会话，退订函数自己清，和 `onEnded` 一致，评审 R5）；聚焦格每 2 秒（`FOCUSED_CWD_MS`）、其余 10 秒（两者都由一个 `CWD_TICK_MS`（500 ms）的节拍驱动 `cwdWanted`，不用两个固定相位的定时器——发问时刻会被焦点变化与回车插进来，固定相位会把「2 秒」拉成 2–4 秒）；接上后（含重连；attach 的重绘不重放 OSC）焦点格立刻读一次 | `term/session/TermSessions.ts`、新 `term/osc.ts`、`panes/term.tsx`、`panes/deps.ts`、`shell/liveCwd.ts`、`shell/useLiveCwd.ts` | （`osc.test.ts`）`cwdFromOsc633 unescapes like VS Code`、`cwdFromOsc7 keeps the path of file URLs and ignores the host`、`other OSC payloads give no directory`；（`liveCwd.test.ts`）`a submitted line asks once after the debounce`、`a second Enter while in flight asks again when the first answer arrives`、`the focused pane is read every 2 s and the others every 10 s`、`a directory reported by the terminal is shown at once`、`a directory reported in this turn wins over the read's answer`、`the debounced read is followed by one more when this turn reported nothing and nothing changed`、`an agent pane does not read the directory when a message is submitted`、`the poll tick is fine enough for a 2 s focused interval`；（`osc.test.ts`）`a directory that is too long to be a path is refused`；（`workspace/model/sheets.test.ts`）`only the active sheet's terminals are visible for the directory poll`；回车后 150 ms 那次读多半太早——`hc` 自己的前台目录要 0.25–0.46 秒才跟上（实测，`hc get` 轮询翻转时刻），所以这一轮没报过 OSC 且答复「没变」时，`SECOND_READ_MS`（500 ms）后再读一次，只补一次（`secondRead`）；这一轮报过目录的不补读——用「这一轮」而不是「这个终端报过没有」：带 integration 的 bash 里 `exec` / `su` 换成不报的 shell 之后，早先那些报告不能说明现在还会报，否则回车后要等 2 秒轮询才更新（评审 R1）；verify-crew（真实 hc）：不注入的 shell（`SHELL=/bin/sh`）里 `cd sub⏎`，10 次里最慢一次 ≤ 1 秒标题栏变（实测 671–691 ms，下限由 `hc` 自己的采样滞后 0.25–0.46 秒决定）；装了 integration 的 bash 里 ≤ 100 ms 且早于该地址第一次 `/cwd` 答复（OSC 直读；别用「1 秒内 0 次请求」当判据，聚焦格每 2 秒本来就会轮询一次）；`hc send <地址> "cd sub"`（不经网页）2 秒内变 | fe-dev（V2 之后，与 V1 并行），0.5 人日 |
| V4 shell integration（后端） | 见「后端」的 **V4 shell integration**：bash / zsh / fish 的注入脚本、包装 argv v2、归属同时认新旧、原生 Windows 的钩子 v2、`scripts/shell-integration-e2e.sh` | `src/hc/mod.rs`、新 `src/hc/integration/`（脚本 `include_str!`）、`src/shell.rs`（起 shell 前确保脚本已写好）、`src/hc/instances.rs` 的测试、`tests/serve_shell.rs`、`scripts/` | 见「后端」该节 | senior-be，2 人日（含 Windows 实测；architect 评审归属判定与注入安全） |

**与并行分支的冲突与合并顺序**（2026-12-01 两个分支都还没有提交，冲突按任务范围预计）：
- `fix/ux-tab-drag-collapse`（前端工程师，tab 拖拽与收起左栏只剩展开按钮）：预计改 `workspace/view/SheetBar.tsx`、`workspace/model/sheets.ts`（`moveSheet`）、`workspace/model/drag.ts`、`shell/Topbar.tsx`、`shell/AsideHead.tsx`、`App.tsx` 的左栏渲染段、`app.css`。与 V1 共用 `sheets.ts`、`SheetBar.tsx`、`App.tsx`，与 V2 共用 `App.tsx`（不同函数）。
- `fix/commander-groups`（senior-be，每个前台 Commander 自当组头、认领标记带 `crew.pid` 读时校验）：预计改 `src/hc/` 的认领与在岗列表、`shell/Instances.tsx`、`api/types.ts`，可能动 `App.tsx` 里拼在岗列表的几处（`terminalName`、`terminalLabel`、`terminalTitle`、`rebind` 的在线列表）。与 V4 可能共用 `src/hc/mod.rs`；与 V2 的 X4 有语义依赖（组头地址要进「曾经列出过」的集合）。它**不改**点击接线（点组头仍调 `onTerminal`，规则由 V1 统一改）。
- 顺序：`fix/ux-tab-drag-collapse` → `fix/commander-groups` → V2 ∥ V2-be ∥ V4 → V1 ∥ V3。V2 的 X4 判定以 `/api/instances` 里出现过的全部地址为准（实例、`tree[].parent`、`shells`），不写死组头结构，所以 commander-groups 晚合并也只需要 rebase；V1 必须等 ux-tab-drag-collapse 合并后再开工。
- 已定（用户 2026-12-01 对话框）：关一个含多个 shell、且其中有正在运行前台程序的标签页时**不确认**，不照 VS Code `terminal.integrated.confirmOnKill`（默认 `editor`：编辑器区里有子进程的终端结束前确认）问一次；与 C3 一致，验收见 V2 行 `shells.test.ts::closing a tab with shells asks nothing and ends exactly those shells`。

#### 前端模块边界（耦合是重点）

```text
web/src/
  workspace/
    model/       纯数据 + 纯函数：tree.ts（拆分、关闭补位、替换、移动、算矩形、按方向找邻居、规范化）、
                 sheets.ts（标签页、聚焦、内容键唯一、意图 → 新状态）、serialize.ts（v1、migrate、预算裁剪、按名接回）
                 + *.test.ts。不 import React、DOM、api，也不 import model/ 以外的任何文件
    registry.ts  PaneKind 接口与注册表（只有类型和一个 Map）；不 import 具体页面
    view/        Workspace.tsx、SheetBar.tsx（顶栏里的标签）、PaneTitleBar.tsx（标题栏）、Divider.tsx、
                 useWorkspace.ts（状态 + cookie 适配）；只经 registry 渲染内容
  panes/         term.tsx、flow.tsx、staff.tsx、settings.tsx、index.ts：把具体页面注册成 PaneKind。
                 唯一同时 import workspace/registry 与具体页面的地方
  term/
    session/     TermSessions.ts（服务：每个地址一个会话，持有 xterm、WebGL、WS、尺寸、停放、history）、
                 sessionState.ts（连接状态机纯函数 + test）
    TermPane.tsx 视图：向服务要句柄、给它一个挂载点、画提示层；不碰 WebSocket
    settings.ts themes.ts size.ts input.ts keyboard.ts links.ts writeBatch.ts noncePatch.ts …（保留）
  keys/          bindings.ts（按键 → 命令的纯函数 + test）、useKeyDispatch.ts（全应用唯一的 keydown / wheel 监听：
                 捕获阶段拦终端也要让出的组合键，冒泡阶段给应用快捷键）
  panes/deps.ts  面板内容要的应用数据（员工详情、界面明暗…），App 经 context 提供；工作区只传 PaneEnv
  theme/         界面主题（ADR 0009）：tokens.ts（13 个颜色变量 ↔ 主题键）、resolve.ts（选主题，纯函数）、
                 apply.ts（CSSOM 写变量、写 `<html data-theme>` = appearance、切换时的过渡抑制）、schemes/crew.json（内置 crew 两套）；
                 叶子层，不 import 别的目录
  shell/ pages/ flow/ editor/ widgets/ api/ i18n/   现有目录
```

接口（TypeScript，实现以此为准，改动先改本节）：

```ts
// workspace/model/sheets.ts
type Content = { kind: "term"; address: string; name: string | null }  // name：hc 终端名，按名接回用；只补不丢
             | { kind: "flow" } | { kind: "staff"; name: string } | { kind: "settings"; section: "terminal" | null };
interface Sheet { id: string; root: PaneNode<Content>; focus: string; title: string | null }  // 每个标签页记自己聚焦的面板；title 是用户起的名字（null = 自动名）
interface Workspace { sheets: Sheet[]; active: string | null; recent: string[]; seq: number }  // 聚焦 = 当前标签页的 focus；recent 最近用过的在前
interface OpenIntent { content: Content; where: "replace" | "right" | "down" | "tab" }
// open(replace)：已开着 → 切过去；整页内容（placementOf = "sheet"）→ 自己的标签页（没有就新建）；
//               分屏内容 → 当前或最近用过的分屏标签页的聚焦面板（没有就新建）。面板 id 换内容时不变。
// removedContents(before, after)：从模型里消失的内容 → 工作区对它们调 PaneKind.dispose（会话生命周期由模型驱动）
// staffIn(ws)：员工页的内容（员工页是哪个员工以它为准，不看地址栏）
// workspace/registry.ts
type ContentKey = string;                       // "term:t12" | "flow" | "staff" | "settings"（model 的 contentKey）
type PaneCommand = { kind: "save" } | { kind: "escape" };  // 全局按键里要由当前内容处理的（App 从 keys/ 的 Command 换过来）
interface PaneEnv {                             // 工作区交给内容的全部能力
  paneId: string;                               // 面板 id：换内容不变；终端拿它当 slot
  focused: boolean;                             // 当前标签页、且是它的 focus
  visible: boolean;                             // 所在标签页是当前标签页；为假 = 停放
  open(intent: OpenIntent): void;               // 打开别的内容（左栏、协作图节点都发意图）
  closeSelf(): void;
  setTitle(title: PaneTitle): void;             // 名字、cwd、状态图标
  setActions(actions: readonly PaneAction[]): void;  // 标题栏右键里内容自己的项（终端：「退出」），视图打开菜单时读
}
interface PaneAction { id: string; label: string; danger?: boolean; run(): void }  // label 是 t() 的英文原句
interface PaneTitle {                           // 内容算好、标题栏只管画（view 不 import shell/）
  name: string; hint: string | null; cwd: string | null;
  status: { glyph: string; cls: "w" | "i" | "b" | "d" | "s"; label: string } | null;  // 同左栏 statusIconFor（含「启动中」），label 已翻译
  shell: boolean;                               // 网页新开的 shell：名字前加「shell」标签（WK4）
  closes: "detach" | "end";                     // 关闭这一格的后果，由内容决定（工作区不认识 shell）；写进 data-closes
}
interface PaneKind<K extends Content["kind"]> {  // P = Extract<Content, { kind: K }>
  kind: K;
  placement: "pane" | "sheet";                  // pane：进分屏树；sheet：整页单例（须与 model 的 placementOf 一致）
  key(props: P): ContentKey;
  render(props: P, env: PaneEnv): ReactNode;
  command?(cmd: PaneCommand, props: P): boolean; // 全局命令（save、escape），返回是否处理了
  canClose?(props: P): Promise<boolean>;        // 关闭前确认（员工页：未保存检查）
  dispose?(props: P): void;                     // 内容离开模型（关了、被换掉、标签页关了）：结束它占的资源。组件卸载不算
}
// 视图只调 renderPane / paneCommand / paneCanClose / paneDispose，不按内容种类分支
// term/session/TermSessions.ts（全应用一个 termSessions）
interface TermSessions {
  open(address: string, options: { slot: string }): TermHandle;  // 同一地址已开着就拿到同一个会话；slot = 面板 id
  release(address: string): void;                    // 结束会话、关 WS；xterm 没被同一格子的新会话接手就 dispose
                                                     // 只由 panes/term.tsx 的 dispose 调（工作区按模型差异驱动）
  configure(look: { options: ITerminalOptions; linkTitle: string }): void;  // 终端设置、配色、链接提示：套到所有会话
}
interface TermHandle {
  readonly address: string;
  mount(host: HTMLElement): void; unmount(): void;   // 只挂 DOM；会话不随组件卸载而结束
  setVisible(visible: boolean): void;                // false = 停放：关 WS，保留 xterm 与 WebGL，超出活终端预算或闲置满 TTL 才淘汰（`liveBudget.ts`）；true = 恢复（被淘汰的重建 xterm、带 history 重连）
  focus(): void;                                     // 连着就给焦点，否则连上时给；别处输入框正在用时不抢
  subscribe(listener: (s: SessionState) => void): () => void;  // 订阅时立刻推一次当前状态
  reconnect(): void;                                 // 提示层的「重新连接」：从头连、清重试计数
}                                                    // 句柄上没有 release：面板结束不了会话
```

给 fe-dev 的两个组件（阶段 B，放在 `workspace/view/`，只 import `workspace/model`、`registry.ts`、`i18n/`、`widgets/`；不认识终端、shell、页面）：

```ts
// workspace/view/PaneTitleBar.tsx：每个分屏面板上方一条（整页标签页没有）
interface PaneTitleBarProps {
  paneId: string;
  title: PaneTitle;                 // 内容经 PaneEnv.setTitle 交出来的；还没交时视图给 { name: 内容键, closes: "detach", … }
                                    // title.closes：detach 画「×」，提示与 aria-label「关闭（终端继续运行）」；
                                    // end 画电源图标，「关闭并结束这个 shell」（WK4 前都是 detach）
  focused: boolean;                 // 聚焦格子的标题栏高亮
  onFocus(): void;                  // 点标题栏空白 = 聚焦这一格
  onSplit(direction: "right" | "down"): void;   // 「向右分屏」「向下分屏」按钮
  onClose(): void;
  onMenu(at: { x: number; y: number }): void;   // 右键或 Shift+F10；菜单项由视图给（向右 / 向下分屏打开协作图、移到新标签页、关闭面板、退出）
}
// DOM 句柄：.pane-title[data-pane]、.pane-kind（title.shell 为真时的「shell」标签）、button[data-closes]、button[data-split="right"|"down"]

// workspace/view/Divider.tsx：分屏树里两块之间的分隔条
interface DividerProps {
  direction: "r" | "c";             // r：左右两块之间的竖条；c：上下两块之间的横条
  ratio: number;                    // a 占的比例（模型已夹在 0.1–0.9）
  onRatio(ratio: number, done: boolean): void;  // 拖动中 done = false（只改内存），松手 done = true（写 cookie）；传原值，夹取在模型里
  onReset(): void;                  // 双击回到 0.5
}
// role="separator"、aria-orientation、aria-valuenow = round(ratio × 100)、aria-valuemin 10、aria-valuemax 90；
// 方向键 ±0.05（Shift ±0.2）、Home / End 到 0.1 / 0.9、Enter 回 0.5；拖动用指针捕获、拖动中 html 加 pane-dragging（同 AsideHandle）。
// 外观：与左栏拖动条（`AsideHandle.tsx`）共用 `.sash` + `data-dir`（`app.css`），6px 命中区、中间 1px 细线，平时 `--line`，悬停 / 拖动 `--accent`，键盘聚焦同色但加粗到 2px；`:focus-visible` 的轮廓去掉，不再在细线两侧套一圈；`::after` 加 `will-change: transform` 自成合成层，125% / 150% 缩放下也对到整设备像素（评审 P2-1）。
// 焦点：指针按下用 `focus({ focusVisible: false })` 拿焦点（`widgets/sashFocus.ts`，两处共用；已经是键盘焦点时先 blur，否则该参数不生效），只有键盘按方向键 / Home / End / Enter 才补成键盘焦点并显示强调色；否则鼠标拖完、指针移开，细线仍是强调色。捕获被意外摘掉时 `onLostPointerCapture` 也收尾。
// DOM 句柄：.pane-divider[data-dir]、.sash
```

- **比例怎么夹**（架构评审 A6）：模型是纯函数，不知道像素和字格大小，所以不保证「不小于 20 列 × 5 行」。模型提供 `setSplitRatio(ws, sheetId, path, ratio, min)`：`path` 是从根到这个拆分节点的 `"a" | "b"` 序列，`min` 是视图按容器像素和一个固定的最小面板像素换算出来的比例下限，结果夹在 `[max(0.1, min), min(0.9, 1 − min)]`。20 列 × 5 行由 `term/size.ts` 的 `clampSize` 兜底：面板太小时终端按最小值排版，超出部分被裁掉。`Divider` 仍然只传原值。
- **所有标签页都渲染**（架构评审 B1）：工作区视图把每个标签页的面板都渲染出来，不是当前标签页的整页 `hidden`，面板的 `env.visible` 为假。终端的停放（关 WS、保留画面；WebGL 超预算才交还）只由 `visible` 驱动，组件卸载只发生在面板真的移动时，所以「移动不断连接」和「看不见就停放」不会互相打架。验收：切走的标签页里 `.term-stage[data-state="idle"]`，并且 hc 日志里那条连接已经 `close`；切回来后重新 `live`、画面不空白。
- **停放的终端按活跃度淘汰**（LRU + TTL，用户 2026-12-07，crew-rs#339；取代 2026-12-03 的 `GL_BUDGET` 只交还 WebGL）：停放本来就关 WS（上一条），停放的终端还占着 xterm（满 5000 行约 18 MB）和 WebGL 上下文（7–17 MB）。「淘汰」= 销毁这个会话的 xterm 与 WebGL（`Engine.dispose`），WS 本来已关；会话、格子、标签页、左栏行都留着，不结束 hc 终端。规则是纯函数 `term/session/liveBudget.ts` 的 `toEvict`，n = 打开着的终端会话数，「活」= 拿着 xterm：
  - n ≤ `KEEP_ALL_UNTIL`（3）：什么都不淘汰。
  - LRU：活终端超过 `LIVE_BUDGET`（8）个时，看不见的按最近活跃时刻从旧到新淘汰，直到不超或没有可淘汰的。
  - TTL：看不见、最近活跃距今满 `IDLE_TTL_MS`（10 分钟，Commander 暂定）的淘汰，但淘汰到剩 `KEEP_ALL_UNTIL` 个活终端为止（与「n ≤ 3 不执行」一致）。
  - 看得见的永不淘汰（可见的超过 8 个也不淘汰，只是没有可淘汰的）。
  - 活跃时刻（`touched`）：在终端里按键 / 粘贴 / 输入法上屏（真发给了 hc 的那批）、点击或被工作区聚焦（`focus`）、变得可见、变得不可见（看着它直到切走也算用过）；终端输出不算。因为切走那一刻也算一次，看不见的终端实际按最近一次切走的时刻排序，按键与聚焦只影响切走之前的那一段。
  - 什么时候判：打开会话、挂载、可见性变化、会话结束时各判一次；另排**一个**定时器到最早的那个「满 TTL」时刻（`toEvict` 返回 `recheckAt`），不轮询。
  - WebGL 不再单独设预算：WebGL 只在活终端上，LRU 之后要么活终端 ≤ 8，要么看不见的全被淘汰，原 `glToRelease` 再也挑不出东西，`glBudget.ts` 删除。可见的超过 Chromium 的 16 个上下文时照旧由「WebGL 上下文用尽」兜底。
  - 恢复：被淘汰的终端再次可见时在 layout effect 里新建 xterm（`Engine`），照常经握手闸门连接，握手带 `history=5000`（WB2），服务端重放屏幕与滚动历史；首屏要等重放到达（verify-crew 记下切回到 `live` 与画面出字的延迟）。没被淘汰的照旧留着画面与 WebGL，切回第一帧不空白。
  - 行为变化（被淘汰的终端切回后，2026-12-07 接受；没被淘汰的终端没有）：滚动位置回到底部、选区丢失；用户用右键「Clear」清掉的本地历史会被 hc 的 history 重放回来；超过 hc 存下的 history（`HISTORY_LINES`，5000 行）的本地滚动缓冲丢失；第一帧是空白，直到重放到达。
  - 验收：`liveBudget.test.ts::nothing is evicted while three or fewer terminals are open`、`liveBudget.test.ts::over the live budget the least recently used hidden terminal is evicted first`、`liveBudget.test.ts::a hidden terminal idle past the TTL is evicted`、`liveBudget.test.ts::visible terminals are never evicted, even past the budget`、`liveBudget.test.ts::TTL eviction stops at three live terminals`、`liveBudget.test.ts::the next check is due when the oldest hidden terminal reaches the TTL`、`liveBudget.test.ts::output alone does not count as activity`；verify-crew：10 个 shell 标签各自持续输出，`.term-host .xterm` 数 ≤ 8、serve 记下的打开着的终端流 ≤ 可见数；被淘汰的切回后能向上滚到切走前的输出；只开 3 个时三个都留着 xterm。

- **会话不属于 React 组件**：xterm 实例、WebGL、WS 都归 `TermSessions`，面板移动（换父节点、移到别的标签页）时视图卸载再挂载，服务把 `terminal.element` 搬到新挂载点（`host.appendChild`），连接不断。
- **spike 结论（WK1，2026-11-30，成立，不走退路）**：把开着的终端的 `terminal.element` 搬到新建的挂载点（换位置、换尺寸）后——
  - Chromium（Playwright headless，`data-renderer="webgl"`）：WebGL 上下文没丢（`isContextLost()` 为假），画布数不变；之后逐键键入的字节到了 hc（假 hc 的 `input 73 70 69 6b 65`），回显画在新位置上（截图）。
  - webkit2gtk 2.52（python gi + Xvfb，`data-renderer="webgl"`）：上下文没丢；用粘贴事件走 xterm 的输入路径，字节到了 hc（`input 776b`）。本机截不了 WebKitGTK 的画面（缺 pycairo、x11grab 是黑屏），**像素未核对**。
  - WebView2：本机没有 Windows，**未测**；它与 Chromium 同一个渲染引擎，WK2 在桌面外壳实机补一次。
  - 注意：元素离开文档再插回时文本框失焦。所以面板挂到新位置后，聚焦的面板要再调一次 `focus()`（`TermPane` 在挂载与换终端时都会调）。
  - 证据在仓库外：`crew-rs-runs/2026-11-30-senior-fe-wk1/evidence/spike/`。
- **会话生命周期由模型驱动**（WK2 阶段 A，架构评审 W1）：`useWorkspace` 每次提交后比较上一份和这一份工作区，`removedContents` 里的内容交给 `PaneKind.dispose`；终端的 `dispose` 调 `termSessions.release(address)`。`TermPane` 卸载只 `unmount`，句柄上没有 `release`。面板移动、标签页停放时组件会卸载再挂载，那不是结束。
- **xterm 跟着格子走**（WK2 阶段 A，架构评审 W4，取代 WK1 的 `spare` 槽）：`open(address, { slot: 面板 id })`。同一个格子里挂上新会话时，直接接手这个格子里上一个会话的 xterm 与 WebGL 上下文（旧会话断开连接、交出引擎），之后旧会话由工作区 `release`，那时它已经没有引擎可销毁。接手不靠计时器和 effect 先后，几个格子同时换终端也各接各的。新连接的第一批字节到了才在同一次写入里清屏 + 画新画面，保住 §4.23 的「切换实例不闪、不跳尺寸、不多开 WebGL 上下文」。没被接手的会话 `release` 时销毁 xterm，并 `loseContext` 交还上下文。
- **WebGL 字形图集合并后重传贴图、渲染器开关**（用户 2026-12-08：中文多、用久了部分字画成别的字的碎片；用户同日决定不上 xterm beta 线，先兜底，等上游正式版再升级并删兜底）：
  - 根因（已复现）：`@xterm/addon-webgl` 0.19 的图集页数到上限（`MAX_TEXTURE_IMAGE_UNITS`）时把 4 页合成一页、后面的页往前挪，`GlyphRenderer` 只比「第 i 格上次传的版本号 == 第 i 页现在的版本号」，版本号每页从 0 数，挪位后碰巧相等就不重传，取到别的字的碎片。单个终端也会中，多个终端共用一份图集（同字体、字号、配色、DPR）只是更早到上限。上游修复：xtermjs/xterm.js#5883（dc726a2a，全局单调版本号），连同 #6042（共用图集按渲染器各自失效）、#6043（页数不超过贴图单元）、#6055 / #6351（清空共用图集），截至 2026-12-08 只在 `0.20.0-beta.*`（配 `@xterm/xterm` 6.1.0 beta），没有正式版。
  - 兜底：`term/session/glAtlas.ts` 的 `AtlasWatch`。任一终端的 WebGL 插件发 `onRemoveTextureAtlasCanvas`（只在合并时发）→ 同一个微任务里对每个 WebGL 终端把 `windowOptions` 换成内容相同的新对象（`terminal.options.windowOptions = { ...windowOptions }`，公开 API）：xterm 按 `!==` 判选项变了，0.19 里任何选项变化都走 `WebglRenderer._handleOptionsChanged → _refreshCharAtlas`（配置没变，仍是同一份图集）→ `GlyphRenderer.setAtlas`，各格版本号记成 -1，下一帧全部重传，`RenderService` 同时整屏重画。选 `windowOptions` 因为它不含颜色、没有监听者。不重设 `theme`（评审 2026-12-08 P1-1）：`ThemeService` 会按主题对象整套重算颜色，冲掉程序用 OSC 4 / 10 / 11 设的配色，换了主题对象后 `Engine.apply` 的逐项比较也永远不等、每次改设置都再冲一遍。不用 `clearTextureAtlas`（会清空共用图集，0.19 里其他终端的顶点不跟着失效，见 #6055）；不用 Tabby 的私有 `_renderService.handleResize`（会把画布清掉一帧）。代价：每次合并每个 WebGL 终端重传一次全部图集页，真显卡上的耗时未测；合并发生的那一帧可能仍有错字，下一帧恢复。
  - **删除兜底**：守卫测试 `glAtlas.test.ts::the installed addon-webgl still lacks the upstream atlas fix, so AtlasWatch is still needed` 读装进来的 `@xterm/addon-webgl` lib，出现 `nextVersion`（dc726a2a 加的 `AtlasPage.nextVersion`；`0.20.0-beta.333` 的 lib 里已有）就失败。它失败时删掉 `AtlasWatch` 与这条测试，再按下面 `make web-mock` 的 `mockCjk` 步骤复核 0 个错像素。升级本身按 §2 走依赖变更。
  - 复现步骤（仓库里的是 mock 那一步；库级脚本与截图不入库，在 2026-12-08 的报告目录 `~/.crew/reports/term-glyph-atlas/`）：`make web-mock`，地址栏 `app.html?mockCjk=3000`（接上后每 16 ms 送 4 行彩色中文，种子按地址固定），打开 `carol-crew-rs` 等它送完，截终端区；再开 `app.html?mockCjk=3000&mockCjkFrom=2900&mockCjkBatch=100`（同一批字只一次送最后 100 行，图集不合并）截一张作对照，两张逐像素比。2026-12-08 实测（Chromium + swiftshader）：去掉兜底 42,625 个像素不同，有兜底 0。库级（4 个 xterm 6.0.0 + webgl 0.19.0，种子 1，400 批）：去掉兜底第 71 批起出现过期贴图、34,726 个像素不同，有兜底 0。
  - 渲染器开关：app.toml `terminal.gpu_acceleration`（§4.36.2），照 VS Code `terminal.integrated.gpuAcceleration`：`auto`（默认，用 WebGL，本页加载失败过一次就不再试，设置改了才清掉这个记录）/ `on`（总是试）/ `off`（DOM）。改了立刻套到开着的终端（卸下或加载 WebGL，再量行列）；`.term-host[data-renderer]` 跟着变。上下文丢失照旧退回 DOM、下次变为可见再试。设置页「终端」一节三个单选（同「光标样式」，Radix 里没有引入单选组原语）。
  - 其余时机对照 VS Code（`xtermTerminal.ts`）：字体变化、DPR 变化由 xterm / addon 自己换图集（配置含字体与 DPR），本页另有 `watchPixelRatio` 重新量行列；面板重新显示照旧重新量；VS Code 只在系统从睡眠恢复（`forceRedraw`）和 macOS 灰度字体切换时调 `clearTextureAtlas`，页面拿不到睡眠恢复事件，本项不做；页面不加载网络字体（没有 `@font-face`），不监听 `document.fonts`（VS Code 终端也不监听）。
  - 验收：`glAtlas.test.ts::an atlas merge re-sets every WebGL terminal's windowOptions once, after the current frame, with the same content`、`glAtlas.test.ts::an atlas merge leaves the theme object alone`、`glAtlas.test.ts::a terminal that dropped WebGL is no longer touched on a merge`、`glAtlas.test.ts::auto uses WebGL until it fails once; on always tries; off never does`、`glAtlas.test.ts::the installed addon-webgl still lacks the upstream atlas fix, so AtlasWatch is still needed`、`appToml.test.ts::gpu_acceleration takes auto, on or off and falls back to auto`；上面 mock 那一步去掉兜底有错像素、有兜底 0。
- **只有获得焦点的面板在连上时 `focus()`**（修 `TerminalView.tsx` 里每个终端连上就抢焦点的问题；断线自动重连也不再抢）；**缩放监听只有一份**（`keys/useKeyDispatch.ts`；改之前每个 `TerminalView` 各挂一份 `window` 捕获监听，多开 N 个时按一次放大 N 级）。缩放热键与 Ctrl+滚轮只在聚焦内容是终端时用来缩放终端；别的页面上同样的键不再交给浏览器做整页缩放，而是拦下（§4.29），Ctrl+滚轮的监听一直挂着（否则滚动事件已被终端接走，整页缩放拦不住）。
- **WK1 的工作区跟着 hash 走**（阶段 A 仍是这样）：`App` 把 hash 换算成 `Content`（终端带上在岗列表里的终端名）交给 `useWorkspace`，模型的 `follow` 算出下一份工作区：hash 指向一个内容 = 一次 `replace` 意图，然后只留当前标签页；hash 空了 = 关掉聚焦面板。为什么只留当前标签页：视图现在只画当前标签页，留着别的就是看不见却还连着的终端。去掉它们，离开终端页时会话由工作区结束，和改之前一样。`.sheet` / `.pane` 包装是 `display: contents`，外观不变。阶段 B 换成左栏、协作图直接发意图，hash 只做镜像，`follow` 删掉。
- **员工页从内容取名字**（WK2 阶段 A，架构评审 W3）：员工页渲染 `{kind: "staff", name}` 里的名字；`PaneDeps.staff.detailOf(name)` 按名字给详情，`App` 按 `staffIn(ws)` 的名字去取，不看 hash；删除也用内容里的名字。以后员工页在后台常驻时，hash 跟着聚焦变成 `#term/…`，员工页的数据和未保存的编辑都不跟着换。
- 阶段 A 的验收测试：
  - 模型：`sheets.test.ts::each sheet remembers its own focused pane`、`sheets.test.ts::whole-page content gets its own sheet; opening it again switches to that sheet`、`sheets.test.ts::a terminal opened from a page sheet gets a tab of its own`（交互模型 v2 V1 改写，原「a terminal opened from a page sheet goes to the most recently used split sheet」）、`sheets.test.ts::opening content that is open nowhere adds a tab and never replaces a pane`（交互模型 v2 V1 改写，原「a terminal replaces the focused pane of the split sheet and keeps the pane id」）、`sheets.test.ts::a terminal's name is filled in but never dropped`、`sheets.test.ts::removedContents lists what left the model, which is what the workspace disposes`、`sheets.test.ts::each staff member gets their own tab and reopening one jumps to it`（交互模型 v2 V1 改写，原「the staff page is whichever staff content is in the workspace, not the address bar」）；
  - 接法守卫：`lifecycle.test.ts::the workspace ends what leaves the model: useWorkspace disposes removedContents`、`lifecycle.test.ts::TermPane only mounts and unmounts; its handle cannot end the session`、`lifecycle.test.ts::the staff page takes its name from the content, not from the address bar`。
- 阶段 A 评审的跟进（WK2 阶段 B 开头）：格子登记抽成纯函数 `term/session/slots.ts`。会话换格子时，旧格子的登记不再指着它；交出 xterm 前核对它确实还在这个格子里，所以两个面板对换内容时谁也拿不走对方的 xterm（`slots.test.ts::two panes swapping their terminals both keep their own xterm`、`slots.test.ts::a session that moved away is never a donor for its old pane`）。关闭聚焦的面板后，焦点给补位那棵子树的第一个面板（`tree.test.ts::the heir of a closed pane is the first pane of the sibling that takes its place`）。
- **阶段 B 的落地**（WK2，2026-11-30）：
  - 工作区为准，地址栏是镜像：左栏、协作图、标题栏都直接发 `OpenIntent`；外部改 hash（直达链接、后退、verify-crew）= 对它的内容发一次 `replace`。`follow` 已删。cookie 读完之前不处理地址栏的初始内容，处理完之后才开始写镜像，所以直达链接不会被恢复出来的布局盖掉，也不会一上来被清掉。
  - 布局 cookie v1 的实际格式：`{"v":1,"active","mru":[标签页 id，最近用过的在前],"sheets":[{"id","f":聚焦的面板 id,"n":节点}]}`；节点同上文。超过 3000 字节时按 `mru` 从后往前丢，当前标签页留着。读的时候重复的面板 id、两页开同一个终端、空地址、超过 8 格的整页都不要，别的照常（`workspace/model/serialize.ts`）。
  - 恢复后按名接回：要等恢复出来的布局真正生效（`restored`）、在岗列表也回来之后才做，在这之前恢复出来的终端面板一律等着、不握手。按名接不回的显示「这个终端已经不在了」+「关闭面板」，不握手。
  - 视图是平铺的：分屏标签页的每个面板按 `rects` 绝对定位，都是标签页容器的直接子元素、按面板 id 作 key。拆分只是多一个兄弟，原来的面板不重新挂载，连接也不断（实测拆分后原面板收到的是一条 resize，不是重连）。分隔条外面包一层盖住整个拆分节点的 `.pane-split-box`（不接指针），`Divider` 按它的尺寸换算比例。
  - 所有标签页都渲染（B1）。WK2 还没有标签栏，所以员工页、设置离开就关（`dropInactivePages`，未保存检查照旧在离开前问）；分屏标签页留着、看不见时停放。WK3 加了标签栏，`dropInactivePages` 已删除：整页标签页常驻，未保存检查只在换员工、关标签页两处问。
  - 标题栏的分屏按钮在 WK4（WB1 新开 shell）之前改为在新格子里打开协作图（WK4 起是「在这个格子里新开一个 shell」，见「阶段 D 的落地」）；标题栏右键是「向右 / 向下分屏打开协作图」、内容自己的项（终端：「退出」，和左栏同一个动作、不确认）、「关闭面板」。左栏实例行 / 组头右键多「向右分屏打开」「向下分屏打开」。
  - 握手闸门（`term/session/gate.ts`）：同一时刻只握手一个，上一个 open 或失败后再连下一个；排队的会话里等着拿焦点的排在前面。同一帧里谁先量出尺寸谁先拿到闸门，所以「先连聚焦面板」是近似的。
    - 上限 3 秒（架构评审 R2）：一个握手 3 秒内没有结果（serve 卡在一个慢的 attach 上），闸门就交给下一个。原来那个照旧等自己的结果，不报错，`.term-stage[data-state]` 停在 `connecting`；之后它 open 或失败都只影响它自己，不再碰闸门。
    - 单测：`gate.test.ts::a handshake stuck past the timeout no longer holds up the panes behind it`、`gate.test.ts::one handshake at a time; the focused one goes first when the gate frees up`、`gate.test.ts::a finished handshake cancels its timeout`、`gate.test.ts::ended sessions are skipped and never hold the gate`。
  - 网页 shell 不按名接回，只按地址（架构评审 R1）：`shell-<n>` 取最小的空号，hc 重启后新开的 shell 又叫 `shell-1`，按名接回会接到别人的新 shell 上，而 shell 格关闭即结束。恢复时同名的在线终端是 shell（`/api/instances` 的 `shells` 里）就不接，那一格按「已经不在了」处理；员工实例照旧按名接回（名字由 `crew revive` 刻意保留）。cookie 格式不变：shell 的内容就是 `{kind:"term", address, name}`，「是不是 shell」运行时由 `shells` 决定。WK2 的 `rebind` 已经这样判断（`LiveTerminal.shell`），WK4 接入 `shells` 时照此保持。单测：`sheets.test.ts::a page-opened shell is matched by address only, never rebound by name`。
  - Ctrl+Shift+W 提前到 WK2：只在有聚焦的格子时在捕获阶段拦下，关闭聚焦格子所在的整个标签页（固定页不关；员工页先过未保存检查；页里有员工格时不结束里面的 shell，用户 2026-12-04）；Ctrl+W 照常发给程序。
  - 验收测试：`tree.test.ts::splitting a pane puts the new pane to the right or below, half and half`、`tree.test.ts::ratios are clamped to 0.1-0.9 and to the minimum the view asks for`、`tree.test.ts::pane rectangles tile the whole sheet`、`tree.test.ts::neighbours are found by the edge they share`、`sheets.test.ts::opening to the right or below splits the focused pane and focuses the new one`、`sheets.test.ts::a full sheet of 8 panes opens a new tab instead of splitting or replacing`（交互模型 v2 V1 改写，原「a full sheet of 8 panes replaces instead of splitting」）、`sheets.test.ts::clicking a pane focuses it and makes its sheet current`、`sheets.test.ts::divider ratios are set through the model and clamped`、`sheets.test.ts::whole pages stay open once you leave them (WK3), and switching back keeps them`、`sheets.test.ts::restoring rebinds terminals by name and reports the ones that are gone`、`sheets.test.ts::a thirteenth tab closes nothing`（交互模型 v2 V1 改写，原「at most 12 sheets: a new one closes the least recently used」）、`serialize.test.ts::a workspace round-trips through the cookie value`、`serialize.test.ts::12 sheets of 8 panes stay within the 3000-byte budget, keeping the current sheet`、`serialize.test.ts::a broken, unknown or hostile cookie gives an empty workspace`、`serialize.test.ts::the cookie name is crew-ws- plus the FNV-1a hash of the project root`、`bindings.test.ts::Ctrl+Shift+W closes the whole tab, Ctrl+W still reaches the program`、`sheets.test.ts::Ctrl+Shift+W on a split tab closes the whole tab, pinned tabs stay`、`sheets.test.ts::close-tab targets the whole tab, close-pane keeps to the focused pane`、`rowActions.test.ts::row_menu_items_offer_splits_before_stop_when_the_sidebar_asks`。
  - 8 个面板同时恢复（flow 夹具里的 8 个终端）：`/api/instances` 最长 6 ms，用的是假 hc；真实 hc 下的数字还没量。WB3 已作废，由 §4.27 取代（2026-12-02）。
- **阶段 C 的落地**（WK3，2026-12-01）：
  - 标签栏在顶栏里（`workspace/view/SheetBar.tsx`）：`App` 把每个标签页的名字（`tabLabel`：员工页 title 加员工名、终端用左栏的叫法、协作图 / 设置用界面文案）和四个动作传进去，视图层不认员工和终端。句柄：`.sheet-tab[data-sheet][data-active]`、`button.sheet-tab-name`、`button.sheet-tab-close`、`#new-tab`。
  - 模型新增 `activate(sheetId)`、`cycle(step)`、`cycleTarget(step)`（有没有可切的，与拦不拦分开）、`closeSheet(sheetId)`、`sheetContent(sheet)`；`OpenIntent.where` 多了 `"tab"`（「新标签页打开」总是新开一个标签页，该内容已经开着就切过去、不新建）；`dropInactivePages` 删除，整页标签页常驻。
  - 未保存检查收窄到两处：`App` 的 `select`（员工标签页里换员工，看 `staffIn(ws)` 现在是谁）与 `closeTab`（关标签页，逐个 `paneCanClose`）。`openContent` 不再问。
  - 快捷键：`bindings.ts` 的 `captureCommand` 在有聚焦内容、没有弹层时拦 Ctrl+Tab / Ctrl+Shift+Tab（`cycle-tab`）与 Ctrl+Shift+T（`new-tab`）；Ctrl+T 与单按 Tab 照旧发给程序（传统编码里它们与带 Shift 的组合是同一个字节，不拦就是发给程序）。帮助弹层列出这两个组合。Ctrl+Tab 两个平台都认 Ctrl（macOS 上 Cmd+Tab 归系统，`new-tab` 仍用 `mod`）。捕获阶段的命令一律吞掉，与执行方是否真的处理无关（`captureAction`）：`run` 返回 `false` 时放行会把 Ctrl+Tab 的 `0x09` 漏进终端，只有一个标签页时尤其明显。
  - 「＋」与 Ctrl+Shift+T 在 WK3 里只提示一句（当时 WB1 还没合并）；WK4 已换成真正的意图（见下面「阶段 D 的落地」）。
  - `#search` 与四个图标按钮都在左栏底部的 `shell/AsideFoot.tsx`（id 不变，`/` 走 `App` 的 `focusSearch`，左栏收起时先展开再聚焦）；按钮只有 `shell/NavButtons.tsx` 一份，所以这些 id 始终唯一。左栏收起时图标行跟着收起（用户 2026-12-01），顶栏只剩展开按钮、标签、招聘（`crew` 标识也随左栏收起，见 `shell/layout.test.ts` 的 `a collapsed sidebar leaves the top bar with just the expand button`）。标签的未保存圆点靠 `widgets/dirty.ts` 的 `subscribeDirty` / `useDirtyOwners`：登记时显式带员工名（`markDirty(key, label, owner)`，不再从 key 里切），登记与注销各通知一次，同一 key 同一文案同一员工重复登记不通知。
  - 左栏「已打开」标记：`App` 把 `contents(ws)` 的内容键集合传给 `InstancesPane`，实例行、组头行与 shell 行都有 `data-open="1"`（行的悬停提示里的「已打开」随悬停提示一起删了，用户 2026-12-09）；**不再画小圆点**（用户 2026-12-02：打开标签页时不要那个黄色 dot，`.open-mark` 已删，样式钩子只剩 `data-open`）。
  - 验收测试：`bindings.test.ts::Ctrl+Tab and Ctrl+Shift+Tab cycle tabs, and Ctrl+Tab still reaches the program`、`bindings.test.ts::Ctrl+Shift+T asks for a new tab, Ctrl+T reaches the program`、`sheets.test.ts::opening in a new tab always adds a sheet, even with a split sheet to reuse`、`sheets.test.ts::clicking a tab activates it and Ctrl+Tab walks the tab order and wraps`、`sheets.test.ts::closing a tab removes its panes and remembers which content is on its tab label`、`rowActions.test.ts::row_menu_items_put_the_new_tab_before_the_splits_when_the_sidebar_asks`、`dirty.test.ts::dirty keys are announced once per change, and the tab dot can read them`、`dirty.test.ts::dirty owners name the staff whose page is open, not a slice of the key`、`bindings.test.ts::Ctrl+Tab is Ctrl on macOS too, because Cmd+Tab belongs to the system`、`bindings.test.ts::一条捕获阶段的命令照样吞掉，就算执行方说自己没处理`、`sheets.test.ts::cycleTarget has nowhere to go with a single tab, and names the neighbour otherwise`、`settingsPage.test.ts::顶栏的稳定句柄都还在（verify-crew 靠它们）`。
- **阶段 D 的落地**（WK4，2026-12-01）：
  - 新开 shell 只有一条路：`App` 的 `openShell(where, from = current)` 调 `POST /api/terminals`（`api.terminal.open(cwd)`，`web/src/api/endpoints.ts`），起点目录由 `web/src/shell/shells.ts` 的 `startDir(content, instances)` 从那个终端的 `cwd` 算（协作图、员工页、设置、空工作区给 `null`，服务端用项目根）。成功后把返回的地址当终端内容打开（内容键 `term:<地址>`，连开两次不互相顶掉），并立刻重读一次 `/api/instances`，左栏「Shell」一组不用等 3 秒轮询。`openingShell` ref 挡住双击「＋」/ 连点分屏按钮的并发请求。失败用常驻错误 toast（`openFailure`：`没能新开 shell：<message>（提示：<hint>）`），不弹确认。
  - 三个入口都走它：「＋」（`#new-tab`）、Ctrl+Shift+T（`new-tab` 命令）、标题栏的「向右 / 向下分屏」（`WorkspaceView` 新增 `onSplit(leafId, direction)`，视图层只报告往哪边拆，`App` 先 `splitFrom(ws, leafId)` 取被点那一格的内容、再 `focus(leafId)`、再 `openShell(direction, from)`——`focus` 要下一次渲染才生效，读「当前聚焦的内容」会拿到上一个格子（WK4 评审 I2））。
  - 「是不是 shell」只有一个来源：`/api/instances` 的 `shells`（`shellAddresses(instances)` → 地址集合）。刚开出来、还没被轮询收进去的地址由 `withOpenedShells(listed, opened)` 并上（`App` 的 `openedShells` 只装 `POST` 回来的那几个，`/api/instances` 一旦列出或地址消失就去掉）：`POST` 一回来格子就画在界面上，这段空窗里不能画成查看格——否则用户一点 × 就把一个 shell 留在身后。格的关闭语义按它定：`App` 的 `terminalTitle` 给出 `shell: true` 与 `closes: "end"`，`PaneTitleBar` 画「shell」标签和电源图标（`data-closes="end"`，提示「关闭并结束这个 shell」）；查看格仍是 `×` + `data-closes="detach"`。
  - 关一个面板：`App` 的 `closePane(leafId)`——先 `workspace.close(leafId)`（面板立刻移除），再对 shell 格 `void endTerminal(address, [address])`（乐观退出：左栏行同一帧消失，kill 在后台跑）；已经自己退出的 shell（`goneAddresses`）只移除格子、不再调 kill。标题栏的 ×、右键「关闭面板」都走它；Ctrl+Shift+W 走 `closeTab`（用户 2026-12-04）。「命令关哪一层」在 `workspace/model/sheets.ts::closeTarget`（`close-tab` → 整页，`close-pane` → 一格），`App` 只按结果分派。
  - 关一个标签页：`closeTab` / Ctrl+Shift+W 先逐个格子 `paneCanClose`（员工页的未保存检查；没过就留着这一页、其余照关）。检查通过后按**此刻**的标签页、`shells`、在岗集合与「正在结束」集合重算要结束哪些：`shellsEndedWith(sheet, shells, onDuty, pending)` 对含员工格的页（`sheetHasStaff`）给空表，其余页是页里的 shell 格（正在结束的地址跳过）。都不确认（C3，2026-12-01 取代确认框）：先 `closeSheet`，再对每个算出来的地址 `void endTerminal(address, [address])`。
  - 左栏「Shell」一组：`InstancesPane` 在在岗树下面画 `#shell-head` / `#shells`，行是等宽的名字 + 淡色 cwd，`data-address` / `data-open` 与实例行一致，点击打开、右键同一个菜单（没有「打开档案」——shell 不属于员工）。`shells` 读不到（`null`）时画「读不到 Shell 列表。」，「正在结束」集合里的地址同样先不画（`shellRows`）。同一个地址已经在岗区列着（网页 shell 里前台 `crew run`，§4.8）时 Shell 组不再画一遍（`shellRows` 第三个参数），它仍在 `shells` 里，关闭照样结束这个 shell；会话退出、label 摘掉后实例行消失，Shell 行按原名或 `alias` 回来。
  - 滚动历史：`term/size.ts` 的 `streamPath(address, size, history = HISTORY_LINES)`、`historyLines(scrollback) = min(scrollback, MAX_HISTORY)`（`MAX_HISTORY = HISTORY_LINES = 5000` 是 serve 的上限）；`TermSessions` 的 xterm `scrollback` 与握手带的 `history` 都从 `app.toml` 的 `terminal.scrollback` 来（§4.36.2），没读到时用 `SCROLLBACK = HISTORY_LINES`。每次连接都带（首次打开、停放后恢复、断线重连都走 `streamPath`），所以切走再切回能往上滚到切走前的输出；服务端把历史放在数据通道、按握手的 `cols` 重排，第一帧仍是 RIS，不会重复。
  - 空状态文案改成「从左栏选一个终端，或按 {keys} 新开 shell。」（全部关完时；员工页自己的空状态不变）。`{keys}` 由 `shell/platform.ts` 的 `isMac()` 给出 `Cmd+Shift+T` / `Ctrl+Shift+T`（WK4 评审 P2-2）。
  - toast 的持有者在 `main.tsx`（`shell/ToastProvider.tsx`）而不是 `App` 的返回值里：`App` 自己调 `useEndTerminal`（关 shell 格、关标签页、标题栏右键「退出」），而组件读不到自己返回值里提供的 context，`useToast()` 会退化成默认的空函数，结束失败的提示被吞掉（WK4 评审 I1）。`App` 只 `useToast()` 读；`ToastProvider.test.ts` 断言这层结构（`<App />` 在 `<ToastProvider>` 里、`App` 不写 `ToastContext.Provider` / `createContext` / `<ToastHost`）。
  - `openedShells` 的清理也去掉 `goneAddresses` 里的地址：自己退出的 shell 留在表里会让下一次关格子对着死地址发 `kill`、白弹一次 404（WK4 评审 P2-3）。
  - 夹具与文档：`references/hc-fixtures/flow/shells.json`（`t30s` = `shell-1`，cwd `/tmp`）、`get/t30s.json`（`crew.shell=1` + 包装命令 argv）、`ls.json` / `ls-all.json` 里 `t14m` 带 `cwd: /tmp`（`ws-new-shell` 用它断言 `--cwd`）；`crew-verify` 的 `hc_fixture_env` 在夹具里有 `shells.json` 时把 `FAKE_HC_LS_SHELL_REPLY` 交给假 hc（这两个脚本在任务范围之外，报告里已声明）。verify-crew 的 `features/workspace.md` 新增 `ws-new-shell`、`ws-shell-group`、`ws-shell-close`、`ws-shell-tab-confirm`、`ws-history`、`ws-end-failure`（I1 的失败路径：桩掉 `kill` 返回 404，断言 `#toast` 有 `err` 类且不 hidden）。
  - 验收测试：`shells.test.ts::a page shell closes its pane, everything else only detaches`、`shells.test.ts::shellRows hides a shell that is being ended and keeps the list object when nothing is hidden`、`shells.test.ts::a shell is recognised by the address list, and its name falls back to the address`、`shells.test.ts::a new shell starts in the cwd of the terminal the page is looking at`、`shells.test.ts::closing a tab with shells asks nothing and ends exactly those shells`（交互模型 v2 改名，原「closing a tab names only the shells it would end, in pane order」）、`shells.test.ts::a shell that would not open says why and what to try, like the other terminal failures`、`shells.test.ts::a shell opened from the page counts as a shell before /api/instances catches up`、`shells.test.ts::a split takes the cwd of the pane that was split, not of the pane focused before it`、`ToastProvider.test.ts::toast 的持有者包住 App，App 自己只读不提供`、`size.test.ts::history asks for the scrollback but never more than MAX_HISTORY`、`pendingEnd.test.ts::a page shell counts as listed, so ending it is not confirmed until the shell list drops it`、`shells.test.ts::a shell claimed by a staff member takes the staff's name on its tab, not the shell name`、`shells.test.ts::the tab goes back to the shell name after the claim ends`。
- **阶段 E 的落地**（WK5，2026-12-01）：
  - 三种拖拽的载荷都是一种 JSON，放在 `dataTransfer` 里（`workspace/model/drag.ts`）：`ROW_TYPE`（左栏行，`{kind:"row", address}`）、`PANE_TYPE`（标题栏，`{kind:"pane", sheetId, leafId}`）、`SHEET_TYPE`（标签页，`{kind:"sheet", sheetId}`）。调序的键仍留在 React 状态里（`useRowDrag`），`dataTransfer` 只是让工作区那边的落点读得到是谁在拖；`decodeDrag` 对坏数据、缺字段、不认识的 kind 返回 `null`，不抛。落点算法是两个纯函数：`dropSide(box, at)` 取最近的一条边（距离相等时按左、右、上、下），`dropIndex(from, over, after)` 算标签页的最终位置（拖走之后后面的标签前移一格）。
  - 模型层（`workspace/model/`，只有纯函数）：`tree.ts` 的 `placeBeside`（把一格按边拆开，`left`/`up` 放前面）、`moveLeaf`（同标签页内换位置，保留叶子 id）；`sheets.ts` 的 `shiftPane`（与左/右邻格交换）、`moveSheet`（标签页换序）、`movePane` / `movePaneToSheet`（跨标签页移动，目标用新叶子 id、源标签页空了就一起关掉）、`tabStepTarget`（上/下一个能接的标签页：跳过整页标签页、跳过已满的）、`sheetOf`。`OpenIntent` 加了 `left` / `up` 与 `at`（拆哪一格、用哪一格所在的标签页），所以「把左栏行拖到格子右边缘」就是 `openContent(content, side, at.leafId)`——一次意图，不经过两段状态。
  - 视图层：`WorkspaceView` 新增 `drag: WorkspaceDrag`（`dropRow` / `movePane`）与 `shiftSteps` / `tabSteps`（右键项的禁用态）、`onShiftPane` / `onMoveToTab`；格子上挂 `onDragOver` / `onDrop`，落点画 `.pane-drop[data-side]`（那一半亮起来 + 一条强调线）；`PaneTitleBar` 的标题栏 `draggable`，拖起来带 `PANE_TYPE`；`SheetBar` 的标签页 `draggable`（`SHEET_TYPE`），也能接 `PANE_TYPE`（拖到标签上 = 移到那个标签页），拖动中 `data-drag`、落点 `data-drop`。
  - 每个拖拽都有等价操作：左栏行本来就有右键「新标签页打开 / 向右分屏打开 / 向下分屏打开」（`rowActions.ts`，WK3/WK4 已有）；面板标题栏右键新增「与左格交换 / 与右格交换」（`move-left` / `move-right`，到边了禁用）与「移到上一个 / 下一个标签页」（`tab-prev` / `tab-next`，`tabStepTarget` 为空时禁用）；标签页右键「标签页左移 / 右移」（`data-id` 同左）与 Alt+← / Alt+→（标签页名上）。
  - 不重建终端：同标签页内移动保留叶子 id，React 不会卸载格子；跨标签页移动时内容键没离开工作区（`removedContents` 只看整个工作区），终端会话留着，`TermSessions.attach` 把 xterm 的元素搬到新挂载点。实测：一次 1280×800 的会话里开 `t14m` → 把 `t15a` 行拖到右边缘 → 把 `t14m` 的标题栏拖到 `t15a` 右边 → 新开 shell 标签 → 标签重排，`hc.log` 里每个地址恰好一条 `terminal.attach`（`t14m`、`t15a`、`t9` 各 1）。
  - 落点的守卫在模型里：`sheets.ts` 的 `canTakePane(ws, sheetId)`（这一页不是整页标签页、且还没到 8 格）是唯一判断，`movePane`（跨页时）、`movePaneToSheet`、`tabStepTarget` 都走它；视图的 `SheetBar.onTabDragOver` 只负责「不显示可以放下」（不 `preventDefault`），不承担拒绝。拖到整页标签页或满 8 格的标签页 = 原样返回，不留坏布局（WK5 评审 P0）。
  - 坏布局的恢复：`serialize.ts` 的 `migrate` 不再整页丢弃，而是用 `tree.ts` 的 `keepLeaves` 把这一页截到能要的格子——整页标签页只留那一格（被拖成「员工页 + 终端」的恢复回整页）、分屏页按顺序留前 8 格、撞了内容键的格子去掉；只有一格都留不下才丢这一页。这样一页 9 格不再把只有一页的工作区清空。
  - 四个方向都能换位置：`shiftPane(ws, leafId, side)` 收 `Side`，标题栏右键有「与左格 / 右格 / 上格 / 下格交换」（`move-left` / `move-right` / `move-up` / `move-down`），到头置灰（WK5 评审 P2-1）。
  - 快捷键能发现：标签页名按钮带 `aria-keyshortcuts="Alt+ArrowLeft Alt+ArrowRight"`，帮助弹层列出「Alt+← →：标签页左移 / 右移」「Shift+F10：标签页 / 面板的操作菜单」（WK5 评审 P2-2）。
  - 已经开着的终端行拖到某一格边缘：走「同一终端全工作区只开一次」，结果是切到它原来的格子而不是搬过来，与右键「向右分屏打开」一致（WK5 评审 P2-3，保持现状并在 verify-crew 文档里写明）。
  - 验收测试：`drag.test.ts::a row payload and a pane payload round-trip and pick their own drag type`、`drag.test.ts::garbage, unknown kinds and half-filled payloads decode to nothing instead of throwing`、`drag.test.ts::the drop side is whichever edge of the pane is nearest, with a fixed order on ties`、`drag.test.ts::a tab dropped on another one lands on the slot the pointer is over, accounting for the gap it leaves`、`tree.test.ts::placing a leaf beside another one splits that leaf in the direction the side asks for`、`tree.test.ts::moving a leaf keeps its id and the sibling takes over where it was`、`sheets.test.ts::dragging a tab to another slot reorders the sheet list, and an out-of-range slot clamps`、`sheets.test.ts::dragging a pane onto another pane's edge moves the content and leaves the pane ids unique`、`sheets.test.ts::dragging a pane inside its own sheet reorders the tree without changing ids`、`sheets.test.ts::keyboard equivalents swap a pane with its neighbour and move it into the next tab`、`sheets.test.ts::moving to the previous or next tab skips whole-page tabs and tabs that are already full`。
- **协作图铺满时的 Esc**：铺满状态从组件挪到 `flow/fullscreen.ts` 的模块里（`exitFullscreen()`），`keys/` 算出 `escape` 命令，经注册表交给协作图内容；离开协作图时复位（同改之前）。

依赖方向（`web/src` 内的相对 import；箭头 = 可以 import）：

| 模块 | 可以 import | 不可以 |
|---|---|---|
| `workspace/model/` | 只有自己 | 其它一切（含 React） |
| `workspace/registry.ts` | `workspace/model/`（类型） | `pages/`、`term/`、`flow/`、`panes/`、`api/` |
| `workspace/view/` | `workspace/model/`、`workspace/registry.ts`、`keys/`（命令类型）、`keymap/`（按钮提示的键位，§4.39.6）、`i18n/`、`widgets/` | `pages/`、`term/`、`flow/`、`panes/`、`api/` |
| `panes/` | `workspace/registry.ts`、`workspace/model/`（类型）、`pages/`、`term/`、`flow/`、`api/`、`i18n/`、`widgets/`、`shell/` | `workspace/view/` |
| `term/`（含 `session/`） | `prefs/`、`api/`、`i18n/`、`widgets/`、`editor/`、`shell/theme.ts` | `workspace/`、`panes/`、`pages/`、`flow/`、`keys/` |
| `prefs/` | `api/appConfig.ts`（类型）、自己 | `term/`、`shell/`、`widgets/`、`pages/`、`flow/`、`panes/`、`keys/`、`workspace/` |
| `keys/` | `keymap/`、自己 | 其它一切 |
| `keymap/`（命令表与认键，§4.39.6） | 只有自己（和 React 包） | 其它一切（含 `i18n/`） |
| `theme/`（界面主题，ADR 0009 §3.13） | 只有自己 | 其它一切 |
| `pages/`、`flow/`、`shell/`、`widgets/`、`editor/`、`api/`、`i18n/`、根目录的文件（`hooks.ts` 等） | 现有依赖照旧（只禁右列）+ `workspace/model/` 的意图类型；目录之间的环只许是例外表里那几条 | `workspace/view/`、`workspace/registry.ts`、`panes/`、`term/session/`、`keys/` |
| `App.tsx`、`main.tsx` | 全部 | — |

**检查**：`web/src/arch.test.ts`（`make web-test` 里跑，`node --test`）读 `web/src/**/*.{ts,tsx}` 的相对 import（不含测试文件），按上表判定，另查：
- 入口（先去掉注释再查）：
  - `keys/` 以外不许出现 `addEventListener("keydown" | "keyup" | "keypress" | "wheel"`、`.onkeydown =` 这类属性赋值，也不许写事件名算出来的 `addEventListener(变量…)`（查不了，一律不许）。这条只管我们自己的源码：第三方库内部注册的 `keydown` 不算「键盘入口」（Radix 的 tooltip / 菜单会在 `document` 上挂 4～5 个捕获监听，见 `~/.crew/reports/ui-lib-research.md` §五.3），它们和我们 `keys/` 的捕获监听并存；**唯一例外是 Esc**：提示（`.tooltip`）开着时 `@radix-ui/react-dismissable-layer` 会先 `preventDefault` 并关掉提示，我们的 `bubbleCommands` 见 `defaultPrevented` 就不发 `escape` 命令，所以悬停在带提示的按钮上时，面板的 Esc 动作要按第二下——协作图的全屏按钮除外，它把退出传给了 `Hint` 的 `onEscape`，一下就退（§4.14「悬停提示」，2026-12-09 评审 P1-1）；终端里的程序照常收到 Esc（xterm 的 keydown 不看 `defaultPrevented`，2026-12-07 评审 I5）；
  - `term/session/` 以外不许出现 `WebSocket`，`new window.WebSocket`、取别名都算；`term/session/` 以外对 `@xterm/*` 只许 `import type`，`import { Terminal as X }` 也算违规；
  - 任何地方都不许动态 `import()`（AGENTS.md 不拆 chunk；它也会躲过方向检查）。
- 传递：`workspace/*`、`keys/`、`keymap/`、`term/session/` 按文件追传递依赖，走到的每个模块都要在它自己的白名单里。经别的模块转手（re-export、再 import）走到禁区也算违规。
- 目录之间成环失败。成环按目录算，`term/session/` 算在 `term/` 里（表里是同一行）；方向仍分开判定（页面可以 import `term/`，不能 import `term/session/`）。
- 例外表（只豁免成环，不豁免方向规则；`arch.test.ts` 的 `EXCEPTIONS` 必须与这一行逐条一致，测试会读这里比对；要加一条先改这里，按 AGENTS.md 要 Commander 同意）：`widgets → pages`（`docSave.ts` 用 `StaffPage` 的 `Tab` 类型）、`widgets → shell`（`DocPane.tsx` 用 `Dialog`、`Toast`）。表里的边在代码里没了，测试失败，两边一起删。
- 判定逻辑是纯函数，测试里先用造出来的文件表单测（违规、例外、成环、过期例外、入口检查、解析不了的 import，以及动态 import、re-export 转手、靠加例外放行、属性赋值等绕过写法各一条），再对真实代码跑。
- WK1 的验收测试是 TS 测试，`arch_tests::plan_test_names_exist_in_code` 只查 Rust 的 `fn`，所以下面按「文件 + 测试标题」写，不写成 `a::b` 形式（写成那样会被当成 Rust 测试名、查不到而失败）：
  - `web/src/arch.test.ts` 的「web/src follows the dependency directions of PLAN §4.26」与判定函数的单测；
  - `web/src/keys/bindings.test.ts`（每个组合键；「Ctrl+S is never captured, so it still reaches a focused terminal's program」）；
  - `web/src/term/session/sessionState.test.ts`（断开后的重连、退避、快照、放弃）；
  - `web/src/workspace/model/sheets.test.ts`、`tree.test.ts`（打开即替换、内容键唯一、关闭补位、跟着 hash 走）。

#### 后端

**WB1 新开 shell**（DESIGN 第 29 条）：

```text
POST /api/terminals  {"cwd": "<绝对路径>" | null}   → 201 {"address":"t9","name":"shell-2","cwd":"/abs/dir"}
GET  /api/instances  → 多一个键 "shells": [hc ls 的终端行…] | null
```

- 归属：`src/serve/` 只做路由、§4.7 写请求校验（`Content-Type: application/json`、256 KiB；HTTP 模式另有 guard）、反序列化（`deny_unknown_fields`：带 `argv`、`env` 等字段 400）、序列化；判断在新的库模块 `src/shell.rs`（L3，可依赖 `infra`、`hc`）；调用 hc 只在 `src/hc/`。`git grep -nE 'run::launch|hc::run\(' -- src/serve/` 仍无输出。
- `shell::open(project, cwd)`：`cwd` 缺省或 `null` → `project.root`；给了就必须是绝对路径、存在、是目录（`canonicalize` 后的路径用于启动和回显），否则 `invalid`（400，什么都不调）。名字取 `shell-<n>`，n 从 1 起取 `hc::live_names()` 里没有的最小值（serve 主循环单线程，不会两个请求抢同一个名字）。
- `hc::shell_args` 的完整 argv（2026-11-30 用户同意，依据架构师调研 `crew-rs-work/reports/2026-11-30-architect-vscode-terminal-research.md` §4–5）：`run --bg --json --no-parent --name shell-<n> --cwd <dir> --label crew.shell=1 -- /bin/sh -c 'unset CREW_BIN CREW_CLAUDE CREW_CODEX CREW_HC CREW_HOME CREW_PI CREW_STAFF; exec "${SHELL:-/bin/sh}"' crew-shell`。`--` 之后是服务端常量 `hc::shell_command()`：hc core 的环境来自第一个拉起它的进程（可能就是 `crew serve`），所以先在终端进程里去掉 crew 自己的变量，再 exec core 环境里的 `$SHELL`，其它变量（PATH、密钥等）不碰。变量清单是 `src/hc/mod.rs` 的 `CREW_ENV_VARS`（放 `hc` 不放 `infra`：`"CREW_HC"` 字面量只许在 `src/hc/`）；`arch_tests::crew_env_literals_are_listed` 检查生产代码里出现的每个 `"CREW_…"` 都在清单里。原生 Windows（WB1-Win，2026-12-01 用户决定参考 VS Code，依据 `crew-rs-work/reports/2026-12-01-architect-windows-shell.md`）：走 `hc connect` 的 `terminal.run`（`hc::run_powershell` → `hc::powershell_spec`），参数是 `{argv: hc::powershell_command(<exe>), name: "shell-<n>", cwd, labels: {"crew.shell": "1"}, env: {}}`，**不传 `caller`**（没有父终端，同 unix 的 `--no-parent`）；argv = `[<exe>, "-NoLogo", "-NoExit", "-Command", "Remove-Item -Path Env:CREW_BIN,…,Env:CREW_STAFF -ErrorAction SilentlyContinue; $global:__crew_prompt = $function:prompt; function global:prompt { [Environment]::CurrentDirectory = (Get-Location -PSProvider FileSystem).ProviderPath; & $global:__crew_prompt }"]`（变量同 `CREW_ENV_VARS`；同一个 PowerShell 进程里先删变量、再装 crew 自己的 prompt 钩子，然后停在提示符，命令里没有引号）。钩子（复审 R2）：PowerShell 的 `cd` 不改进程 / .NET 的当前目录，不装钩子时 `[IO.Path]::GetFullPath('x')` 一直按起点目录解析，hc 自己起的 PowerShell 装了同类钩子；T3b 实测加钩子后跟着 `cd` 走。`hc get` / `hc ls` 的 `cwd` 字段不管有没有钩子都只是起点目录（Linux 上同样）；实时目录在 `hc get` 的 `foreground.cwd`，Windows 上要靠这个钩子才跟上 `cd`（2026-12-01 实测：不装钩子时一直是起点目录），网页经 `GET /api/terminals/<addr>/cwd` 读它（下面 WK4-cwd）。加钩子前的尾巴（只在未合并的 `feat/wb1-windows-shell` 上出现过，main 上 Windows 一直 409）不再认，没有需要兼容的旧网页 shell。`<exe>` 由 `shell::windows_shell(env, list, exists)` 按固定位置找、不查 PATH：`%ProgramFiles%\PowerShell\<N>\pwsh.exe`（目录名是整数的最大 N）→ `%LOCALAPPDATA%\Microsoft\WindowsApps\Microsoft.PowerShell_*\pwsh.exe` → `%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe`；都没有就 `refused`（409，hint：装 PowerShell 或在 herdr 里新开终端），什么都不调。不提供选 shell 的设置；用户 PowerShell profile 运行时还看得到 `CREW_*`（用户接受）。`hc connect` 失败时 502，hint 换成面向 shell 的（hc core 是否在、`<exe>` 能否在该目录启动）。
- 成功在 stderr 记一行 `crew: opened shell <address> in <cwd> (hc run, requested from the page)`。不写受管文件，所以不过凭据扫描、不持锁。
- 错误：cwd 不合格 400（hint：`pass an absolute path of an existing directory, or omit cwd to start in <项目根>`）；写请求校验 403 / 415 / 413；`GET /api/terminals` 405；hc 失败 502（hint 用 hc 给的）。
- `/api/instances` 的 `shells`：`hc ls --json --label crew.shell=1` 的 `terminals`，去掉远端地址，再按 argv 过滤（`hc::instances::page_shells`；每个地址的 `hc get` 结果按地址缓存在 `hc::ShellCache`，地址从列表里消失就清掉）（2026-11-30 用户同意，依据架构师调研 `crew-rs-work/reports/2026-11-30-architect-vscode-terminal-research.md` §4–5）；这一次调用失败时 `shells: null`，其余键照常（左栏「Shell」一组显示「读不到」）。
- 结束 shell：§4.23 第 16 项的「左栏列得出」扩成「crew 实例、它们的上级、`crew.shell=1`、本机、且 `hc get` 的 argv 是包装命令的终端」（`hc::is_page_shell` → `hc::page_shell_argv(平台, argv)`：unix 逐字等于 `hc::shell_command()`；Windows 上程序是 `pwsh.exe` / `powershell.exe` 的绝对路径（文件名不分大小写），其余 4 项逐字等于 `hc::powershell_command` 的尾巴，PowerShell 升级换路径后旧 shell 照样认得；`hc get` 在 Windows 上原样回读 argv 数组，WB1-Win T2 实测；kill 时对这一个地址现查 `hc get`，不用缓存）（2026-11-30 用户同意，依据架构师调研 `crew-rs-work/reports/2026-11-30-architect-vscode-terminal-research.md` §4–5）；判断仍在 `crate::hc::instances::stoppable`。只打了 label 的终端 409。
- 不加 CLI、不加 MCP 工具。
- **原生 Windows 的上线开关**（WB1-Win）：去掉 409 的前提是 `crew-rs-work/reports/2026-12-01-architect-windows-shell.md` §3 的 T1–T7 在原生 Windows 上全部通过；以后 hc 升级任何一项不再成立（尤其 T2 argv 原样回读），就恢复 409 并在这里写明是哪一项。联调脚本 `scripts/win-shell-e2e.sh`（不进 `cargo test`，最后一行 `win-shell-e2e ok`）：私有 `HC_SESSION`，经 `scripts/lib/win-hc-session.sh` 认领（起之前连不上、Windows 进程看得到这个会话名、起之后为空且 core id 与默认 core 不同、有这个会话名的命名管道，缺一条就什么都不 kill、只打印手工命令；认领后结束时 `hc server stop` 停掉它；`scripts/win-e2e.sh` 同样，复审 R1；`CREW_E2E_DRILL_DROP_SESSION=1` 演练 HC_SESSION 传不到时不碰用户 core）、core 由带 `CREW_HOME` / `CREW_HC` / `CREW_STAFF` 的客户端拉起；起交叉编译的 `crew.exe serve`，`POST /api/terminals`（起点目录带空格和中文）→ T1 屏幕上 `CREW_*` 为空、别的变量照留，T2 `hc get` 的 argv 与包装命令逐项一致，T3 `hc get` 的 cwd 与 `Get-Location` 一致，T4 labels 只有 `crew.shell=1`、`parent: null`，T7 伪造 label 的 PowerShell 不进 `shells`、kill 409 且仍 live，T6 kill 网页 shell 200 且 shell 里 `Start-Process` 起的和前台的子进程都随之结束；T3b `Set-Location` 到子目录后 `[IO.Path]::GetFullPath('x')` 落在子目录（hc get 的 cwd 只记录），T1 的正对照（不经包装命令的 PowerShell 里 `CREW_HOME`、`CREW_STAFF` 都在）；T0（不带 argv 时 hc 起的 `powershell.exe` 带它自己的提示符钩子）、T5（`env` 里值为 `""` 会删掉变量，`null` 被拒）只记录。2026-12-01 在只装了 Windows PowerShell 5.1 的机器上通过（hc 0.1.22）；PowerShell 7 与应用商店版那两支只有单测。
- 验收：`hc::tests::shell_argv_is_exact`；`shell::tests::open_refuses_a_relative_cwd`、`shell::tests::open_refuses_a_missing_or_non_directory_cwd`、`shell::tests::start_dir_defaults_to_the_project_root_and_canonicalizes`、`shell::tests::next_shell_name_skips_live_names`、`shell::tests::audit_line_names_the_address_and_directory`；`hc::instances::tests::stoppable_includes_local_shells`；`tests/serve_shell.rs` 的 `open_shell_runs_hc_with_exact_argv_and_logs_to_stderr`、`open_shell_without_cwd_starts_in_the_project_root`、`open_shell_needs_x_crew_request_and_same_origin`、`open_shell_rejects_unknown_fields_without_calling_hc`、`open_shell_maps_an_hc_failure_to_502`、`instances_lists_shells_and_survives_a_failed_shell_listing`、`kill_ends_a_shell_opened_from_the_page`（调用序列里 kill 之前多一次 `get`）、`kill_refuses_a_terminal_that_only_carries_the_shell_label`（只打 label 的终端 409、不调 kill；同一份数据在 `instances_lists_shells_and_survives_a_failed_shell_listing` 里不进 `shells`，且第二次轮询不再 `get`）；`hc::instances::tests::page_shells_keep_only_the_wrapper_argv`、`hc::instances::tests::is_page_shell_needs_label_local_address_and_exact_argv`、`hc::labels::tests::shell_cache_asks_hc_once_per_address_and_forgets_gone_ones`、`arch_tests::crew_env_literals_are_listed`、`arch_tests::crew_env_rule_flags_unlisted_names_in_production_code_only`，原生 Windows 上换成 `tests/serve_shell.rs` 的 `open_shell_on_native_windows_runs_powershell_through_hc_connect`（前两个 `open_shell_runs…`、`open_shell_without_cwd…` 与 502 那条不在 Windows 上跑；WB1-Win 另有 `hc::tests::powershell_shell_request_is_exact`、`hc::tests::powershell_shell_failure_hints_at_the_shell`、`hc::tests::page_shell_argv_accepts_both_powershells_on_windows`、`shell::tests::windows_shell_prefers_pwsh_then_windows_powershell`、`shell::tests::windows_shell_without_powershell_is_refused`，Linux 上也跑）；`tests/serve_api.rs` 的 `instances_come_from_fake_hc`（多一次 `ls --label crew.shell=1`、多一个 `shells` 键）；`tests/serve_term.rs` 的 `kill_refuses_a_terminal_the_page_does_not_list`、`kill_unknown_address_is_404_with_hint`（不是实例或组头时多问一次 shell）。假 hc：`ls --label crew.shell=1` 输出 `FAKE_HC_LS_SHELL_REPLY`，`FAKE_HC_EXIT_ON=ls-shell` 只让这一次失败。

**WK4-cwd 终端的当前目录**（架构师复核 K2，依据 `crew-rs-work/reports/2026-12-01-architect-review-wb1-windows.md` 文末「复核」；用户在聚焦终端里 `cd` 之后，新 shell 的起点应是那里，而 `/api/instances` 的 `cwd` 来自 `hc ls`，只有启动目录）：

```text
GET /api/terminals/<address>/cwd → 200 {"address":"t2","cwd":"/w/repo/src","source":"foreground"|"launch"}
```

- 来源：`hc get <address> --json` 的 `foreground.cwd`（前台进程此刻的目录，随 `cd` 变；hc 0.1.21 Linux 实测；hc 0.1.22 原生 Windows 上 PowerShell 的 `Set-Location` 只有装了 prompt 钩子才反映到这里，网页 shell 的包装命令带 crew 的钩子（WB1-Win），`scripts/win-shell-e2e.sh` T3b 断言 `/cwd` 给出 `cd` 之后的目录）；没有（终端已结束时 `foreground: null`，或字段缺失、为空串）就回退 `cwd`（启动目录），`source` 写 `launch`；两者都没有 502。判断在 `hc::TerminalCwd::from_info`（`src/hc/cwd.rs`），`hc::TerminalInfo` 多一个 `foreground`。
- 放行：和右键「退出」同一判定 `hc::instances::sidebar_terminal(address, Access)`（从 `stop` 抽出，`Access::End` / `Access::ReadCwd` 只换文案）：本机的员工实例、组头、网页 shell（label + argv）放行；远端地址 409、不调 hc；hc 不认识 404；认识但左栏不列（用户自己的终端、只打 label 的终端）409。放行网页 shell 时已经 `hc get` 过，目录直接用那次的结果，不再查第二次。
- hc 调用序列：员工实例 / 组头 = `ls --json --label crew=1` → `get <addr> --json`；网页 shell = `ls --label crew=1` → `ls --label crew.shell=1` → `get`；拒绝时以 `ls --all` 收尾、不读目录。
- 错误（都带 hint）：409 `terminal <addr> is on another machine`（hint：`ask the crew serve of that machine; …`）；404 `hc has no terminal <addr>`（hint：`reload the page; the instance list shows the addresses whose directory can be read`）；409 `… so the page will not read its directory`（hint：`… read other terminals with hc get`）；hc 失败 502；先过 `serve::guard`（没 token 401，不调 hc）；非 GET 405。只读，不过写请求校验。
- 不改 `POST /api/terminals` 的请求体（仍只有 `cwd`）。
- 前端（WK5 之后接线，2026-12-01）：格子标题栏的目录与新 shell 的起点目录都改成「此刻的目录」。读在 `web/src/api/endpoints.ts` 的 `api.terminal.cwd(address)`，只有 `api/` 层发这个请求；节奏在 `web/src/shell/liveCwd.ts`（纯函数）与 `web/src/shell/useLiveCwd.ts`：
  - （交互模型 v2 V3 起：终端自己报的 OSC 633 / OSC 7 当场生效，这一轮报过就以它为准、`/cwd` 的答复不用；回车后 150 ms 读一次（这一轮没报且没变时 500 ms 补读一次），只轮询当前标签页里的终端，聚焦格每 2 秒、其余 10 秒，接上后焦点格立刻读一次，见「交互模型 v2」；下面是 WK4-cwd 的原节奏。）聚焦的那一格换人（`focused` 变了）立刻读一次；其余终端每 `LIVE_CWD_MS`（10 秒）读一次，不跟 3 秒的 `/api/instances` 轮询——这个接口每次要一次 `hc ls`，每格每秒一个请求会把 serve 拖垮（架构师 K2）。同一个地址在飞时不重复发（`requestCwd`），在飞期间又来了一次回车就等这次答复回来再问（`settleCwd`）。
  - 要开新 shell 时（`＋`、Ctrl+Shift+T、分屏、右键「新标签页打开」）先读一次那个终端的目录，再把它作为 `POST /api/terminals` 的 `cwd`；分屏读的是被拆的那一格（`splitFrom`），不是上一次聚焦的格子。
  - 读失败（404 / 409 / 502 / 断网）静默退回 `/api/instances` 里的启动目录（`withoutCwd` 忘掉读到过的 + `cwdFor` 的兜底），不弹错误：目录只是锦上添花，但也不要一直挂着上一次读到的旧目录。
- 验收：`liveCwd.test.ts::the focused pane's directory is read first, then the rest on a slow timer`、`liveCwd.test.ts::switching focus reads that terminal right away even if it was just read`、`liveCwd.test.ts::a directory read back is kept per address, and a failed read changes nothing`、`liveCwd.test.ts::a failed read forgets the address, so the launch directory shows again`、`liveCwd.test.ts::the live directory wins, and the launch directory is the fallback when the read failed`；verify-crew 用真实 hc：在 shell 里 `cd` 子目录后，标题栏显示新目录，分屏新开的 shell 起点是子目录。
- 验收：`hc::cwd::tests::terminal_cwd_prefers_the_foreground_directory`、`hc::cwd::tests::terminal_cwd_falls_back_to_the_launch_directory`；`tests/serve_cwd.rs` 的 `cwd_of_a_staff_instance_is_the_foreground_directory`、`cwd_of_a_group_header_is_allowed`、`cwd_falls_back_to_the_launch_directory_when_hc_has_no_foreground`、`cwd_of_a_page_shell_reuses_the_ownership_check`、`cwd_refuses_terminals_the_page_does_not_list`、`cwd_unknown_address_is_404_with_hint`、`cwd_refuses_a_remote_address_without_calling_hc`、`cwd_needs_the_token_and_only_answers_get`、`cwd_maps_an_hc_failure_to_502`；`tests/serve_term.rs` 的 kill 测试不变（抽出判定后行为与调用序列不变）。

**V4 shell integration：提示符出现时报目录**（交互模型 v2，2026-12-01 用户 Q4「要像 VS Code 那样注入脚本」，DESIGN 第 29 条；方案与出处在 `crew-rs-work/reports/2026-12-01-architect-interaction-v2.md`「定稿」节）：

- **照 VS Code 的哪几处**（`microsoft/vscode@4027af6aa38aa098ef5a00449f5d2420563cc2ac`）：`src/vs/platform/terminal/node/terminalEnvironment.ts` L146-254（bash `--init-file`、fish `--init-command`、zsh 用 `ZDOTDIR` 指向自己的目录并把 `.zshrc` / `.zshenv` 等放进去，`USER_ZDOTDIR` 记住用户原来的）与 L329-337（各 shell 的参数）；脚本在 `src/vs/workbench/contrib/terminal/common/scripts/`：`shellIntegration-bash.sh` L31-35（注入时先 `. ~/.bashrc`）、L151 起 `__vsc_escape_value`（`\` → `\\`、`;` → `\x3b`、0x20 以下 → `\xHH`）、L267（`printf '\e]633;P;Cwd=%s\a'`）；`shellIntegration-rc.zsh` L7-33（防重入、`HISTFILE` 回到用户目录、还原 `ZDOTDIR` 后加载用户 `.zshrc`）与 `shellIntegration-env.zsh`（加载用户 `.zshenv`）；`shellIntegration.fish` L177（`--on-event fish_prompt` 报 `Cwd`）；`shellIntegration.ps1` L132（在 prompt 返回的字符串里带 `OSC 633 ; P ; Cwd`）。crew 只取「报目录」这一项：不做命令边界（633 A/B/C/D）、不做环境上报、不带 nonce（目录只用于显示，起点目录仍以 `/cwd` 为准）。
- **只做非登录交互 shell**，与现在的 `exec "$SHELL"` 一致（不改成登录 shell）；bash 读非登录交互 shell 本来就读的两个文件：`/etc/bash.bashrc`（可读时；`--init-file` 会让 bash 跳过它，Debian / Ubuntu / Arch 的 bash 编译时默认读它）与 `~/.bashrc`，不读 profile（2026-12-01 实现时补上前者，交 architect 评审）。
- **脚本文件**：内容是 crew 二进制里的常量（`src/hc/integration/` 下的 `crew.bash`、`crew.fish`、`zshenv`、`zshrc`，`include_str!`），起 shell 前由 `shell::open` 确保写到 `<CREW_HOME>/cache/shell-integration/<h>/`（`<h>` = 按 `hc::integration::FILES` 的顺序把四个文件的「相对路径 NUL 内容 NUL」依次喂给 64 位 FNV-1a，16 位小写十六进制，`hc::integration::dir_name`；目录 0700，`infra::fsutil::create_private_dir_all` 建、`write_atomic` 写；已存在且内容相同就不写，`shell::prepare_integration`）。改了脚本内容 → 换一个目录，旧目录留给还没启动完的 shell，`cache/` 可以随时整个删掉。写失败（只读、磁盘满、`<CREW_HOME>` 路径里有 `"` `$` `` ` `` `\` 换行、回车这类会被 shell 解释的字符，或拼出来的目录不是归属判定认得的形状）→ 用旧的包装命令起 shell（不注入），stderr 记一行 `crew: shell integration is off for <address>: <原因>`，不拒绝请求。
- **包装命令 v2**（unix）：`/bin/sh -c '<W2>' crew-shell <目录>`，`<目录>` 是上面那个绝对路径（`$1`）。`<W2>` 是服务端常量：先 `unset` [`CREW_ENV_VARS`]，`s="${SHELL:-/bin/sh}"`，按 `${s##*/}` 分流——`bash`：`$1/crew.bash` 可读就 `exec "$s" --init-file "$1/crew.bash"`；`zsh`：`$1/zsh/.zshenv` 与 `.zshrc` 都可读就 `export CREWSH_USER_ZDOTDIR="${ZDOTDIR-}" ZDOTDIR="$1/zsh"` 后 `exec "$s" -i`；`fish`：`$1/crew.fish` 可读就 `exec "$s" --init-command "source \"$1/crew.fish\""`；其余或文件不在 → `exec "$s"`（与 v1 一样）。变量名用 `CREWSH_` 前缀而不是 `CREW_`：它不是 crew 的配置，不进 `CREW_ENV_VARS`，`arch_tests::crew_env_literals_are_listed` 不会把它当成漏列。
- **各脚本做的事**（每个都先照常加载用户配置、再装钩子，钩子只在提示符出现前 `printf '\e]633;P;Cwd=%s\a' <转义后的 $PWD>`，转义同 VS Code）：
  - `crew.bash`：防重入（非导出变量 `CREWSH_INTEGRATION`）；依次加载 `/etc/bash.bashrc`（可读时）与 `~/.bashrc`（可读时）；把 `__crew_cwd` 放到 `PROMPT_COMMAND` 最前面（数组和字符串两种写法都处理，同 VS Code L485-493 的做法）。
  - `zsh/.zshenv`：`ZDOTDIR` 暂时换回 `${CREWSH_USER_ZDOTDIR:-$HOME}`，加载用户的 `.zshenv`，再换回 crew 的目录（让 zsh 接着读 crew 的 `.zshrc`）。`zsh/.zshrc`：`ZDOTDIR` 还原为用户的（原来没设就 `unset ZDOTDIR`），`HISTFILE` 若被全局 zshrc 指到了 crew 的目录（例如 macOS 的 `/etc/zshrc` 按 `${ZDOTDIR:-$HOME}` 设它）就换回用户目录下的同名文件（没设的不替用户设），`rcs` 选项开着时加载用户的 `.zshrc`，`unset CREWSH_USER_ZDOTDIR`，`add-zsh-hook precmd __crew_cwd`。之后在这个 shell 里再起 `zsh`，读的是用户自己的配置。
  - `crew.fish`：不是交互就退出；`function __crew_cwd --on-event fish_prompt`（fish 在 `--init-command` 之前已经读完 `config.fish`）。
  - 原生 Windows：不写文件，钩子仍内联在 `-Command` 里。钩子 v2 = `$global:__crew_prompt = $function:prompt; function global:prompt { $p = (Get-Location -PSProvider FileSystem).ProviderPath; [Environment]::CurrentDirectory = $p; ([string][char]27) + ']633;P;Cwd=' + $p.Replace('\','\\').Replace(';','\x3b') + [char]7 + (& $global:__crew_prompt) }`（只用单引号，不出现双引号：Windows 命令行的引号拼接对它无害）。
- **归属判定同时认新旧**（`hc::page_shell_argv`，写成纯函数，Linux 上也测）：unix 认 v1（逐字等于今天的 `shell_command()`，注入前起的 shell）或 v2（前 4 项逐字等于 v2 的常量，第 5 项是绝对路径、以 `/cache/shell-integration/<16 位小写十六进制>` 结尾、不含上面那几个危险字符）；不认 `<CREW_HOME>` 是不是本 serve 的（换过 `CREW_HOME` 的旧 shell 也认得，与 Windows 认任意位置的 `pwsh.exe` 同理）。Windows 认程序 + 尾巴 v1 或尾巴 v2。以后每改一次包装命令或钩子文本，旧的一版加进「仍认」清单，不删（argv 创建后不变，删了就认不出还开着的旧 shell）；脚本内容改动不影响 argv 的形状，所以不增加版本。
- **员工的 agent 终端**不是 crew 包的 shell，不注入；目录靠 V3 的聚焦格 2 秒轮询（`/cwd`），回车不读（`submitReadWanted`：agent 每发一条消息就是一次回车，读回来也不会变，评审 2026-12-02 R6）。
- **维护成本**：四个脚本各 15–30 行，钩子只有「报目录」一件事；每种 shell 的注入方式各有一处会坏（bash 的 `PROMPT_COMMAND` 被用户 rc 整个覆盖、zsh 框架改 `ZDOTDIR`、fish 的事件名变），坏了的结果只是退回 V3 的 `/cwd` 读法，shell 本身照常可用。新 shell 版本与新 shell 种类要人工跑一遍 `scripts/shell-integration-e2e.sh`；包装命令的版本清单只增不减：历代原文写死在 `hc` 的 `UNIX_PLAIN_WRAPPERS`、`UNIX_INTEGRATED_WRAPPERS`、`POWERSHELL_COMMANDS` 里，不由 `CREW_ENV_VARS` 现算，新起的 shell 用各清单的最后一版；`CREW_ENV_VARS` 变了时 `hc::tests::latest_wrappers_unset_every_crew_env_var` 失败，做法是在清单末尾加一版（`hc::tests::page_shell_argv_keeps_recognizing_every_released_wrapper` 用写死的原文守住旧版，评审 2026-12-01 R1）。全局 zshrc 会在 crew 的 `zsh/` 目录里留下文件（Ubuntu 的 `/etc/zsh/zshrc` 跑 `compinit` 时 `ZDOTDIR` 还指向那里，写出 `.zcompdump`），这是预期行为：它们不在 `FILES` 里、不影响目录名，随 `cache/` 一起删即可；不设 `skip_global_compinit`，那会改变用户平时的行为（评审 R2）。
- **目录必须只归自己**（评审 R3，照 ssh 的 StrictModes）：`shell::prepare_integration` 在比对、写入之前检查 `cache/shell-integration/`、`<h>/`、`<h>/zsh/` 都是真目录（不是链接）、属主是本进程的有效 uid（`infra::sys::effective_uid`）、`mode & 0o022 == 0`；不满足就退回 v1，stderr 的原因写明哪一层、属主或权限（`shell::tests::integration_dir_that_others_can_write_is_not_used`）。`cache/` 本身不查：它由别的功能按 umask 建，umask 002 的发行版（Ubuntu）上是 0775，查它会让这些用户永远注入不了。
- 验收：`hc::tests::shell_argv_with_integration_is_exact`、`shell::tests::shell_argv_falls_back_to_the_plain_wrapper_when_the_dir_has_unsafe_characters`、`hc::tests::page_shell_argv_accepts_the_plain_and_the_integrated_wrapper`、`hc::tests::page_shell_argv_refuses_an_integration_dir_outside_the_cache_shape`、`hc::tests::powershell_tail_reports_the_directory_and_keeps_net_in_step`、`hc::tests::page_shell_argv_accepts_both_powershell_hooks`、`hc::integration::tests::integration_dir_is_named_after_the_script_contents`、`hc::integration::tests::integration_dir_shape_is_checked`、`shell::tests::integration_scripts_are_written_once_and_reused`、`tests/serve_shell.rs::open_shell_without_integration_files_uses_the_plain_wrapper`（cache 路径被占成文件时仍 201、argv 是 v1、stderr 有那一行）、`tests/serve_shell.rs::kill_ends_an_integrated_shell_opened_from_the_page`（v2 argv 的 shell 列在 `shells`、能结束，别的 `CREW_HOME` 的目录也认）、`hc::integration::tests::bash_script_sources_bashrc_before_adding_the_hook`、`hc::integration::tests::zsh_scripts_restore_the_user_zdotdir_and_histfile`、`hc::integration::tests::fish_script_reports_on_fish_prompt`、`hc::integration::tests::scripts_use_only_the_crewsh_prefix`；`tests/serve_shell.rs::open_shell_runs_hc_with_exact_argv_and_logs_to_stderr` 的期望 argv 换成 v2（并断言四个文件的内容与 0700），`hc::tests::shell_argv_is_exact` 留给 v1；`scripts/shell-integration-e2e.sh`（真实 hc、每种 shell 一个隔离 `HC_SESSION`、临时 `HOME` 里放带标记的 rc）：S1 用户 rc 生效（标记变量可见）；S2 `cd sub` 后 `hc attach` 的原始输出里有 `ESC ]633;P;Cwd=…/sub`（2026-12-01 已在隔离 core 上实测 hc 会把 OSC 633 与 OSC 7 原样转给 attach 的一方）；S3 `CREW_*` 都不在；S4 zsh 的 `ZDOTDIR`、`HISTFILE` 是用户的，嵌套 `zsh -i` 读用户配置；S5 a. `cache/shell-integration` 被文件占着、serve 写不出脚本：仍能起 shell（argv 是 v1、stderr 有那一行）、S1 仍成立、没有 OSC 633；b. v2 argv 但脚本目录不在：包装命令退回 `exec "$SHELL"`、S1 仍成立、没有 OSC 633、仍列在 `shells` 里；S2 另测目录里的 `;` 报成 `\x3b`；S6 用 v1 argv 起的旧 shell 仍列在 `shells`、能右键「退出」。原生 Windows 在 `scripts/win-shell-e2e.sh` 加 T3c（`Set-Location` 后 attach 输出里有 OSC 633）与 T8（钩子 v1 的旧 shell 仍认）。

**C 终端配色告诉 hc**（2026-12-02，herdr 对照的 C；协议见 §4.23 第 8a 条）：

- **前端**（fe-dev）：握手时把当前终端主题的 `foreground` / `background` / `cursor` 转成 `#rrggbb` 放进 `fg` / `bg` / `cursor`（主题里不是这种写法、或带透明度的，转不了就不带那一项），格子尺寸按 xterm 实际排版的 CSS 像素 × `devicePixelRatio` 四舍五入放进 `cell=<宽>x<高>`。之后 **主题变化**（切主题、跟随界面明暗切换）、**字号 / 字体 / 行高 / 字间距变化**（含 Ctrl+`=` / `-` / `0` 与 Ctrl+滚轮缩放）、**`devicePixelRatio` 变化**（换显示器、系统缩放）时，发一条 `{"display":{…}}` 文本帧；值没变不发。顺序：字号变化时先发 `display`、再发尺寸帧（程序被 SIGWINCH 叫醒时问到的已经是新格子，同 herdr-app `src/terminal.rs` 的 `fit`）。纯函数放 `web/src/term/`，测试写在对应的 `*.test.ts`。
- **后端**（senior-be）：§4.23 第 8a 条；验收：`hc::stream::tests::attach_request_carries_display_only_when_given`、`serve::term::tests::display_query_is_parsed_and_validated`、`serve::term::tests::display_frame_becomes_facts_or_is_dropped`、`tests/serve_term.rs::stream_attaches_with_the_display_from_the_query`、`tests/serve_term.rs::stream_without_display_attaches_exactly_as_before`、`tests/serve_term.rs::stream_rejects_a_bad_display_without_attaching`、`tests/serve_term.rs::stream_turns_a_display_message_into_a_facts_frame`（假 hc 收到 FACTS 帧记 `facts <payload>` 并回显）；真实隔离 hc：带浅色 `bg` 握手后，程序查询 OSC 11 得到那个浅色。

**WB2 终端流带滚动历史**（§4.23 第 5 条）：

```text
GET /api/terminals/<address>/ws?cols=<c>&rows=<r>&history=<n>   # n 可省，缺省 0（与现在相同）
```

- `history` 是 0–5000 的整数（上限 = 前端 `scrollback`），不是整数或越界 400、不 attach（在 `serve::term::initial_history` 校验，与 `cols` / `rows` 同一处、同在 101 之前）。原样放进 `terminal.attach` 的 `history`；`hc::attach(address, size, history)`，`history` 是 `u32`。上限放在 serve 而不是 `src/hc/`：它是前端 `scrollback` 的策略，hc 本身不设上限（实测见下）。
- 前端每次连接（首次打开、停放后恢复、断线重连）都带 `history=5000`，新连接的第一批字节照旧以 RIS 开头整屏替换（§4.23 第 11 条），所以不会重复。
- 验收（短名）：`src/hc/` 单测 `attach_request_carries_history`；`tests/serve_term.rs` 的 `stream_passes_history_to_attach`、`stream_rejects_a_bad_history_without_attaching`、`stream_without_history_attaches_with_zero`。

**hc 的 `history` 语义（实测，hc 0.1.21，2026-11-30）**：`scripts/e2e-history.sh` 用自己的 `HC_SESSION` 和临时 XDG 起一个隔离 core，在终端里跑一个打印固定行数再长睡的假程序，再按 §4.23 第 5 条的 framed 协议自己 attach（脚本里的 python 部分，不进 `cargo test`）。结果：

- **单位是行**，不是字节：终端滚出 400 行后，`history: 10` 与 `history: 100` 分别多收到正好 10 / 100 行（`\r\n` 计数 28+10、28+100）；`history: 1000` 时只有 400 行可给，就只给 400 行，不补空行。
- **历史在前、含当前屏幕**：整段第一批字节仍以 RIS（`\x18\x1b[!p`）开头，接着是从最老的一行开始的历史（`line001…`），最后是当前屏幕；总行数 = 历史行数 + 屏幕行数，不重复。
- **历史按握手时的 `cols` 重排成行**：`history` 数的是重排后的行。终端 B 是 209 字符的逻辑行，`history: 300` 在 `cols=100` 与 `cols=200` 都是 328 行（300 行历史 + 28 行屏幕），但 `cols=100` 时每行只装得下 1/3 个逻辑行、同样 300 行只覆盖到 `big04892`，`cols=200` 覆盖到 `big04837`。所以前端按行（`scrollback`）算上限是对的，字节数会随 `cols` 变化。
- **走同一条 DATA 通道，受流控，回执能续上**：每帧最多 16 KiB；不回执时停在正好 262144 字节（256 KiB 窗口），逐帧回执能拿到全部 323891 字节（最后一批是屏幕）；中途停 4 秒不回执、再逐帧回执，照样能拿到全部——hc 不会因为窗口耗尽就永久停掉这段重放。`pump_frames` 每收到一帧就按字节数发回执，所以历史不用额外处理。
- **可用历史有上限**：hc 按行留滚动历史（实测约 4 千行，`scrollback` 语义）。终端 B 是 5000 行 209 字符，在 `cols=100` 下重排成上万行，`history: 5000` 实际只给到最老 `big03496` 起的 4515 行（323891 字节；最早一行顶部被截断，最后一帧是 `READY`）。所以前端 `history=5000` 拿到的就是这段可用历史，不会补、也不会报错。
- **重复 attach 不叠加**：同一终端连两次，字节完全相同（终端 A、`history: 100`、`cols=200` 时两次都是 `6302` 字节 / 118 行）。
- 大于可用历史或荒谬大值（`5001`、`100000`、`4294967295`）都不报错，按可用行数给；`history: 0` 与不传一致，即现在的输出。
- 备用屏不在历史里（`hc schema` 写的是 main screen only；未实测，前端用 xterm 的备用屏，`history` 对它无影响）。

~~**WB3（有条件）握手移出主线程**~~（2026-12-02 作废：由 §4.27 / ADR 0002 取代。§4.27 不仅把 attach 挪出主循环，还把所有碰 hc 的请求挪出主循环并加上期限；原文保留如下）：：今天 `hc::attach` 在 serve 主线程上同步完成才回 101（§4.23 第 10 条）。WK2 验收实测「恢复 8 个面板时 `/api/instances` 的最长响应」，超过 500 ms 才做：`terminal_stream` 整个交给新线程（`tiny_http::Request` 是 `Send`）。验收：`tests/serve_term.rs` 加「一个慢 attach 不挡 `/api/instances`」。

#### 失败模式

| 情况 | 行为 |
|---|---|
| 同时恢复多个面板 | 先连聚焦面板，其余可见面板逐个连（上一个 open 或失败后再连下一个）；停放的不连 |
| 面板的终端自己结束 | 面板移除、兄弟补位、空标签页关闭；退出码非零时右下角自动消失的提示（交互模型 v2 X1，取代「提示层 + 最后快照」）；网页新开的 shell 自己退出不弹（用户 2026-12-09） |
| 右键「退出」 | 面板移除、兄弟补位、空标签页关闭 |
| WS 断开 / serve 连不上 | 每个会话各自走 §4.23 第 11 条的重连与退避；断开 1 秒内恢复不显示提示（v2 X5） |
| 注入的 shell integration 脚本写不出来 / 被删 | 用旧的包装命令起 shell（不注入），stderr 记一行；标题栏目录退回 V3 的 `/cwd` 读法（v2 V4） |
| 恢复时地址已不在 | 按实例名接回；接不回直接去掉这一格，不握手（v2 X3） |
| cookie 解析失败 / 版本不认识 / 超预算 | 空工作区 / 裁掉最久没看的标签页；不报错 |
| 新开 shell 失败 | 不建标签页，错误 toast 显示 message 与 hint |
| 关闭 shell 格时 kill 失败（hc 失败 502 等） | 格子已移除、不恢复；常驻错误 toast 显示 message 与 hint；shell 仍列在左栏「Shell」一组，可右键「退出」重试 |
| 关闭 shell 格时它已经结束（kill 得 409 / 404） | 当作成功，不提示 |
| 关闭含 shell 的标签页（页里没有员工格） | 不确认，其中的 shell 一起结束（v2 C3，取代确认框） |
| 关闭含 shell 的标签页（页里有员工格） | 不确认，就只有格子关掉：shell 一个都不结束，继续运行、留在左栏「Shell」一组（2026-12-04 用户，见本节「含员工的标签页」） |
| `shells` 读不到 | 左栏「Shell」一组显示读不到，其余照常 |
| WebGL 上下文用尽 | 最早的丢失 → 该会话退回 DOM 渲染（§4.23 第 11 条已有）；拿着上下文的终端只有活终端，由上面「停放的终端按活跃度淘汰」限在 `LIVE_BUDGET`（8）个以内（可见的除外）；停放不当场交还（2026-12-03：会让切回来的第一帧空白） |
| WebGL 字形图集合并（中文多、开得久） | 合并后所有 WebGL 终端重传贴图（上面「WebGL 字形图集合并后重传贴图」，上游 #5883 正式发布前的兜底）；仍有问题时设置里把 GPU 加速关掉（`terminal.gpu_acceleration = "off"`） |
| 窄着重连、之后放宽，历史仍折着、右侧空白 | **已知限制，不修**（用户 2026-12-08：「不改了，允许牺牲」，看板 crew-rs#376）。原因：重连（停放后切回、淘汰后重建、断线）时 hc 重放 history，把软折行写成硬 `\r\n`，xterm 无从拼回；在线时 xterm 自己能重排。hc 不改；没采用的两条路：宽度变了就重新 attach（丢滚动位置与选区），或照 herdr-app 让停放的活终端不断开、看不见的也跟着改尺寸（推翻本节「停放即关 WS」）。诊断见 `~/.crew/reports/term-reflow.md` |

#### 里程碑

| 期 | 内容 | 验收 | 估算 | 派谁 | 依赖 / 并行 |
|---|---|---|---|---|---|
| FS 左栏占满高度（工作区之前的一步） | 左栏占满窗口高度、顶栏只在主区上方、crew 标识与折叠按钮移进左栏顶部；不改路由和内容 | 以 `feat/full-height-sidebar` 的任务与报告为准（不在本节）；对本节的要求：顶栏只覆盖主区、`#aside-toggle` / `#search` 等 verify-crew 句柄仍可用 | senior-fe 估 | senior-fe | **所有 WK 期都在 FS 合并之后开工**：FS 改 `App.tsx` 外框、`shell/Topbar.tsx`、`shell/Aside.tsx` 与 `app.css` 的布局，和 WK1（`App.tsx`）、WK3（顶栏并入标签栏）改同一批文件；WB1–WB3 只改 `src/`、`tests/`，不受影响 |
| WK1 基座（外观不变） | `keys/`、`term/session/` + `TermPane`（从 `TerminalView` 拆出，修抢焦点、缩放成倍）、`workspace/model/` + `registry.ts` + `panes/`（一个标签页、一个面板）、`web/src/arch.test.ts`；搬 `terminal.element` 的 spike | `make check` 全绿；arch 测试的判定函数单测（违规、例外、成环）；verify-crew 终端功能清单（`references/features/terminal.md`）原样通过；spike 结论写进本节 | 4 人日 | senior-fe；architect 评审边界 | FS 合并之后；与 WB1、WB2 并行（文件不重叠） |
| WK2 分屏 | **第一个提交先改接口、单独评审**（WK1 架构评审 W1–W3，Commander 2026-11-30 定）：会话生命周期由模型驱动（`PaneKind.dispose`，`TermPane` 只 mount / unmount）；每个标签页记自己的聚焦、`open` 按 placement 分流、终端内容带 `name`（cookie v1 之前）；员工页从内容取名字。之后：分屏树视图、分隔条、面板标题栏、协作图面板、左栏点击 = 切换、右键分屏、cookie v1 与按名接回、乐观退出移除面板 | `workspace/model/*.test.ts`（内容键唯一、补位、比例夹紧、矩形之和、邻居、序列化往返、12×8 上限 ≤ 3000 字节、按名接回）；verify-crew：3 个面板 `data-cols` / `data-rows` 与各自面板尺寸一致、拆分后原面板 `.term-stage[data-state]` 一直是 `live`、只在聚焦面板键入有效、关闭面板后 `hc ls` 里终端仍在、刷新后布局还原；开 8 个面板量 `/api/instances` 最长响应（决定 WB3） | 4–5 人日 | senior-fe（model、view）+ fe-dev（标题栏、分隔条、样式、文案） | WK1 之后 |
| WK3 标签页 | 标签栏并入顶栏、`#search` 移到左栏底部、员工 / 设置整页标签页常驻、停放与恢复、Ctrl+Tab、Ctrl+Shift+W、未保存检查收窄、hash 同步 | `keys/bindings.test.ts`（每个组合键、终端聚焦时 Ctrl+S 不拦）；verify-crew：切走的标签页里 `.term-stage[data-state="idle"]` 且 serve 记下连接关闭，切回不空白；员工页改了不保存 → 切到终端再切回内容还在、没弹确认；四种旧 hash 直达；退出一个开着的终端后面板消失 | 3–4 人日 | fe-dev 主做、senior-fe 评审；ui-designer 先出顶栏 + 标签 + 标题栏视觉稿（以 FS 的外框为底） | WK2 之后；标签栏放进 FS 留下的主区顶栏 |
| WB2 history | 见上 | 见上（含真实 hc 联调） | 1 人日 | junior-be，senior-be 评审 | 现在就能做；先于 WB1（两者都改 `src/hc/mod.rs`、`src/serve/term.rs`） |
| WB1 新开 shell | 见上 | 见上；architect 评审安全边界 | 2 人日 | senior-be | WB2 之后；与 WK1–WK3 并行 |
| WB1-Win 原生 Windows 网页 shell | `shell::windows_shell`、`hc::powershell_command` / `page_shell_argv` / `run_powershell`、去掉 Windows 上的 409、`scripts/win-shell-e2e.sh` | 见 WB1「原生 Windows 的上线开关」；`make check`、`make win-clippy`、`scripts/win-test.sh`、`scripts/win-shell-e2e.sh` | 1.5 人日（实现 0.5、联调与修正 1） | senior-be；architect 评审 | 无（`main` 上已有 WB1） |
| WK4 接 shell 与历史 | 「+」/ Ctrl+Shift+T / 分屏按钮新开 shell、左栏「Shell」一组、shell 格的「结束」关闭按钮与关标签页（不确认）、连接带 `history` | verify-crew：Ctrl+Shift+T（终端聚焦时）新建标签页且终端没收到按键；关 shell 格后 `hc ls --label crew.shell=1` 里没有它、关员工格后 `hc ls` 里员工终端仍在；两种关闭按钮的 `data-closes` 分别是 `end` / `detach`；关含 shell 的标签页直接关、不确认；含员工格时其中的 shell 不结束（2026-12-04）；新 shell 的 cwd 等于聚焦终端的 cwd；切回停放的标签页能向上滚到切走前的输出 | 2 人日 | fe-dev | WK3、WB1、WB2 之后 |
| WK4-cwd 当前目录接口 | `GET /api/terminals/<addr>/cwd`（见上） | 见上；Linux 隔离真实 hc 实测 `cd` 前后 | 0.5 人日 | senior-be | WB1 之后；前端接线另派 |
| WK5 拖拽 | 左栏行拖到面板边缘拆分、标签拖动重排、拖标题栏换位置 / 移到别的标签页；每个拖拽都有右键或键盘等价操作 | verify-crew：拖到右边缘只新建一条 WS；重排后刷新顺序保留 | 2 人日 | fe-dev | WK3 之后，可与 WK4 前后任意（都改 `workspace/view/`，不同时做） |
| ~~WB3~~ | 作废（2026-12-02），由 §4.27 SC 取代 | — | — | — | — |
| V2 关闭与退出 | 见「交互模型 v2」 | 见该节 | 1 人日 | senior-fe | `fix/ux-tab-drag-collapse`、`fix/commander-groups` 之后 |
| V2-be 退出码随流关闭带回 | 见该节 | 见该节 | 0.5 人日 | senior-be | 与 V2 并行 |
| V1 打开规则 | 见该节 | 见该节 | 1.5 人日 | senior-fe | V2 之后；必须在 `fix/ux-tab-drag-collapse` 合并后 |
| V3 目录实时（前端） | 见该节 | 见该节 | 0.5 人日 | fe-dev | V2 之后，与 V1 并行 |
| V4 shell integration | 见「后端」V4 | 见该节 | 2 人日 | senior-be，architect 评审 | `fix/commander-groups` 之后（可能共用 `src/hc/mod.rs`）；与 V2、V1 并行 |

每期都改 `.claude/skills/verify-crew/` 的 Feature Map 与句柄（`.sheet[data-sheet]`、`.pane[data-pane][data-content][data-focused]`、`.pane-divider`；`.term-host` 从唯一变成每面板一个），由 tester 按它跑一遍。估算都是估算，未拆任务卡复核。

#### 与 herdr app 的刻意不同

只学交互形态（标签、分屏、面板路径条、焦点），不复刻外观、图标、命令名和布局文件格式。

| herdr app | crew |
|---|---|
| 关闭面板 / 标签页会结束终端 | 只有网页新开的 shell 随格子结束（标题栏用「结束」图标标明）；员工和其它终端只断开查看，结束只有右键「退出」 |
| 新标签页可以起任意程序、agent 与首条消息 | 只起 `$SHELL`：程序是服务端写死的包装命令（先去掉 `CREW_*` 再 exec `$SHELL`），请求里没有 argv（DESIGN 第 29 条） |
| 左栏 Spaces（文件夹 / 机器） | 没有；左栏是员工与在岗树 |
| pane zoom、peek、settle、mod 面板、`layout.*` 布局文件 | 不做 |
| 同一终端可在多个 viewer 同时看 | 网页里同一终端只开一次 |

### 4.27 SC：`crew serve` 并发分发与 hc 调用期限

依据：`docs/adr/0002-serve-concurrency-and-hc-deadlines.md`（2026-12-02 用户选「A–E 全做」的 A；取代 §4.26 的 WB3）。2026-12-02 已实现（`feat/serve-concurrency`），验收测试名已换成完整写法。

- **分发**：
  - 主循环只做鉴权（`serve::guard`）、静态资源和分发；
  - 读请求（`GET`，静态资源以外）进读线程池（4 个线程，有界队列 64，满了回 503，hint 为 `crew serve is busy; retry in a moment`）；
  - 写请求（`POST` / `PUT` / `DELETE`）进唯一的写线程，按到达顺序逐个执行（写队列同样有界 64，满了同样回 503）；
  - 鉴权（`serve::guard` 的 `check`）在主循环里先做一次，没过的直接回、不进队列；静态资源（`/`、`/index.html`、`/app.css`、`/app.js`）和不认识的方法也在主循环里直接回；线程池与「忙」的回复在 `src/serve/dispatch.rs`；
  - WebSocket 每条连接一个线程，attach 在这个线程里做。握手失败照旧回带 hint 的 HTTP 错误，成功才回 101（§4.23 第 10 条不变）。
- **期限**：
  - `src/hc/invoke.rs` 的 `invoke_output` 本身带 5 秒期限（`HC_CALL_DEADLINE`），不保留没有期限的版本；超时就结束子进程，返回 `Error::external`，message 为 `hc did not answer within 5 s (hc <子命令>)`，hint 为 `check that the hc core is running (hc server status) and retry; if WSL is starting, wait a few seconds`。CLI 超时 exit 3，serve 回 502。
  - `hc connect` 握手（hello + attach，以及原生 Windows 的 `terminal.run`）带 10 秒期限（`ATTACH_DEADLINE`），超时同样处理，message 是 `hc did not answer within 10 s (hc connect, terminal.attach)` / `(hc connect, terminal.run)`。做法：握手在另一条线程里读写，到期就结束 `hc connect`，那条线程读到 EOF 自己退出（`hc::invoke::within`、`abandon`）。
  - CLI 调用的 stdout、stderr 各由一条线程读到 EOF，再等进程结束（只等进程不读管道的话，输出超过管道缓冲区时 hc 卡在写上，会被误判成超时）；到期只 `kill`、另起线程收尸，不让调用方等一个杀不掉的进程。
  - **会起东西的调用另算**（ADR 0002 决定 2a，架构评审 R1）：`hc run --bg`（`crew dispatch`、`crew revive`、网页新开 shell）和原生 Windows 的 `terminal.run` 期限 30 秒（`RUN_DEADLINE`，只用在 `src/hc/` 的这两处）；超时时结果不确定（core 可能已经起来了），message 照旧（`hc did not answer within 30 s (hc run)` / `(hc connect, terminal.run)`），hint 不说重试，是 `the terminal may have started anyway; check crew brief (or hc ls) before retrying`（`RUN_HINT`）；crew 不自动重试、不替用户去查或结束。只读查询和可以重复的写（`kill`、`label`）仍是 5 秒加原 hint。
  - 泵线程里的数据流不加期限（§4.23 的看门狗管）。
- **缓存锁**：`labels`、`shells` 两个缓存采用「锁内取快照 → 锁外调 hc → 锁内写回」，不在持锁时调用 hc。每个缓存带一个代数（`serve::Cached`）：写回时代数没变才写并加一，变了说明别人先写回了更新的结果，丢掉自己这份（少掉的条目下次轮询再问 hc）。`/api/instances` 用两个缓存（`Server::with_caches`），`/api/flow/graph` 只用 label 缓存（`Server::with_labels`），不再把 shell 缓存的旧快照写回去（架构评审 R2：慢的协作图请求曾能「复活」轮询刚删掉的网页 shell 条目）。
- **退出**：`--exit-on-stdin-close` 读到 EOF 后不再接新请求，最多等 `STOP_GRACE` 让在途的读、写请求完成，然后退出。
- **不新增 `CREW_*` 变量**：期限是库里的常量，单测调带 deadline 参数的内部函数（用短期限测）；新增 `CREW_*` 会改变网页 shell 包装命令里 unset 的清单，旧 shell 就会失认（V4 评审 R1）。
- **假 hc**：`FAKE_HC_HANG_ON=<键>`（键的写法同 `FAKE_HC_EXIT_ON`：`ls`、`ls-shell`、`get`、`kill`、`run`、`hello`、`attach`），命中就睡 600 秒、不输出（connect 里的 `hello` / `attach` / `run` 改成读 stdin 到 EOF，调用方没了它就退出，测试不留睡眠进程；睡之前把 pid 写到 `<FAKE_HC_LOG>.hang.pid`，测试据此确认进程被结束）；另加 `FAKE_HC_SLEEP_ON=<子命令>` + `FAKE_HC_SLEEP_MS`（先记日志、再睡、照常回，测写请求串行与停下时等在途请求），`FAKE_HC_LS_SHELL_FILE`（网页 shell 列表从文件读，测试中途能改）。
- **验收**：
  - 集成测试：`tests/serve_concurrency.rs::hung_hc_ls_does_not_block_other_requests`（`/api/staff` 1 秒内 200）、`tests/serve_concurrency.rs::instances_time_out_with_502_and_hint`（真实 5 秒）、`tests/serve_concurrency.rs::hung_attach_does_not_block_other_requests`、`tests/serve_concurrency.rs::writes_run_one_at_a_time_in_arrival_order`、`tests/serve_concurrency.rs::concurrent_instances_polls_do_not_wait_on_each_other`、`tests/serve_concurrency.rs::stdin_eof_waits_for_in_flight_requests_then_exits`、`tests/serve_concurrency.rs::a_slow_flow_graph_does_not_bring_back_a_removed_shell`、`tests/cli_brief.rs::brief_times_out_with_exit_3_and_hint`；
  - 单测：`hc::tests::invoke_gives_up_after_the_deadline_and_kills_the_child`、`hc::tests::attach_handshake_gives_up_after_the_deadline`、`hc::tests::connect_run_gives_up_after_the_deadline`、`hc::tests::run_timeout_says_the_terminal_may_have_started`、`hc::tests::connect_run_timeout_says_the_terminal_may_have_started`、`serve::dispatch::tests::full_read_queue_is_503_with_hint`、`serve::dispatch::tests::full_write_queue_is_503_with_hint`、`serve::dispatch::tests::single_worker_runs_jobs_in_order_without_overlap`、`serve::tests::a_stale_snapshot_is_not_written_back`；
  - `arch_tests::crew_env_literals_are_listed`、`hc::tests::shell_argv_is_exact` 的期望值不变；
  - 真实 hc 复现（隔离 core 加 SIGSTOP）：`/api/staff` 不受影响，`/api/instances` 5 秒左右回 502，`SIGCONT` 后下一次轮询恢复 200。
- 派谁：senior-be，architect 评审；估算 2 人日。之后的 C（attach 带 `display`）、D（hc 协议小修）都改 `src/serve/term.rs` / `src/hc/stream.rs`，排在本节之后。

### 4.28 RN：员工改名（改 `name`，不是 title）

依据：用户 2026-12-02「允许在员工档案里面修改员工的名字（注意是name，目前title可以，但name不行）」。取代 `manage::ProfileEdit` 注释里的「`name` 不可改：改名等于换员工」。员工名仍是数据身份（DESIGN 第 24 条：命令参数、label、路径），改名就是把这个身份整体换掉；身份在 crew 管的数据里一处不漏地跟着换，在人写的文字里（任务文件、报告、他人 PROFILE.md 的正文、teamup）不动。

```text
crew rename <old> <new> [--json]
POST /api/staff/<old>/rename  {name: "<new>"}
```

- **输出**：人读一行 `renamed staff <old> to <new> (<新目录>)`；警告写 stderr。`--json` 与接口相同：`{"from": "<旧名>", "name": "<新名>", "dir": "<新目录绝对路径>", "relabeled": ["<hc 地址>"…], "warnings": ["…"]}`。
- **跟着换的**（库 `manage::rename(home, old, new)`，外壳只解析参数和序列化）：
  1. 目录 `staff/<old>/` → `staff/<new>/`（档案、记忆、日志、私有 skill、mcp.toml、`.lock` 一起走）。
  2. 它的 `profile.toml` 的 `name`。**只改那一行的值**（顶层、第一个 `[表]` 之前的单行 `key = "…"` / `key = '…'`，写回成 `"<new>"`），其余字节——注释、`projects` 里的 `~` 写法、空行、换行符——原样保留；改完重新解析，核对只有这一两个字段变了，对不上（多行字符串、带转义、写在表里）就拒绝、什么都不写，hint 让把这一项写成单行字符串（`manage::rename::set_top_level_string`）。不经 `Profile` 往返：`Profile::parse` 读档案时就展开 `~`，`to_toml` 写回会把 `~/x` 换成本机绝对路径（复审 P1，2026-12-02）。
  3. 它的 `PROFILE.md` 第一行正好是 `# <old>`（招聘模板生成的标题）时换成 `# <new>`；别的写法不动。
  5. Commander 预渲染提示：对旧名、新名以及第 4 步改过的员工各 `commander_prompt::refresh` 一次（旧名的那份因 profile 已不在而删掉）。
  6. hc 里本机 `stopped_by_restart`、还没 revive 过、label `crew.staff=<old>` 的终端（`crew revive` 要接回的），改打 `crew.staff=<new>`（`hc label`）。哪些终端在改名之前查（`revive::revivable_of`：认本 home 的终端要靠旧名的档案还在；查询失败按 hc 失败拒绝、什么都不改），label 在改名提交之后才改；失败只记进 `warnings`，hint 给出手工命令 `hc label <地址> crew.staff=<new>`，不回滚——数据已改好，回滚反而让已改的 label 对不上。其他已结束的终端不改：只有 revive 读它们的 `crew.staff`。
- **不换的**：`memory.log` 里历史记录的 `by` 保留旧名（历史日志记的是当时的身份；undo 只核对当前操作者和目标员工，不看 `by`，所以改名后照常能撤销）；`cache/claude-plugin/<old>/`、`cache/pi-extension/<old>.js`（每次上岗重建，同 §4.24）；已结束终端的实例名 `<old>-<slug>`（实例名只是名字）；人写的文字。
- **拒绝**（什么都不改；exit 1 + hint，hc 查询失败 exit 3；网页 400 / 404 / 409 / 502）：
  - 新名不合法（`StaffName::parse`，`invalid`）；新名等于旧名（`invalid`）；旧名不存在（`not_found`）。
  - 新名已被占用：`staff/` 下已有同名目录，**按 ASCII 不分大小写比较**（`refused`）——员工名只有小写，但手放的 `Foo/` 在 Windows / macOS 上和 `foo` 是同一个目录。
  - `staff/<old>` 是符号链接或 junction（`refused`，理由同 §4.24 第 2 条）。
  - 有在岗实例：`hc ls --json --label crew.staff=<old>` 有本机终端（含 `crew run` 起的前台 Commander，它的认领也打 `crew.staff`）（`refused`，hint 让先下岗、或退出前台的 `crew run`）；hc 失败原样报 `External`。在岗时不改名：实例的 MCP 注册里写着 `--staff <old>`、环境里是 `CREW_STAFF=<old>`，改名后它的记忆写入会全部失败。列出的终端各 `hc get` 一次：带 `crew.interactive=1` 但认领它的 `crew run` 已不在前台（`Claim::Stale`：被 SIGKILL、重启后换成新 shell）的不算在岗，改名照常进行，`warnings` 里给出摘 label 的命令（`stale_claim_note`）；`hc get` 失败的照旧算在岗。
  - 它的 `profile.toml` 读不出（`invalid`，hint 先修好、跑 `crew lint`）：改名要重写这份文件。
  - Commander 没有额外规则：`role` 原样保留，改名不改变「至少一个 commander」。**直接 `pi --commander` 的会话不打 label**（扩展不调 hc），挡不住改名；改名后预渲染的 `index.json` 已换成新名，在那个会话里 `/reload` 才注入新名的提示。
  - 员工会话里拒绝（`session::check_write`）；MCP 没有改名工具。
- **锁与顺序**：
  1. 持 `<CREW_HOME>/cache/staff-set.lock`（`FileLock`；取代 §4.24 的 `delete.lock`）。删除、改名、招聘（`manage::hire` / `hire_from` / `hire_checked`）都持它，所以「新名是否已占用」在三者之间不会竞争。**旧的 `cache/delete.lock`**：新版本不读不删，残留无害（锁文件本身没有内容，`cache/` 可随时删）；只有新旧两个版本的 crew 同时删除员工时两者互不排斥，升级时先停掉旧的 `crew serve`。
  1a. 查在岗实例与要改 label 的旧终端（hc，每次最多 5 秒）：放在员工锁之外，持锁调 hc 会让在岗员工的记忆写入等锁超时；`crew run` 本来不持员工锁，持锁查在岗也挡不住并发上岗（与 §4.24 删除相同的残余窗口）。
  2. 再持这个员工自己的 `StaffLock`（2026-12-03 起别人的档案里不再有指向它的字段，不用再持全部员工锁）。
  3. 读出全部要写的文件的原内容，算出新内容，新内容过凭据扫描。
  4. 写：先在原目录里写它自己的 `profile.toml`、`PROFILE.md`，再写其他员工的 `profile.toml`，最后把目录整体改名（`fsutil::rename`）——**目录改名是提交点**。改名前任一步失败：按相反顺序把已写的文件写回原内容，返回原错误；写回也失败时 message 说明「改名未完成且未能完全还原」、hint 列出没还原的文件并让跑 `crew lint`。Windows 不能改名含已打开文件的目录，改名前先放它自己的员工锁（同 §4.24 第 7 条）；改名失败后再取回它的锁才写回。
  5. 放锁后做「跟着换的」第 5、6 步。
  6. **中断后的恢复**：进程在写完文件、目录改名之前被杀（SIGKILL、断电）时来不及写回，留下「`staff/<old>/profile.toml` 里已是 `name = "<new>"`」。**原样重跑同一条 `crew rename <old> <new>` 就补完**：自己的 `name` 已是新值，不用再改，接着改目录名、改 label、刷新提示。`crew lint` 对 name 与目录名不符的 hint 就是这条命令（`crew rename <目录名> <name>`），不再让人手工改目录名（那样会漏掉 label 和预渲染提示）。
- 目标目录竞争：Linux 的 `rename` 能把目录换到一个**空**的同名目录上；第 1 步的全局锁让 crew 自己的招聘不会在中间建出 `staff/<new>/`，crew 以外的进程不管。
- 网页：员工页右上「重命名…」（在「删除…」旁），弹层 `web/src/pages/RenameDialog.tsx` 填新名，接口封装 `api.staff.rename(name, newName)`（`web/src/api/endpoints.ts`）。成功后关掉旧名的员工标签页、打开新名的；有 `warnings` 时用提示条显示。提交前先过这个员工的未保存检查（同删除）：改名后旧名的编辑缓冲区没处可存。

验收：`tests/cli_rename.rs` 的 `rename_moves_the_dir_and_rewrites_the_name`、`rename_rewrites_the_profile_md_heading`、`rename_keeps_the_commander_role_and_moves_its_prompt`、`rename_relabels_revivable_terminals`、`rename_json_shape`、`rename_refuses_with_live_instance`、`rename_refuses_an_existing_name`、`rename_refuses_a_bad_new_name`、`rename_refuses_the_same_name`、`rename_refuses_a_missing_staff`、`rename_refuses_inside_a_staff_session`、`rename_refuses_a_symlinked_staff_dir`（后两个只在 unix）；`tests/serve_write.rs` 的 `rename_via_api_moves_the_staff`、`rename_via_api_refuses_an_existing_name`，`tests/cli_rename.rs` 另有 `rename_warns_when_relabeling_fails`、`rename_refuses_when_hc_fails`；`src/manage/tests.rs` 的 `rename_refuses_a_name_that_differs_only_in_case`、`rename_retitles_only_the_template_heading`；复审修复补的 `tests/cli_rename.rs` 的 `rename_changes_only_the_name_lines_and_keeps_comments_and_tilde`、`rename_refuses_a_profile_it_cannot_change_by_one_line`、`rename_ignores_a_stale_foreground_claim`、`rename_finishes_after_an_interrupted_run`、`rename_rolls_back_when_the_directory_cannot_be_renamed`（最后一个只在 unix），`src/manage/tests.rs` 的 `hire_waits_for_the_staff_set_lock`、`set_top_level_string_changes_one_line_only`；前端 `web/src/panes/lifecycle.test.ts::closing a staff page, deleting or renaming a staff member asks only about that member's unsaved changes`（`make web-test`）。

### 4.29 BF：去浏览器味（整页滚动 / 缩放 / 刷新 / 后退 / 拖放）

依据：用户 2026-12-02 原话「当我用我的触控板在app二指往下拉的时候，我居然可以把整个内部窗口移动。这更像是“没有把浏览器的味道去掉”」。桌面外壳用的是 WebView2（Windows）/ WebKitGTK（Linux），宿主自己的手势与快捷键会漏进来。

- **整页不是滚动容器**：`html` / `body` / `#root` 固定高度（`height:100%`）+ `overflow:hidden` + `overscroll-behavior:none`；真正要滚的容器（`main`、`.aside-body`、标签栏、正文、对话框、终端以外的表格等）加 `overscroll-behavior: contain`，滚到边缘不再把滚动链交给页面。实测（verify-crew，1400×900）：页面里没有任何元素撑宽 / 撑高 `documentElement`（`scrollHeight == clientHeight`、`scrollWidth == clientWidth`，`#staff/bob` 页里 1047 的内容全在 `main` 里）；二指下拉时整窗移动是宿主的弹性回弹 / 下拉刷新，不是页面滚动。
- **宿主行为一律在 `keys/` 拦**（`web/src/keys/browser.ts`，纯函数 `browserGesture`）：
  - 整页缩放：`Ctrl/Cmd + = - 0`，终端聚焦时由 `captureCommand` 先接走（吞掉），其余时候拦下；KB1 起宿主缩放不看有没有终端、也不看键表，一律拦（§4.39.5「宿主手势」）；Ctrl+滚轮一直挂着监听、`preventDefault`。网页与桌面外壳两个界面都拦，只有终端区保留自己的字号缩放（用户 2026-12-02 经 Commander 拍板，第 2 条）。
  - 刷新：F5、`Ctrl+R` / `Ctrl+Shift+R`（macOS `Cmd+R`）拦下。桌面外壳没有地址栏，刷新会丢掉整个工作区状态且没有替代的恢复入口；不改用别的恢复入口，要刷新就重开 app（用户 2026-12-02 经 Commander 拍板，问题清单第 1 条）。
  - **只 `preventDefault`，不 `stopPropagation`**（复审 2026-12-02 P0）：拦的是宿主，不是按键本身。终端（xterm 的 textarea）仍要收到 `Ctrl+R` / `F5` / `Alt+←/→` 并发成 `\x12` / `\x1b[15~` / `\x1b[1;3D`；可编辑区里的 `Alt+←/→` 不归宿主管，交给 CodeMirror 的按词移动（它自己 `preventDefault`，宿主不会后退）。应用自己的命令（§4.26 的表）仍然吞掉，因为那些是 crew 自己占用的组合键。
  - 后退：`Alt+←` / `Alt+→` 拦下（用户 2026-12-02 经 Commander 拍板，第 3 条）。`hooks.ts` 只用 `replaceState` 写 hash，历史里没有应用的页面，后退只会离开当前内容。
  - Backspace 后退：焦点不在输入 / 文本域 / 搜索框 / 可编辑区时拦下，输入区照常编辑。
  - 查找条：`Ctrl+F`、`Ctrl+G`、`Ctrl+Shift+G`、`F3`、`Shift+F3`（macOS `Cmd+F` / `Cmd+G` / `Cmd+Shift+G`）一直拦下，不看焦点、弹层、键表（crew-rs#439，用户 2026-12-10：按 `Ctrl+Shift+G` 偶尔弹出查找条）。`Ctrl+Shift+G` 是 `open_flow` 的默认键，弹层开着（`app` 范围不成立）、命令解绑或改键、输入法组字中时命令不接，原来漏给宿主；组字中宿主手势也按不在组字认键。捕获阶段只为拦宿主而 `preventDefault` 的事件记在 `useKeyDispatch` 的 `hostOnly`（`WeakSet`），冒泡阶段经 `keys/browser.ts::bubbleView` 不把它当成「别处已处理」：用户把 `Ctrl+F` 绑给 `focus_search`、`F3` 绑给 `help`、`Ctrl+G` 绑给 `save` 时命令照跑、宿主照拦（评审 P0-1；F5、`Ctrl+R`、Backspace 原来也有同样的漏法，一并修好）。只 `preventDefault`：终端照样收到 `Ctrl+F`（readline 的 `\x06`）；编辑器没装 `@codemirror/search`，这些键在 CodeMirror 里没有绑定（macOS 的 `Ctrl+F` 是它的 emacs 式光标右移，不在表里）。
- **拖放**：`isFileDrag(types)`（`dataTransfer.types` 里有 `Files` 或 `application/x-moz-file`）为真的 `dragover` / `drop` 在 window 上 `preventDefault`，文件拖进窗口不再让 WebView 打开文件；`dragsBrowserPayload(target)`（`a[href]` / `img`）为真的 `dragstart` 拦下，拖链接 / 图片不拖出浏览器那一套。应用自己的行、标签页、面板标题栏拖放带自定义 MIME，不受影响（`desktop/main.rs` 的 `.disable_drag_drop_handler()` 仍是要的，理由见 §4.12）。
- **选中与右键**：非输入区文字不选中（`body { user-select: none }`，输入框、文本域、可编辑区、`.cm-content`、`.xterm`、`.diff`、`pre`、`table`、`.body`、`.finding`、弹层段落、`.setting`、`.term-notice` 例外——错误提示里的 `crew: … hint: …`、lint 结果、设置页路径都要能复制），`img, a { -webkit-user-drag: none }`；系统右键菜单只留在输入框 / 编辑器（`shell/nativeMenu.ts`，已有，2026-12-02 之前就实现；用户 2026-12-02 经 Commander 确认按这个计划）。**终端有自己的右键菜单**（用户 2026-12-03：「右键终端的时候仍然是浏览器默认的 tooltip，这个要改掉」）：和左栏行、面板标题栏同一个 `widgets/ContextMenu.tsx`，项由 `web/src/term/menu.ts` 的 `termMenuItems` 生成（纯函数，`menu.test.ts`）——「复制」（没有选区时置灰）、「粘贴」、「全选」、「清屏」，顺序固定；「清屏」只清 xterm 的画面与回滚内容（`terminal.clear()`），不发任何字节给终端里的程序；不提供「向右 / 向下分屏」（要新开 shell，那是 `App` 的 `openShell`，面板内容拿不到，标题栏右键仍有这两项）。打开方式与左栏行一致：右键，或 `Shift+F10` / 菜单键（捕获阶段拦下，xterm 收不到这条键；`web/src/term/TermPane.tsx`），关掉后焦点回终端。面板自己的 `onContextMenu` 先 `preventDefault` 再 `stopPropagation`，比 `App` 的窗口监听早，`.xterm` 因此从 `nativeMenu.ts` 的白名单里去掉；xterm 自己的 `contextmenu` 处理器仍先跑（把光标下的词选上、挪 textarea），所以「复制」读到的是这一下之后的状态。剪贴板走系统异步剪贴板 `navigator.clipboard`（`web/src/term/clipboard.ts`：`copyText` / `pasteText`，被拒或不可用时返回 `false`，由 `panes/term.tsx` 弹 toast「没能写入剪贴板」/「读不到剪贴板」）；粘贴经 `terminal.paste()` 交回 xterm（和键盘 Ctrl+V 同一条路径，受终端程序的括号粘贴模式约束）；桌面外壳里网页读剪贴板要窗口开 `enable_clipboard_access()`（Tauri 默认不放），`desktop/` 还没开——在 app 里「粘贴」暂时可能报上面那条 toast。键盘路径不经过这里、也不读剪贴板（用户 2026-12-04）：键位按键盘所在的系统判断（`web/src/term/clipboardKeys.ts::clipboardAction`，纯函数，`clipboardKeys.test.ts` 逐平台测：`clipboardKeys.test.ts::Windows: Ctrl+C copies a selection and leaves the program alone without one`、`clipboardKeys.test.ts::Windows: Ctrl+V pastes, Ctrl+Shift+C copies, Ctrl+Shift+V pastes`、`clipboardKeys.test.ts::Linux: Ctrl+C / Ctrl+V still reach the program, Ctrl+Shift+C / V copy and paste`、`clipboardKeys.test.ts::macOS: Cmd+C / Cmd+V, and Ctrl+C / Ctrl+V still reach the program`、`clipboardKeys.test.ts::the help dialog shows the keys each platform actually accepts`（帮助弹层的键位表与判断是同一份）；用 `navigator.platform`，不按 serve 跑在哪——Windows 桌面 app 连 WSL 也按 Windows），认出来的键在 `attachCustomKeyEventHandler` 里返回 `false` 且不 `preventDefault`，浏览器自己的 copy / paste 事件落到 xterm 的处理器上（选区写进 `clipboardData`、剪贴板内容按程序的括号粘贴模式编码），Windows 上 Ctrl+C / Ctrl+V、Linux 上 Ctrl+Shift+C / V（Chromium 没有 Ctrl+Shift+C 这个加速键，自己发一次 copy 事件）、macOS 上 Cmd+C / V。验收：`menu.test.ts::copy is disabled until the terminal has a selection`、`menu.test.ts::the terminal menu offers copy, paste, select all and clear in order`、`clipboard.test.ts::paste hands the clipboard text to the terminal`、`nativeMenu.test.ts::列表行、正文、空白处、终端换成应用自己的菜单`。菜单开着时终端继续输出不会把它关掉（xterm 的滚动条是自绘的 `xterm-scrollable-element`，不派发 `scroll`，`ContextMenu` 的捕获阶段 `scroll` 监听收不到；2026-12-03 用持续输出的假 hc 实测 5 秒菜单仍在）。已知取舍：程序开了鼠标上报（`vim` 的 `mouse=a`、`tmux`）时，右键既会作为鼠标事件发给程序，也会弹这个菜单——还没按 `mouseTrackingMode` 分流，需要的话再改成只在 `Shift+右键` 时弹。
- **桌面外壳侧**：不调 `zoom_hotkeys_enabled(true)`；刷新 / 后退是否还会被 WebView2 自己吃掉（`AreBrowserAcceleratorKeysEnabled` Tauri 不暴露）要在 Windows 实机验证，未验证前记在报告。
- **验收**：`web/src/keys/browser.test.ts::page zoom keys are the browser's whether or not a terminal is shown`、`web/src/keys/browser.test.ts::reload keys are always the browser's, in every focus target`、`web/src/keys/browser.test.ts::find keys are always the host's, whether or not open_flow takes Ctrl+Shift+G`、`web/src/keys/browser.test.ts::a find key bound to a bubble command still runs it while the host is kept out`、`web/src/keys/browser.test.ts::history on Alt+arrow is blocked outside editors, Backspace only outside text editing`、`web/src/keys/browser.test.ts::a file drop carries Files; an in-app row or text drag does not`、`web/src/keys/browser.test.ts::dragging a link or an image is the browser's, dragging an app row is not`、`web/src/keys/browser.test.ts::host gestures are only default-prevented so the terminal still receives the key`；页面级：`documentElement.scrollHeight == clientHeight` 且二指下拉 / Ctrl+滚轮 / F5 / 拖文件进窗口后工作区不移动、不刷新、不跳页（verify-crew 的 `web` 驱动只能在 Chromium 里验证前半截，宿主手势在 Windows 实机补）。

### 4.31 IPC：前端打进 app，页面只走 Tauri IPC，外壳 ↔ serve 走 stdio（方案 C）

依据：用户 2026-12-03 拍板「直接弄方案 C」；只做 app，不再需要浏览器；外壳边界改为「也转发页面的 `/api/*` 请求与终端流，只搬运、不做业务判断，不调用 hc，不读写 `~/.crew`」；通道用 stdio；serve 的 HTTP 监听只留给测试和调试；`api` 号严格相等。设计与对比见 `crew-rs-work/reports/2026-12-03-senior-be-split-frontend-c-reeval.md`、ADR 0003。

```
页面（app 内本地页）──invoke / Channel──▶ crew-desktop ──stdin/stdout 帧──▶ crew serve --stdio（WSL 或本机）──▶ hc
```

#### 4.31.1 页面 ↔ 外壳（Tauri IPC）

命令只给 `crew` 窗口（`desktop/capabilities/`）；参数、返回都是 JSON（camelCase），`Channel` 见下。

| 命令 | 参数 | 返回 | 说明 |
|---|---|---|---|
| `api` | `{method, path, body?, ifMatch?}` | `{status, etag, contentType, body}` | `method` ∈ `GET` `POST` `PUT` `DELETE`；`path` 以 `/api/` 开头、可带 `?query`（原样转给 serve）；`body` 是 JSON 文本（字符串）或省略，≤ 256 KiB；`ifMatch` 原样作为 `If-Match`。`status` / `body` 就是 serve 的回复（`body` 是文本：JSON 或 `text/markdown`），`etag` 没有时是 `null`。**非 2xx 也是正常返回**（页面照旧解析 `{error,hint}`）。外壳自己的失败也合成成同样的形状：serve 还没就绪或正在重启 → `503` + `{"error","hint","backend":"restarting"}`；serve 已经退出且不再重启 → `503` + `"backend":"stopped"`；参数不合规（方法、路径、体积）→ `400`。invoke 本身只在参数无法反序列化时 reject |
| `term_open` | `{path, onData: Channel<ArrayBuffer>, onEvent: Channel<TermEvent>}` | `id`（u32） | `path` 就是原来 WS 的 `/api/terminals/<地址>/ws?cols=&rows=&history=&fg=…`（`term/size.ts::streamPath` 照用），外壳原样交给 serve。立即返回 `id`；打开成功与否经 `onEvent` 告知 |
| `term_input` | `{id, data: number[]}` | — | 键入的字节（原来的 WS 二进制帧）；serve 照旧去掉 Ctrl+\ |
| `term_text` | `{id, text}` | — | 原来的 WS 文本帧原样：`{"cols","rows"}` 或 `{"display":{…}}`；别的 serve 丢弃 |
| `term_ack` | `{id, bytes}` | — | 流控：页面把 `onData` 收到的字节**写进 xterm 之后**（`terminal.write` 回调里）报告字节数；外壳原样转给 serve，serve 原样作为 hc 的 CREDIT。不报就会在 hc 的窗口用完后停住输出 |
| `term_close` | `{id}` | — | 关闭；之后不再有该 `id` 的事件。窗口关闭时外壳自动关掉该窗口的全部终端 |
| `get_desktop` | — | `{location: {kind, distro?}, frame: "custom", api, build: {version, commit}, legacyCookie}` | 取代 `window.__CREW_DESKTOP__`；serve 还没连上时也回答（`crew` 窗口先于 serve 打开，§4.12「启动」），这时 `api` / `build` 为 `null`，连上后来自当前 serve 的 hello，`location` 是正在连的位置。`legacyCookie` 是旧版留在 `http://127.0.0.1/` 下、名字以 `crew-` 开头的 cookie（`name=value; …`），读不到为 `null`；页面据此一次性迁移偏好到 localStorage（是否迁移过由页面记在 `crew-prefs-migrated`，外壳不记状态） |
| `get_backend` | — | `{phase: "connecting", location, restart}` \| `{phase: "ready", location}` \| `{phase: "failed", location, problem: {message, hint, stderr, open_advanced}}` | 与 serve 的连接到了哪一步（`page::backend_view`）；页面载入时问一次、每收到 `backend-state` 再问一次。`restart`：W5 正在重启 |
| `retry_start` | — | — | 失败屏的「重试」：按保存的位置重新启动，窗口不变；没有保存的位置时 reject `{message, hint}` |
| `switch_location` | — | — | 取代导航到 `/.crew-desktop/switch-location`：结束 serve、打开选择页（`?choose=1`）、关掉 `crew` 窗口 |
| `set_ui_lang` | `{lang}` | — | 页面换语言时调；外壳改托盘文字并记进 `cache.json` 的 `ui_lang_seen`（§4.36.2；取代读 cookie `crew-lang`）。`lang` 必须是托盘表里有的语言 |
| `set_ui_theme` | `{theme}` | — | 页面启动时与生效主题变化时由 `shell/theme.ts` 的 `watchTheme` 调（所选界面主题的 `appearance`，`dark` / `light`；骨架屏期间也调，ADR 0009 §3.11）；外壳立刻改 `crew` 窗口背景，并记进 `cache.json` 的 `ui_theme_seen`；下次启动窗口与选择页在页面画出来之前就用 `app.toml` 的 `ui.theme`（为 `dark` / `light` 时），否则用 `ui_theme_seen`（启动不闪，2026-12-03；§4.36.5）。窗口一律先隐藏：`crew` 窗口等页面调 `page_ready` 才显示，选择页在 load 完成时显示，5 秒兜底（`desktop/src/reveal.rs`）。验证：`reveal::tests::backgrounds_match_the_page_stylesheets`、`reveal::tests::theme_tags_round_trip_and_reject_others` |
| `list_fonts` | — | `string[]` | 本机装了的字体族（设置页的字体选择器）：Windows 用 PowerShell 的 `InstalledFontCollection`（不弹窗口），Linux `fc-list : family`，macOS `system_profiler SPFontsDataType -json`；成功的结果缓存，失败不缓存（下次再试）；PowerShell 用 System32 下的绝对路径，10 秒没结束就杀掉、返回空表（选择器只剩「默认」）；Windows 返回本地化族名（「微软雅黑」），CSS 里同样能用（2026-12-03 真机）。不加依赖。验证：`fonts::tests::fc_list_keeps_the_first_name_of_each_family_once` 等（`desktop/src/fonts.rs`） |
| `get_app_config` | — | `{path, revision, exists, doc, error}` | 本机 `app.toml` 转成的 JSON，字段含义只由页面解释；完整语义见 §4.36.5。验证：`desktop/src/appfile.rs::tests::toml_turns_into_plain_json` 等（§4.36.9） |
| `set_app_config` | `{ops: [{op: "set", path, value} \| {op: "remove", path}]}` | 写入后的同一形状 | 按键改写、保留注释与不认识的键；不能写 `[location]`；不合规或文件有语法错时整批拒绝（reject `Problem`），什么都不写；完整规则见 §4.36.5 |
| `get_themes` | — | `{dir, revision, files: [{name, text, problem}], error}` | app 配置目录下 `themes/` 里的主题文件原文（ADR 0009 §3.9）：外壳只按文件名（第一层、`.json` 结尾不分大小写、不以 `.` 开头、跟随符号链接的普通文件）、大小（单个 ≤ 1 MiB 否则 `too_large`）、个数与总量（≤ 64 个、≤ 8 MiB，超出 `over_limit`）筛选，不解析内容；非 UTF-8 记 `not_utf8`；读失败的文件整轮等一次 100 ms 后各重读一次，仍失败记 `unreadable`。`revision` 从 1 起，扫描结果与上次不同才加一；`error` 是目录本身读不了的英文原因。async，不在主线程读文件。外壳启动时建这个目录。验证：`themedir::tests::files_past_the_limits_are_named_but_not_read`、`themedir::tests::an_unreadable_file_is_read_again_once`、`themedir::tests::a_file_read_again_keeps_its_place_in_the_total`（重读的文件第一遍先按大小占住总量，结果与没被锁时相同）、`themedir::tests::the_revision_moves_only_when_the_folder_changed`、`themedir::tests::the_text_is_the_files_bytes`、`themedir::tests::the_view_serializes_as_the_page_expects`；`git grep -n serde_json desktop/src/themedir.rs` 无输出 |
| `page_ready` | — | — | 页面第一屏提交到 DOM 后调一次（`web/src/main.tsx` 的 `Ready`）：外壳这时才显示 `crew` 窗口（托盘启动的不显示）。只等 load 完成时，浅色主题下先亮出 70–100 ms 的空白背景（2026-12-03）；load 完成后 2 秒仍没收到就照样显示（`reveal::AFTER_LOAD`），5 秒总兜底不变。验证：`tests::the_crew_window_leaves_html5_drag_and_drop_to_the_page`（源码核对 `.visible(false)` 与 `reveal::AFTER_LOAD`）与真机逐帧录屏 |

`TermEvent`（`onEvent` 的消息，按 `type` 区分）：

| `type` | 字段 | 含义 |
|---|---|---|
| `size` | `cols, rows` | 连上了；hc 回复的终端尺寸（原来 WS 的第一条文本帧） |
| `error` | `status, error, hint` | 打开失败（原来 WS 握手前的 HTTP 错误），之后不再有事件 |
| `closed` | `code, reason` | 流结束。`1000` 正常；`4000` 终端已结束，`reason` 是 `{"exit_code":…}`（同 §4.26 V2-be）；`1012` serve 重启或退出（`reason` 为 `backend-restarted` / `backend-stopped`），页面等 `backend-restarted` 事件后重开 |

`onData` 的每条消息是一段原始终端字节（`ArrayBuffer`）。外壳读空就发：阻塞取到第一段后，把已经到达的都取完，最多攒 64 KiB 发一条，不用定时器。

窗口事件：`backend-restarted`（无载荷）在 serve 重启并通过 hello 校验后发给 `crew` 窗口；页面重新拉数据、重开终端。重启后 `api` 不相等时不发，`crew` 窗口换成失败屏。`backend-state`（无载荷）在连接状态可能变化时发给 `crew` 窗口，页面收到后调 `get_backend`。`app-config-changed`（无载荷，§4.36 AT2）在外壳的监听线程发现 `app.toml` 的字节与外壳上次读到或写入的不同时发给 `crew` 窗口，页面收到后调 `get_app_config`；外壳自己的写入不发（`desktop/src/appwatch.rs`，验证见 §4.36.9）。`themes-changed`（无载荷，ADR 0009 §3.9）：`appwatch` 的目录模式（`appwatch::spawn_themes`，第二个监听线程，去抖同 §4.36.6）监听 `themes/`、其中符号链接文件指向的目录和上一级配置目录（`themes/` 删掉再建时重挂），去抖后重扫，结果与上次不同时发给 `crew` 窗口，页面收到后调 `get_themes`；`Access` 事件不算。验证：`appwatch::tests::theme_files_wake_the_themes_watcher`、`appwatch::tests::a_theme_file_change_reaches_the_callback_once`、`appwatch::tests::a_removed_themes_folder_is_watched_again`、`appwatch::tests::an_edit_of_a_linked_theme_reaches_the_callback`、`appwatch::tests::a_dangling_theme_link_is_seen_when_its_file_appears`（真 inotify，按轮数断言：一次改动恰好一轮，扫描自己的读事件和无关文件零轮）。悬空的主题链接：目标所在目录存在就一起监听，目标文件出现时即时生效；目录也不存在时不监听、不轮询，等下一次别的事件或页面重载。`serve-event`（§4.35，EV3 起）：载荷是 serve `EVENT` 帧 payload 的原文（字符串，例如 `{"topic":"staff"}`），外壳不解析、原样发给 `crew` 窗口；页面按 `topic` 静默重取。

页面入口：`crew` 窗口加载 app 内的 `app.html`（与选择页 `index.html` 同在 `frontendDist`）。


**界面字体与缩放（2026-12-03，用户：「可以修改 UI 界面的字体和 zoom，放到设置里；字体允许 search，不应该直接输入；终端字体只能有一个，界面字体也只能有一个」）**：设置页新增「界面」一节。

- **界面字体**：从 `list_fonts` 的全部字体里选一个（可搜索，输入框只过滤），存 app.toml 的 `ui.font`（§4.36.2；旧版在 localStorage `crew-ui-font`），套到 `:root` 的 `--ui`，后面自动接 app.css 原来的默认栈（`web/src/widgets/fonts.ts` 的 `DEFAULT_UI_STACK`，`fonts.test.ts` 核对两边一致）。
- **终端字体**：同一个选择器，只列等宽字体（页面在画布上量 `i` 与 `W` 同宽才算）。比例字体会把终端的格子排乱，所以不列。
- **缩放**：整个界面（含终端）一起缩放，同 VS Code 的 `window.zoomLevel`，用 WebView 自己的缩放（`webview.setZoom`，capability `core:webview:allow-set-webview-zoom`），文字按新的设备像素重排、不糊，xterm 按 CSS 像素算格子不受影响。档位 50%–200%（`ZOOM_STEPS`），存 app.toml 的 `ui.zoom`，首帧之前套上。
- **快捷键**：`Ctrl/⌘ + = - 0` 与 `Ctrl+滚轮`：终端在显示时照旧改终端字号，别处缩放整个界面（`keys/bindings.ts` 的 `ui-zoom`）。
- **验证**：`web/src/widgets/fonts.test.ts`（过滤、迁移、档位）、`web/src/keys/bindings.test.ts::zoom keys size the terminal font while a terminal is shown and the whole window elsewhere`。

#### 4.31.2 外壳 ↔ serve（`crew serve --stdio` 的帧协议）

- 拉起：本机 `crew serve --stdio`，WSL `wsl.exe -d <发行版> --cd <工作目录> --exec /usr/bin/env PATH=<登录 PATH> [HC_SESSION=…] <crew> serve --stdio`。外壳靠 `serve --help` 里有 `--stdio` 认出够新的 crew（取代 `--no-open`）。`--stdio` 与 `--port`、`--open`、`--exit-on-stdin-close` 互斥（用法错误，exit 2）；stdin 读到 EOF 即停止（同 `--exit-on-stdin-close` 的收尾与 5 秒宽限）。
- serve 先写一行 `CREW-STDIO/1\n`，然后只写帧。外壳逐行跳过这一行之前的任何输出（记 stderr，最多 64 KiB），10 秒内等不到就当作启动失败。`--stdio` 模式下 serve 一启动就把原来的 stdout 留给帧写入器、把 fd 1 指到 stderr，子进程或误用的 `println!` 都不会破坏帧。
- 帧：9 字节头 `channel: u32 LE`、`kind: u8`、`len: u32 LE`，然后 `len` 字节 payload，单帧最多 16 MiB（与 hc connect 同一布局）。

| kind | 方向 | channel | payload |
|---|---|---|---|
| `0x01 HELLO` | serve → 外壳 | 0 | `{"api":<整数>,"build":{"version","commit"}}`，紧跟在 `CREW-STDIO/1` 之后，只发一次 |
| `0x10 REQUEST` | 外壳 → serve | 请求号（≥1） | `{"method","path","body"?,"if_match"?}`（`path` 含 `?query`；`body` 是字符串） |
| `0x11 RESPONSE` | serve → 外壳 | 同请求号 | `{"status","content_type","etag"?,"body"}`（`body` 是字符串）。回复可以乱序 |
| `0x20 TERM_OPEN` | 外壳 → serve | 流号（≥1） | `{"path"}`（同 `term_open`） |
| `0x21 TERM_TEXT` | 双向 | 流号 | serve → 外壳：第一条是 `{"cols","rows"}`；外壳 → serve：尺寸 / 配色 JSON |
| `0x22 TERM_DATA` | 双向 | 流号 | 原始字节：serve → 外壳是终端输出，外壳 → serve 是键入 |
| `0x23 TERM_CREDIT` | 外壳 → serve | 流号 | `u32 LE` 字节数（页面的 `term_ack`） |
| `0x24 TERM_CLOSE` | 双向 | 流号 | 外壳 → serve：空，关闭；serve → 外壳：`{"code","reason"}` |
| `0x25 TERM_ERROR` | serve → 外壳 | 流号 | `{"status","error","hint"}`：打开失败，流随之结束 |
| `0x30 EVENT` | serve → 外壳 | 0 | `{"topic":"staff"}`（§4.37 起另有 `{"topic":"hc"}`）：服务器主动推送，数据变了、该重取了（§4.35，EV2 起）；`topic` 只加不改，外壳原样转成窗口事件 `serve-event` |

- 请求在 serve 里照 §4.27 分发：读请求进读池、写请求进唯一的写线程、队列满回 503；路由、`If-Match`、`{error,hint}` 与 HTTP 完全相同（同一个 `Server::dispatch`）。stdio 不过 guard（管道只有父进程持有，等同鉴权）；HTTP 模式照旧过 guard。
- 终端流：每条一个线程，与 WS 相同地 attach（失败回 `TERM_ERROR`；终端已结束则直接 `TERM_CLOSE` 4000）；输出写成 `TERM_DATA`，**不在 serve 里给 hc 记 CREDIT**，只转发外壳的 `TERM_CREDIT`，背压从页面一路传到 hc。没有 ping / 看门狗：外壳死了 stdin 就 EOF，serve 退出时 drop 全部写端。
- 外壳：stdout 一条读线程按 channel 分发（请求号 → 等待中的 `api` 调用；流号 → 该终端的 `onData` / `onEvent`）；写 stdin 只经一条写线程（队列，调用方不阻塞）。stdout EOF = serve 退出：所有在途 `api` 回 503，所有流发 `closed 1012`，然后按 §4.12 W5 重启。

#### 4.31.3 版本

- `crew::serve::API_LEVEL`（2 起是 stdio，3 起招聘带 `template` / `ui_lang`；回复里只加字段不升，**请求里新增字段要升**（请求体拒收未知字段，新页面打旧 serve 会 400），删改字段、改语义、改协议也升）出现在 hello 和 `GET /api/meta` 的 `api`；`API_LEVEL` 现为 8（4 是主干已有的版本，5 是显示名路由进来时升的，6 是 §4.35 的 `EVENT` 帧与 `/api/events/ws`，7 是 §4.37 的 `/api/hc*`，8 是已读路由 `POST /api/terminals/<address>/seen`）：新增路由也升号（2026-12-03 Commander 决定）——老页面不调 `POST /api/terminals/<address>/alias`（第 17 项），但新页面打旧 serve 会拿到 404 才发现版本不匹配；升号让外壳在 hello 就拒绝启动并给出升级命令，比页面上少一个功能清楚。`build.commit` 由 build.rs 取 `git rev-parse --short HEAD`，取不到写 `unknown`，只用于提示。
- 外壳编进 `EXPECTED_API`，hello 的 `api` 必须严格相等，否则结束 serve，`crew` 窗口的失败屏报错：两边的 `api` 与 commit、可以照做的升级命令（WSL：在发行版里重新安装 crew，例如 `make install-linux`；本机：重新运行安装包），用户点「重试」即重新探测。
- EV2（§4.35.6）新增帧 `0x30 EVENT` 与 HTTP 路由 `/api/events/ws`，按本条升到 6，`EXPECTED_API` 同一提交改。
- HI（§4.37.3）新增 `GET /api/hc`、`GET /api/hc/latest`、`POST /api/hc/install`，按本条升一号（合并时主干的号加一，现在是 6 → 7），`EXPECTED_API` 同一提交改。
- 已读路由 `POST /api/terminals/<address>/seen`（§4.23 第 18 项）按本条升到 8（#400 先合进主干占了 7），`EXPECTED_API` 同一提交改。
- UP2（§4.41）新增 `GET /api/update`、`GET /api/update/latest`、`POST /api/update`，按本条升一号（合并时主干的号加一，现在 8 → 9），`EXPECTED_API` 同一提交改。外壳 `get_desktop` 加的 `appVersion`、`appUpdatable` 只是回复字段。
- 检查：`arch_tests::desktop_expects_the_served_api_level`（读 `desktop/src/backend.rs` 断言两数相等）。改接口时是否升号靠评审：路由表改动必须同时说明「只加字段」还是升号。

#### 4.31.4 验收

`tests/serve_stdio.rs::hello_carries_the_api_level_and_build`、`tests/serve_stdio.rs::a_request_round_trips_like_http`、`tests/serve_stdio.rs::a_terminal_stream_forwards_data_and_credit`、`tests/serve_stdio.rs::a_finished_terminal_closes_with_4000_and_a_bad_open_is_an_error`、`tests/serve_stdio.rs::stdin_eof_stops_the_server`、`tests/serve_stdio.rs::nothing_but_frames_follow_the_magic_line`、`tests/cli_serve.rs::stdio_conflicts_with_port`、`tests/serve_write.rs::meta_reports_api_level_and_build`、`serve::stdio::frame::tests::frame_bytes_match_the_desktop_wire`；`desktop/src` 的帧编解码与分发单测；`arch_tests::main_crate_embeds_no_web_assets`。

### 4.32 TPL：员工档案模板按语言选、Commander 模板

依据：DESIGN 第 31 条（用户 2026-12-03，三次变更后定稿：不判断首次安装；招聘不带语言参数；网页招聘的模板语言跟 app 界面语言）。

- **目录**：`prompts/template/{cn,en}/profile/{default,commander}.md`（原 `prompts/profile.md` 挪成 `cn/profile/default.md`）。四份都只许 `{name}`，开头 `# {name}`，不写 `profile.toml` 的字段（DESIGN 第 30 条）。`staff::template::ProfileTemplate::text` 用 `include_str!` 取。
- **模板种类**：`crew hire --template default|commander`（clap 值，不认识的是用法错误 exit 2；`--from` 不能同时用）；网页 `POST /api/staff` 的 `template`（`"default"` / `"commander"`，省略为 default，不认识的 400）。`commander` 写 `role = "commander"`。名字、agent、title、scope 照旧必填：侧栏空状态的「新建 Commander」按钮由页面填 `name = "commander"`、`agent = "pi"`、`scope = "global"`、title 用界面语言，不写模型。
- **模板语言**（`staff::template`，纯函数）：
  - 网页招聘：请求的 `ui_lang`（页面当前界面语言，界面上不出现语言选项）→ `lang_from_ui`：`zh` 开头为 cn、`en` 开头为 en，别的 400（hint 写可用的值）；省略时同命令行。
  - 命令行 / 省略 `ui_lang`：`os_lang` → `detect_lang`：原生 Windows 看 `GetUserDefaultUILanguage`（主语言 0x04 为 cn）；其余按 `LC_ALL` > `LC_MESSAGES` > `LANG` 里第一个非空的值，`C` / `POSIX`（含 `C.UTF-8`）判断不出；判断不出用 en。
  - **WSL 的 `C.UTF-8`**：不去问 Windows 的语言（要起 Windows 进程，为一次招聘不值）；从 app 招聘时模板语言本来就跟界面语言走，只有命令行在这种环境里会拿到英文模板，由负责招聘的 agent 按用户语言改写 PROFILE.md（teamup 招聘一节写了这句）。
- **回复**：`crew hire --json` 与网页招聘的回复多 `role`（`staff` / `commander`）和 `template`（`default` / `commander`，`--from` 导入时为 `null`）。
- **接口版本**：请求体拒收未知字段，新页面带 `template` / `ui_lang` 打旧 serve 会 400，所以 `API_LEVEL` 升到 3（§4.31.3 的规则改为「请求里新增字段要升」）。
- **成员规程改英文**：`prompts/protocol.md` 的语义不变、仍在 1536 字节内；四个小节标题是 `Done and scope`、`Reporting`、`Memory`、`Stop and report`。报告首部的键仍是 `结论` / `未验证项`（`crew accept` 用 `report::CONCLUSION_KEY` / `UNVERIFIED_KEY` 解析，规程里原样写出并注明 keys verbatim）。系统提示里 crew 自己生成的段标题（`成员规程`、`你的档案` 等）这次不动。
- **不做**：不判断「首次安装」、不自动建员工、不写标记文件。

验收：`staff::template::tests::locale_values_map_to_template_languages`、`staff::template::tests::os_language_follows_posix_precedence_and_falls_back_to_english`、`staff::template::tests::windows_uses_the_ui_language`、`staff::template::tests::ui_language_tags_pick_the_template_and_others_are_refused`、`staff::template::tests::templates_use_only_the_name_placeholder`、`staff::hire::tests::commander_template_writes_the_role_and_its_profile`、`tests/cli_hire.rs::commander_template_follows_the_system_language`、`tests/cli_hire.rs::unknown_template_is_a_usage_error`、`tests/cli_hire.rs::json_shape`、`tests/serve_write.rs::hire_takes_the_template_and_the_page_language`、`launch::prompt::tests::section_order_fixed`。

### 4.33 RT：汇报树、通信规则与「在干什么」

依据：DESIGN 第 32 条（用户 2026-12-03 审过草案后拍板：规程上限提到 2048；删除 `profile.toml` 的 `reviews_to`，汇报关系只由 Commander 派活时定；对接人只记在被派活的一端；没有汇报标签不连线；`crew msg` 本次不做；并入 `crew.doing`）。调研：`crew-rs-work/reports/2026-12-03-scout-agent-hierarchy.md` §1、§6。ADR 0004。

#### 4.33.1 数据：hc 标签

| 标签 | 值 | 谁写 | 何时失效 |
|---|---|---|---|
| `crew.reports_to` | 汇报对象的实例名（hc 终端名）；目标是本项目的 Commander 时是符号 `^commander`（`hc::report::COMMANDER_TARGET`）；别的没有名字的目标是 `@<地址>` | `crew dispatch`、`crew revive`（沿用）、`crew report-to` | 终端结束 |
| `crew.liaison` | 对接人实例名，逗号分隔（只记在被派活的一端） | `crew dispatch --liaison` | `crew accept` 摘掉；终端结束 |
| `crew.doing` | 一个短语：在做的事（不写「已完成」「等待评审」这类状态词，状态由界面图标表达；交付后保留最后一句，用户 2026-12-09），用任务的语言写（用户 2026-12-09：任务文件是 Commander 按用户语言写的，doing 跟着它，不新增配置；员工自己写的 ≤ 32 列，`infra::width` 按显示宽度计、汉字算 2 列，约 16 个汉字；去掉换行与首尾空白，过凭据扫描。用户 2026-12-03：「员工只需要简单写 doing 即可」。派活时默认取任务文件标题，**整句照写、不截断**（用户 2026-12-09：截断会在左栏留下「…」，放不下由界面右端渐变淡出）；标题命中凭据、带控制字符、或超过 1 KiB（`hc::report::DOING_FROM_TASK_MAX_BYTES`）时不打这个标签、stderr 警告，见 §4.33.2） | `crew dispatch`（默认取任务文件标题）、`crew doing`、MCP `crew_doing`、`crew revive`（沿用） | 终端结束（用户 2026-12-09：验收不摘，人回来还要看） |

- 存实例名：revive 换地址不换名字；`hc send <名字>` 可用；`crew dispatch` 保证实例名不重名。
- `^commander`（用户 2026-12-03）：Commander 的终端常常没有实例名（用户在自己终端里 `crew run` 起的前台会话），按地址存 revive / 重开就断。写入：`crew dispatch` 没给 `--report-to`、或给的目标就是派活人自己的终端，且派活人是本项目的 Commander（终端的 `crew.staff` 的档案 `role = commander`、`crew.project` 等于这次派活的项目，`launch::relation::caller_commander`）时写这个符号；`crew report-to <实例> <目标>` 的目标是该实例所在项目的 Commander 终端时同样写它；`crew revive` 沿用它的前提是运行 revive 的就是本项目的 Commander，否则换成运行者。dry-run 不查 hc，不写符号。规程里的 `{report_to}`（`hc send` 目标）渲染成 Commander 现在的名字，没有名字时是地址。
- 同项目有多个 Commander 终端时（`hc::report::commander_for`）：这个实例的 hc `parent`（派它的那个）是其中之一就取它；否则取 `created_ms` 最大的（最近启动的），同时启动的取地址小的。结果不依赖 `hc ls` 的顺序。
- 解析（库函数 `hc::report::resolve`，纯函数，输入是在岗终端列表和标签）：`crew.reports_to` 的名字在岗 → `{name, address, source: "label"}`；`^commander` → 本项目当前的 Commander 终端，同样 `source: "label"`；名字不在了 → 本项目的 Commander 实例（`crew.staff` 的档案 `role = commander`，前台认领的终端也算）`source: "commander"`；再没有 → hc `parent` `source: "parent"`；**没有这个标签 → `null`**。
- 读标签要 `hc get`（`hc ls --json` 不带标签）：左栏每 3 秒轮询一次，每个 crew 实例一次 `hc get`，不缓存（`crew.doing` 随时会变；`LabelCache` 只缓存不会变的 `crew.staff`）。

#### 4.33.2 CLI 与 MCP

- **`crew dispatch <staff> --task <file> … [--report-to <实例名|地址>] [--liaison <实例名|地址>]... [--doing <文本>]`**：`--report-to` 收实例名或地址（地址会换成那个终端的名字再存，没有名字存 `@<地址>` 并在 stderr 警告）；没给就是派活人（`HC_TERMINAL_ID` 的终端，查不到名字时按 `@<地址>` 存，不拒绝）。显式给的汇报对象或对接人不在岗：exit 1 + hint（先 `crew brief`），不起终端。`--doing` 没给时取任务文件第一个非空行（必须以 `# ` 开头），去掉 `任务：` / `Task:` 前缀，**整句照写、不按列截断**（用户 2026-12-09：派活不因标题长失败，也不要「…」；左栏放不下时右端渐变淡出）；没有标题、或标题只有「任务」「Task」时不打这个标签。标题**不截断**，但三种情况不写 `crew.doing`、只在 stderr 上警告（派活照常、exit 0，`crew.doing` 留空）：命中凭据扫描（只报模式名，不回显原文）、含控制字符（ESC 之类会经 `crew brief` 打到终端）、按 UTF-8 超过 1 KiB（`DOING_FROM_TASK_MAX_BYTES`：标签随派活命令行走 argv，`check_cmdline_budget` 只管 agent 那条命令行，原生 Windows 的 `CreateProcess` 整条命令行上限 32767 个 UTF-16 单元）。三条都带 `hint: pass --doing "<short phrase>"` 或各自的做法。`--doing` 宽过 32 列、含凭据：exit 1（不截断），hint 是「Keep doing to a short phrase in the language of the task, at most 32 columns; details go in your report」，不调 hc。`crew doing` 与 MCP `crew_doing` 同一上限、同样拒绝；`crew_doing` 的工具说明写明「a short phrase (<= 32 columns), not a sentence; no paths, no details」、「Write it in the language of your task」与「Never a status word (\"done\", \"waiting for review\", \"blocked\", \"已完成\", \"等待评审\"): it says the work, so when you deliver, wait for review or are blocked, keep the last one instead of changing it」，示例中英各一个（`"修标签页闪烁"` / `"fixing tab flash"`）。这三个标签排在 crew 自己的标签与 `crew revive` 带过来的标签之后。`--dry-run` 不查 hc，按原文记。`--json` 多 `reports_to`（存进标签的值）、`liaisons`、`doing`。
- **系统提示**：规程的 `{report_to}` 渲染成汇报对象的实例名（原来是地址），revive 后不用重写；「关于你」段去掉评审线。**不**另加「汇报对象 / 对接人」行：「关于你」只从 `profile.toml` 现算（DESIGN 第 30 条），对接人写在任务文件里，汇报对象已由 `{report_to}` 给出。
- **`crew revive`**：旧终端上 `crew.` 开头的标签照旧带过去（含 `crew.doing`、`crew.liaison`）；`crew.reports_to` 指向的实例还在岗就沿用，不在岗时换成 `--report-to` 或运行 revive 的终端（不在岗的旧值只会让树断掉）；`--report-to` 优先。
- **`crew report-to <实例> <目标> [--json]`**：改 `crew.reports_to`，再 `hc send <实例>` 一行 `crew: from now on you report to <目标>; send reports, questions and blockers there (crew report-to).`（它系统提示里还是旧的汇报对象，只能靠消息覆盖）。`hc send` 失败只警告（标签已改），hint 给出手动发送的命令，`--json` 的 `notified` 为 `false`。员工会话里拒绝（DESIGN 第 22 条）；实例或目标不在岗、目标是它自己、实例不是 crew 起的终端：exit 1 + hint，什么都不改。`--json`：`{instance, address, staff, label, value, notified}`。
- **`crew doing <实例> <文本> [--json]`**：Commander 改某个实例的 `crew.doing`；文本为空（`""`）就摘掉。员工会话里拒绝。`--json` 同 `report-to`，没有 `notified`。
- **MCP 工具 `crew_doing {text}`**：员工改**自己**的 `crew.doing`。身份：MCP 进程的 `HC_TERMINAL_ID`（及其祖先）里属于当前数据目录的员工终端（`hc::caller_staff_terminal`），它的 `crew.staff` 必须等于 MCP 的员工身份，否则拒绝（不能改别人的）；不在 crew 起的 hc 终端里也拒绝。校验同上表。工具共 10 个（DESIGN 第 22 条）。
- **`crew accept`**：照旧打 verdict；另外摘掉被验收实例的 `crew.liaison`（清空而不是写「待命」：界面语言由前端定，标签里不放界面文案）。`crew.doing` **不摘**（用户 2026-12-09：「accept 的时候也不要清理掉。doing 要给人看的。你直接清掉等人回来又看不到了」）：保留到终端结束，或被 `crew doing` / `crew_doing` 改写。
- **`crew brief`**：每个实例下的缩进行加 `doing <一句话>`、`to → <汇报对象>`（回退来的写 `(fallback: commander|parent)`）、`peer <对接人>`；`--json` 每个实例多 `reports_to: {name, address, source}|null`、`liaisons`、`doing`。为了按名字找汇报对象，`--all` 时也查一次 `hc ls --json`。

#### 4.33.3 serve 与协作图

- `GET /api/instances`：`terminals[]` 与 `tree[].parent` 里的每个实例对象加 `doing: string|null`、`reports_to: {name, address, source}|null`、`liaisons: string[]`。
- `GET /api/flow/graph`：节点加 `doing`、`reports_to`（解析后的地址或 `null`）、`report_source`（`label` | `commander` | `parent` | `null`）；另加 `turn`、`seen_turn`（从终端对象照抄，同 §4.8「完成 / 空闲」，协作图节点也先过 `shownStatus`）。前端按 `reports_to` 连线：回退解析出的（`report_source` 是 `commander` / `parent`）和标签直指的一样画普通实线；`null`（没有标签的旧实例）不连，旧数据不维护（用户 2026-12-03：「虚线直接不要」）。
- 员工 JSON、`POST /api/staff`、`PUT /api/staff/<n>` 去掉 `reviews_to`；请求里带它是 400。删了字段，`API_LEVEL` 升到 4（§4.31.3），外壳 `EXPECTED_API` 同步。

#### 4.33.4 删除 `reviews_to`

- `profile.toml` 里出现 `reviews_to` → 解析失败（`invalid`），hint：「删掉这一行；汇报关系由 Commander 派活时用 `crew dispatch --report-to` 指定」。`crew lint` 照常报解析失败。
- `crew hire --reviews-to` 删掉（clap 报未知参数，exit 2）；`crew rename` 不再改别人的 `reviews_to`；`crew delete` 不再因为别人指向它而拒绝；`view` 的员工 JSON 去掉该字段；PROFILE.md 的重复检查去掉「评审线」。
- 迁移真实数据由 Commander 做（删掉各员工 `profile.toml` 里的 `reviews_to` 行）；清单在实现报告里。

#### 4.33.5 成员规程（英文，`prompts/protocol.md`）

在「Reporting」之后加一节「Talking」，字节上限从 1536 提到 2048（替换掉原来只靠口头约定的「评审意见发给谁」） 。系统提示里规程段的 2000 字上限（`PROTOCOL_MAX_CHARS`，Q3）按**模板**计字，不按展开后的正文：占位符换成实例名、汇报对象、项目路径、crew 路径会变长，按正文计时长名字派活会被拒（2026-12-03 实测 `fe-dev-term-context-menu` 展开到 2005 字），展开的部分由总长上限兜底；验收 `launch::prompt::tests::long_names_do_not_push_the_protocol_over_its_cap`、`tests/cli_run.rs::dispatch_with_long_names_is_not_refused_for_the_protocol_cap`。原文：

```
## Talking

Talk along your chain: tasks down, reports up to {report_to}. Peers only via a liaison your task names for that task. Pass artifacts down past a level only with it in cc; skip {report_to} upward only for a stop-line case, cc {report_to}. Decisions and approvals never skip. Review findings go to whoever you report to. On phase change, set crew_doing to a <= 32-column phrase in your task's language: the work, never a status word ("done", "waiting for review", "blocked"); after delivery keep the last doing.
```

#### 4.33.6 验收测试

- 标签与解析：`hc::report::tests::a_target_is_stored_by_name_and_a_nameless_one_by_address`、`hc::report::tests::report_target_follows_the_label_then_commander_then_parent`、`hc::report::tests::doing_is_one_short_line_without_secrets`、`hc::report::tests::doing_defaults_to_the_task_title`、`hc::report::tests::liaisons_split_on_commas`
- dispatch：`tests/cli_run.rs::dispatch_labels_report_line_liaison_and_doing`、`tests/cli_run.rs::dispatch_doing_flag_overrides_the_task_title`、`tests/cli_run.rs::dispatch_reports_to_the_dispatcher_by_name_by_default`、`tests/cli_run.rs::dispatch_refuses_a_report_target_or_liaison_that_is_not_live`、`tests/cli_run.rs::dispatch_refuses_a_doing_over_32_columns`、`tests/cli_run.rs::dispatch_keeps_a_long_task_title_whole`、`tests/cli_run.rs::dispatch_skips_a_task_title_that_looks_like_a_secret`、`tests/cli_run.rs::dispatch_skips_a_task_title_with_control_characters`、`tests/cli_run.rs::dispatch_skips_a_task_title_over_the_label_byte_limit`、`hc::report::tests::doing_limit_counts_columns_cjk_as_two`、`hc::report::tests::a_long_task_title_keeps_the_whole_sentence`、`hc::report::tests::a_task_title_over_one_kibibyte_is_skipped_not_cut`、`hc::report::tests::a_task_title_with_control_characters_is_skipped`、`hc::report::tests::a_task_title_with_a_secret_never_reaches_the_label`、`tests/cli_run.rs::json_output_shape`
- revive：`tests/cli_revive.rs::revive_keeps_the_old_report_target_while_it_is_on_duty`、`tests/cli_revive.rs::revive_keeps_the_commander_symbol_only_for_the_projects_commander`
- `^commander`：`hc::report::tests::the_commander_symbol_resolves_to_the_projects_current_commander`、`hc::report::tests::several_commanders_in_a_project_pick_the_parent_then_the_newest`、`tests/cli_run.rs::dispatch_from_the_commander_stores_the_commander_symbol`、`tests/cli_relation.rs::report_to_the_commander_stores_the_commander_symbol`
- report-to / doing：`tests/cli_relation.rs::report_to_sets_the_label_and_tells_the_instance`、`tests/cli_relation.rs::report_to_json_shape`、`tests/cli_relation.rs::report_to_refuses_targets_that_are_not_live_or_itself`、`tests/cli_relation.rs::report_to_warns_when_the_notice_fails`、`tests/cli_relation.rs::doing_sets_and_removes_the_label`、`tests/cli_relation.rs::doing_refuses_long_text_and_secrets_before_calling_hc`、`tests/cli_relation.rs::staff_sessions_cannot_change_relations`
- MCP：`tests/cli_mcp.rs::crew_doing_sets_the_own_terminal_label`、`tests/cli_mcp.rs::crew_doing_refuses_other_terminals_and_bad_text`
- accept / brief / serve：`tests/cli_accept.rs::accept_json_structure`、`tests/cli_brief.rs::brief_json_shape`、`tests/serve_api.rs::instances_carry_doing_and_resolved_report_target`、`tests/serve_flow.rs::flow_graph_nodes_carry_doing_and_report_target`
- 删除 `reviews_to`：`tests/cli_lint.rs::reports_reviews_to_as_a_removed_field`

#### 4.33.7 以后：`crew msg` 网关

按 §4.33.1 的标签校验消息方向（`assign` / `handoff` 向下、`report` 向上、`escalate` 可跳到 Commander 并抄送直属上级、`consult` 只限对接人）、写审计日志、再 `hc send`；员工经 MCP 用。本次不做（用户 2026-12-03）。

### 4.34 TUI：光敲 `crew` 的员工选择器

依据：DESIGN 第 33 条（用户 2026-12-03：「像 sshm 一样」；入口为光敲 `crew`、回车只做 `crew run`、最近用过的排前面）。依赖：§2 的 `crossterm`（Commander 2026-12-03 批准）。

**分层**

| 位置 | 内容 |
|---|---|
| `src/picker/mod.rs`（L3，新模块，登记在 `arch_tests::LAYERS`） | 纯函数与状态机：`entries()`（最近启动的在前，其余按 `Profile::load_all` 的顺序，即 `crew staff` 的顺序；不在可用范围的置灰并带原因，规则同 `crew run` 的 `Profile::available_in`）、`matches()`（按空白切词，每个词是名字或头衔的子序列，不分大小写，不按匹配度重排）、`Picker::key()`（按键 → `Stay` / `Quit` / `Run(name)`）、`render()`（一屏的每一行与样式、搜索时的光标位置；宽度走 `view::table::width`，超宽截断加 `…`） |
| `src/picker/recent.rs`（同上） | `<CREW_HOME>/recent.json` 的读写 |
| `src/cli/picker.rs`（bin 薄壳） | 判断要不要打开（`wanted()`：没有参数、stdin 与 stdout 都是终端）、raw mode + 备用屏 + 隐藏光标、crossterm 按键翻译成 `picker::Key`、把 `render()` 的行画出来；`Terminal` 析构时还原，panic hook 里也还原 |
| `src/cli/run.rs` | `crew run` 的本体抽成 `launch(staff, agent_args)`，选择器回车后直接调它；`plan()` 成功之后、启动 agent 之前写最近启动记录 |
| `src/main.rs` | 在 clap 解析之前：`cli::picker::wanted()` 为真就打开选择器，否则照旧解析 |

**按键**（照 sshm：浏览时 `j` `k` `q` 是命令；用户要求「输入即过滤」，所以别的可打印字符直接开始过滤）

| 键 | 浏览 | 搜索 |
|---|---|---|
| ↑ ↓、Ctrl+P / Ctrl+N、PgUp / PgDn、Home / End | 移动 | 移动 |
| `j` / `k` | 下 / 上 | 进过滤框 |
| `q` | 退出 | 进过滤框 |
| `/` | 进入搜索（要找 j、k、q 开头的名字时用） | 进过滤框 |
| 其他可打印字符 | 进入搜索并作为第一个字 | 进过滤框 |
| Backspace | — | 删一个字；删空回到浏览 |
| Enter | 可用 → 恢复终端后 `crew run <员工>`；置灰的 → 状态行显示原因，不启动 | 同左 |
| Esc、Ctrl+C | 退出（exit 0，终端还原） | 退出 |

画面：第 1 行 `crew run · <当前目录>`（家目录写成 `~`），第 2 行过滤框，然后每个员工一行（名字、头衔、agent、模型，列按全部员工对齐；置灰的行尾 `(not available here)`），最后一行是计数与按键提示，或回车选中置灰员工时的原因。没有员工时不进 raw mode，直接报错并提示 `crew hire`。

**`recent.json`**：`{"version": 1, "runs": [{"staff": "<名字>", "at": "<RFC 3339 本地时间>"}, …]}`，新的在前，每个员工只留最近一次，最多 50 条（`picker::recent::LIMIT`）。`crew run` 在 `plan()` 成功之后、启动 agent 之前（unix 上 exec 之后就回不来了）调 `picker::recent::record`：持 `recent.lock`（`fsutil::FileLock`）读 → 改 → 过凭据扫描 → `fsutil::write_atomic`。读不到、格式不对、版本不认识都按空表；写失败只在 stderr 写 `crew: warning: …` 和 hint，不挡启动。`crew dispatch` 不记（选择器只做 `crew run`）。

**验收**

- 纯函数：`picker::tests::recently_run_staff_come_first_newest_first`、`picker::tests::staff_outside_this_project_are_listed_but_refused_with_the_reason`、`picker::tests::filter_matches_name_or_title_as_a_subsequence_ignoring_case`、`picker::tests::typing_filters_at_once_but_j_k_q_are_commands_while_browsing`、`picker::tests::enter_runs_the_selected_staff_and_q_esc_ctrl_c_quit`、`picker::tests::the_cursor_stays_in_range_and_scrolls_with_the_list`、`picker::tests::render_draws_title_filter_rows_and_status_within_the_size`、`picker::tests::render_in_search_shows_the_query_the_cursor_and_no_match`、`picker::tests::long_lines_are_cut_to_the_width_by_display_columns`。
- 记录：`picker::recent::tests::push_moves_the_staff_to_the_front_once`、`picker::recent::tests::push_keeps_at_most_the_limit`、`picker::recent::tests::a_broken_or_foreign_file_reads_as_empty`、`picker::recent::tests::record_writes_newest_first_and_survives_a_broken_file`。
- 集成：`tests/cli_picker.rs::bare_crew_without_a_terminal_prints_the_help_as_before`（stderr 与 `crew --help` 的 stdout 逐字相同、exit 2）、`tests/cli_picker.rs::crew_run_records_the_staff_newest_first`、`tests/cli_picker.rs::a_refused_crew_run_records_nothing`。
- 真终端：隔离 tmux（临时 `CREW_HOME` / `HOME`、假 agent）里打开、过滤、回车启动、退出后屏幕还原，逐屏存证（报告附脚本）。
- 依赖：`cargo tree -p crew-rs -e normal | grep tokio` 无输出；`make win-clippy` exit 0。

### 4.35 EV：员工数据变了，app 自动跟上（serve 监听、经 stdio 推事件）

依据：DESIGN 第 34 条、ADR 0005（看板 crew-rs#336；用户 2026-12-07 拍板「只做事件驱动方案 A，不要定时轮询，也不要窗口获焦刷新兜底」；同日用户按架构师报告 `~/.crew/reports/336-staff-events.md` 的建议定下五项：收不到事件时只在 serve stderr 说明、不兜底、`/api/meta` 不加字段；`API_LEVEL` 升号；加 `GET /api/events/ws`（EV5）；本次不刷新已打开的员工页、不监听用户级 skill 目录；批准 `notify` 8.2）。本节写的验收测试名都是**尚未实现**的短名（不带 `模块::tests::` 前缀，`arch_tests::plan_test_names_exist_in_code` 不查）；实现时改成完整写法，让检查生效（同 §4.26 的做法）。

#### 4.35.1 问题与约束

- 现状：左栏员工列表与 lint 徽章只在页面挂载时取一次（`web/src/App.tsx` 的 `useAsync(api.staff.list)` / `useAsync(api.lint)`），只有 app 自己的招聘、改名、删除会 `reload()`。用 CLI、MCP（员工 `crew_mem_add` 也会改 `memory_entries`）、或 app 里终端中的 Commander 改了员工，左栏不变，要重开 app。
- 受影响的人：开着 app、同时让 Commander（多半就在 app 的终端里）招人、改名、删人的用户。
- 不能动的约束：不轮询、不靠窗口获焦（用户 2026-12-07）；主 crate 不引入 tokio（§2）；外壳只搬运、不解析所搬的 JSON（DESIGN 第 15 条）；页面只经 Tauri IPC、只有 `web/src/api/` 碰 `window.__TAURI__`（`web/src/arch.test.ts`）；serve 不在持锁时调 hc、stdio 读循环不能被堵（§4.27、§4.31.2）；数据只在 `~/.crew`，不写任何新文件（DESIGN 第 4、10 条）。

#### 4.35.2 方案对比

| 方案 | 做法 | 代价 | 风险 | 回滚 |
|---|---|---|---|---|
| 什么都不改 | 照旧 | 0 | bug 留着：外部改了员工，左栏要重开 app 才对 | — |
| 轮询 / 获焦刷新（`staff-list-refresh` 分支已写的 `useQuietPoll`，5 秒 + 获焦） | 页面定时静默重取 | 前端几十行 | 每 5 秒一次 lint（实测本机 17 个员工 `crew lint --json` 约 0.36 s，含进程启动）；**用户已否决** | 删前端代码 |
| **A：serve 监听数据目录、经 stdio 推事件（选定）** | 系统文件事件 → 去抖 → 比指纹 → `EVENT` 帧 → 外壳转 Tauri 事件 → 页面静默重取 | 一个依赖（`notify`）、serve / 外壳 / 页面各一小段、`API_LEVEL` 升号 | 某些文件系统收不到事件（见 4.35.8）；事件风暴、自激（见 4.35.4） | revert 各提交，`API_LEVEL` 回到原号（无数据迁移） |
| B：写入方通知 serve（CLI / MCP 写完后连上 serve 说一声） | crew 每个写入口写完再发通知 | 要一个 serve 能被找到的会合点（stdio 模式没有端口；只能在 `~/.crew` 放 socket / 端口文件，还要处理 serve 被杀后的残留、同时开着几个 serve 的情形）；每个写入口都要记得发 | 漏发（新写入口、旧版本 crew、用户手改文件都不通知）；WSL 与原生是两份数据、两套会合点 | 删通知代码 |
| C：serve 内部定时比 mtime | serve 每 N 秒走一遍 `staff/` | serve 里一条线程 | 本质是轮询，只是挪到了 serve（用户否决的是轮询本身） | 删线程 |

选 A，放弃的是：B 的「只在 crew 自己写时才动」的精确性（A 也会看到用户手改文件，这是好事）；以及在 9P / 网络文件系统上的自动刷新（A 在那里收不到事件，见 4.35.8，C 能收到但被否决）。

#### 4.35.3 模块边界与依赖方向

```mermaid
flowchart LR
  W["CLI / MCP / app 写入"] --> D["~/.crew/staff、config.toml"]
  D -->|系统文件事件| IW["infra/watch.rs（notify）"]
  IW -->|Change| SW["staff/watch.rs（范围、去抖、指纹）"]
  SW -->|变了| H["serve/events.rs（分发）"]
  H -->|EVENT 帧| SH["desktop backend.rs"]
  SH -->|serve-event| P["web api/desktop.ts"]
  P --> A["App.tsx：staff / lint 静默重取"]
```

| 位置 | 内容 | 挡住哪种变化 |
|---|---|---|
| `src/infra/watch.rs`（L0） | `notify` 的唯一使用处：按给定目录（递归 / 不递归）起监听，把 `notify::Event` 换成 crew 自己的 `Change { kind: Access \| Other \| Rescan, paths }`，可以中途加 / 去一个目录；`fs_type()`：读 `/proc/self/mountinfo` 取路径所在挂载的文件系统类型（纯函数，按最长挂载点前缀）。不知道「员工」是什么 | 换掉 `notify`（或某平台换后端）只改这一个文件；上层测试不需要真实文件事件 |
| `src/staff/watch.rs`（L1） | 业务判断：监听哪些路径、哪些 `Change` 算数、去抖状态机（纯函数，时间由参数传入）、指纹（`read_dir` + `DirEntry::metadata`）；`spawn(home, on_change, on_warning)` 起一条线程跑这些（`on_warning`：中途补不上 `staff/` 的监听时交给 serve 写 stderr；`blind_filesystem(home)` 给 4.35.5 的文件系统警告） | 「什么算员工变了」的规则只在这里改；serve 不知道路径和文件名 |
| `src/serve/events.rs`（L4 壳） | `Hub`：`subscribe() -> Receiver<Event>`；第一个订阅者到来时才调 `staff::watch::spawn`（stdio 一启动就订，HTTP 模式等第一条 `/api/events/ws`）；变了就把同一条 JSON 发给所有订阅者，断开的订阅者丢掉 | 传输有两种（stdio 帧、HTTP 的 WS）：判断不随传输复制 |
| `src/serve/stdio.rs` | 写 HELLO **之前**订阅；一条转发线程把收到的事件写成 `EVENT` 帧（经已有的 `Out` 队列，不碰 stdin 读循环） | — |
| `desktop/src/backend.rs`、`main.rs` | `wire::EVENT` 分支：payload 原样（UTF-8 文本）交给 `EventSink`；`main.rs` 的实现 `emit_to(CREW, "serve-event", <文本>)` | 以后新的 `topic` 外壳不用改 |
| `web/src/api/ipc.ts`、`api/desktop.ts` | `listen` 把事件载荷交给回调，并在订阅生效时回调 `onReady`；`parseServeEvent(payload)`（纯函数）、`onServeEvent(handler, onReady)` | 页面别处不碰 IPC（已有规则） |
| `web/src/hooks.ts`、`web/src/quiet.ts` | `useAsync().refresh()`：静默重取，取 `staff-list-refresh` 分支已写的 `sameJson` / `quietMerge`；**加**「在途时再要一次 → 回来后补跑一次」的合并（纯函数，在 `quiet.ts`） | — |
| `web/src/App.tsx` | 订阅：`topic == "staff"` → `staff.refresh()` + `lint.refresh()`；订阅生效时、`backend-restarted` 时各补一次 | — |

依赖方向：`serve` → `staff::watch` → `infra::watch` → `notify`；`staff/` 是 L1、`infra/` 是 L0，层号表（§1）不变，不新增顶层模块。`mcp` 不订阅（员工用不到）。

#### 4.35.4 监听范围、去抖与指纹

- **范围**：`<CREW_HOME>` 本身**不递归**（只为看见 `staff/` 与 `config.toml` 的出现、消失、替换），`<CREW_HOME>/staff/` **递归**。根目录上只有名字是 `staff`、`config.toml` 的 `Change` 算数（`recent.json`、`cache/`、用户自己放的 `tasks/` 等都不看）。`staff/` 启动时不存在、或中途被删再建：根目录上看到 `staff` 出现就把递归监听加上。为什么含 `config.toml`：`crew lint` 读它（`[mcp.*]`、skill 来源）。不看的：agent 的用户级 skill 目录（`~/.agents/skills` 等，lint 会查但范围太大），它们变了要等下一次员工事件或重开 app。
- **算数的 `Change`**：`Access`（打开、读、`close-nowrite`、`close-write`）一律不算——2026-12-07 在本机 WSL2（ext4，内核 6.6）上用 `notify` 8.2 实测：serve 自己读 `memory.toml`、走目录都会产生 `Access(Open)`，持 `StaffLock` 会产生 `Access(Close(Write))`；不滤掉就会「页面重取 → serve 读文件 → 事件 → 页面重取」地自激。其余（`Create`、`Modify`、`Remove`、`Rescan`、未知）都只是「醒来」的理由，是否推送由指纹决定。
- **去抖**：第一条算数的 `Change` 到来后等到「安静 150 ms」再算指纹，持续有事件时最迟 1 s 也算一次（两个数都是估算，不是实测；实测本机一次 `fsutil` 原子写产生 4 条非 `Access` 事件、相隔不到 1 ms）。状态机是纯函数：`fn deadline(first, last, now) -> Option<Instant>`。
- **指纹**：`staff/` 下所有不以 `.` 开头的条目（递归；跳过 `.lock`、`fsutil` 的 `.<名字>.tmp-*`）的「相对路径、是否目录、长度、修改时间」，加上 `config.toml` 的同样三项；目录只记名字、不记修改时间（2026-12-07 实测原生 Windows 上目录的修改时间会因子项变化滞后更新，单独报 `Modify(Any)`）。和上一次推送时的指纹相同就不推；不同就推一条并记下。只用 `read_dir` 与 `DirEntry::metadata`：原生 Windows 上元数据来自目录枚举，不逐个打开文件。本机实测 17 个员工共 28 个目录、80 个文件。
- **算指纹出错**（目录在走的过程中被搬走，例如 `crew delete`）：照样推一条，并把基准记成「未知」，下一次算成功一定再推一次。多推一次的后果只是页面多取一次。
- **它不是轮询**：不定时走目录；只在系统报了算数的事件之后才走一次。

#### 4.35.5 线程与生命周期（serve）

- `notify` 自己的后台线程收系统事件，回调里只 `send` 进一条 std `mpsc`，不做别的；`staff::watch` 的线程（`crew-watch`）`recv_timeout` 做去抖、算指纹、调 `on_change`；`on_change` 只把事件交给 `Hub`，`Hub` 对每个订阅者 `send`（不阻塞）；stdio 的转发线程把事件写进已有的 `Out` 队列。stdin 读循环、读线程池、写线程都不参与，任何一步慢都不会堵请求。
- stdio：订阅在写 HELLO 之前完成，所以「页面收到 hello 之后才发出的第一次 `GET /api/staff`」之后的任何变化都有事件。
- HTTP：第一条 `/api/events/ws` 连上才起监听（其他 HTTP 集成测试不占 inotify 实例），起了就一直到进程退出。
- 退出：stdin EOF 照 §4.31.2 收尾；监听线程随进程结束，不需要单独停。
- 起监听失败（inotify 实例或 watch 数用完、`CREW_HOME` 不存在、权限）：stderr 一行 `crew: cannot watch <路径> for staff changes (<原因>); the app's staff list will not follow outside changes` + 下一行 `hint: …`（inotify 上限给出 `fs.inotify.max_user_instances` / `max_user_watches`），serve 照常服务，不重试、不退回轮询；`/api/meta` 不加「是否在监听」之类的字段，页面不提示（2026-12-07 用户按架构师建议拍板）。
- Linux 上起监听前看 `fs_type(CREW_HOME)`：是 `9p`、`drvfs`、`cifs`、`smb3`、`nfs`、`nfs4` 时 stderr 警告 `crew: <CREW_HOME> is on <类型>, which reports no file events; the app's staff list will not follow outside changes`（hint 指向 DESIGN 第 14 条：把数据放在 crew 所在系统自己的文件系统里）。2026-12-07 实测：WSL2 的 `/mnt/c`（`9p`，`aname=drvfs`）上，连 WSL 里的进程自己写，inotify 也一条事件都不报。

#### 4.35.6 协议与版本

- stdio 新帧（§4.31.2 表里加一行）：`0x30 EVENT`，serve → 外壳，channel `0`（与 HELLO 同为「整条连接」的消息），payload `{"topic":"staff"}`。以后的 `topic` 只加不改；页面不认识的 `topic` 忽略。事件不带「哪个员工、改了什么」：页面一律重取，事件只是「该去看看了」，这样丢一条、多一条、合并几条都不会让页面错。
- Tauri 窗口事件（§4.31.1 窗口事件段加一句）：`serve-event`，载荷是 EVENT 帧 payload 的原文（字符串），外壳不解析；只发给 `crew` 窗口，窗口不在（只剩托盘）时丢弃并记 stderr，窗口再打开时页面本来就会重新取数据。capability 的权限不变（`core:event:allow-listen` 已有，`backend-restarted` 在用），只在 `desktop/capabilities/crew.json` 的 `description` 里补上 `serve-event`。
- HTTP（只给测试与调试，DESIGN 第 13 条）：新路由 `GET /api/events/ws`，WebSocket，与终端 WS 相同的 `serve::guard` 校验；连上后每个事件一条文本帧，内容与 EVENT 帧 payload 逐字相同；客户端发来的数据帧忽略，close 照常（读写只能在同一线程，空闲时每 1 s 发一次 ping、读到 pong 或 close 为止，客户端要像浏览器那样回 pong）。给 verify-crew 的替身用（`scripts/tauri-shim.js` 把它转成 `serve-event`），否则页面这一段只有真 Windows app 能验。
- `API_LEVEL`：**升一号**（以合并时主干的号为准，现在是 5 → 6），外壳 `EXPECTED_API` 同一个提交里改（`arch_tests::desktop_expects_the_served_api_level`）。理由同 §4.31.3「新增路由也升」：旧外壳碰上新 serve 虽然只会把 `0x30` 记一行 stderr 后丢掉、能用，但左栏不跟着变，用户看到的就是这个 bug 又回来了；升号让外壳在 hello 就拒绝并给出升级命令。

兼容矩阵：

| 组合 | 结果 |
|---|---|
| 新外壳 + 新 serve | 推送生效 |
| 旧外壳 + 新 serve、新外壳 + 旧 serve | hello 的 `api` 不等：失败屏，给出升级命令（§4.31.3 现有机制） |
| 新页面 + 旧外壳 | 不存在：页面打在 app 里，与外壳同版本 |
| HTTP 调试客户端（curl、旧版替身） | 不连 `/api/events/ws` 就和今天一样，其余路由不变 |

调用方清单：`desktop/src/backend.rs`（读帧）、`desktop/src/main.rs`（发窗口事件）、`web/src/api/desktop.ts`（订阅）、`.claude/skills/verify-crew/scripts/tauri-shim.js` / `web.mjs`（替身）。没有数据格式变化，旧数据照读；不需要灰度、双写、下线时间点。

#### 4.35.7 web

- `api/ipc.ts`：`listen(event, handler, onReady?)` 的 `handler` 收到事件的 `payload`（已有调用方不读参数，不受影响）；`t.event.listen(...)` 的 promise 兑现时调 `onReady`。
- `api/desktop.ts`：`parseServeEvent(payload: unknown): { topic: "staff" } | null`（不是字符串、不是 JSON、没有认识的 `topic` → `null`）；`onServeEvent(handler, onReady)`。
- `hooks.ts` / `quiet.ts`：复用 `staff-list-refresh` 分支的 `refresh()`、`sameJson`、`quietMerge`（数据相同不换引用、失败留旧数据、不进加载态），**去掉 `useQuietPoll` 与 `STAFF_MS`**（用户否决的轮询与获焦）。改一处语义：那里「在途就跳过」对轮询没问题（下一轮会补），对事件会丢——在途的请求可能是变化之前发出的。改成：正常加载或静默重取在途时又要一次，就记一笔，回来后补跑**一次**（多次只补一次）；这个合并写成 `quiet.ts` 里的纯函数。
- `App.tsx`：订阅 `onServeEvent`，`topic == "staff"` 时 `staff.refresh()`、`lint.refresh()`；`onReady` 时补一次（订阅生效之前的变化）；`onBackendRestarted` 时也补一次（serve 停着时的变化没有事件）。app 自己的写入照旧 `reload()` / `set()` 立刻生效，随后同一次写入触发的事件重取因数据相同不重渲染。
- 不在本次范围（2026-12-07 用户按架构师建议拍板）：打开着的员工页（档案、记忆、设置）不跟着刷新；被外部删掉或改名的员工，已打开的员工页照现在的行为（下一次请求报 404）。以后可以订阅同一个事件，但编辑器里有未保存内容时不能覆盖，要另行设计。
- `make web-mock` 的假外壳（`web/dev/mock/`）可以加一个手动触发 `serve-event` 的入口，不是验收项。

#### 4.35.8 失败模式

| 情形 | 行为 |
|---|---|
| 一次写入产生多条系统事件（原子写 = 建临时文件、写、改名，实测 4 条） | 去抖合并；指纹相同的不推 |
| serve 自己读文件、持锁 | `Access` 不算数；即便某平台把读报成别的种类，指纹不变也不推（不会自激） |
| inotify 队列溢出 | `Rescan` → 算一次指纹 |
| 监听起不来 / 文件系统不报事件（9P、drvfs、网络盘） | stderr 说明 + hint；serve 照常；左栏只在 app 自己的写入、`backend-restarted`、重开 app 时更新（即今天的行为） |
| `staff/` 被删再建 | 根目录监听看到 `staff` 出现，重新加递归监听并推一次 |
| 外壳不读 stdout（卡死） | 事件与其他帧一样排在 `Out` 队列；外壳死了 stdin EOF，serve 退出 |
| `crew` 窗口不在 | 外壳丢掉事件；窗口打开时页面重新取 |
| 事件到时上一次重取还在途 | 回来后补跑一次 |
| 重取失败（serve 正在重启的 503） | 留着旧数据；`backend-restarted` 时补一次 |
| 原生 Windows：算指纹的 `read_dir` 恰好和 `crew delete` / `crew rename` 的目录改名撞上 | 改名可能因目录被占用失败，CLI 报现有的 hint（关掉占用的程序后重试），什么都没删、没改。这与今天页面 `GET /api/staff` 读目录时撞上的风险相同，只是多了一个读者；按 4.35.9 的 Windows 实测确认 |

#### 4.35.9 验收

单测（Rust，实现时改成 `staff::watch::tests::…` / `infra::watch::tests::…` 完整写法）：

| 文件 | 测试 |
|---|---|
| `src/staff/watch.rs` | `staff::watch::tests::access_changes_do_not_wake_the_watcher`、`staff::watch::tests::only_staff_and_config_toml_count_at_the_root`、`staff::watch::tests::a_burst_fires_once_after_the_quiet_window`、`staff::watch::tests::a_steady_stream_fires_within_the_max_delay`、`staff::watch::tests::fingerprint_skips_dot_entries_and_directory_times`、`staff::watch::tests::an_unchanged_fingerprint_sends_nothing`、`staff::watch::tests::a_failed_walk_sends_and_forgets_the_baseline`、`staff::watch::tests::a_change_to_the_staff_dir_itself_asks_for_a_new_watch` |
| `src/infra/watch.rs` | `infra::watch::tests::fs_type_comes_from_the_longest_mount_prefix`、`infra::watch::tests::event_kinds_map_to_access_other_and_rescan` |
| `src/serve/stdio/frame.rs` | 已有的 `serve::stdio::frame::tests::every_kind_round_trips_through_its_byte` 加上 `Kind::Event`（EV2 已加） |
| `desktop/src/backend/tests.rs` | `backend::tests::an_event_frame_reaches_the_event_sink_unparsed` |

集成测试（真实 inotify，临时 `CREW_HOME`，经 `Sandbox` 起 `crew serve --stdio` 并读帧；等事件最多 5 s，断言「没有事件」时等 2 s，比最长去抖 1 s 长）：

| 文件 | 测试 |
|---|---|
| `tests/serve_stdio.rs` | `tests/serve_stdio.rs::hiring_from_the_cli_pushes_one_staff_event`（payload 逐字 `{"topic":"staff"}`，2 s 内只有一条）、`tests/serve_stdio.rs::rename_delete_and_memory_add_each_push_an_event`、`tests/serve_stdio.rs::config_toml_change_pushes_an_event`、`tests/serve_stdio.rs::reads_and_refused_writes_push_no_event`（连续 `GET /api/staff`、`/api/lint`、`/api/staff/<名字>`、`crew mem <名字> list`，再加一次因凭据命中被拒的 `crew mem <名字> add`（持过 `StaffLock`、什么都没写），之后 2 s 内没有 EVENT 帧）、`tests/serve_stdio.rs::staff_dir_created_after_start_is_watched`、`tests/serve_stdio.rs::staff_dir_replaced_while_running_is_watched_again`（删掉再在同一个去抖窗口里建回来） |
| `tests/serve_events.rs`（新） | `tests/serve_events.rs::events_ws_carries_the_same_payload_as_stdio`、`tests/serve_events.rs::events_ws_requires_the_token` |

前端（`make web-test`，实现时写成 `<文件>.test.ts::<原句>`）：`api/desktop.test.ts` 里 `parseServeEvent reads the staff topic and ignores anything else`；`quiet.test.ts` 里 `a refresh asked while one is in flight runs once more after it settles`、`many refreshes asked during one flight add only one more run`。

依赖与平台：

- `cargo tree -p crew-rs -e normal | grep tokio` 无输出；`make check-all`（含 Windows 交叉 clippy）exit 0。
- 原生 Windows：`make win-test` 跑上面的 `tests/serve_stdio.rs` 事件用例（ReadDirectoryChangesW）；另跑一遍 `cli_delete`、`cli_rename` 的成功用例 20 次、期间开着 `crew serve --stdio`，失败 0 次（4.35.8 最后一行）。
- macOS：没有机器，未验证（同 §4.0「macOS 走 unix 代码路径，没有实测」）。

实测（verify-crew）：

- 替身（Linux，`crew-verify`，EV5 之后）：页面开着、焦点留在页面上不动，另开终端用同一个 run 的 CLI `hire` → `rename` → `mem add` → `delete --confirm`，每一步之后 2 s 内左栏跟着变（截图 + `web console` 里没有 4xx/5xx）；之后 60 s 不动，替身记下的 `serve-event` 没有新增（替身把收到的每条 `serve-event` 记进 `crew-verify web serve-events`，`web console` 仍只放错误、应为 `[]`；无自激）。
- 真 app（Windows + WSL，`references/features/desktop.md` 的隔离 `CREW_HOME`）：app 窗口**不在前台**（焦点在别的窗口，证明不是获焦刷新），在 WSL 里用同一个 `CREW_HOME` 跑 CLI 的 hire / rename / delete，逐步截图左栏；serve 的 stderr 里没有 `ignored a frame`。

#### 4.35.10 实施拆分

| 步 | 内容 | 谁 | 依赖 | 交付前检查 |
|---|---|---|---|---|
| EV1 | `Cargo.toml` 加 `notify`（§2）、`src/infra/watch.rs`、`src/staff/watch.rs` 与单测；§1 模块表登记两个文件 | senior-be | — | `make test-lib M=staff::watch`、`make test-lib M=infra::watch`、`make win-clippy` |
| EV2 | `frame::Kind::Event`、`src/serve/events.rs`、stdio 接线、`API_LEVEL` 与 `EXPECTED_API` 同步升号、`tests/serve_stdio.rs` 事件用例 | senior-be | EV1 | `make test-file T=serve_stdio`、`make check` |
| EV3 | 外壳：`wire::EVENT`、`EventSink`、`serve-event` 窗口事件、单测 | senior-be | EV2 | `cargo test -p crew-desktop`、`make check-all` |
| EV4 | 页面：`ipc.ts`、`api/desktop.ts`、`hooks.ts` / `quiet.ts`（含补跑合并）、`App.tsx` | senior-fe（在 `staff-list-refresh` 那个 worktree 里改，先删掉 `useQuietPoll` 与 `STAFF_MS`） | 只依赖本节的事件名与载荷，可与 EV1–EV3 并行 | `make check-web` |
| EV5 | `GET /api/events/ws`、`tests/serve_events.rs`；verify-crew 替身转 `serve-event`、Feature Map（`references/features/staff.md`）加一条、升 skill `version` | senior-be（serve）+ 维护 verify-crew 的人（替身） | EV2；端到端还要 EV4 | `make test-file T=serve_events`、替身实测 |

EV1–EV3 一条分支（serve 与外壳同一提交升号，分开合会让主干上外壳与 serve 的号不等）；EV4 单独分支，先合后合都行（新页面在没有事件的外壳里就是今天的行为）；EV5 最后。估算（不是实测）：EV1 1 人日、EV2 0.5、EV3 0.5、EV4 0.5、EV5 1。

#### 4.35.11 以后：在岗实例也走这条通道（这次不做）

`/api/instances` 现在每 3 秒轮询（§4.6）。在岗实例的变化来自 hc，不是文件，所以不能复用本节的文件监听；可复用的是 `EVENT` 帧、`serve-event`、`Hub` 与页面的 `onServeEvent`：

- 新 `topic`（例如 `instances`）只加不改，外壳不用动；页面收到后对 `/api/instances` 做同样的静默重取。
- 事件源要一个长连着 hc 的订阅（如果 hc 提供状态变化流），只能写在 `src/hc/`，并照 §4.27 带期限与重连；hc 没有这类接口时就保持轮询。先读 `hc --skill` 核对 hc 有什么，再写成任务。
- 删掉 3 秒轮询之前，要对 hc 订阅断开、core 重启时的行为给出和本节 4.35.8 同样完整的失败模式表。

### 4.36 AT：crew app 的设置存进本机 `app.toml`（外壳读写与监听，页面解释字段）

依据：用户 2026-12-08（「app 存一个叫 app.toml 的东西，而这个 app.toml 在运行 app 的那个机器上，而不是放在运行 crew 的目录上」，同意 Commander 方案「ok 可以改了」）；ADR 0006；DESIGN 第 35 条草稿在 ADR 末尾，等 Commander 写入。**状态：设计已定（2026-12-08）：4.36.11 的五项由用户与 Commander 定下，§2 的两个外壳依赖已批准；AT1（外壳读写、迁移、两条命令）已实现（分支 `feat/app-toml-shell`），AT2（外壳监听）已实现（分支 `feat/app-toml-watch`），AT3、AT4 未实现。** 本节写的验收测试名，AT1、AT2 之外的仍是**尚未实现**的短名（Rust 只写函数名，前端只写 `test("…")` 的原句，文件放单独一列），实现时改成 `模块::tests::名字`、`<文件>.test.ts` 加 `::原句` 的完整写法，让 `arch_tests::plan_test_names_exist_in_code` 生效（同 §4.26、§4.35 的做法）；完整写法见 ADR 0006「验证方式」。

#### 4.36.1 问题与约束

- 现状：用户设置在页面 localStorage（`crew-lang`、`crew-theme`、`crew-ui-font`、`crew-ui-zoom`、`crew-term`）和外壳的 `config.json`（运行位置，加上页面语言、主题的副本 `ui_lang` / `ui_theme`，§4.12「外壳配置」）。手改不了、不能写注释、换机器带不走；终端回滚行数写死 5000（`web/src/term/session/TermSessions.ts` 的 `SCROLLBACK`）。
- 受影响的人：想手改或备份 app 设置的用户；Windows app + WSL crew 的用户（设置应跟着 Windows 这台机器走，与 crew 的数据无关）。
- 不能动的约束：外壳不依赖主 crate、不读写 `~/.crew`、不做业务判断（DESIGN 第 14、15 条）；Rust 用户可见文字只写英文（第 21 条）；页面只经 `web/src/api/` 碰 IPC；不轮询（第 34 条的原则）；不动 `crew serve`、不升 `API_LEVEL`；serve 的历史回放上限 5000 行（§4.26 WB2 的 `MAX_HISTORY`）本次不改。

#### 4.36.2 文件、位置与字段

**位置**：Tauri `app_config_dir()`（标识符 `dev.herdrcrew.desktop`，与今天的 `config.json` 同目录）。

| 平台 | 路径 |
|---|---|
| Windows（含连 WSL 的 app） | `%APPDATA%\dev.herdrcrew.desktop\app.toml` |
| Linux | `$XDG_CONFIG_HOME/dev.herdrcrew.desktop/app.toml`，缺省 `~/.config/dev.herdrcrew.desktop/app.toml` |
| macOS | `~/Library/Application Support/dev.herdrcrew.desktop/app.toml` |

开发版（`tauri::is_dev()`）认 `CREW_DEV_APP_DIR`，有值就用它代替上面的目录（`desktop/src/dev.rs`，同 `CREW_DEV_HOME`；`make app-dev` 默认设到 `$CARGO_TARGET_DIR/by-worktree/<worktree>/app-dir`），开发与 verify-crew 不碰用户自己的文件。同目录另有外壳自己写的 `cache.json`（下表末）。启动时 `create_dir_all` 这个目录（监听要挂在已存在的目录上）。

**示例**（外壳第一次创建文件时写第一行注释；之后只改被操作的键）：

```toml
# crew app settings for this computer. Comments and unknown keys are kept.

[ui]
lang = "zh-CN"
theme = "dark"
zoom = 1.25

[terminal]
font_family = "JetBrains Mono"
font_size = 14
scrollback = 10000

[terminal.theme]
auto_detect = false
fixed = "dracula"

[location]
last = "wsl:Ubuntu-24.04"

[location.wsl."Ubuntu-24.04"]
workdir = "~/work"
```

**字段**（「不写」= 文件里没有这个键；坏值 = 类型不对或越界，一律按默认值处理并在设置页列出，4.36.8）：

| 键 | 类型 | 默认 | 取值 | 现在存在哪（迁移来源） | 谁解释 |
|---|---|---|---|---|---|
| `ui.lang` | string | 不写 = 跟系统（`navigator.languages`，判断不出用 `en`） | `"en"`、`"zh-CN"`（`web/src/i18n/core.ts` 的 `LANGS`） | localStorage `crew-lang`（`config.json` 的 `ui_lang` 是外壳记的副本、可能只是检测结果，不迁移，4.36.7） | 页面；外壳只用于选择页语言（再按 `tray::check_lang` 校验） |
| `ui.theme` | string | `"system"` | `"system"`、`"dark"`、`"light"` | `crew-theme`（没有 = system） | 页面；外壳只用于首帧窗口背景与选择页 |
| `ui.font` | string | `""` = 默认字体栈 | 一个字体族名：≤ 200 字符，不含 `,` `;` `'` `"` `\` 与换行，首尾无空白（`widgets/fonts.ts` 的 `isFamilyName`） | `crew-ui-font` | 页面 |
| `ui.zoom` | float | `1.0` | `0.5`、`0.67`、`0.75`、`0.8`、`0.9`、`1`、`1.1`、`1.25`、`1.5`、`1.75`、`2`（`ZOOM_STEPS`）；不在档位里算坏值 | `crew-ui-zoom` | 页面 |
| `terminal.font_family` | string | `""` | 一个族名（同 `ui.font`）；旧版的整串 font-family（≤ 300 字符、无 `;` 与换行）也认，读到字体表后由今天的 `migrateTermFont` 改成一个族名 | `crew-term` 的 `fontFamily` | 页面 |
| `terminal.font_size` | integer | `13` | 6–100（写成浮点数时四舍五入） | `fontSize` | 页面 |
| `terminal.line_height` | float | `1.0` | 1–3 | `lineHeight` | 页面 |
| `terminal.letter_spacing` | float | `0` | -5–20 | `letterSpacing` | 页面 |
| `terminal.font_weight` | string 或 integer | `"normal"` | `"normal"`、`"bold"`、`"100"`…`"900"`；整数 100–900 的整百与对应字符串相同 | `fontWeight` | 页面 |
| `terminal.font_weight_bold` | 同上 | `"bold"` | 同上 | `fontWeightBold` | 页面 |
| `terminal.cursor_style` | string | `"block"` | `"block"`、`"line"`、`"underline"` | `cursorStyle` | 页面 |
| `terminal.cursor_blink` | bool | `false` | — | `cursorBlink` | 页面 |
| `terminal.scrollback` | integer | `5000` | ≥ 0 的整数，不设上限（照 VS Code，4.36.11 Q1）；越大越占内存（xterm 按行留在内存里，估算每格约 12 字节：200 列 × 10 万行 ≈ 240 MB / 终端）；重连时向 serve 要的历史行数取 `min(scrollback, 5000)`，5000 是 serve 的上限，serve 不改；交给 xterm 时夹到 `0xFFFF_FFFF - 1000` 以内（xterm 按 `rows + scrollback` 建数组，超过 2^32 − 1 抛 `RangeError`），文件里的值本身仍不设上限 | 新增（今天写死，`term/size.ts` 的 `HISTORY_LINES`） | 页面 |
| `terminal.gpu_acceleration` | string | `"auto"` | `"auto"`、`"on"`、`"off"`（照 VS Code `terminal.integrated.gpuAcceleration`；§4.26「WebGL 字形图集合并后重传贴图、渲染器开关」） | 新增（2026-12-08） | 页面 |
| `terminal.theme.auto_detect` | bool | `true` | — | `autoDetectColorScheme` | 页面 |
| `terminal.theme.dark` | string | `"crew-dark"` | `web/src/term/themes/*.json` 的文件名（`isThemeId`） | `preferredDarkColorTheme` | 页面 |
| `terminal.theme.light` | string | `"crew-light"` | 同上 | `preferredLightColorTheme` | 页面 |
| `terminal.theme.fixed` | string | `"crew-dark"` | 同上；`auto_detect = false` 时用（Commander 方案里没有这一项，少了它关掉跟随后无主题可选，ADR 0006 决定 2） | `colorTheme` | 页面 |
| `location.last` | string | 不写 = 没选过（打开选择页） | `"native"` 或 `"wsl:<发行版>"`；发行版只含 `[A-Za-z0-9._-]`（§4.12 同一校验） | `config.json` 的 `last`（`{kind, distro}`） | 外壳 |
| `location.native.crew` | string | `""` | 高级里手填的 crew 路径（§4.12 的路径规则） | `native.exe` | 外壳 |
| `location.native.pinned` | bool | `false` | — | `native.pinned` | 外壳 |
| `location.native.workdir` | string | `""` = 默认（`launch::default_workdir`） | — | `native.workdir` | 外壳 |
| `location.wsl.<发行版>.crew` / `.pinned` / `.workdir` | 同上 | 同上 | 发行版名含 `.` 时键要加引号（`[location.wsl."Ubuntu-24.04"]`），外壳写入时由 `toml_edit` 处理 | `wsl.<发行版>.exe` / `.pinned` / `.workdir` | 外壳 |

回滚行数的控件只在失焦或 Enter 时提交：它是当场改开着的终端的缓冲的，逐键提交会把 5000→500→50→5 这些中间值套上去，xterm 每改一次就按新长度截掉历史，截掉的找不回来（其余数字框仍是合法就立即提交）。输入框还有焦点时离开设置页（组件卸载、浏览器不一定补一次 blur）也在卸载时把合法且与已存值不同的草稿提交一次，输了一半的行数不会白输。

**不进 `app.toml` 的**：

| 放哪 | 内容 | 理由 |
|---|---|---|
| `cache.json`（同目录，外壳写，删掉无损失） | `spots.<native\|wsl:发行版>.found`、`.path`（WSL 探测到的 crew、登录 PATH，原 `config.json` 的同名字段）；`ui_theme_seen`、`ui_lang_seen`（页面上次**生效**的主题与语言，原 `config.json` 的 `ui_theme` / `ui_lang`，由 `set_ui_theme` / `set_ui_lang` 写） | 这些是外壳探测或观察到的结果，不是用户的选择；W2 会在后台改写登录 PATH，写进用户的文件会让开着它的编辑器弹「文件已更改」；把生效主题写进 `ui.theme` 会把「跟随系统」变成固定值（ADR 0006 决定 3，4.36.11 Q3） |
| localStorage（页面） | `crew-aside-w`、`crew-aside-collapsed`、`crew-staff-collapsed`、`crew-inst-collapsed`、`crew-staff-order`、`crew-inst-order`、`crew-ws-<项目根哈希>`、`crew.flow.layout`、`crew-term-zoom`（新，终端热键缩放增量，从 `crew-term` 的 `zoom` 拆出）、`crew-prefs-migrated`、`crew-app-toml-migrated`（新，4.36.7） | 界面状态，用户不会去手改 |

**写入规则**（页面）：设置页里动了哪个控件，就对哪个键发一次 `set`（值等于默认也写，用户能在文件里看到自己选过什么）；没有动过的键不写。今天设置页没有「恢复默认」，以后加的话发 `remove`。

#### 4.36.3 谁解析：外壳转 JSON、按键改写，页面解释字段

| 方案 | 做法 | 代价 | 风险 | 回滚 |
|---|---|---|---|---|
| 什么都不改 | localStorage + `config.json` | 0 | 需求不满足：手改不了、scrollback 不能设 | — |
| P1 外壳强类型 | 外壳用 serde 定义全部字段，交给页面整齐的 JSON | 外壳懂每个字段 | 页面加一个设置就要改外壳（违反「外壳只搬运」）；serde 往返丢注释 | revert |
| P2 页面解析 | 外壳只搬原文；页面用 JS TOML 库解析，改完整份写回 | 一个前端依赖 | 外壳为 `[location]` 与首帧本来要解析，两个解析器可能对同一文件给出不同结论；JS 侧保注释的编辑库维护少；整份写回会盖掉页面读完之后的手改 | revert |
| **P3 外壳通用转换 + 页面解释（选定）** | 外壳 `toml_edit` 解析 → 通用规则转 JSON；页面发叶子键的 `set` / `remove`，外壳在刚读出的文本上逐键改 | 一个外壳依赖、约 250 行纯函数 | 外壳要拒绝页面写 `[location]`（结构规则，不是业务）；整数 / 浮点的区分靠 JSON 数字是否整数 | revert（4.36.10） |

放弃的：P1 的「页面拿到的一定是合法值」（P3 由页面兜底：坏值回默认）；P2 的「外壳完全不碰 TOML」（外壳本来就要读 `[location]` 和首帧主题）。

外壳解释的只有三样：`[location]`（它自己的）、`ui.theme` 与 `ui.lang`（首帧背景、选择页语言；今天由 `config.json` 副本承担同一件事）。检查：`git grep -nE '"(terminal|font_size|scrollback|zoom)"' -- desktop/src` 无输出（2026-12-08 在 main 上跑过，现为无输出）。

**TOML → JSON**（`get_app_config` 的 `doc`）：表与内联表 → 对象；数组与表数组 → 数组；字符串 → 字符串；整数 → 数字；浮点 → 数字（`nan`、`inf` → `null`）；布尔 → 布尔；日期时间 → 它在 TOML 里的原文字符串。**JSON → TOML**（`set` 的 `value`）：`serde_json` 判为 i64 的数字 → 整数，其余数字 → 浮点；字符串、布尔照搬；数组（≤ 256 个、元素只能是前述标量）→ 数组；对象与 `null` 拒绝（页面只写叶子，缺的表由外壳新建）。

#### 4.36.4 模块边界与依赖方向

```mermaid
flowchart LR
  file[(app.toml)] --> appfile
  appwatch -->|字节变了| main
  appwatch -->|refresh| appfile
  main -->|读写都经| appfile
  main --> migrate
  migrate --> appfile
  main -->|get/set_app_config、app-config-changed| api[web/src/api/appConfig.ts]
  api --> store[web/src/prefs/store.ts]
  store --> schema[web/src/prefs/appToml.ts]
  consumers[term/、shell/theme.ts、widgets/uiPrefs.ts、i18n/I18nProvider] --> store
```

| 模块 | 职责 | 依赖 |
|---|---|---|
| `desktop/src/appfile.rs`（新，纯函数） | `parse(text)`（错误带行列）、`to_json`、`Op` 与校验、`apply(text, ops, Writer::Page\|Shell)`、`location_from(doc)` / `location_ops(Config)`、`ui_hints(doc)`、新文件的首行注释 | `toml_edit`、`serde_json`、`launch`（`Location`、`Spot`、`Problem`）|
| `desktop/src/appwatch.rs`（新） | `notify` 挂目录、名字过滤（`counts`）、去抖状态机（纯函数 `deadline(first, last, now)`）、指纹比较（在 `AppFile` 锁内调 `AppFile::refresh`，字节与记下的相同就不回调）；回调交给 `main`（`Shell::reload_location` 后发 `app-config-changed`） | `notify`、`appfile::AppFile`（只用 `path` 与 `refresh`，不碰 TOML） |
| `desktop/src/migrate.rs`（新） | `config.json` → `app.toml` + `cache.json` → `config.json.bak`（纯函数 `from_legacy(text)` 加一个做文件操作的 `run(dir)`） | `appfile`、`launch` |
| `desktop/src/launch.rs` | `Config` 去掉 `ui_lang` / `ui_theme`；新增 `Cache`（`found`、`path`、`ui_*_seen`）；`Spot` 在内存里形状不变 | — |
| `desktop/src/main.rs` | `Shell` 多一把 `Mutex<AppFile>`（文件路径、上次的字节、`revision`、当前视图）与 `Mutex<Cache>`；两条命令；`setup` 里迁移、读文件、起监听；`get_state` 的 `ui_lang` / `ui_theme` / `config_path` 改来源 | 上面各模块 |
| `web/src/api/appConfig.ts`（新） | `getAppConfig`、`setAppConfig`、`onAppConfigChanged`、`parseAppConfig`（形状校验） | `api/ipc.ts` |
| `web/src/prefs/appToml.ts`（新，纯函数） | 字段表（键名 ↔ 现有设置对象的字段）、`doc` → 各节原始值、问题列表、改动 → `Op[]`、迁移计划 | 无（各字段的校验仍用各自模块的函数，由调用方传入，避免 `prefs → term → prefs` 成环） |
| `web/src/prefs/store.ts`（新） | 当前视图（按 `revision` 只进不退）、订阅、写入队列（同一时刻最多一个在途，在途时的改动按键合并、回来后再发一次） | `api/appConfig.ts`、`prefs/appToml.ts` |
| 使用者 | `shell/theme.ts`、`widgets/uiPrefs.ts`、`i18n/I18nProvider.tsx`、`term/useTermSettings.ts`、`term/settings.ts`（去掉持久化的 `zoom`、加 `scrollback`）、`term/session/TermSessions.ts`（`scrollback` 改为读设置、运行中改 `terminal.options.scrollback`）、`pages/SettingsPage.tsx`（回滚行数控件、问题横幅） | `prefs/` |

- 依赖方向：外壳里 `appfile` 不碰 Tauri（可在 Linux 上单测）；`appwatch` 不懂 TOML。页面里 `prefs/` 不 import `term/`、`shell/`、`widgets/`；`term/` 要读设置，所以 §4.26 依赖方向表与 `web/src/arch.test.ts` 的 `TERM_ALLOWED` 加 `prefs/`（规则表新增一项，不是例外表）。
- 抽象挡住的变化：`prefs/appToml.ts` 的字段表挡住「设置存在哪、键叫什么」的变化（使用者只认今天的 `TermSettings` / `UiPrefs` 形状）；`appfile::apply` 挡住「页面加字段」对外壳的影响。没有为两种存储再包一层接口：localStorage 那边的用户设置在 AT3 之后不再写。
- 锁：`AppFile` 与 `Shell.inner` **从不同时持有**：监听线程先在 `AppFile` 锁内读文件、算出新的 `[location]`，放锁后再拿 `inner` 合并；「启动」保存位置时先在 `inner` 里 `remember`、放锁，再拿 `AppFile` 写文件。`Cache` 的锁同样不与这两把同时持有。读文件与合并之间若有「启动」或 W2 的 PATH 探测 `remember`，合并时把这几次重放到读到的 `[location]` 上（`Inner` 留最近 16 次；超过就丢掉这次合并、保留内存，评审 P2-6）。

#### 4.36.5 IPC 与事件（§4.31.1 表在 AT1 加这几行）

| 命令 | 参数 | 返回 | 说明 |
|---|---|---|---|
| `get_app_config` | — | `AppConfigView`：`{path, revision, exists, doc, error}` | `path`：文件的绝对路径（设置页显示，可复制）；`revision`：外壳每看到一次内容变化（自己写入或监听到）加一，从 1 开始；`exists`：文件在不在；`doc`：转好的 JSON 对象（文件不存在时是 `{}`，读不出时是 `null`）；`error`：`null` 或 `{line, column, message}`（语法错时行列从 1 起；读不出——权限、非 UTF-8、超过 256 KiB——时 `line`、`column` 为 `null`）。`message` 是英文（`toml_edit` 的原文去掉片段，或外壳的读错误） |
| `set_app_config` | `{ops: Op[]}`；`Op` = `{op: "set", path: string[], value}` \| `{op: "remove", path: string[]}` | 写入之后的 `AppConfigView` | 结构校验（不合格整批拒绝、什么都不写）：1–64 个操作；`path` 1–4 段，每段 1–64 字符、无控制字符；第一段不能是 `location`（外壳自己的表）；`value` 见 4.36.3；字符串 ≤ 4096 字节。外壳持锁重读文件 → 语法错就拒绝 → 逐个操作改 → 结果与原文相同就不写、`revision` 不变 → 否则原子写、记下字节、`revision` 加一。中间某层不是表（例如文件里写了 `terminal = 3`）时拒绝。`remove` 不存在的键算成功。拒绝时 reject `Problem`（`{message, hint, stderr, open_advanced}`，同 `retry_start`） |

| 窗口事件 | 载荷 | 发给 | 何时 |
|---|---|---|---|
| `app-config-changed` | 无 | `crew` 窗口 | 监听线程发现文件字节与外壳上次读到或写入的不同（4.36.6）。页面收到后调 `get_app_config`；外壳自己的写入不发（页面已从 `set_app_config` 的返回拿到新视图） |

- capability：`desktop/capabilities/crew.json` 加 `allow-get-app-config`、`allow-set-app-config`（`core:event:allow-listen` 已有）；`desktop/build.rs` 声明两条命令。选择页 `main` 不加：它从 `get_state` 拿 `ui_lang` / `ui_theme`。
- 已有命令的变化：`get_state` 的 `ui_lang` = `app.toml` 的 `ui.lang`（通过 `tray::check_lang`）否则 `cache.json` 的 `ui_lang_seen`；`ui_theme` = `ui.theme` 为 `dark` / `light` 时取它，否则 `ui_theme_seen`，都没有为 `null`；`config_path` 改为 `app.toml` 的路径；`config` 里不再有 `ui_lang` / `ui_theme`（选择页只读顶层那两个，`desktop/ui/src/tauri.ts` 的类型同步删）。`set_ui_lang` 改托盘、写 `ui_lang_seen`；`set_ui_theme` 改窗口背景、写 `ui_theme_seen`；两者都不再写 `config.json`。窗口与选择页的首帧背景：`ui.theme` 为 `dark` / `light` 时用它，否则 `ui_theme_seen`，否则系统（今天的 `saved_theme` 改这个来源）。
- 页面启动（`web/src/main.tsx`）：`Promise.all([loadDesktop(), getBackend(), loadAppConfig()])` → 旧 cookie 迁移（今天的 `migrateLegacy`）→ app.toml 迁移（4.36.7）→ 按视图套主题、语言、界面字体与缩放 → 挂 React。窗口照旧等 `page_ready` 才显示，首帧不闪。不在外壳里（`web/dev` 的 mock、浏览器）时 `web/dev/mock` 提供内存里的 `get_app_config` / `set_app_config`，正式构建不带（`web/bundle.test.ts` 已在查）：写入前先照 `appfile::ops_from_json` + `check` + `check_value` 看 `ops` 的结构（字段数、路径段数、`location`、null / 表 / 超长字符串 / 数组项，拒绝文案带 `operation {i}`）、再看文件能否解析，`set` / `remove` 的中间层不是表、叶子本身是表也拒绝；内容没变不涨 `revision`、页面自己的写入不发 `app-config-changed`；地址栏的 `mockAppEdit=theme|broken` 模拟别处改文件（2 秒后改内容并发事件）。
- 运行中：`app-config-changed` → `get_app_config` → `store` 只接受更大的 `revision` → 订阅者重套：主题、语言（`I18nProvider` 改为跟 `store`）、界面字体与缩放、终端设置（已是 `useSyncExternalStore`）、`scrollback`（所有活着的 xterm 改 `options.scrollback`）。

#### 4.36.6 监听、去抖、指纹与并发

- **范围**：`notify` 8.2 的 `RecommendedWatcher` 挂在 app 配置目录上，**不递归**。只看名字是 `app.toml` 的事件；`Rescan` 与没有路径的事件也算（可能漏了）；`Access` 一律不算（外壳自己读文件就会产生，ADR 0005 实测）。临时文件 `.app.toml.tmp-<pid>`、`cache.json`、`config.json*` 都不算。监听目录而不是文件：原子替换（外壳自己和多数编辑器的「写新文件再改名」）会让挂在旧 inode 上的监听失效。`app.toml` 是符号链接（dotfiles）时，链接指向的文件所在目录也挂上，指向的文件名同样算数；每轮去抖之后重算链接指向，指向别处了就换目录（评审 P2-4，Commander 2026-12-08 选 (a)）。被监听的目录本身被删或移走：它的监听随旧目录没了，这一轮结束时目录已重建就重新挂上，还不在就 stderr 一行（`the folder does not exist`），不轮询它回来（评审 P2-2）。文件按名字匹配、不按完整路径：macOS 的 FSEvents 报 canonical 路径（notify 8.2.2 `src/fsevent.rs`），目录路径里有符号链接（`/var` → `/private/var`）时和挂监听用的路径不同；目录本身的事件同样认它的 canonical 形式，重挂时仍用原路径（评审 P2-7）。
- **去抖**：同 §4.35.4 的数（估算，不是实测）：第一条算数的事件之后等到安静 150 ms，持续有事件时最迟 1 s 也看一次；编辑器保存时「删旧 → 建新」的瞬间缺失被合在一次里。监听一挂上就先算一轮（150 ms 后读一次），补上启动读文件到挂上监听之间的手改（评审 nit-2）。状态是 `appwatch::Round`，线程与时间线测试用的是同一个类型（评审 P2-5）。
- **指纹**：文件的全部字节（不存在记为「无」；超过 256 KiB 只记长度与修改时间，同时视图里报错）。与 `AppFile` 里记的「上次读到或写入的字节」相同就什么都不做（挡住自激与只改了时间戳的保存）；不同就更新字节、`revision` 加一、重算视图；语法正确时更新外壳自己用的 `[location]` 与首帧提示，语法错时保留上一份好的；然后发 `app-config-changed`。比较不只看监听线程这次读：页面或「启动」在去抖窗口内写入时会先重读、把手改记进来，所以 `AppFile` 另记「读到外部变化的次数」（`outside_changes`，外壳自己的写入不加），监听线程看到它变了就回调（评审 P2-1；多发一次无害，页面按 `revision` 丢重复的）。
- **线程**：一条 std 线程收 `notify` 回调经 `mpsc` 送来的事件并跑去抖，随进程退出；不碰主线程（发窗口事件可以在任意线程）。监听起不来（目录不存在且建不了、inotify 上限、网络盘）时 stderr 一行 `crew-desktop: cannot watch <目录> for changes to app.toml: <原因>` + `hint: edits made outside the app apply at the next start`，不退回轮询。挂上了但事件不会来的，挂上时用同一格式提前说明：Linux 上读 `/proc/self/mountinfo`，目录在 `9p`、`drvfs`、`cifs`、`smb3`、`nfs`、`nfs4` 上（同 §4.35.5 的名单，读法拷自 `src/infra/watch.rs::fs_type_in`）；Windows 上目录是 UNC 路径（`\\server\share\…`、`\\?\UNC\…`）（评审 P2-3，Commander 2026-12-08 选 (a)）。
- **并发写**：`AppFile` 一把进程内锁串起「重读 → 改 → 原子写（同目录临时文件 → `sync_all` → `rename` → unix 上 fsync 目录）→ 记字节」，页面写入、外壳写 `[location]`、监听线程都走它。页面只发叶子键的操作、不整份写回，所以手改了别的键不会被盖掉；同一个键在两边几乎同时改时，后落盘的赢，随后监听把真实内容推给页面——**以文件为准**。不加跨进程文件锁（编辑器不认）。两个 app 进程同时写不会发生：`tauri-plugin-single-instance`；开发版与安装版用不同目录（`CREW_DEV_APP_DIR`）。
- **页面的写入队列**（`prefs/store.ts`）：改动先在界面上生效，再排队写；同一时刻最多一个 `set_app_config` 在途，在途期间的改动按键合并成下一批；队列空了才用返回的视图覆盖界面值（避免连按缩放时界面被较早的回复拉回去）；写失败就弹 toast 并重新 `get_app_config`，界面回到文件里的值。

#### 4.36.7 迁移（一次）

外壳（`setup` 里、开任何窗口之前，`migrate::run`）：

1. 目录里有 `app.toml`：不迁移，`config.json` 在也不碰（例如降级后又升级，旧版又写了一份）。
2. 没有 `app.toml`、也没有 `config.json`：什么都不做（首次安装）。
3. 没有 `app.toml`、有 `config.json`：
   1. 解析失败：不迁移、不动它，选择页显示 `Problem`（`cannot read the old shell config file <路径>: <原因>`，hint `pick the run location again; the old file is left as it is`），与今天读坏 `config.json` 的行为相同。用户点「启动」后写出新的 `app.toml`，下次起走第 1 步。
   2. 解析成功：按 4.36.2 的对应关系生成 `[location]`（`exe` → `crew`；没手填过的空字段不写），原子写 `app.toml`（带首行注释）；把 `found`、`path`、`ui_theme`（→ `ui_theme_seen`）、`ui_lang`（→ `ui_lang_seen`）写进 `cache.json`；最后把 `config.json` 改名为 `config.json.bak`（覆盖已有的 `.bak`；留着不删，4.36.11 Q2）。任何一步失败：stderr 说明，已写成的留着；下次启动按第 1 步走（`app.toml` 已在）或重来（还没写成）。
   - `ui_lang` 不迁进 `ui.lang`：外壳在页面每次启动时都记一次它（`set_ui_lang`），值多半只是检测结果，迁成固定语言会让「跟系统」失效；用户真正选过的语言在 localStorage `crew-lang`，由页面迁。`ui_theme` 同理（记的是生效结果）。

页面（`main.tsx`，`migrateLegacy` 之后）：

1. `crew-term` 里有 `zoom` 而 localStorage 没有 `crew-term-zoom`：拆过去（与 app.toml 无关，先做）。
2. 视图 `error` 不为 `null`：本次不迁移，也不记标记，下次启动再试。
3. localStorage 有 `crew-app-toml-migrated`：不迁移。
4. 否则：读 `crew-lang`、`crew-theme`、`crew-ui-font`、`crew-ui-zoom`、`crew-term`（用各自今天的解析函数），每个**与默认值不同、而文件里还没有**的字段生成一个 `set`；有操作就一次 `set_app_config`；成功（或没有操作）后写 `crew-app-toml-migrated = "1"`；失败不写标记，下次再试。
5. 旧的 localStorage 键**不删**：降级回旧版时它们原样可用（值停在迁移那一刻）。之后新版不再读它们（`crew-term-zoom` 除外）。

**降级**（新版用过之后装回旧版）：旧版找不到 `config.json` → 选择页出现一次，重新选运行位置（WSL 会重新探测）；语言、主题、字体、终端设置从 localStorage 读到迁移那一刻的值；新版之后在 `app.toml` 里改的设置旧版看不到。想免掉重选：把 `config.json.bak` 改回 `config.json`。再升级回新版：`app.toml` 已在，按外壳第 1 步，旧版写的 `config.json` 被忽略。

#### 4.36.8 失败模式

| 情形 | 外壳 | 页面 |
|---|---|---|
| 文件不存在 | `exists: false`、`doc: {}`；第一次写入时创建（带首行注释） | 全部默认值 |
| 启动时语法错 | `doc: null`、`error: {line, column, message}`；`[location]` 当作没有 → 打开选择页并显示同一错误（今天读坏 `config.json` 的行为）；点「启动」照常启动、保存被拒（stderr 一行） | 全部默认值；设置页顶部横幅「app.toml 第 N 行第 M 列：…，改好之前用默认值，设置页的改动不会保存」；启动后弹一次 toast 指向设置页 |
| 运行中手改出语法错（保存到一半） | `revision` 加一、发事件；保留上一份好的 `[location]` 与首帧提示 | **保留上一份好的值**（不让界面整体跳回默认）；横幅同上；同一 `revision` 只弹一次 toast |
| 有语法错时页面写 | 拒绝，`Problem`：`app.toml has a syntax error at line N, column M; nothing was written` + hint `fix the file or delete it, then change the setting again` | toast 显示 `message` 与 `hint`，界面回到视图的值 |
| 某个字段类型不对或越界 | 原样转交 | 该字段用默认值，设置页横幅逐条列出（键、文件里的值、用了什么）；判断方法：原始值存在且与校验后的值不同 |
| `[location]` 里某个字段坏 | 该字段用默认值，stderr 一行（键名与原因，不回显路径以外的内容） | 不涉及 |
| 不认识的键 / 表 | 原样保留，写入不碰 | `[ui]`、`[terminal]`、`[terminal.theme]` 里不认识的键在横幅里列为「此版本忽略」（多半是拼错）；不认识的表不提（可能是新版本加的）；`[keys]` 由 `keymap/` 校验与报告（§4.39.5，KB2），prefs 不看 |
| 超过 256 KiB、非 UTF-8、没有读权限 | `doc: null`、`error.line: null`；写入拒绝 | 同语法错 |
| 写失败（权限、磁盘满、Windows 上文件被别的程序独占打开导致 `rename` 失败） | 删临时文件，原文件不变，`revision` 不变，reject `Problem`（hint：关掉占用它的程序或检查目录权限后再改一次） | toast，界面回到文件里的值 |
| 写入与手改撞上 | 后落盘的赢（4.36.6） | 收到事件后显示文件里的值 |
| 文件被删 | 视为不存在，`revision` 加一、发事件；内存里的 `[location]` 清空（`retry_start` 会说没有保存的位置） | 全部回默认 |
| 监听起不来 / 收不到事件（网络盘、重定向的 `%APPDATA%`） | stderr 一行，不轮询；挂上时能认出的（Linux 的 9p / drvfs / cifs / smb3 / nfs，Windows 的 UNC 路径）也提前一行（4.36.6） | 手改下次启动生效；页面自己的写入照常 |
| 运行中配置目录被删 | 这一轮结束时已重建就重新挂上；还不在就 stderr 一行，不轮询 | 视为文件被删；目录回来之后的手改下次启动生效 |
| `app.toml` 是符号链接 | 读写都经链接到它指向的文件（AT1）；指向的文件所在目录也监听（4.36.6） | 改链接指向的文件同样即时生效 |
| 事件重复、合并、晚到 | — | 每次都整份重取，`revision` 只进不退，旧回复丢掉 |
| `cache.json` 坏或不存在 | 当作空：下次 WSL 启动重新探测，首帧背景按 `ui.theme` 或系统 | 不涉及 |

#### 4.36.9 验收

Rust 单测（`desktop/` 的检查命令；AT1、AT2 的已写成完整名字，由 `arch_tests::plan_test_names_exist_in_code` 核对）：

| 文件 | 测试 | 断言 |
|---|---|---|
| `desktop/src/appfile.rs` | `appfile::tests::toml_turns_into_plain_json` | 表、内联表、表数组、日期时间（原文字符串）、`nan` → `null` 的完整 JSON |
| | `appfile::tests::a_parse_error_names_line_and_column` | 第 3 行第 7 列的错误报成 `{line: 3, column: 7}`（多字节字符按字符数算列） |
| | `appfile::tests::set_keeps_comments_and_unknown_keys` | 带注释、空行、不认识的表与键的文件改一个值，输出与期望文本逐字相等 |
| | `appfile::tests::set_creates_missing_tables_and_quotes_odd_keys` | 空文件写 `location.wsl."Ubuntu-24.04".workdir`（外壳写入）、`terminal.theme.fixed` 得到期望文本 |
| | `appfile::tests::remove_drops_only_that_key` | 删一个键，其余字节不变 |
| | `appfile::tests::integers_stay_integers_and_floats_stay_floats` | `14` → `14`，`1.2` → `1.2`，往返后类型不变；手写的 `1.0` 收到 `1` 不写、`1.5` 收到 `2` 写成 `2.0`（JSON 分不出 1 与 1.0，评审 P2-3） |
| | `appfile::tests::ops_refuse_objects_long_paths_and_the_location_table` | 对象值、`null`、5 段路径、65 个操作、页面写 `location.*` 各自被拒且原文不变 |
| | `appfile::tests::a_broken_file_refuses_every_write` | 语法错的文本上任何操作都返回 `Problem`，带行列 |
| | `appfile::tests::ops_apply_to_the_text_on_disk_not_to_a_cached_copy` | 读视图 → 文件被另写一个键 → 页面写入：两个键都在 |
| | `appfile::tests::applying_the_current_value_changes_no_bytes` | 设成已有的值：输出与输入相同（调用方据此不写、`revision` 不变） |
| | `appfile::tests::a_new_file_starts_with_the_header` | 不存在时第一次写入的首行是那行注释 |
| | `appfile::tests::an_oversized_or_non_utf8_file_is_an_error` | 256 KiB + 1 字节、非 UTF-8 → `error.line` 为空、写入拒绝 |
| | `appfile::tests::location_round_trips_through_app_toml` | `Config`（本机 + 两个发行版，含带 `.` 的名字）→ 操作 → 文本 → `Config` 相等（缓存字段除外） |
| | `appfile::tests::a_bad_location_field_falls_back_and_is_named` | `pinned = "yes"`、`last = "wsl:bad name"` → 用默认并返回键名 |
| | `appfile::tests::ui_hints_prefer_app_toml_then_the_cache` | `ui.theme`、`ui.lang` 与 `cache.json` 各种组合下 `get_state` 的 `ui_theme` / `ui_lang` |
| | `appfile::tests::a_crlf_file_keeps_its_line_endings` | CRLF 文件（Windows 记事本）改一个键：输出等于原文只换那一行，新键也是 CRLF；设成已有的值不写（AT1 评审 P1-1） |
| | `appfile::tests::a_write_replaces_the_file_by_rename` | unix：写之前给 `app.toml` 建硬链接，写后链接仍是旧内容、`app.toml` 是新内容，目录里无临时文件（证明走 rename，杀掉「原地写」变异） |
| | `appfile::tests::a_symlink_stays_a_link_and_the_mode_is_kept` | unix：`app.toml` 是指向 dotfiles 的符号链接时写进链接指向的文件、链接仍在；0600 写后仍是 0600；链接指向的文件不存在时在那边新建（Commander 2026-12-08 定） |
| `desktop/src/migrate.rs` | `migrate::tests::config_json_moves_to_app_toml_and_cache_then_becomes_bak` | 临时目录：`app.toml`、`cache.json` 内容逐字、`config.json` 不在、`config.json.bak` 与原文相同；再跑一次什么都不变 |
| | `migrate::tests::an_existing_app_toml_wins_over_config_json` | 两个都在：两个文件都不动 |
| | `migrate::tests::a_broken_config_json_is_left_alone_and_reported` | 坏 JSON：没有 `app.toml`，`config.json` 原样，返回 `Problem` |
| | `migrate::tests::the_page_language_copy_is_not_migrated_as_a_choice` | `ui_lang` / `ui_theme` 只进 `cache.json`，`app.toml` 里没有 `[ui]`；65 个字符的发行版名照常迁移、其余位置都在（评审 P2-2） |
| | `migrate::tests::a_failed_write_after_reading_keeps_the_location_for_this_start` | `cache.json` 写不进去：返回 `Partly`（不是错误），`app.toml` 在、`config.json` 原样、hint 写实情；再跑一次什么都不做（AT1 评审 P2-1） |
| | `migrate::tests::an_unwritable_folder_moves_nothing_and_still_knows_the_location` | unix：目录只读、`app.toml` 写不了：返回 `Partly` 带旧文件的运行位置，目录里只有 `config.json` |
| `desktop/src/appwatch.rs` | `appwatch::tests::only_app_toml_wakes_the_watcher` | 临时文件、`cache.json`、`config.json.bak` 的事件不算，`app.toml` 与 `Rescan` 算 |
| | `appwatch::tests::access_events_do_not_wake_the_watcher` | `Access(*)` 不算 |
| | `appwatch::tests::a_burst_fires_once_after_the_quiet_window` | 纯函数时间线 |
| | `appwatch::tests::a_steady_stream_fires_within_the_max_delay` | 纯函数时间线 |
| | `appwatch::tests::own_write_sends_no_event` | 外壳写入后监听到的字节与记下的相同 → 无回调 |
| | `appwatch::tests::a_hand_edit_reaches_the_callback_once` | 真 inotify、临时目录：模拟编辑器「写新文件再改名」一次，5 s 内回调一次，之后 2 s 内没有第二次 |
| | `appwatch::tests::a_deleted_file_reads_as_empty` | 删除 → 回调一次，视图 `exists: false`、`doc: {}` |
| | `appwatch::tests::a_folder_that_is_gone_cannot_be_watched` | 目录不存在 → `spawn` 返回错误；stderr 文案逐字 |
| | `appwatch::tests::a_write_right_after_a_hand_edit_still_reaches_the_callback` | 手改后马上页面写入：回调一次（评审 P2-1） |
| | `appwatch::tests::a_removed_folder_is_watched_again_or_reported` | 目录删掉马上重建：回调，之后的手改也回调；删掉不再建：回调一次并警告一行（评审 P2-2） |
| | `appwatch::tests::an_edit_of_the_symlink_target_reaches_the_callback` | unix：`app.toml` 链到另一个目录的文件，改那个文件回调一次，经链接的自写不回调（评审 P2-4） |
| | `appwatch::tests::blind_filesystems_and_network_shares_are_named` | 纯函数：mountinfo 最长前缀取类型；9p、nfs4、UNC 路径给出原因，ext4、`C:\`、`\\?\C:\`、`\\.\` 不给（评审 P2-3） |
| | `appwatch::tests::events_in_canonical_form_still_count` | unix：经符号链接进入的配置目录，事件路径是 canonical 形式时 `app.toml` 的事件与目录本身被删仍算数、`cache.json` 不算，重挂用原路径（评审 P2-7） |
| | `appwatch::tests::an_edit_before_the_watch_started_is_not_missed` | 读文件之后、挂监听之前的手改，由监听的第一轮补上（评审 nit-2） |
| `desktop/src/main.rs` | `tests::capabilities_grant_the_windows_the_least_they_need`（已有，期望表加两条命令） | `crew.json` 逐项比对 |
| | `tests::the_app_file_lives_in_the_config_dir_unless_dev_overrides_it` | 纯函数：非开发版忽略 `CREW_DEV_APP_DIR` |
| | `tests::a_hand_edit_of_the_location_reaches_the_shell_and_replays_what_was_remembered_meanwhile` | 手改后内存里的 `[location]` 等于文件的（`found` / `path` 从 `cache.json` 补上）；写坏时保留上一份好的；读文件与写内存之间的启动与 PATH 探测重放在手改之上、手改的键不丢；超过 16 次则丢掉这次合并；删掉文件后没有保存的位置（4.36.4，评审 P2-6） |
| | `tests::a_hand_edit_of_the_location_followed_by_a_page_write_reaches_the_shell` | 真 inotify：手改 `[location]` 后马上页面写入，回调照样来、内存里的 `last` 是手改的值（评审 P2-1） |
| | `tests::a_partly_moved_config_json_does_not_open_the_chooser` | `load_settings`：迁移读到了旧文件、只是 `cache.json` 写不进去时 `error` 为 `None`，运行位置、`found`、`ui_theme_seen` 都在内存里 |

前端（`make web-test`；实现时写成 `文件::原句`）：

| 文件 | 测试（`test("…")` 原句） |
|---|---|
| `web/src/prefs/appToml.test.ts` | `every field reads from its table and key`；`a value of the wrong type or out of range falls back to the default and is reported`；`a numeric font weight reads like its string`；`unknown keys in known tables are reported as ignored and other tables are not`；`a settings change becomes one set op on that key`；`choosing the system language removes ui.lang instead of writing null`；`migration writes only values that differ from the defaults and are missing from the file`；`migration waits for a file that parses`；`terminal zoom moves out of crew-term into its own key`；`a negative or non-integer scrollback falls back to 5000 and large values are kept`；`choosing system on the settings page writes theme system`；`a broken file keeps the last good values while running and uses defaults at start` |
| `web/src/prefs/store.test.ts` | `an older revision never replaces a newer one`；`changes made while a write is in flight go out as one more write`；`a failed write puts the file values back` |
| `web/src/api/desktop.test.ts`（或新的 `appConfig.test.ts`） | `parseAppConfig reads the view and refuses other shapes` |
| `web/src/term/size.test.ts` | `history asks for the scrollback but never more than MAX_HISTORY` |
| `web/src/term/settings.test.ts` | `the scrollback handed to xterm is capped where its array length would overflow` |
| `web/src/arch.test.ts` | 已有检查；`TERM_ALLOWED` 加 `prefs` 后 `prefs/` 不许 import `term/`（成环即失败） |

源码与依赖检查：`git grep -nE '"(terminal|font_size|scrollback|zoom)"' -- desktop/src` 无输出；`git grep -nE '~/\.crew\b|"\.crew"|wsl\.localhost|\\\\wsl\$' -- desktop/ | grep -vE '^[^:]+:[0-9]+:[[:space:]]*(//|#|;)'` 仍无输出（§4.12）；`cargo tree -p crew-desktop -e normal --prefix none --format '{p}' | grep '^crew-rs '` 仍无输出；`cargo tree -p crew-desktop -e normal -i toml_edit@0.25 --depth 1` 不报 ambiguous、只有 0.25.19 一个 0.25 版本，直接依赖方是 `crew-desktop` 与 `proc-macro-crate`（tauri 另带的 0.19 / 0.20 是别的大版本，不算）；`make check-all` exit 0。

实测（verify-crew 真 app，`references/features/desktop.md` 加一条；隔离：开发版设 `CREW_DEV_APP_DIR`，安装版用测试账号），逐步截图：

1. 旧版留下 `config.json` 与 localStorage 设置（语言中文、浅色、终端字号 16）→ 装新版启动：不出选择页、设置与之前相同；目录里有 `app.toml`（内容贴进报告）、`cache.json`、`config.json.bak`。
2. app 开着、焦点在编辑器：把 `terminal.font_size` 改成 20 保存 → 1 s 内终端字号变（不点 app 窗口）。
3. 写坏一行保存 → 横幅报出行列；在设置页改一项 → toast 拒绝；10 s 后文件 sha256 与写坏后相同。改好 → 横幅消失。
4. 加一行注释和一个 `[future] x = 1`，在设置页改字号 → `diff` 只有那一行变。
5. 删掉 `app.toml` → 界面回默认；重启 → 选择页。
6. Windows + WSL：`app.toml` 在 `%APPDATA%\dev.herdrcrew.desktop\`，WSL 里的 `~/.crew` 没有新文件。

#### 4.36.10 实施拆分

| 步 | 内容 | 谁 | 依赖 | 交付前检查 |
|---|---|---|---|---|
| AT1 | 外壳：`desktop/Cargo.toml` 加 `toml_edit`（§2 批准后）；`appfile.rs`、`migrate.rs`、`launch.rs` 的 `Config` / `Cache`；`main.rs` 换掉 `config.json` 的读写（`load_config` / `save_config` 删除）、两条命令、`get_state` / `set_ui_*` 改来源；`build.rs`、`capabilities/crew.json`；`dev.rs` 的 `CREW_DEV_APP_DIR` 与 Makefile `app-dev` 设它；`desktop/ui/src/tauri.ts` 删两个类型字段；PLAN §4.12「外壳配置」「托盘与界面语言」与 §4.31.1 表改成现状；单测 | senior-be | §2 批准 | `cargo fmt --check -p crew-desktop`、`cargo clippy -p crew-desktop --all-targets -- -D warnings`、`cargo test -p crew-desktop`、`make check-web`、`make check-all` |
| AT2 | 外壳：`desktop/Cargo.toml` 加 `notify`；`appwatch.rs`、监听线程、`app-config-changed`、监听结果更新内存里的 `[location]`；单测 | senior-be | AT1 | 同上 |
| AT3 | 页面：`api/appConfig.ts`、`prefs/`、`main.tsx` 启动顺序与迁移、各使用者改读 `store`、`scrollback`（设置页控件、`TermSessions`、`size.ts`）、设置页问题横幅、`web/dev/mock` 的两条命令、`arch.test.ts` 的 `TERM_ALLOWED` 与 §4.26 依赖表；设置页主题加「跟随系统」第三项（写 `ui.theme = "system"`，4.36.11 Q4） | senior-fe | AT1（命令要在）；与 AT2 并行 | `make check-web`、`pnpm exec tsc --noEmit`、`make check` |
| AT4 | verify-crew：`references/features/desktop.md` 加 4.36.9 的实测、升 skill `version`；`docs/dev/frontend.md` 写 `CREW_DEV_APP_DIR`；按 4.36.9 截图存证 | 维护 verify-crew 的人 | AT1–AT3 | 实测报告 |

- 每步能单独合并：AT1 合进 main 后页面仍读 localStorage，外壳的首帧提示从 `cache.json` 取（`set_ui_*` 照旧报来），行为与今天相同，只是 `config.json` 变成了 `app.toml` + `cache.json`；AT2 不合时手改要下次启动生效；AT3 不依赖 AT2（收不到事件就是「下次启动生效」）。**发版要求 AT1–AT3 一起**：只有 AT1 时用户看到的 `app.toml` 里只有 `[location]`。
- 估算（不是实测）：AT1 1.5 人日、AT2 0.5、AT3 1.5、AT4 0.5。

**回滚**：AT3 单独 revert → 页面回到 localStorage（旧键没删，值停在迁移那一刻）。AT2 revert → 手改要下次启动生效。AT1 revert → 外壳回到 `config.json`，它已改名为 `.bak`：选择页出现一次，或手动改回原名；`app.toml`、`cache.json` 留在磁盘上无人读。没有不可逆的数据操作。

#### 4.36.11 已定（2026-12-08）

| # | 问题 | 决定 | 谁定 |
|---|---|---|---|
| Q1 | `terminal.scrollback` 的范围；serve 的历史回放上限 | 照 VS Code 只有这一个设置：默认 5000，下限 0，不设上限，设置页说明里写清「越大越占内存」；重连时补回 `min(scrollback, 5000)` 行，serve 的 `MAX_HISTORY` 不改。出处：VS Code 的 `terminal.integrated.scrollback` 默认 1000、没有上限，`terminal.integrated.persistentSessionScrollback` 默认 100 且不超过 `scrollback` | 用户 |
| Q2 | 迁移后 `config.json` 怎么处理 | 改名 `config.json.bak`，留着不删 | 用户 |
| Q3 | 探测缓存与「上次生效的主题 / 语言」放哪 | 放 `cache.json`，不进 `app.toml` | Commander |
| Q4 | 设置页主题加「跟随系统」 | 加（AT3） | 用户 |
| Q5 | `[terminal.theme]` 加 `fixed` 键 | 加 | Commander |

依赖：`toml_edit` 0.25、`notify` 8.2 批准，只用于 `desktop/`（§2）。DESIGN 第 35 条与第 12、15 条的改写由 Commander 照 ADR 0006 末节写入。

### 4.37 HI：crew app 里安装 / 手动更新 herdr-core（hc）

依据：DESIGN 第 36 条、ADR 0007（crew-rs#400）。用户 2026-12-09 提出需求，同日决定「不自动更新、不自动检查」，又按架构师报告 `~/.crew/reports/hc-install-design.md` 的建议拍板五项、确认五个界面默认（经 Commander 转达）。同日 senior-be 设计评审（`~/.crew/reports/hc-install-design-review.md`，1 P0 / 4 P1 / 8 P2）后 Commander 决定全收：P0-1 脚本输出改写临时文件、unix 用 `setsid`；P1-4 取 `installable = via != env && state != other`。界面 demo 在 `feat/hc-install-demo`，界面只认 `web/src/shell/hcInstall.ts` 的 `HcInstaller`。本节写的验收测试名都是**尚未实现**的短名（不带 `模块::tests::` 或 `文件::` 前缀，`arch_tests::plan_test_names_exist_in_code` 不查）；实现时改成完整写法，让检查生效（同 §4.35）。

#### 4.37.1 已定（2026-12-09）

| # | 决定 | 谁定 |
|---|---|---|
| D1 | 由 `crew serve` 执行（库 `src/hc/install.rs` + 三条路由 + `EVENT` topic `hc`），外壳只升 `EXPECTED_API`；不做 CLI 子命令 | 用户 |
| D2 | 找 hc 加兜底：`CREW_HC` → PATH → 安装脚本的默认目录；走兜底时 hc 子进程的 PATH 前面加上该目录。CLI 行为随之变化（见 4.37.2） | 用户 |
| D3 | Windows 执行时用 `%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe` 的绝对路径，加 `-NoProfile -NonInteractive`；对话框显示、复制的仍是原文 | 用户 |
| D4 | 安装最多 10 分钟，到期结束整个进程组、进失败页；serve 退出（关 app、W5 重启）不结束脚本；没有「取消」 | 用户 |
| D5 | 跨 protocol generation 不加 `--force`：脚本拒绝就显示失败页 | 用户 |
| U1–U5 | 界面：安装中不能关（无按钮、Esc 无效）；打开时焦点在「稍后」；点「稍后」后本次运行不再问、下次启动再问（不写 `app.toml`）；「已是最新」在设置页那一节就地显示一行；失败页保留命令显示 | 用户确认 Commander 的默认 |

#### 4.37.2 库：`src/hc/install.rs`（L2，只依赖 L0）

- **找 hc**：`locate(crew_hc, path, home, local_app_data, hc_install_dir, os, is_file) -> Located { program, via: Env | Path | InstallDir | None, install_dir }`。
  - 平台和「文件在不在」作参数；PATH 按 `os` 用 `;` / `:` 自己切，路径按 `os` 拼（不用宿主的 `split_paths`）。现有的 `find_program` 合进来，`program()`、`program_path()` 都改走它。
  - 顺序：`CREW_HC` 有值就原样用，不走兜底；否则 PATH 上的 `hc`；再否则安装目录（`$HC_INSTALL_DIR`，缺省 unix `~/.local/bin`、Windows `%LOCALAPPDATA%\Programs\herdr-core`）里的 `hc`，再 `herdr-core`（Windows 带 `.exe`）；都没有时仍是 `hc`、`via = None`，报错文案不变。
  - **PATH 前置走现有的 `envs` 参数**：`src/hc/mod.rs` 里约 20 个 `xxx_with(&program(), …, &[])` 改成从私有的 `located_env()` 取 program 和 envs，`via == InstallDir` 时 envs 带 `PATH=<安装目录><分隔符><原 PATH>`（只改那条子进程，不改 serve 自己的环境）；`invoke` / `connect` / `stream` 的三处 `Command::new` 不改，`envs` 的元素类型放宽到能带 `OsString`。
  - 前置只在 core 由 crew 这次调用拉起时传给员工终端（hc 终端的环境来自 core，core 继承第一个拉起它的客户端；hc 0.1.21 实测）。更新时 core 由脚本里的 `update --from` 重启，所以安装任务的环境也加同一份前置。
  - CLI 的变化：以前 PATH 上找不到 hc 报 `cannot run hc`，现在安装目录里有就能跑。`--dry-run` 在 Linux 上的输出形状不变（仍打印 `CREW_HC` 的值或 `hc`，`src/cli/dispatch.rs`），只有 `via == InstallDir` 时打印兜底找到的绝对路径；dry-run 的 argv 不带 PATH 前置。设了 `CREW_HC` 的环境（含全部测试）不变。
- **状态** `status()`：`<program> --version`，期限 `HC_CALL_DEADLINE`（5 秒）。第一行匹配 `^hc (\d+)\.(\d+)\.(\d+)\S*$` → `ok`；全部候选 `NotFound` 或 `CREW_HC` 指向的文件不存在 → `missing`；能跑但输出不是 herdr-core → `other`；非零退出、超时、无权限 → `broken`。`installable = via != Env && state != other`。`other` 的 hint：`another program named hc comes first on PATH (<路径>); install herdr-core in a terminal with <命令>, then set CREW_HC to <安装目录>/herdr-core`。
- **最新版本** `latest()`：unix 执行 PATH 上的 `curl`，Windows 执行 `%SystemRoot%\System32\curl.exe`，argv 固定 `-fsSL --max-time 10 https://releases.herdr.dev/core/latest.json`；外层期限 15 秒，stdout 最多 64 KiB，serde_json 只取 `version`、`generation`。不带查询参数、cookie 或自定义 User-Agent。
- **比较** `newer(current, latest)`：只按数字比 major.minor.patch，忽略 `-` 后缀（与 `install.sh` 的 awk 相同）；解析不了就报错。
- **安装** `Job`：同一时间一个（`Mutex`）。
  - **命令只有一份字面量**：两段原文用 `macro_rules!` 定义，显示用的常量和执行用的文本都由 `concat!` 拼出（`concat!` 只收字面量）。`INSTALL_SH` = `curl -fsSL https://releases.herdr.dev/core/install.sh | sh`；`INSTALL_PS1_SCRIPT` = `irm https://releases.herdr.dev/core/install.ps1 | iex`；`INSTALL_PS1` = `powershell -c "<INSTALL_PS1_SCRIPT>"`。界面显示、复制的是 `INSTALL_SH` / `INSTALL_PS1`。
  - 执行 argv：unix `[<setsid>, "/bin/sh", "-c", "exec >\"$1\" 2>&1 </dev/null; <INSTALL_SH>", "sh", <日志文件路径>]`（日志路径作 `$1` 传，不拼进文本；`<setsid>` 依次找 `/usr/bin/setsid`、`/bin/setsid`，找不到就去掉这一项、改用 `process_group(0)`；用 setsid 时不能再设 `process_group(0)`，否则 setsid 会 fork、`wait` 提前返回）；Windows `["<SystemRoot>\System32\WindowsPowerShell\v1.0\powershell.exe", "-NoProfile", "-NonInteractive", "-Command", <INSTALL_PS1_SCRIPT>]`，stdout、stderr 经 `Stdio::from(File)` 接日志文件。
  - 页面常量的检查 `page_shows_the_commands_serve_runs`（arch_tests）只认 `web/src/shell/hcInstall.ts` 里 `export const INSTALL_(SH|PS1) = <单行字符串字面量>;` 这种写法，单双引号都行，字面量里有反斜杠算失败；认出的值必须和 Rust 的 `INSTALL_SH` / `INSTALL_PS1` 逐字相同。
  - 环境：继承 serve 的，去掉 `HERDR_RELEASES_URL`、`HC_VERSION`、`HC_BUNDLE_ONLY`；保留 `HC_INSTALL_DIR`、`HC_SESSION`；加上 `located_env()` 的 PATH 前置。stdin 接 null。
  - **输出写临时文件，不接管道**（Commander 2026-12-09 批准，取代「日志只在内存里、不落盘」）：接管道时 serve 一退出，脚本下一次写输出就被 SIGPIPE 杀掉，正好死在建 `hc` 链接之前。`infra::fsutil` 新增 `create_private_temp_in(dir, prefix, ext)`：安装任务在 `std::env::temp_dir()` 下 `create_new` 建 `crew-hc-install-<serve pid>-<随机>.log`，unix 权限 0600，返回路径与句柄；删除也经 fsutil。读线程每 100 ms 读新增的字节，按行切、扫描后放进内存日志；进程结束后读完剩余、删掉文件。对外（`HcView`、serve 的 stderr）只给扫描过的行，stderr 只记开始、退出码、耗时。serve 中途退出时文件留下；下一次任务开始时删同前缀、修改时间超过 1 小时的残留（删不掉就跳过）。
  - 期限 `INSTALL_DEADLINE` = 10 分钟，到期结束整个进程组：unix `/bin/sh -c 'kill -s TERM -- -"$1"' sh <pgid>`，2 秒后 `-s KILL`（POSIX 写法；dash 不认 `kill -TERM -- -<pgid>`，H2 实测）；Windows `%SystemRoot%\System32\taskkill.exe /T /F /PID <pid>`。原因 `the install script did not finish within 10 minutes`。
  - 日志：按 `\n`、`\r` 切行，去掉 ANSI 转义，每行最多 4 KiB，整份最多 200 行、64 KiB（超出丢最早的，开头记 `… N lines dropped`）；每行先过 `infra::secrets::scan`，命中整行换成 `[line hidden: looks like <模式名>]`。
  - **判定**是纯函数 `verdict(purpose, exit, before, after) -> Result<Option<Problem>, Problem>`，以重新查到的状态为准（`curl … | sh` 在 curl 失败时 sh 仍以 0 退出）：安装 = 退出码 0 且 `status()` 为 `ok`；更新 = 退出码 0 且版本号变了。Windows 硬链接分支：找到的 hc 就是 `<安装目录>\hc.exe`、更新后版本没变时再看安装目录里的 `herdr-core.exe --version`（PATH 上别处的 `hc.exe`，如 scoop、winget 的，不进这一支，按「版本没变」算失败；评审 P1-1），它是新版本就算成功并带警告 `hc.exe in <目录> still runs the old build (it is a hard link to the replaced file)`，hint `delete <目录>\hc.exe and run the install again; the script recreates the link`。退出码 0 却没找到 hc：`the install script finished but hc was not found`，hint 给出安装目录和 `CREW_HC` 的做法。
  - 进度经构造时传入的 `on_change: Box<dyn Fn() + Send>` 通知调用方；库不认识 `serve`。`Job` 有一个可传 argv 与期限的内部构造函数，给单测用（同 §4.27）。测试放外置的 `src/hc/install/tests.rs`。
- `arch_tests::SPAWN_ALLOWED` 加 `"hc/install.rs"`。不加依赖（§2 不变；`setsid` 是 util-linux 的程序，不是 crate）。

#### 4.37.3 serve：路由与事件

| 路由 | 线程 | 回复 |
|---|---|---|
| `GET /api/hc` | 读池 | 200 `HcView` |
| `GET /api/hc/latest` | 读池（最长约 15 秒） | 200 `{"current": "0.1.21" \| null, "latest": "0.1.23", "newer": true}`；没装（或状态不是 `ok`）时 `current` 为 `null`、`newer` 为 `true`；网络失败或清单坏了 502 `{error, hint}`（hint：`check the network or proxy, then try again`） |
| `POST /api/hc/install` | 写线程先查一次状态（`hc --version`，最长 5 秒），再启动 `Job`、立即返回，不等脚本 | 202 `HcView`（`job.phase = "running"`）；body 必须是 `{}`（空请求体按 `{}` 处理，与其它写接口相同），带字段 400；两种 409 的回复都是 `{error, hint}`，不带 `conflict`（那是「文件已被别处修改」专用）；已有任务在跑 409（hint：`an install is already running; wait for it to finish`）；`installable = false` 时 409，hint 按原因：`CREW_HC` 时 `unset CREW_HC, or point it at the hc you want crew to use`，`other` 时同 4.37.2 |

`HcView`：`{"state": "ok|missing|other|broken", "version", "path", "via": "env|path|install_dir", "installable", "problem": null|{error,hint}, "job": null|{"purpose": "install|update", "phase": "running|done|failed", "log": [...], "exit_code", "version", "problem"}}`。`via` 只在哪里都没找到时为 `null`（这时 `version`、`path` 也是 `null`）；`CREW_HC` 指向不存在的文件时 `state = missing`、`via = "env"`、`path` 是 `CREW_HC` 的路径（绝对路径；单段名字时是 PATH 上找到的，找不到原样）、`version` 为 `null`、`problem` 有值；`installable` 见 4.37.2；`problem` 在 `other`、`broken`、以及 `missing` 且 `via == env` 时有值；`job.problem` 失败时是原因，成功时可以是警告（硬链接分支）；`job` 是这个 serve 进程启动以来最近一次任务；`purpose` 由 serve 定（`state == ok` 是 `update`，否则 `install`）。

事件：`events::HC_EVENT = {"topic":"hc"}`，任务开始、有新日志行、结束时发；两条之间至少隔 200 ms，节流窗口结束时还有没发出的变化就补发一条（下载阶段没有输出，不补就要等到结束）。§4.35.6「topic 只加不改」，帧表与外壳不改。`API_LEVEL` 按 §4.31.3「新增路由也升」升一号（以合并时主干的号为准，现在是 6 → 7），外壳 `EXPECTED_API` 同一个提交改。

#### 4.37.4 页面

- `web/src/api/hc.ts`：`getHc()`、`getHcLatest()`、`installHc()`，只经 `api` IPC；`api/desktop.ts` 的 `parseServeEvent` 认 `topic: "hc"`。
- `web/src/shell/hcInstaller.ts`：在 crew app 里（有 IPC）返回真实现，不在 app 里为 `null`。开发时的 mock 不再替换安装器，而是在 mock 外壳的 `api` 后面假装 `/api/hc*` 并发 `topic: "hc"` 事件（`web/dev/mock/hc.ts`，H4 实现时改：web-mock 截图跑的就是真实现）。
  - `get_backend` 变成 `ready`（及之后每次 `backend-restarted`）时 `GET /api/hc`；`missing`、`installable` 为真且本次运行没点过「稍后」才打开 `missing` 对话框。
  - **「安装 / 更新」按钮只在 `installable` 为真时出现**（对话框与设置页都是）；为假时设置页就地显示 `problem` 的 hint。
  - `start()` → `POST /api/hc/install`；之后每收到 `topic: "hc"` 就 `GET /api/hc`，`job` 映射成 `installing` / `done` / `failed`。
  - `check()`：`installable` 为假不开对话框；没装开 `missing`，`broken` 开带 `reinstall` 的 `missing`（说「不能用，重装吗」，评审 P2-2）；装了 `GET /api/hc/latest`，`newer` 开 `update`，否则就地显示「已是最新」，失败就地显示错误。
  - 安装中 serve 重启（`backend-restarted` 后 `job` 为 `null`）→ `failed`，`exitCode: null`，原因 `crew serve restarted during the install, so its outcome is unknown; retry if needed`；失败页另起一行显示当前版本（`GET /api/hc` 是 `ok` 才有，没有就不提版本；Commander 2026-12-09）。
  - 更新成功后走 `TermSessions.backendRestarted()` 的同一入口立即重连终端，并重取 `instances` 和协作图。
- 接口补字段（`hcDialogView` 与对话框结构不变）：`HcSnapshot.check`（`null | checking | latest {version} | error {error, hint}`）；`HcInstalled.problem`、`via`、`installable`（`via == install_dir` 时设置页多一行：hc 装在 `<目录>`、不在你的 PATH 上，crew 能找到，自己的终端要先加进 PATH）；`failed.problem`（退出码 0 却没找到 hc、超时、serve 重启）；`done.problem`（硬链接警告）。
- 界面按 4.37.1 的 U1–U5；demo 的初始焦点要从复制按钮改到「稍后」。
- 文档（放进 H4 的提交）：`docs/faq.md` 第 55 行附近、`README.zh-CN.md` / `README.md` 第 30 行附近各加一句「crew app 找不到 hc 时会提示安装」；改 `README.zh-CN.md` 要同步英文译本并更新首行哈希（`make i18n-release-check`）。

#### 4.37.5 失败模式

完整表见 ADR 0007 第 5 节。要点：没网 / 代理拦截 → 失败页（日志末尾、重试、复制命令）；下载卡住 → 10 分钟结束进程组；重复点击 → 409；安装中 serve 退出 → 脚本输出在临时文件里、另起会话，照样跑完，页面转失败；更新时员工终端开着 → 由 `hc update --from` 重启 core、终端照常，页面立即重连；Windows 上 `hc.exe` 硬链接没跟着更新 → 成功并带警告；PATH 上的 `hc` 是别的程序 → `other`、不给安装按钮、hint 让用户自己装再设 `CREW_HC`；包管理器装的 hc → 装完版本没变，算失败并给 hint；`CREW_HC` 有值 → 不弹窗、没有按钮、安装 409；`hc --version` 卡住 → `broken`、不弹窗。

#### 4.37.6 验收

- 单测（`src/hc/install/tests.rs`）：`hc::install::tests::locate_prefers_crew_hc_then_path_then_install_dir`、`hc::install::tests::locate_uses_localappdata_on_windows`、`hc::install::tests::fallback_dir_goes_first_on_the_child_path`、`hc::install::tests::install_job_env_carries_the_fallback_dir`、`hc::install::tests::dry_run_prints_the_fallback_path_only_for_install_dir`、`hc::install::tests::version_line_parses_only_herdr_core`、`hc::install::tests::newer_compares_major_minor_patch`、`hc::install::tests::installable_is_false_for_env_and_other`、`hc::install::tests::install_argv_is_exact`（unix 带 / 不带 setsid、windows 三份完整 argv）、`hc::install::tests::job_survives_the_reader_going_away`、`hc::install::tests::job_times_out_and_kills_the_group`（setsid 与 `process_group(0)` 两种）、`hc::install::tests::log_file_is_removed_after_the_job`、`infra::job::tests::log_lines_with_credentials_are_hidden`、`infra::job::tests::throttle_sends_a_trailing_event`、`hc::install::tests::update_without_a_version_change_is_a_failure`、`hc::install::tests::stale_hc_exe_link_is_success_with_a_warning`；另有 `hc::install::tests::version_output_maps_to_the_four_states`、`hc::install::tests::latest_manifest_reads_version_and_generation`、`infra::job::tests::stale_logs_older_than_an_hour_are_removed_at_start`、`hc::install::tests::install_refuses_when_crew_hc_is_set_or_hc_is_another_program`、`hc::install::tests::view_shows_null_fields_when_hc_is_nowhere`。
- 单测（`infra::fsutil`）：`infra::fsutil::tests::private_temp_file_is_owner_only_and_unique`。
- 集成测试 `tests/serve_hc.rs`（unix；测试写一个假 `curl`（`tests/common/curl.rs`）放进受控 PATH，记下自己的 argv：参数是 `install.sh` 时输出一段把 `fake-hc` 复制到 `$HOME/.local/bin/hc` 的脚本，是 `latest.json` 时输出清单；不联网）：`tests/serve_hc.rs::status_reports_missing_when_hc_is_nowhere`、`tests/serve_hc.rs::install_runs_the_fixed_command_and_finds_hc_afterwards`、`tests/serve_hc.rs::install_that_exits_0_without_hc_is_a_failure`、`tests/serve_hc.rs::second_install_while_running_is_409_with_hint`、`tests/serve_hc.rs::install_refuses_when_crew_hc_is_set`、`tests/serve_hc.rs::install_refuses_when_another_hc_comes_first`、`tests/serve_hc.rs::install_body_with_fields_is_400`、`tests/serve_hc.rs::latest_compares_with_the_installed_version`、`tests/serve_hc.rs::latest_network_failure_is_502_with_hint`、`tests/serve_hc.rs::install_finishes_after_serve_is_killed`（安装开始后 SIGKILL serve，`hc` 照样装好，临时目录留下一个日志文件；评审 P2-1）。
- `tests/serve_stdio.rs::serve_starts_without_hc`、`tests/serve_stdio.rs::install_progress_arrives_as_hc_events`。
- arch_tests：新增 `arch_tests::page_shows_the_commands_serve_runs`；已有的 `arch_tests::desktop_expects_the_served_api_level`。
- 前端纯函数测试（`make web-test`）：`HcView` 映射成对话框状态 `hcInstall.test.ts::a job maps to installing, done and failed with the serve's reason`、`hcInstall.test.ts::failed with a reason says the reason instead of the exit code`、`hcInstall.test.ts::the dialog follows the job until it is closed and picks up a running one`；启动时何时弹窗 `hcInstall.test.ts::missing hc opens the install dialog only when connecting, installable and not put off`；`installable` 为假时没有按钮 `hcInstall.test.ts::without installable there is no install or update button`；「稍后」本次运行内有效 `hcInstaller.test.ts::Later counts for the rest of the run: a reconnect does not ask again`、`hcInstaller.test.ts::without Later a reconnect asks again`；安装器的状态转换（假外壳，评审 P1-1）`hcInstaller.test.ts::an hc event refetches, the dialog follows the update to done and the core restart is announced once`、`hcInstaller.test.ts::a 409 with a running install follows that install; a refusal shows the serve's reason`、`hcInstaller.test.ts::a refetch while the install request is pending does not override it`、`hcInstaller.test.ts::a serve restart during the install turns the dialog into a failure`、`hcInstaller.test.ts::check for updates says latest or the error in place and opens reinstall for a broken hc`；`broken` 时说重装 `hcInstall.test.ts::a broken hc asks to install again instead of saying it was not found`、`hcInstall.test.ts::an open install dialog closes once hc works or crew cannot install it`；serve 重启后转失败 `hcInstall.test.ts::a serve restart during the install turns into a failure`；更新成功才重连终端 `hcInstall.test.ts::only a finished update restarts the terminals`；检查更新 `hcInstall.test.ts::check for updates opens the update dialog or says it is the latest`；句中的安装位置 `hcInstall.test.ts::inside a sentence the target reads in lower case without a colon`；回复核对 `web/src/api/hc.test.ts::parseHcView reads the serve reply and rejects other shapes`、`desktop.test.ts::parseServeEvent reads the hc topic`。
- **测试名改成完整写法**：上面都是短名，检查不到它们。H2、H3、H4 各自在提交里把本节对应的名字改成完整写法（`hc::install::tests::…`、`infra::fsutil::tests::…`、`tests/serve_hc.rs::…`、`tests/serve_stdio.rs::…`、`arch_tests::…`；前端写成「`hcInstall.test.ts`、两个冒号、`test("…")` 里的原句」，与 §4.26 等处的前端测试名同一写法），让 `arch_tests::plan_test_names_exist_in_code` 在合并前真正核对。
- 假 hc 与 Sandbox 的补充见 §5.2、§5.3。

#### 4.37.7 真机实测清单（H5）

WSL：
- ① 新发行版、没有 `~/.local/bin`、没有 hc：启动弹窗 → 装好 → 不重启 app 就能派活，员工终端里 `command -v hc` 有结果。
- ② 点「稍后」后本次不再弹、重启再弹。
- ③ 0.1.21 → 新版，员工终端开着：`hc ls` 地址不变、终端还活着，页面终端自动重连；更新后**新开**的员工终端里 `command -v hc` 有结果。
- ④ 断网：安装失败页；检查更新时就地显示错误。
- ⑤a 安装中关 app：脚本跑完，`~/.local/bin/herdr-core` 和 `hc` 链接都在；重开后状态正确。

原生 Windows：
- ⑤b 安装中关 app：脚本跑完，`herdr-core.exe`、`hc.exe`、注册表里的用户 PATH 都在；重开后状态正确。
- ⑥ 没有 hc：装好 → 不重启 app 就能开 shell、派活，新开 PowerShell 终端里 `Get-Command hc` 有结果。
- ⑦ 不闪控制台窗口。
- ⑧ 用户名含中文时的日志显示。
- ⑨ core 在跑时更新成功、终端照常；`hc.exe --version` 与 `herdr-core.exe --version` 一致（不一致就走硬链接分支，并给 herdr-core 提 issue）；更新后新开的员工终端里 `Get-Command hc` 有结果。
- ⑩ 设了 `HTTPS_PROXY` 能装。

macOS 没有机器，不在清单内。

#### 4.37.8 实施拆分

| 步 | 内容 | 谁 | 依赖 | 验收 | 估算 |
|---|---|---|---|---|---|
| H0 | 提交并合并 demo（`feat/hc-install-demo`） | Commander | — | `make check-web` | — |
| H1 | 本节、DESIGN 第 36 条、ADR 0007 合入 | Commander | — | `make check` | — |
| H2 | 4.37.2：H2a `locate` + `located_env()`（`program_path` 合并进来）→ H2b `status` / `latest` / `newer` / `verdict` → H2c fsutil 临时文件、`Job`（setsid、写文件、tail、扫描、节流、期限） | senior-be | H1 | `make test-lib M=hc`、`make test-lib M=infra::fsutil`、`make check`；4.37.6 里库那部分的测试名改成完整写法、`plan_test_names_exist_in_code` 通过 | 1.75 人日 |
| H3 | 4.37.3 的路由、`installable`、事件、`API_LEVEL` / `EXPECTED_API`；假 hc `--version`；Sandbox 两个方法；`tests/serve_hc.rs`、`serve_stdio` 两条 | senior-be | H2 | `make test-file T=serve_hc`、`make test-file T=serve_stdio`、`make check`；对应测试名改成完整写法 | 1 人日 |
| H4 | 4.37.4 的页面、i18n 词条、`page_shows_the_commands_serve_runs`、faq / README 一句 | senior-fe | H0、H3 | `make check-web`、`make check`、`make i18n-release-check`；对应测试名改成完整写法 | 1 人日 |
| H5 | 4.37.7 真机实测 | verifier | H4 | 截图、日志，逐条通过 / 不通过 | 1 人日 |

估算（不是实测）合计约 4.75 人日（评审后 H2 多 0.25：临时文件与 setsid；H5 多 0.25：⑤ 拆成两条、⑨ 多两项）；H4 的纯前端部分可按 4.37.3 的形状与 H2 并行。**回滚**：revert 各提交，`API_LEVEL` 退回原号、外壳同步；没有数据格式变化，已装上的 hc 不用管；只回滚查找兜底时，退回「PATH 上找不到就报错」。

### 4.38 WT：协作图上的工作时长

依据：用户 2026-12-09 原话（经 Commander，任务 `~/.crew/tasks/work-time.md`）：「需要统计 agent 的工作时间，即 agent 从开始工作的时间到完成工作的时间。然后工作时间要展示到协作图上面。在工作的时候要展示时间，工作完成的时候要展示工作了多久。空闲则不展示。commander 因为子 agent 而显示的 working 状态则不统计工作时间……计算时间的底层规则就是按后端实际状态来。」DESIGN 第 37 条。同日拍板（Commander 转达）：数据来源用方案 B（Commander 定）；受阻后恢复工作接着上一段累计、不含受阻时间，直到完成（用户选）；受阻显示到受阻为止的时长 + 暂停图标，error 同完成（用户选）。4.38.6 的 Rust 测试名写成完整写法，由 `arch_tests::plan_test_names_exist_in_code` 检查；前端测试在别的分支，写短名。

#### 4.38.1 hc 给什么（实测，hc 0.1.21）

证据：`~/crew-rs-work/evidence/work-time/`（`emit2.sh` 用 OSC 7501 造状态序列、`run-exp.sh` 在隔离 `HC_SESSION` 里每 0.5 秒 `hc get` 并同时跑 `hc events`；`poll2.txt`、`events2.jsonl` 是结果；`pi-observe.txt` 是对一个在干活的真实 pi 只读轮询 60 秒）。

| 问题 | 结论 | 依据 |
|---|---|---|
| `working` 时的 `status_ms` 是不是进入 working 的时刻 | **是**。`hc schema`：「When that word last changed」。同一个 `state` 重复上报、`msg` 变化都**不**刷新它 | `poll2.txt`：working 之后 msg 换了 3 次、又不带 msg 报了一次，`status_ms` 一直是进入 working 那一刻；真实 claude-code（本会话 t2gh）连续工作 4.5 分钟、`msg` 随工具调用变化，`status_ms` 不变；真实 pi（`pi-observe.txt`）工作 7 分钟以上不变 |
| `turn` 何时加 1 | 离开 `working` 时（到 blocked、error、done、idle 都算）；进入 working 不加；不经过 working 的变化（blocked → done、done → idle）不加 | `poll2.txt`：working→blocked 0→1，blocked→working 不变，working→error 1→2，working→done 2→3，done→idle 不变 |
| blocked 之后回到 working | hc 算**新的一轮**：离开 working 时 `turn` 已加 1，回来时 `status_ms` 是回来的时刻 | 同上 |
| 结束时能不能拿到「这一段从何时开始」 | **不能**。离开 working 后 `status_ms` 变成新状态的时刻；再变一次（done → idle）连结束时刻也没了。`hc get` / `hc ls` 都不留上一段的起点 | 同上 |
| `hc ls --json` 有没有 `status_ms` | **没有**（`status` 是字符串，另有 `turn`）；`hc get` 才有 `status`（对象，含 `msg`）与 `status_ms` | `hc ls --json` 字段并集：address、agent、cwd、name、parent、state、status、turn、where |
| `hc events`（`events.subscribe`） | 先给快照（终端对象含 `status_ms`、`turn`），之后每次变化一行：`status`（`msg` 变化也发）、离开 working 时另发 `turn {state, turn}`；事件**不带时间戳**；每 15 秒 `heartbeat`；跟不上时 `missed` + 新快照 | `events2.jsonl` 与 `hc schema` 的 `events.subscribe` |

所以：**当前这一段 working 的时长 hc 现成给**（`now − status_ms`，`hc get` 每 3 秒轮询本来就在问，§4.8 `with_relations`）；**完成后的时长、受阻前已累计的时长要 crew 自己记**（4.38.2 定了受阻后接着累计）。

#### 4.38.2 规则（2026-12-09 已定）

- **只看 hc 的真实状态**：`hc get` / `hc events` 的 `status.state`、`status_ms`、`turn`。界面上「下级在工作所以上级显示等待中」（`web/src/shell/instStatus.ts::statusIconWithReports`、协作图的 `FlowNode.waiting` 与 `lit` 路径）是显示层的推导，**不计时**：Commander 自己是 idle、下级在 working 时，Commander 节点不显示时长。
- **一次工作**：从状态由非受阻（idle、done、error、刚启动）进入 `working` 开始，到第一次进入 done、idle、error 或程序退出为止。中间的 `blocked` 是**暂停**：受阻的时间不算，恢复 `working` 后接着累计（用户选定）。时长 = 这次工作里每一段 `working` 的长度之和；一段 = hc 的一轮（进入 working 到离开，离开时 `turn` 加 1，4.38.1）。
  - `blocked` 直接变 done / idle / error（不经过 working）：这次工作就此结束，时长是受阻前累计的。
  - error 之后再 working 是新的一次（error 同完成）。
  - 不是从 working 进入的 `blocked`（done / idle / error 之后、或刚启动时先弹确认框）不属于任何一次工作：不显示；之后的 working 是新的一次，从 0 算（2026-12-09 架构评审 P1-1：真实 hc 复现过把上一次工作接着算成 4012 ms）。
- 显示（协作图节点，见 4.38.5）：
  - `working` → 这次工作已累计的时长，每秒走（`3m 12s`）。
  - `blocked` → 到受阻为止累计的时长，静止，前面加暂停图标（lucide `Pause`）。
  - 完成（hc `done`；#408 合并后是 `shownStatus` 的「完成」，即 `turn > seen_turn` 的 idle / done）与 `error` → 这次工作一共多久，静止。
  - 空闲（hc `idle`；#408 合并后是看过之后的「空闲」）→ 不显示。
  - 程序退出（终端 finished、`status` 为 `null`）→ 不显示。
- **serve 没看全这次工作时不显示**（宁可不显示，也不显示错的）。hc 不留历史（4.38.1），serve 只知道自己在跑期间看到的变化，所以：
  - serve 从这次工作的起点就看着（看到它从非受阻状态进入 working；或快照里它正在 working 且 `turn = 0`，即从没离开过 working，前面不可能有被打断的段）→ 显示。
  - 否则（serve 启动、重连、`missed` 时它已在 working 且 `turn > 0`，或已在 blocked）→ 这一次工作**从头到尾都不显示**，包括后面恢复的 working 和最后的完成：之前可能还有 serve 没看到的段，现算的时长只会少算。等它这次工作结束、下一次开始，就又能显示。
  - 已结束（done / idle / error）的那次工作 serve 没看到结尾 → 不显示。
  - 所以打开 app（或 serve 重启）那一刻正在干活的 agent，除非 `turn = 0`，这次工作都不显示时长；这是「接着算」的代价（只按 hc 一轮计时时，工作中的时长任何时候都能从 `status_ms` 算出来）。

#### 4.38.3 数据来源：方案对比（选定 B）

| | 做法 | 完成时长准不准 | 代价 | 风险 |
|---|---|---|---|---|
| A：借现有轮询 | 不加线程。serve 每次处理 `/api/instances` 或 `/api/flow/graph` 时把 `hc get` 的 `(state, status_ms, turn)` 喂给内存里的计时表 | 只在页面一直在轮询时准：协作图页面不可见就停（`useVisiblePoll`），最小化时 WebKit 节流定时器；两次轮询之间连变两次（working→blocked→working）就漏掉一段 | 最小 | 显示错：漏掉的段会少算 |
| **B：serve 订阅 `hc events`（选定）** | serve 起一个线程跑 `hc events`（只在 `src/hc/`），按事件到达的时刻记每个终端这次工作的累计与当前段起点（内存里的计时表，纯函数状态机）；接口照旧轮询、按地址取结果 | 只要 serve 在跑（app 开着，最小化也算）就准：每段的终点是 `turn` 事件到达的时刻，和实际只差事件传递的毫秒数 | 库约 300 行（状态机 + 读流线程）+ serve 约 30 行；每个 serve 多一个长连的 `hc events` 子进程 | 流断开、core 重启：照 §4.27 带期限重连，断开期间的那次工作按 4.38.2 不显示 |
| C：B + 写进 hc label | 在 B 的基础上，每段开始、结束时给终端写 `crew.work=…` | 多覆盖「app 关掉再打开」 | 每段两次 `hc label`；多个 serve 同时写；`labels` 事件自激要过滤；label 会出现在别的客户端里 | 写 hc 状态的东西多一个 |

B 内存不落盘。B 也是 §4.35.11「在岗实例以后改为推送」需要的那条 hc 订阅，将来去掉 3 秒轮询时可以复用。C 以后需要再加，不改接口。

#### 4.38.4 后端

- **`src/hc/work.rs`（新，纯函数）**：`WorkClock`，按地址记 `Entry { turn, last_state, known, worked_ms, since_ms: Option }`（`worked_ms` 是这次工作里已结束各段之和，`since_ms` 是正在进行那一段的起点，不在 working 时为 `None`；`known = false` 表示这次工作 serve 没看全）。时间一律由调用方传入（事件到达时刻），状态机自己不读钟。输入：
  - 快照（启动、重连、`missed` 之后）：记下快照的 `seq`，之后 `seq` 不大于它的事件丢掉（hc `SubscribeResult.seq` 的规则）。已有记录且 `turn` 相同（同一个 `turn` 里没离开过 working）→ 保留，快照的状态按一次状态变化补上（时刻用快照的 `status_ms`）；否则重建：`working` 且 `turn = 0` → `{known, worked 0, since: status_ms}`；`working` 且 `turn > 0`、或 `blocked` → `{known: false}`；其他 → 删。快照里没有的地址删。
  - `status` 事件 `state = working`：已在 working（`msg` 变化、重复上报）→ 不变；上一个状态是 `blocked` 且这次工作在暂停 → 接着算（`since = 到达时刻`，`known` 不变）；上一个状态是 `blocked` 但没有在暂停的工作 → 新的一次；其他 → 新的一次（`{known, worked 0, since: 到达时刻}`）。
  - `status` 事件离开 working（到 blocked、done、idle、error）：**段在这里结束**，`worked += 到达时刻 − since`、`since = None`；到 blocked 是暂停，其余是这次工作结束（记录留着，给「完成」显示总时长）。
  - `status` 事件从非 working 进入 `blocked`：不属于任何工作，删掉记录（见 4.38.2）。`blocked` 直接到 done / idle / error：这次工作结束，`worked` 不变。
  - `turn` 事件 `{state, turn}`（离开 working 时 hc 在 `status` 之后发）：按带的 `state` 补一次状态变化（`status` 已经到过时什么都不做，只在 `status` 丢了时结束这一段）；跳号说明中间漏了事件，这次工作记成不知道。
  - `missed`（跟不上的订阅者，hc 随后发新快照）：所有记录记成不知道，新快照到了再对账；这几次工作不显示。
  - `finished`、`removed`、`lost`、`restarted` → 删这个地址。
  - 查询 `work(address, state, turn, status_ms)`（三者来自同一轮的 `hc get`）：有记录、`known`、记录的 `turn` 等于 hc 的 `turn`，且状态对得上（hc 是 working ⇔ 记录在跑）→ `{worked_ms, since_ms}`，在跑时 `since_ms` 用 hc 的 `status_ms`（与事件到达时刻只差毫秒，统一用 hc 的值）；其余 `null`。hc get 比事件流快一步（这一轮已经看到新 `turn`、事件还没读到）时这一轮给 `null`，下一轮（≤ 3 秒）就对上。
- **`src/hc/work_events.rs` 读流线程**（`hc::follow_work`）：`hc events --json`（不加 `--label`：Commander 所在的根终端可能没有 `crew=1`），逐行解析交给 `WorkClock`；每次连之前现取 `hc::install::located_env()`（PLAN §4.37：serve 起来时 hc 可能还没装，装进不在 PATH 上的安装目录后，下一次重连就用上；子进程 PATH 与别的 hc 调用一样前置安装目录）；45 秒没收到任何一行（heartbeat 15 秒一次）当断开，结束子进程重连，退避 1、2、4…30 秒，收到过 heartbeat（或连了 45 秒以上）才复位（给完快照就断的 hc 不会每秒被起一次）；断开、重连只在状态变化时往 stderr 写一行（不刷屏）；hc 找不到时同样按退避重试。serve 退出时子进程的 stdout 断开，hc 下一次写 heartbeat 时就退出（实测 hc 0.1.21：读端关掉后约 16 秒退出，`~/crew-rs-work/evidence/work-time/epipe.log`），不留孤儿进程。起进程放在 `src/hc/invoke.rs::spawn_events`（`arch_tests::only_allowlisted_files_spawn_processes` 的白名单不变）。
- 计时表的锁中毒时照用（状态机每一步都不会写一半），`work` 键始终在。
- **`TerminalInfo`** 加 `status`（hc get 的对象，只取 `state`）与 `status_ms`；`turn` 与 #408 共用同一个字段（谁后合并谁去重）。
- **serve**：`App` 持有 `Arc<Mutex<WorkClock>>`；第一次处理 `/api/instances` 或 `/api/flow/graph` 时启动读流线程（`std::sync::Once`；stdio 与 HTTP 一样，页面一打开就会请求）。`hc::instances::with_work` 用 `with_relations` 同一轮 `hc get` 的结果（`TerminalInfo` 的 `status`、`status_ms`、`turn`）查表，给 `terminals[]`、`tree[].parent` 盖 `work`，不另问 hc；`flow::graph` 的节点照抄。
- **接口**（只在回复里加字段，按 §4.31.3 **不升 `API_LEVEL`**）：`/api/instances` 的 `terminals[]`、`tree[].parent`，`/api/flow/graph` 的 `nodes[]` 加

  ```jsonc
  "work": {"worked_ms": 42000, "since_ms": 1796805521127}  // 工作中：总时长 = worked_ms + (现在 − since_ms)
  "work": {"worked_ms": 54000, "since_ms": null}           // 受阻 / 完成 / 出错：总时长 = worked_ms
  "work": null                                             // 没有 status、空闲以外的不知道（4.38.2），或程序已退出
  ```

  空闲时如果这次工作 serve 看全了，`work` 照样给（`since_ms: null`），显示与否由页面按「完成 / 空闲」判断（#408 的已读在页面上）。不在 `shells[]`、`others` 里加。字段名不与 #408 的 `turn`、`seen_turn` 撞。
- 不进 CLI / MCP（`crew brief` 以后要显示时复用 `work`）。

#### 4.38.5 前端

- 纯函数 `web/src/flow/workTime.ts`：
  - `toLocalWork(work, offsetMs)`：把 serve 的钟换到本机。`offsetMs = generated_ms − 收到回复时本机的 Date.now()`（`/api/flow/graph` 本来就带 `generated_ms`；Windows app 连 WSL 里的 serve 时两边钟可能差几百毫秒）。`buildFlow(graph, written, receivedMs)` 调它（`written` 是本页刚写出去的已读轮次，§4.8），`FlowNode.work` 是换算后的 `{workedMs, sinceMs}` 或 `null`（旧 serve 没有 `work` 键也是 `null`）；`useFlow` 记下收到回复的时刻。
  - `workShown(status, work, nowMs) → {kind: "live" | "paused" | "ended", ms} | null`：`status` 是节点自己的状态过了已读轮次之后的样子（`FlowNode.shown` = `seen.ts::shownStatus` 的结果，未看的完成是 `done`、看过是 `idle`，`error` 原样），不是 `lit`。`work` 为 `null` → 不显示；`working` 且有进行中的段 → `live`（`workedMs + max(0, now − sinceMs)`）；`blocked` → `paused`；`done`、`error` → `ended`；空闲、启动中 → 不显示；状态与记录对不上（working 却没有进行中的段，或反过来）→ 不显示。
  - `nodeWork(node, nowMs)`：节点上真正显示的那个——等待中（`FlowNode.waiting`：自己空闲 / 完成、下级真在 working，§4.16「改版」）一律 `null`，哪怕它自己上一次工作的时长还没看过（用户 2026-12-09：等待不计时）；其余交给 `workShown(node.shown, …)`。
  - `formatDuration(ms)`：往下取整；`< 1 分钟` → `45s`；`< 1 小时` → `3m 12s`；`< 1 天` → `1h 05m`；更长 → `2d 3h`。单位经 `t()`（中文 `3分12秒` 这类），不用 `Intl.DurationFormat`（WebKitGTK 没有）。
- 节点（`web/src/flow/view/FlowCanvas.tsx`，#296 改版的节点见 §4.16）：第二行 doing 之后、靠右放 `<span class="work" data-work="live|paused|ended">`，等宽数字（`font-variant-numeric: tabular-nums`），`live` 用工作色、`paused` 用淡色并在前面加 lucide `Pause` 图标；终端已不在的节点不显示。节点没有悬停提示（§4.14）：静止的时长接在节点的 `aria-label` 后面（`{label}, worked {time}` / `… worked {time} before it blocked`）；走秒的不念（每秒变会干扰读屏）。
- 每秒刷新：一个全局秒表（`web/src/flow/useSecond.ts`，`useSyncExternalStore`；有订阅者才起 `setInterval(1000)`，最后一个退订时清掉），只有 `live` 的那块订阅，图的布局与其余节点不随之重渲染。`prefers-reduced-motion` 不影响：数字更新不是动画，这块不加过渡。

#### 4.38.6 测试与验收

- 计时表（`src/hc/work/tests.rs`）：`hc::work::tests::working_from_a_fresh_start_counts_from_its_arrival`、`hc::work::tests::leaving_working_ends_the_segment_at_the_status_arrival`、`hc::work::tests::msg_changes_do_not_restart_the_segment`、`hc::work::tests::blocked_then_working_adds_up_without_the_blocked_time`、`hc::work::tests::blocked_straight_to_done_ends_with_the_time_before_the_block`、`hc::work::tests::error_then_working_starts_a_new_count`、`hc::work::tests::idle_or_done_then_working_starts_a_new_count`、`hc::work::tests::a_snapshot_working_at_turn_zero_is_known`、`hc::work::tests::a_snapshot_working_after_a_turn_is_unknown_until_the_next_start`、`hc::work::tests::a_snapshot_blocked_is_unknown_through_the_resumed_work`、`hc::work::tests::a_snapshot_that_matches_keeps_the_running_count`、`hc::work::tests::finished_removed_lost_or_restarted_terminals_are_forgotten`、`hc::work::tests::a_query_out_of_step_with_hc_get_gives_null`、`hc::work::tests::a_status_before_created_is_unknown`、`hc::work::tests::blocked_without_working_first_is_not_a_pause`、`hc::work::tests::a_blocked_start_then_working_is_a_new_count`、`hc::work::tests::a_turn_event_alone_ends_the_segment`、`hc::work::tests::events_at_or_below_the_snapshot_seq_are_ignored`、`hc::work::tests::a_missed_line_forgets_what_was_known`。
- `with_work`：`hc::instances::tests::work_comes_from_the_same_round_and_only_when_the_turn_matches`。
- 假 hc：`events` 子命令按 `FAKE_HC_EVENTS_FILE` 逐行输出（行 `{"sleep_ms":N}` 表示停顿），输出完每秒发一行 heartbeat（serve 退出后写不进去就退出，不留孤儿进程）；`FAKE_HC_EVENTS_EXIT=1` 时输出完就退出（测重连）；它在后台、启动时刻不确定，所以不写 `FAKE_HC_LOG`（完整调用序列的断言不受影响），每次启动的完整 argv（`events --json`）记在 `FAKE_HC_EVENTS_LOG`，测试逐行断言。集成测试：`tests/serve_work.rs::instances_carry_work_for_a_working_terminal_seen_from_its_start`、`tests/serve_work.rs::flow_nodes_carry_the_total_after_a_block_and_resume`、`tests/serve_work.rs::a_block_after_done_does_not_carry_the_old_work`、`tests/serve_work.rs::work_is_null_when_serve_joined_in_the_middle`、`tests/serve_work.rs::the_event_stream_is_reopened_after_it_ends`（假 hc 日志里 `events` 出现两次）。
- 前端（WT2）：`web/src/flow/workTime.test.ts::a working node counts up from worked plus since`、`web/src/flow/workTime.test.ts::a blocked node shows the time before the block as paused`、`web/src/flow/workTime.test.ts::a done or error node shows the total`、`web/src/flow/workTime.test.ts::an idle node shows nothing`、`web/src/flow/workTime.test.ts::a commander lit only by working reports shows no time`、`web/src/flow/workTime.test.ts::a node without work shows nothing`、`web/src/flow/workTime.test.ts::clock skew from generated_ms is corrected and never negative`、`web/src/flow/workTime.test.ts::durations are formatted by size`、`web/src/flow/workTime.test.ts::an unseen done shows its time and turns silent once seen, a starting node never counts`。
- 真实环境（verify-crew，隔离 `HC_SESSION`，不起模型：终端用 OSC 7501 脚本造状态）：截图放 `~/.crew/reports/work-time/`——工作中走秒（两张相隔 2 秒，数字不同）、受阻显示暂停时长、恢复后接着累计、完成显示总时长、空闲不显示、Commander 自己 idle 而下级 working（Commander 节点亮着但没有时长）。

#### 4.38.7 以后

- 已知限制（评审 P2-6，概率很低，这次不做）：`hc events` 断开期间如果终端 blocked → done → blocked（`turn` 不变），重连快照与记录同一个 `turn`、同为 blocked，会保留断开前的累计；但中间那次工作其实已经结束。要堵住，可以在对账时让 blocked 只在 `status_ms` 早于断开时刻时才保留。
- C（写 hc label 持久化，app 关掉再打开也能接上）见 4.38.3。
- serve 中途加入的那次工作现在完全不显示；如果用户觉得空白太多，可以改成显示「至少」（`≥ 3m 12s`，下限 = 当前段），这要用户另外同意，接口加一个 `partial: true` 即可。
- 左栏、面板标题栏也显示时长：接口已经有 `work`，只改前端。

#### 4.38.8 拆分

| # | 内容 | 谁 | 前置 | 验证 |
|---|---|---|---|---|
| WT1 | `src/hc/work.rs`、`src/hc/work_events.rs`、`TerminalInfo` 字段、`with_work`、serve 启动线程、`flow::graph` 照抄；假 hc `events`；4.38.6 的 Rust 测试 | senior-be | 本节批准 | `make test-lib M=hc::work`、`make test-file T=serve_work`、`make check` |
| WT2 | 4.38.5 的纯函数、`useSecond`、节点那一块、i18n 词条、前端测试 | senior-fe-magpie-flow（在 #296 的 `feat/flow-demo` 里做，Commander 2026-12-09 调整；可参考 senior-be 的草稿 `~/.crew/reports/work-time/frontend-draft.patch`） | 只依赖接口形状（`work`），可与 WT1 并行；字段有变由 senior-be 同时告诉 senior-fe-magpie-flow 与 Commander | `make check-web` |
| WT3 | 4.38.6 的真实环境验证：WT1 用隔离 hc + OSC 脚本验接口；截图等 WT2 合并后做 | senior-be | WT1、WT2 | 接口 JSON、截图、日志 |

估算（不是实测）：WT1 1.5 人日、WT2 1 人日、WT3 0.5 人日。**回滚**：revert 各提交；没有数据格式变化，接口只删一个回复字段，旧页面不读它。

### 4.39 KB：用户自定义快捷键（`app.toml` 的 `[keys]`）

依据：用户 2026-12-09（「调研一下能不能让用户配置热键，用户可以选自己的按键组合，然后按键组合存在 app 的 config 里面」）；ADR 0010（编号与本节号暂定，合并时按先后让号：`docs/opencode-adapter` 草稿占 0008、`docs/color-scheme` 草稿占 0009、`feat/work-time` 草稿占 §4.38）。**状态：设计已定（2026-12-09）：4.39.11 的五项由用户拍板（第 5 项编号由 Commander 定）；senior-fe 评审（ISSUES，7 条 P1）后按评审改过一轮（2026-12-09）；KB1 已实现（`feat/keys-kb1`，2026-12-09），KB2 已实现（`feat/keys-kb2`，2026-12-10），KB3 已实现（`feat/keys-kb3`，2026-12-10），KB4 未实现。** 4.39.9 里已实现的验收测试写成 `<文件>.test.ts::原句` 的完整写法（`arch_tests::plan_test_names_exist_in_code` 检查），未实现的仍是短名并标明哪一步做（同 §4.36 的做法）。

#### 4.39.1 问题与约束

- 现状：快捷键写死在 `web/src/keys/bindings.ts`（`captureCommand`、`chordStep`、`bubbleCommands` 里逐个比 `code` / `key`），宿主手势的键写死在 `keys/browser.ts`；键位文字另抄几处：§4.26 快捷键表、`shell/HelpDialog.tsx` 的 `SHORTCUTS`、各处 `<Hint keys="…">`（`SheetBar.tsx`、`PaneTitleBar.tsx`、`NavButtons.tsx`）、`NavButtons.tsx` 的 `aria-keyshortcuts="?"`、`App.tsx` 空工作区那句「press {keys} for a new shell」。`HelpDialog` 与 `Hint` 写死 `Ctrl`，macOS 上实际是 `Cmd`（帮助弹层与提示在 macOS 上显示错，现存问题）。
- 受影响的人：习惯别的键位的用户（VS Code / JetBrains / tmux）、想把 `Ctrl+1…8`、`Ctrl+K` 还给终端程序的 vim / emacs 用户。
- **`Ctrl+\` 还不回终端**：xterm 把 `Ctrl+\` 与 `Ctrl+4` 都编成字节 0x1c，serve 按 §4.23 第 8 条把它丢掉（`src/serve/term.rs` 的 `DETACH_KEY`，`src/serve/term/tests.rs` 有测试：hc 把它当「离开」键，转过去程序会收到 SIGQUIT），前端 `term/session/TermSessions.ts` 也不发。本节不改它（serve 不改）：解绑 `split_right` 后 `Ctrl+\` 什么都不做，设置页与帮助不说它「还给了终端」。要让程序收到 0x1c 是另一项改动（改 §4.23 第 8 条与 serve），不在本节。
- 不能动的约束：`keydown` / `wheel` 监听只在 `keys/`（`web/src/arch.test.ts`）；`keys/` 不 import `keymap/` 以外的目录；`app.toml` 的规则（§4.36：外壳只做格式转换、页面解释字段；坏值用默认并在设置页列出；手改即时生效）；外壳与 serve 不改、`API_LEVEL` 不升；捕获阶段认下的组合键一律吞掉、不漏给终端（`captureAction`，评审 I2）；IME 下按物理键认（§4.26，用户 2026-12-03）；不加前端依赖。

#### 4.39.2 命令表（默认键位）

`mod` = macOS 上 Cmd、其余平台 Ctrl。作用范围：

- **全局**：任何时候，弹层开着也算。
- **应用**：没有弹层。
- **格子**：没有弹层、工作区有聚焦格。
- **页面**：没有弹层、焦点不在输入框 / 编辑区 / 终端、事件没被 `preventDefault`（列表、按钮先处理过的键不抢）；冒泡阶段。
- **内容**：没有弹层、事件没被 `preventDefault`（编辑器自己处理过的不抢）；焦点在输入框里也跑；冒泡阶段。

前三种叫**捕获阶段命令**：在 window 捕获阶段拦下、吞掉，终端收不到。后两种叫**冒泡阶段命令**：不拦终端。

**与今天的行为**：KB1 的验收是今天的测试照样通过；只有下面七处是有意的变化（第 7 条是 KB1 评审补的），对应的断言在 KB1 里改、逐条写进提交说明：

1. 宿主的整页缩放拦截不再看「有没有终端在显示」（4.39.5「宿主手势」）：`keys/browser.test.ts` 第 34 行那条（`zoomActive: true` 时返回 `null`）改成返回 `"zoom"`，所在测试改名。
2. Windows / Linux 上 `Win+S` / `Super+S` 不再保存（默认表按平台去掉系统键，4.39.5「默认表」）：`keys/bindings.test.ts` 第 109 行那条改成在 macOS 处境下断言 `Cmd+S`。
3. 带 Ctrl / Alt / Cmd 的键 Shift 要完全一致（4.39.3）：`Ctrl+Shift+0`、`Ctrl+Shift+小键盘 + - 0` 不再缩放，`Ctrl+Shift+S` 不再保存（今天 `zoomAction`、`bubbleCommands` 不看 Shift；现有测试没有断言这几种）。这几个键宿主照样拦，不会整页缩放（宿主手势表比缩放命令宽）。
4. 输入法组字中（`isComposing`）缩放与保存不再触发（今天不看）。
5. `zoomAction` 删除（`browser.ts` 改查宿主手势表）：`bindings.test.ts` 里它的两条测试按原来的输入与期望改写成「缩放命令」与「宿主手势表」的匹配测试（4.39.9）。
6. 页面命令（`/`、`?`）在事件已被 `preventDefault` 时不跑（今天不看；现有测试没有断言这种）。
7. Dvorak 这类字母键位不同的布局上，物理 S 键（`code: KeyS`，打出 `o`）加 Ctrl 也会保存（字母按物理键优先，同新标签页、关标签页今天的认法；今天保存只认 `key`）。写着 S 的键（`code: Semicolon`）照样保存（第二个候选）。KB1 评审 P2-1，接受这个变化；测试 `web/src/keys/bindings.test.ts::Dvorak Ctrl+O on the physical S key saves, and the S key still does`。

| id | 说明（英文原句，`t()` 翻译） | 默认键 | 范围 |
|---|---|---|---|
| `new_shell_tab` | New tab with a shell | `mod+shift+t` | 应用 |
| `open_flow` | Open the team flow | `mod+shift+g` | 应用 |
| `toggle_sidebar` | Toggle the sidebar | `mod+shift+b`（Windows / Linux `Ctrl+Shift+B`，macOS `Cmd+Shift+B`） | 应用 |
| `toggle_rail` | Toggle the right sidebar | `ctrl+alt+b`（`Ctrl+Alt+B`） | 应用 |
| `next_tab` / `previous_tab` | Next tab / Previous tab | `ctrl+tab` / `ctrl+shift+tab`（两个平台都是 Ctrl：Cmd+Tab 归系统） | 格子 |
| `close_tab` | Close the tab | `mod+shift+w` | 格子 |
| `split_right` | Split the focused pane to the right | `mod+backslash` | 格子 |
| `split_down` | Split the focused pane downward | `mod+k mod+backslash` | 格子 |
| `focus_pane_1` … `focus_pane_8` | Focus pane {n} | `mod+1` … `mod+8` | 格子 |
| `focus_left` / `_right` / `_up` / `_down` | Focus the pane to the left / … | `mod+k mod+left` / `right` / `up` / `down` | 格子 |
| `move_pane_left` / `_right` / `_up` / `_down` | Move the focused pane left / … | `mod+alt+left` / … | 格子 |
| `zoom_in` | Zoom in (terminal font inside a terminal, the interface elsewhere) | `["mod+=", "mod+shift+=", "mod+plus", "mod+shift+plus", "mod+numpad_add"]`（`mod+shift+plus`：瑞士键盘的 `+` 是 `Shift+1`，KB1 评审 P1-1） | 全局 |
| `zoom_out` | Zoom out | `["mod+-", "mod+shift+-", "mod+numpad_subtract"]` | 全局 |
| `zoom_reset` | Reset zoom | `["mod+0", "mod+numpad0"]` | 全局 |
| `save` | Save the profile being edited | `["mod+s", "ctrl+s", "meta+s"]`，按平台去掉系统键后：macOS `Cmd+S`、`Ctrl+S`，Windows / Linux `Ctrl+S` | 内容 |
| `focus_search` | Focus the search box | `/` | 页面 |
| `help` | Show keyboard shortcuts | `?` | 页面 |

**固定行**（不可改；设置页列出、灰显、无按钮，帮助弹层照列；`[keys]` 里写这些 id 时横幅报「cannot be changed」）：

| id | 键 | 为什么固定 |
|---|---|---|
| `terminal_copy` / `terminal_paste` | 按平台，从 `clipboardAction` 推出：Linux `Ctrl+Shift+C/V`；Windows `Ctrl+C/V` 与 `Ctrl+Shift+C/V`；macOS `Cmd+C/V` 与 `Cmd+Shift+C/V` | 依赖浏览器原生 copy / paste 事件（§4.26「终端冲突的取舍」），换键就要读剪贴板权限 |
| `close_overlay` | `Esc` | 关弹层、离开搜索框、协作图退出铺满；录制框也靠它 |
| `search_submit` | 搜索框里的 `Enter` | 控件自己的键（WCAG 2.1.1，下同） |
| `move_tab` | 标签栏上 `Alt+←/→` | 控件键；同一组键也是宿主「后退」，一直拦（4.39.5） |
| `move_row` | 左栏行上 `Alt+↑/↓`（`StaffList.tsx`、`Instances.tsx`） | 控件键 |
| `submit_form` | 记忆表单里 `Ctrl+Enter` / `Cmd+Enter`（`MemoryTab.tsx`） | 控件键 |
| `open_menu` | `Shift+F10`、菜单键（`ContextMenu`） | 控件键 |
| `wheel_zoom` | `Ctrl+滚轮`（macOS 另有 `Cmd+滚轮`、触控板捏合） | 滚轮不是键 |
| `splitter_keys` | 拖动条上的方向键 / Home / End / Enter | 控件键 |

组合键前缀的超时 `CHORD_TIMEOUT_MS = 1000` 不开放。

新命令必须进命令表：`keys/` 里不许再出现按字面比较键名的代码（4.39.9 的检查）。左栏（#429）通过 `toggleAside` 切换，沿用按钮的焦点交接和 localStorage 持久化。收起时若焦点在左栏内的其他控件或宽度手柄上，先将焦点交给内容区。默认键带 Shift，给终端保留 `Ctrl+B`（Claude Code 转后台、tmux 前缀或光标左移）。验收见 `web/src/keys/bindings.test.ts::the sidebar shortcut toggles from the app and is swallowed before reaching the terminal`、`web/src/keys/bindings.test.ts::rebinding the sidebar shortcut captures the new key and releases the old one`、`web/src/shell/helpRows.test.ts::help lists the effective keys and leaves out unbound commands`、`web/src/shell/asideFocus.test.ts::sidebar search and staff row focus moves to content before collapsing`、`web/src/shell/asideFocus.test.ts::sidebar resize handle focus moves to content before collapsing`、`web/src/shell/asideFocus.test.ts::sidebar toggle focus is handed to the replacement toggle`、`web/src/shell/asideFocus.test.ts::the toggle focus follows its replacement while expanding`、`web/src/shell/asideFocus.test.ts::content focus and an unfocused state do not move focus`。

右栏的 `toggle_rail`（#327，CH3 落地）：`Ctrl+Alt+B` 登记在命令表，右栏的分发与 `Topbar.tsx`、`RightRail.tsx` 的提示、帮助弹层（`helpRows.ts`）都查表，设置页可改键。Alt 组合按 4.39.3 识别。验收见 `web/src/keys/bindings.test.ts::the configurable right-rail shortcut works with no pane and inside a terminal`。

#### 4.39.3 键的写法

- 一个键 = 修饰键 + 键名，用 `+` 连；两步组合键用一个空格隔开，最多两步。大小写不敏感，读入时规范化。
- 修饰键：`ctrl`、`alt`（macOS 的 Option）、`shift`、`meta`（别名 `cmd`、`win`、`super`）、`mod`。
- 键名（照 VS Code 的键名表）：`a`–`z`、`0`–`9`、`f1`–`f24`、`` ` `` `-` `=` `[` `]` `backslash` `;` `'` `,` `.` `/`、`plus`（`+` 是分隔符，另起名）、`left` `right` `up` `down` `pageup` `pagedown` `home` `end` `insert` `delete` `backspace` `tab` `enter` `escape` `space` `contextmenu`、`numpad0`–`numpad9` `numpad_add` `numpad_subtract` `numpad_multiply` `numpad_divide` `numpad_decimal`。反斜杠的规范写法是 `backslash`：TOML 双引号里写 `"mod+\"` 是语法错，会让整个文件按 §4.36.8 回到默认，所以设置页一律写 `backslash`、文档举例也只用它；读入时 `\`（单引号字符串里）也认。
- 另外任何一个可打印字符（`?`、`@`、`ü`）也是键名，只用于不带 `ctrl` / `alt` / `meta` 的键，并且**不能再写 `shift`**：字符本身已经含了 Shift，`shift+?`、`shift+a` 算坏值，原因写「Shift is part of the character: write ? instead」。
- **一次按键认成哪个键**：`chord.ts` 的 `strokeOf(event)` 返回**有顺序的候选**，最多两个，分发与设置页都用它：
  1. 带 `ctrl` / `alt` / `meta`：一个候选按物理键认（`event.code` → 美式键位的键名），一个按 `event.key` 认（合成事件 `code` 为空、德语键盘上单独的 `+` 键、AZERTY 这类布局）。**顺序分两层**（KB1 评审 P1-1，Commander 2026-12-10 批准）：`code` 是字母、数字或命名键时按物理键的在前（AZERTY、Dvorak 的字母，输入法）；`code` 是美式**符号键**（`` ` `` `-` `=` `[` `]` `backslash` `;` `'` `,` `.` `/`）而 `key` 是另一个可打印字符时，按 `key` 的在前——符号在各布局上位置不同，用户按的是字符：北欧键盘的 `+` 在美式 `-` 的位置（`code: Minus`、`key: +`），按物理键认会把「Ctrl 加 +」当成缩小。`pick` 第一个候选没命中会试第二个，所以德语 `Ctrl+#`（`code: Backslash`）仍认成 `ctrl+backslash`。两个相同只留一个；`key` 是 `"Process"`（Windows 开着输入法，keyCode 229）只留按 `code` 的；`code` 为空只留按 `key` 的。Shift 要完全一致。
  2. 不带这三个修饰键：可打印字符按 `event.key` 认、**不看 Shift**（`?` 在德语键盘上是 `Shift+ß`，照样认）；命名键（`f1`、方向键、`space`、`pageup`…）按名字认、**Shift 要完全一致**（`f10` 不认 `Shift+F10`，后者是固定行）。`key` 是 `"Process"` 时按 `code` 认；这时按着 Shift 的可打印键没有候选（不知道实际打出的是哪个字符，`Shift+/` 可能是 `?`；KB1 评审 P2-2）。
  3. `event.isComposing` 为真时没有候选（输入法正在组字）。
  4. 小键盘关着 NumLock 时 `code` 是 `Numpad4`、`key` 是 `ArrowLeft`：候选是 `[numpad4, left]`，方向键命令由第二个候选认到；小键盘数字不算 `1`–`8`（今天的规则）。

  `pick` 对候选逐个问：第一个候选此刻有范围成立的命令（或范围成立的两步键前缀）就用它；一条也没有，才试第二个。例：AZERTY 上按 `Ctrl+Shift+` 写着 W 的那个键（`code` 是 `KeyZ`、`key` 是 `w`），候选是 `[mod+shift+z, mod+shift+w]`：没有命令绑 `mod+shift+z` 时跑 `close_tab`；有命令绑了 `mod+shift+z` 就跑那条（物理键优先，同今天）。
- **两步组合键**：第一步按下后等 1 秒；第二步按下时，带着第一步的修饰键或不带都算，其余修饰键要一致（用户 2026-12-03：按完 `Ctrl+K` 先松开 Ctrl 再按方向键）；只有修饰键的 keydown 不结束等待；Esc 取消并吞掉；不是续键就作废、第二个键照常走，已吞掉的前缀不补发。前缀只在至少一条以它开头的组合键的范围成立时才开始等（今天 `Ctrl+K` 只在有聚焦格时等）。只有捕获阶段命令能用两步键（4.39.5）。
- **规范形**（比较用）：按平台解出 `mod` 后，第二步里与第一步相同的修饰键去掉。`mod+k mod+left` 与 `mod+k left` 在 Windows 上规范形都是 `ctrl+k left`：按下去是同一串键，所以算同一个键——共用判断、`pick`、设置页的比较、「与默认相同」都用规范形；文件里存、界面上显示照用户写的。
- **显示**：`mod` 按平台换成 `Cmd` / `Ctrl`；macOS 写 `Cmd`、`Ctrl`、`Option`、`Shift`，Windows 写 `Ctrl`、`Alt`、`Shift`、`Win`，Linux 写 `Ctrl`、`Alt`、`Shift`、`Super`；方向键写 `←→↑↓`，`backslash` 写 `\`，键名首字母大写（`Ctrl+Shift+T`、`Cmd+K Cmd+\`）。键位不翻译。`aria-keyshortcuts` 另有一份 ARIA 写法（`Control+Shift+T`、`Meta+Backslash`）；两步键不写（ARIA 里空格分隔的是几种可选按法，没有「先按这个再按那个」的写法，写成 `Meta+K Meta+Backslash` 读屏会念成两个各自能用的键；KB1 实现时定）。非美式键盘上带修饰键的键按美式键位显示（4.39.7）。

#### 4.39.4 `app.toml` 里的格式

```toml
[keys]
new_shell_tab = "mod+t"                     # 换成 Ctrl+T（Cmd+T）；Ctrl+T 从此不再发给终端
close_tab = ["mod+shift+w", "mod+alt+w"]    # 两个键都行
focus_pane_8 = []                           # 解绑：Ctrl+8 回到终端里的程序
split_right = "mod+alt+backslash"
split_down = "mod+k mod+-"
help = "f1"
```

- 表名 `keys`，键是命令 id（`snake_case`，与 `app.toml` 现有键同风格；不用 VS Code 那种带点的 id：TOML 里不加引号的 `workspace.newTab` 会被读成嵌套表）。
- 值：一个字符串，或字符串数组（≤ 8 个）。**写了就整体取代**这条命令的默认键（照 Obsidian：一条命令可以有多个键）；`[]` = 解绑；没写 = 默认。同一条命令里规范形相同的键只留第一个（默认与 `[keys]` 一样：`["mod+t", "ctrl+t"]` 在 macOS 上是两个键，在 Windows / Linux 上是一个，不算写错）。不另设 VS Code 的「`-command` 删除规则」：每条命令一行，删默认就写 `[]`。
- 只存改过的命令；设置页「恢复默认」发 `remove`（§4.36.2 写入规则里预留的那一步）。
- **设置页录到的键怎么写**：
  - macOS 上 Cmd 写 `mod`、Ctrl 写 `ctrl`；其余平台上 Ctrl 写 `mod`，但换成 `cmd` 后落在 macOS 系统名单上的写 `ctrl`（Windows 上录 `Ctrl+Tab` 写 `ctrl+tab`，否则同步到 Mac 成了被拒的 `cmd+tab`）；Alt、Shift、Win 照录；反斜杠写 `backslash`。
  - 录完后这条命令的键（本平台规范形，不计顺序）与它的默认完全相同，就发 `remove`、不写入：不然这条命令的键会从「默认键」变成「用户写的键」，共用时谁跑会悄悄变（4.39.5 第 3 条）。
- 不分平台：`app.toml` 本来就跟着运行 app 的那台机器（DESIGN 第 35 条），`mod` 又让同一份文件在 macOS 与 Windows / Linux 上都能用。不设 `[keys.mac]` 这类平台表（需要时再加：读法向后兼容）。
- 外壳不改：`["keys", "<id>"]` 两段路径、id ≤ 64 字符、字符串数组都在 §4.36.5 的结构校验之内。2026-12-09 用一个只 `#[path]` 引入 `desktop/src/appfile.rs` 的临时 crate 实测：写 `close_tab = ["mod+shift+w", "mod+alt+w"]`、`split_right = 'mod+\'`（单引号）、`focus_pane_8 = []`，转回 JSON 一致，同值重写不改字节。KB2 把这条补成外壳单测（只加测试，不改外壳代码）。

#### 4.39.5 校验、冲突与终端

**默认表**：`commands.ts` 里写的默认键先按平台过一遍下面的校验，落在本平台「系统先拿走」名单（拒绝、警告两级都算）上的键，从这个平台的默认里去掉（`defaultsFor(platform)`）；同一条命令里规范形相同的键只留第一个（`save` 的 `mod+s` 与 `ctrl+s` 在 Windows / Linux 上是同一个键，macOS 上 `meta+s` 就是 `mod+s`）。去掉以后还剩坏值、系统键警告或共用键，就是命令表写错，测试拦（4.39.9）。目前去掉的只有 `save` 的几个：macOS 剩 `mod+s`、`ctrl+s`，Windows / Linux 剩 `mod+s`。终端警告不算错：默认的 `mod+k` 前缀会吞掉 `Ctrl+K`，设置页照样显示警告，告诉用户解绑就能还给程序。

**坏值**（与 §4.36.8 一致：这条命令用默认键，设置页横幅逐条列出键、文件里的值、用了什么）：

- 值不是字符串 / 字符串数组、超过 8 个、写法解析不了、超过两步；
- 永远不能绑的键：只有修饰键；不带 `ctrl` / `alt` / `meta` 的 `escape`、`tab`、`enter`（Esc 关弹层、Tab 走焦点出终端（WCAG 2.1.2）、Enter 确认；录制框也靠这三个键）；可打印字符前写 `shift`（4.39.3）；
- **第一步要带修饰键**：捕获阶段命令与「内容」命令，第一步必须带 `ctrl`、`alt` 或 `meta`，或者是 `f1`–`f24`。捕获阶段：否则终端和输入框里打不了这个字。内容：它在输入框和编辑器里也跑，`save = "s"` 会让每个输入框都打不出 `s`；
- **页面命令**不带修饰键时，只能是可打印字符或 `f1`–`f24`：不带修饰键的方向键、`space`、`pageup` / `pagedown`、`home` / `end`、`backspace`、`delete`、`insert`、`contextmenu` 是列表、按钮、滚动自己的键；
- **两步键只给捕获阶段命令**：前缀必须在捕获阶段吞掉才不漏给终端和输入框，而冒泡阶段命令要到冒泡阶段（看 `defaultPrevented`）才知道自己能不能跑，前缀吞不吞在那之前就得定；
- **系统先拿走、页面收不到的键（拒绝）**：只收有出处的。macOS 上 Tauri 默认菜单（外壳没关 `enable_macos_default_menu`；tauri 2.12.7 `menu/menu.rs` 的 `Menu::default` 与 muda 0.20.0 `items/predefined.rs` 的加速键）的 `cmd+q`、`cmd+w`、`cmd+h`、`cmd+alt+h`、`cmd+m`、`ctrl+cmd+f`、`cmd+z`、`cmd+shift+z`、`cmd+x`、`cmd+a`，与系统的 `cmd+tab`、`cmd+space`；Windows 上 `alt+tab`、`alt+f4`、`ctrl+alt+delete`。都没在真机上测过（KB4 实测，测出能收到的从名单里删）；
- **与固定行撞键**：本平台的 `clipboardChords(platform)`（从 `clipboardAction` 推出，见 4.39.2 固定行）、`alt+left` / `alt+right`、`alt+up` / `alt+down`、`ctrl+enter` / `meta+enter`、`shift+f10`、`contextmenu`（这几个是在元素上处理的，捕获阶段命令先拿到就把它们吞了）。

**忽略**（横幅列为「此版本忽略」）：`[keys]` 里不认识的 id（多半拼错或新版本的命令）、固定行的 id（原因写「cannot be changed」）。`keys` 不是表（`keys = 3`）算一条坏值，全部用默认。

**系统可能拿走（警告，不拒绝）**：没有出处、只凭经验的先只警告，录制框与列表行显示「the system may take this key」：Windows 上一切 `meta+…`（Win 键组合多数归 Explorer）与 `alt+space`（窗口菜单）；Linux 上一切 `meta+…`（GNOME / KDE 常占 Super）。KB4 实测后，确实收不到的升为拒绝，能收到的删掉。

**共用键：允许并存**（用户 2026-12-09，照 VS Code / Obsidian）。同一个键序列（按规范形比，4.39.3）可以绑给几条命令，文件里、设置页里都不拒绝，也不替用户改别的命令。按下时**最多跑一条**。`strokeOf` 给出的候选逐个看（4.39.3）；对一个候选按下面的顺序选（纯函数 `keymap/resolve.ts` 的 `pick`，分发与设置页共用这一个）：

1. 只看此刻范围成立的命令（4.39.2 的五种范围）；不成立的当作不存在。所以范围不同的两条可以各管一段：`close_tab`（格子）与 `new_shell_tab`（应用）都绑 `mod+shift+t` 时，有聚焦格就关标签页，工作区空着就开新标签页。
2. 捕获阶段的命令先于冒泡阶段的：捕获阶段认下就吞掉，冒泡阶段收不到。
3. 同一阶段里，用户在 `[keys]` 里写的键先于默认键（照 VS Code：用户规则排在默认规则之后，后面的赢）。
4. 还分不出时，命令表里排前面的赢。不按文件里的先后：外壳把 TOML 转成 JSON 时键按字母排，先后已经丢了（2026-12-09 实测，4.39.4）。

单步键与以它开头的两步键（例：用户把 `mod+k` 绑给 `close_tab`，而 `split_down` 默认是 `mod+k mod+backslash`；两步键只属于捕获阶段命令，所以这里只在捕获阶段内比）按同一个顺序比：此刻范围成立的候选里排第一的是单步键，就立即执行、不等第二步（这一刻那几条两步键按不出来）；排第一的是两步键，就开始等，等到续键跑那条两步键，超时或按了别的键什么都不跑（已吞掉的前缀不补发，同今天）。不做 Zed 那种「超时后跑单步键」：多一个 1 秒延迟，按下去会发生什么也更难看出。

共用不是错误，不进横幅。设置页把它标出来（4.39.7）：共用键的 `<kbd>` 带冲突图标，悬停说明按上面的顺序算出的结果——这条总被遮住、只在某种处境下被遮住（「有聚焦格时跑 Close the tab」）、还是它遮住了别的。`describeShare` 返回结构（共用的命令 id、各自在什么范围下跑、被谁遮住），句子由设置页用 `t()` 拼：`keymap/` 不 import i18n。

**终端**（警告，不禁止；照 herdr-app `keys.json` 的说明）：把键绑给捕获阶段命令时，录制框与列表行显示一行警告，说明终端里的程序从此收不到它：

- `ctrl+` 字母与 `ctrl+[` `]` `space`：控制字符，点名常用的 `ctrl+c`（中断）、`ctrl+d`（EOF）、`ctrl+z`（挂起）、`ctrl+r`（反向搜索）、`ctrl+w`（删词）、`ctrl+u`、`ctrl+k`、`ctrl+l`、`ctrl+a`、`ctrl+e`、`ctrl+[`（Esc）；
- `alt+` 字母 / 数字：readline 的 Meta 键；macOS 上 Option+字母还是打字符（`Option+2` = `™`）；
- Windows 上 `ctrl+alt+` 可打印键：AltGr（德语键盘 `AltGr+Q` = `@`）；
- 不带修饰键的 `f1`–`f12`：htop、mc 等全屏程序用 F1–F10。

`ctrl+backslash`、`ctrl+4` 不警告：它们编成 0x1c，crew 本来就不发（4.39.1）。警告只在设置页显示，不进横幅（不是错误）。要把一个默认键还给终端，就解绑那条命令（`[]`）。不做 VS Code 的 `commandsToSkipShell` / Zed 的 `SendKeystroke` 那种「只在终端里透传」：要按焦点区分时再加，表的读法向后兼容。

**命令跑了以后 `preventDefault`**：默认键沿用今天的 `prevents()`（`help` 的 `?` 不拦）；用户写的键，命令跑了一律 `preventDefault`（`help = "ctrl+p"` 时不能顺带让 WebView2 弹打印框）。捕获阶段命令本来就吞。

**宿主手势：拦截不看键表**。刷新、后退、Backspace 后退、整页缩放、查找条这几类宿主行为，键写成 `keymap/commands.ts` 里一张固定的 `HOST_GESTURES` 表（不是命令：不进设置页与帮助，`[keys]` 改不了），与今天 `browserGesture` 认的组合逐个对应：`reload`（`f5` 带任何修饰键、`mod+r`、`mod+shift+r`）、`history`（`alt+left`、`alt+right`，同今天也认另外按着别的修饰键的，如 `Ctrl+Alt+←`）、`zoom`（三条缩放命令的默认键，加 `mod+shift+0`、`mod+shift+numpad_add`、`mod+shift+numpad_subtract`、`mod+shift+numpad0`）、`backspace`（`backspace`、`shift+backspace`）、`find`（`mod+f`、`mod+g`、`mod+shift+g`、`f3`、`shift+f3`，不认另外的修饰键；crew-rs#439）。`browser.ts` 用同一个 `strokeOf` 查这张表（按不在组字认键：组字中命令不跑，宿主手势照拦），处境判断（可编辑区里的 `Alt+←/→`、输入区里的 Backspace 放行）照旧，不再 import `zoomAction`。缩放一类**一直** `prevent`，不看 `zoomActive`：缩放命令接走时 `captureOutcome` 已经先返回 `swallow`、不会重复；用户把 `zoom_in` 改成别的键或解绑以后，终端里按 `Ctrl+=` 既不缩放字号，也不会让 WebView 整页缩放。用户把 `F5` 或 `Ctrl+R` 绑给捕获阶段的命令时命令先接走（吞掉），宿主照样不刷新；绑给冒泡阶段的命令（`focus_search`、`help`、`save`）时捕获阶段只 `preventDefault` 并记进 `hostOnly`，冒泡阶段按 `bubbleView` 看作没人处理过，命令照跑（crew-rs#439 评审 P0-1）。WebView2 的浏览器加速键（`Ctrl+F`、`Ctrl+P`、`Ctrl+R`、`F5`、`Ctrl+±`、`Ctrl+Shift+C`、`F12`）在页面 `preventDefault` 时不执行（今天的刷新拦截已这样用；`Ctrl+P` / `Ctrl+F` 没测，KB4）。普通浏览器标签页（`make web-mock`）里 `Ctrl+W` / `Ctrl+T` / `Ctrl+N` 页面拦不住，只影响开发调试，不处理。

#### 4.39.6 模块边界与依赖方向

```mermaid
flowchart LR
  store[prefs/store.ts] -->|keys 原始表| app[App.tsx]
  app -->|resolveKeymap| keymap[keymap/]
  app -->|Keymap| keys[keys/useKeyDispatch]
  keys --> keymap
  app -->|KeymapProvider| ui[HelpDialog、Hint 调用方、设置页]
  ui --> keymap
  ui -->|edit ops| store
```

| 模块 | 职责 | 依赖 |
|---|---|---|
| `web/src/keymap/`（新） | `commands.ts`（命令表：id、英文说明、默认键、范围；固定行；`HOST_GESTURES`；`defaultsFor(platform)`）；`chord.ts`（解析、规范化与两步键规范形、显示、ARIA 写法、`strokeOf(event)` → 有序候选）；`resolve.ts`（`resolveKeymap(raw, platform, reserved)` → 有效键表、问题（`KeyProblem`）、警告（`warningsOf`）；`pick`（一组候选此刻跑哪条，4.39.5）；`describeShare(keymap, binding)`（返回结构：这条在它范围成立的处境里总跑 / 有时跑 / 总被遮住，与每个共用者在哪些处境下谁遮住谁；处境是范围能分出的五种：开着弹层、有 / 没有聚焦格 × 焦点在 / 不在输入处，与分发同一套 `pick`））；`recording.ts`（录制的接收者：设置页登记、`keys/` 读）；`KeymapProvider.tsx`（React context 装 `resolveKeymap` 的整个结果；`useKeymap`、`useKeyLabel`，设置页横幅用 `useResolvedKeymap` 取问题）。命令说明存英文原句 `string`，调用方 `t(说明, { n })`（词典按原句查，不要求字面量写在 `t()` 里） | 只有自己（和 React 包）；不 import `i18n/` |
| `web/src/keys/` | 监听不变；`bindings.ts` 的 `captureCommand` / `chordStep` / `bubbleCommands` 改成按 `Keymap` 查表、`prevents` 按 4.39.5 看键的来源，范围判断照旧用 `KeyContext`；`browser.ts` 查 `HOST_GESTURES`；录制：接收者已登记**且录制框有焦点**时，除不带修饰键的 Esc / Tab / Enter 外的键交给接收者、吞掉、不跑命令，那三个键照常走给对话框（取消、走焦点、保存） | `keymap/` |
| `web/src/prefs/store.ts` | 多一个 `edit(ops)`（同 `change` 的排队与按路径合并）和 `keys()`（也在 `state().keys`；`prefs/useAppConfig.ts` 的 `useAppKeys` 只在它的引用变了时重渲染）：最后一份 `error === null` 的视图里的 `doc.keys`（与 `good` 同时记下），再套上排队中的改动；文件读不出时它不变，内容没变时引用不变。不解释 `[keys]` | 不变 |
| `App.tsx` | `useMemo` 按 `store.keys()` 的引用与平台算 `resolveKeymap(…, clipboardChords(platform))`，交给 `useKeyDispatch` 与 `KeymapProvider`；空工作区那句提示改成查表，`new_shell_tab` 解绑时换成不带键的「Select a terminal on the left.」 | — |
| `term/clipboardKeys.ts` | 加 `clipboardChords(platform)`：把 `c` / `v` 与各种修饰键组合逐个喂给 `clipboardAction`（`hasSelection` 取真），不是 `send` 的就是占用；`helpKeys` 不变（只管显示） | 不变 |
| `term/session/TermSessions.ts` | 不改：0x1c 不发，与 serve 一致（4.39.1） | 不变 |
| `shell/HelpDialog.tsx` | 行从命令表与 `Keymap` 生成，删掉 `SHORTCUTS`；`focus_pane_1…8`、`focus_left…down`、`move_pane_*` 三组在有效键仍符合原来的规律（每条只有一个键，且只差最后一个键名）时合成一行（今天的写法），否则逐条列；解绑的命令不列；底部加「Customize…」跳 `#settings/keys` | `keymap/` |
| `pages/SettingsPage.tsx` | 新一节「Keyboard shortcuts」（`#settings/keys`）；横幅多列 `Keymap` 的问题 | `keymap/`、`prefs/` |
| `<Hint keys>` 与 `aria-keyshortcuts` 调用方（`SheetBar`、`PaneTitleBar`、`NavButtons`） | 改成 `useKeyLabel("new_shell_tab")`（解绑时不显示 `<kbd>`、不写 `aria-keyshortcuts`），ARIA 写法同源 | `keymap/` |
| 说明文字里的键位（KB1 评审 P2-6，KB2 改） | 设置页「界面」一节与终端设置底部的缩放说明从键表取三条缩放命令的第一个键（`term/TermSettingsSection.tsx` 由设置页传 `zoomKeys`，`term/` 不 import `keymap/`），有一条解绑就不提键；记忆表单的占位文字按平台写 `submit_form` 的主修饰键（`builtInLabel("mod+enter", platform)`） | `keymap/` |

- 依赖规则表（§4.26）在 KB1 改两行，不动例外表：`keys/` 由「只有自己」改为「`keymap/`、自己」；`workspace/view/` 加 `keymap/`（`SheetBar`、`PaneTitleBar` 的提示）；新增一行 `keymap/`：只有自己。`arch.test.ts` 的 `RULES` 与 `TRANSITIVE` 同步。其余目录默认就能 import `keymap/`（`DEFAULT_RULE` 不禁它）。`prefs/` 不 import `keymap/`：`[keys]` 的含义只在 `keymap/`。
- 抽象挡住的变化：`keymap/commands.ts` 挡住「哪个键做什么」（分发、宿主拦截、帮助、提示、设置页都查它）；`Keymap` 挡住「键从哪来」（默认、`app.toml`）。`keys/` 只剩「事件 + 处境 → 查表」。
- 合并掉的旧规则：§4.26 的快捷键表、`HelpDialog` 的 `SHORTCUTS`、各处写死的 `keys="Ctrl+…"` 与 `aria-keyshortcuts` 合成命令表一份；§4.26 那张表改成指向本节的一句话（KB1）。

#### 4.39.7 设置页

```text
▸ Keyboard shortcuts  2 commands changed · 1 shared key   [ Search commands or keys…     ]
```

展开后（`▾`）：

```text
▾ Keyboard shortcuts  2 commands changed · 1 shared key   [ Search commands or keys…     ]
( ) Changed only  ( ) Shared keys only                                [ Reset all to default ]
────────────────────────────────────────────────────────────────────────────────────
New tab with a shell              Ctrl+Shift+T ⇆                     [+]       Anywhere
Close the tab              ⟲      Ctrl+Alt+W ×  Ctrl+Shift+T ⇆ ×     [+]       A pane is focused
Focus pane 3               ⚠      Ctrl+3 ×                           [+]       A pane is focused
Split the focused pane downward   Ctrl+K Ctrl+\ ×                    [+]       A pane is focused
Copy in the terminal       Fixed  Ctrl+Shift+C                                 The terminal
```

- 折叠（#437，用户 2026-12-10「快捷键设置不要全量展示，改成可折叠区域，默认折起来」）：整节默认折起，标题行是折叠按钮（箭头、标题、概要）和一直可见的搜索框；开关、「Reset all to default」、说明与列表都在折叠区里，折起时不画。概要是 `keySettings.ts::keysSummary`：改过几条命令、几个键被共用（同一个键只算一次），都没有时写「All default」。搜索框有字时展开（`openAfterSearch`，清空不替用户收起）；`#settings/keys` 直达与帮助弹层的「Customize…」都展开并把焦点放到折叠按钮 `#keys-toggle`。开没开只记在这次会话（`keysSectionOpen`，模块里的小存储，不写 `app.toml`），重载回到折起。部件：Radix 没引入 Collapsible，照 `changes/DiffView.tsx` 的写法用标题里的 `<button aria-expanded aria-controls>`，另挂 `data-state` 给 `app.css`（箭头旋转，减少动态时即时）；不新增依赖（Commander 2026-12-10 同意）。验收：`web/src/pages/keySettings.test.ts::the shortcuts section starts folded, opens for a search and sums changed and shared keys`、`web/src/pages/settingsPage.test.ts::the shortcuts section is a disclosure that opens from #settings/keys and from Customize`。
- 实现（KB3）：范围不另占一列，改成分组标题（命令表里第一次出现的顺序：应用、格子、全局、内容、页面，最后是固定行）；行尾 `⋯` 打开应用自己的 `widgets/ContextMenu`（不是下面写的 `DropdownMenu`：`@radix-ui/react-dropdown-menu` 会把 `react-remove-scroll-bar` 打进包，那个包没有 LICENSE 文件，`make web` 的许可证清单拒绝构建；2026-12-10 KB3 实测）；工具行另有「Reset all to default」（确认后对每条写过的命令发 `remove`，不认识的 id 与固定行的条目不动）；帮助弹层底部「Customize…」开这一节。行、搜索、句子、录制状态与录制框的检查（`checkRecorded`：拒绝原因含「已有这个键」「已有 8 个键」，共用说明，警告）是 `pages/keySettings.ts` 的纯函数，画面在 `pages/KeysSection.tsx`。
- 横幅顺序（KB2 评审 P2-6）：字段与 `[keys]` 的问题合在一起，先列全部坏值（`[keys]` 的在前、字段的在后），再列全部忽略的；`[keys]` 坏值的原因逐条一行「写的键：原因」，原因是 `keymap/` 给的英文模板（`Reason`：`text` + `values`），查词典，与录制框同一组句子（P2-2）。
- 草图里 `⇆` 是共用键的图标：悬停「Close the tab」那一格显示「Also bound to New tab with a shell. This one runs while a pane is focused; New tab with a shell runs otherwise.」
- 一行一条命令：说明、键（每个 `<kbd>` 带 ×）、`+`（录一个新键）、范围；改过的行有「恢复默认」（⟲）；共用键的 `<kbd>` 带冲突图标、有终端或系统键警告的行带警告图标，悬停用 `Hint` 说明（共用键写清和谁共用、什么处境下跑哪条，4.39.5）。固定行灰显、无按钮。
- 搜索框同时搜说明（当前语言与英文原句）、id 与键的显示文字（输 `ctrl+shift` 列出用到它的命令）；两个 `Switch`：「只看改过的」「只看共用键」。
- 录制：`+` 打开 `Modal`（原生 `<dialog>`，此时应用快捷键本来就停用）。录制框有焦点时才收键（Tab 到「保存」按钮后按空格是点按钮，不录）；按下的键实时显示；最多两步，第三下从头录；按住不放的自动重复（`event.repeat`）不算新的一步；不带修饰键的 `Enter` 保存、`Esc` 取消、`Tab` 走焦点（这三个键不录、不吞，4.39.6）；录到坏键直接说明原因、保存按钮不可点；录到已被占用的键时列出共用它的命令、按 4.39.5 说明谁会跑，保存照常可点（只写这一条命令）；有终端或系统键警告时显示一行。写入规则见 4.39.4（`mod` 与 `ctrl`、与默认相同发 `remove`）。系统拿走的键（`Cmd+Q`、`Alt+Tab`）根本收不到，按了没反应——录制框写一句「Some keys never reach crew: the system takes them」。
- 非美式键盘：带 Ctrl / Alt / Cmd 的键按物理位置认，所以按美式键位显示与保存（AZERTY 上按写着 A 的键录到 `Ctrl+Q`），录制框写一句「Keys with Ctrl, Alt or Cmd are shown as on a US keyboard」。按当前布局显示（`navigator.keyboard.getLayoutMap()`）首版不做：只有 Chromium / WebView2 有这个接口，macOS 与 Linux 外壳用的 WebKit 没有，要维护两套显示。
- 交互部件：`Modal`、`Switch`、`Hint`、行尾菜单（`widgets/ContextMenu`：恢复默认、全部移除；见上一条为什么不是 `DropdownMenu`）都是已有的；不新增依赖。文案英文为源、中文进 `zh-CN.ts`；键位不翻译。

#### 4.39.8 失败模式

| 情形 | 行为 |
|---|---|
| `[keys]` 里某条写坏 | 那条用默认键；横幅列出；其余照用 |
| 文件语法错 | 同 §4.36.8：运行中保留最后一份读成功的 `[keys]`（`store.keys()` 不变，自定义键不会一下子回到默认），启动时就坏则用默认；设置页的录制保存被拒、toast |
| 手改出共用键 | 两条都保留，按 4.39.5 的顺序跑一条；不进横幅，设置页标出 |
| 用户解绑了所有分屏键 | 照办；标题栏按钮仍可用；帮助弹层不列解绑的命令 |
| 用户改掉或解绑缩放键 | 原来的 `Ctrl+=` 等不再缩放，宿主照样拦（不整页缩放） |
| 用户解绑 `split_right` | `Ctrl+\` 什么都不做：0x1c 前端与 serve 都不发（4.39.1） |
| 录制时开着输入法 | `isComposing` 期间不收；`Process` 键按 `code` 收 |
| 录制框开着时手改文件 | 键表照常刷新，录制框按新键表重算冲突 |
| 写入失败 | 同 §4.36.8：toast，界面回到文件里的键 |
| 旧版 app 读到 `[keys]` | 不认识的表，不提示、不碰（§4.36.8） |
| 两步组合键的前缀被用户绑成单步键 | 按 4.39.5 的顺序：单步键排第一时立即执行、不等第二步；否则照常等 |

#### 4.39.9 验收

前端（`make web-test`）。KB1 已实现的写成 `文件::原句`（`arch_tests::plan_test_names_exist_in_code` 检查）；还没实现的仍写短名，标明哪一步做：

| 文件 | 测试（`test("…")` 原句） |
|---|---|
| `web/src/keymap/chord.test.ts` | `web/src/keymap/chord.test.ts::key strings parse, normalise and print back`；`web/src/keymap/chord.test.ts::mod means Cmd on macOS and Ctrl elsewhere`；`web/src/keymap/chord.test.ts::aliases, plus and backslash parse to the same key`；`web/src/keymap/chord.test.ts::bad key strings are refused with a reason`；`web/src/keymap/chord.test.ts::shift in front of a printable character is refused`；`web/src/keymap/chord.test.ts::a modified key gives the code candidate before the key candidate`；`web/src/keymap/chord.test.ts::an unmodified printable key ignores shift and a named key needs the exact shift`；`web/src/keymap/chord.test.ts::an IME composition gives no candidate and Process keeps only the code`；`web/src/keymap/chord.test.ts::a second step that repeats the first step's modifiers normalises to the same chord`；`web/src/keymap/chord.test.ts::keys print per platform and as aria-keyshortcuts` |
| `web/src/keymap/resolve.test.ts` | KB1：`web/src/keymap/resolve.test.ts::the default keymap has no conflicts on any platform`；`web/src/keymap/resolve.test.ts::the default keymap passes its own validation on every platform`；`web/src/keymap/resolve.test.ts::a user entry replaces the defaults and an empty list unbinds`；`web/src/keymap/resolve.test.ts::a shared key runs only commands whose scope applies`；`web/src/keymap/resolve.test.ts::capture-phase commands beat bubble-phase commands on a shared key`；`web/src/keymap/resolve.test.ts::a user key beats a default and then the earlier command in the table wins`；`web/src/keymap/resolve.test.ts::a single key and a chord that starts with it follow the same order`；`web/src/keymap/resolve.test.ts::on AZERTY the code candidate wins only when a command takes it`；`web/src/keymap/resolve.test.ts::capture-phase and content commands need ctrl, alt, meta or a function key`；`web/src/keymap/resolve.test.ts::page commands refuse unmodified named keys`；`web/src/keymap/resolve.test.ts::only capture-phase commands take chords`；`web/src/keymap/resolve.test.ts::keys the system takes are refused or warned per platform`。KB2（`[keys]` 的校验与报告、`describeShare`）：`web/src/keymap/resolve.test.ts::a bad entry falls back to the default and is reported`；`web/src/keymap/resolve.test.ts::unknown and fixed ids are reported as ignored`；`web/src/keymap/resolve.test.ts::keys of fixed rows are refused per platform`；`web/src/keymap/resolve.test.ts::terminal warnings name what the program loses`；`web/src/keymap/resolve.test.ts::a shared key is described with who runs and when`。KB3（录制的写入规则）：`web/src/keymap/resolve.test.ts::recorded keys are written with mod, and ctrl where Cmd would be a macOS system key`；`web/src/keymap/resolve.test.ts::a command whose keys equal its defaults is removed from [keys]`；`web/src/keymap/resolve.test.ts::a recorded key is checked against the keymap with only that command changed` |
| `web/src/pages/keySettings.test.ts`（设置页一节的纯函数） | KB3：`web/src/pages/keySettings.test.ts::the list groups commands by scope and finds them by label, id or key`；`web/src/pages/keySettings.test.ts::changed only and shared keys only keep the matching commands`；`web/src/pages/keySettings.test.ts::a shared key is explained with who runs where`；`web/src/pages/keySettings.test.ts::terminal warnings and system warnings are shown once per row`；`web/src/pages/keySettings.test.ts::a recorded key takes the first candidate that can be written and a third key starts over`；`web/src/pages/keySettings.test.ts::a recorded key is explained against the keymap with only that command changed`；`web/src/pages/keySettings.test.ts::holding a key down records it once and releasing a modifier keeps the others`（KB3 评审 P1-1：自动重复的 keydown 不算新的一步）；`web/src/pages/keySettings.test.ts::the recorder refuses keys that cannot be saved and still allows a shared key`；#437：`web/src/pages/keySettings.test.ts::the shortcuts section starts folded, opens for a search and sums changed and shared keys`、`web/src/pages/settingsPage.test.ts::the shortcuts section is a disclosure that opens from #settings/keys and from Customize` |
| `web/src/keys/bindings.test.ts` | 现有全部测试，只加 `Keymap`（`KeyContext.keymap`）、断言不改，例外只有 4.39.2「与今天的行为」第 2、5 条（第 3、4、6、7 条另加新断言），另有一处只换写法：两步键等待中的前缀从 `"k"` 改成第一步规范形的文字（`"ctrl+k"` / `"meta+k"`），因为前缀不再只有一种；第 5 条的两条测试改名为后两条。KB1：`web/src/keys/bindings.test.ts::a rebound new tab key is captured and the old one reaches the program`；`web/src/keys/bindings.test.ts::an unbound pane key reaches the terminal`；`web/src/keys/bindings.test.ts::a user chord prefix waits like Ctrl+K`；`web/src/keys/bindings.test.ts::a user key on a bubble-phase command prevents the default`；`web/src/keys/bindings.test.ts::on a shared key the pane command runs with a focused pane and the app command without one`；`web/src/keys/bindings.test.ts::Ctrl+Shift+S does not save and Ctrl+Shift+0 does not reset the zoom`；`web/src/keys/bindings.test.ts::an IME composition runs no command`；`web/src/keys/bindings.test.ts::page commands skip keys a control already handled`；`web/src/keys/bindings.test.ts::the zoom commands and the host zoom keys know Ctrl (Cmd on macOS) with = + - 0 and the keypad`；`web/src/keys/bindings.test.ts::the zoom commands and the host zoom keys ignore everything else`；`web/src/keys/bindings.test.ts::a punctuation key matches the typed character first: Ctrl and + zooms in on a Nordic keyboard`；`web/src/keys/bindings.test.ts::Dvorak Ctrl+O on the physical S key saves, and the S key still does`。KB3：`web/src/keys/bindings.test.ts::while recording every key but Esc, Tab and Enter goes to the recorder and no command runs`；`web/src/keys/bindings.test.ts::dispatch and the share description agree on every scope in every situation`（KB2 评审 P2-3） |
| `web/src/keys/browser.test.ts` | 现有测试，例外只有 4.39.2「与今天的行为」第 1 条（所在测试改名为 `web/src/keys/browser.test.ts::page zoom keys are the browser's whether or not a terminal is shown`）；KB1：`web/src/keys/browser.test.ts::page zoom keys are prevented even when the zoom commands are unbound` |
| `web/src/term/clipboardKeys.test.ts` | KB2：`web/src/term/clipboardKeys.test.ts::clipboard chords are exactly the keys clipboardAction does not send` |
| `web/src/prefs/store.test.ts` | KB2：`web/src/prefs/store.test.ts::key edits queue by path and show in keys before the write returns`；`web/src/prefs/store.test.ts::keys keep the last good table while the file does not parse` |
| `web/src/shell/helpRows.test.ts`（`HelpDialog` 的纯函数） | KB1：`web/src/shell/helpRows.test.ts::help lists the effective keys and leaves out unbound commands`；`web/src/shell/helpRows.test.ts::help groups the pane keys into one row while they keep the pattern` |
| `web/src/arch.test.ts` | 规则表的两行改动（KB1 已改）；KB1：`web/src/arch.test.ts::keys/ compares no key names literally outside the command table`（`keys/` 下所有非测试文件，含 `browser.ts`：`key` / `code` 与字面量比较（两个方向、中间可有 `.toLowerCase()`）、拿正则或 `startsWith` 认、对它们 `switch`、拿它们查集合（`.has(event.key)`）或表（`TABLE[event.code]`）即失败，只许 `Escape`、`Tab`、`Enter`、修饰键名、`Process`） |

外壳（`desktop/` 的检查命令）：KB2 加 `appfile::tests::a_string_array_round_trips_and_an_equal_array_writes_nothing`（只加测试：`[keys]` 的字符串数组与 `[]` 往返、同值重写不改字节、手写的单引号 `'mod+\'` 与注释在写别的键时保留）。

实测（verify-crew 真 app，`references/features/` 加一条；开发版 `CREW_DEV_APP_DIR` 隔离）：

1. 设置页把 `close_tab` 录成 `Ctrl+Alt+W` → `app.toml` 的 `diff` 只多 `[keys]` 一行；终端里按 `Ctrl+Alt+W` 关标签页，`Ctrl+Shift+W` 发给程序（`cat -v` 里看到 `^W`）。
2. 手改 `focus_pane_3 = []` 保存 → 1 s 内 `Ctrl+3` 进终端（`cat -v` 看到 `^[`）；帮助弹层不再列它。
3. 录 `Ctrl+Shift+G` 给 `new_shell_tab` → 录制框说明与「Open the team flow」共用、`New tab with a shell` 会跑；保存后 `diff` 只多 `new_shell_tab` 一行，列表里两行都带冲突图标；按 `Ctrl+Shift+G` 开新标签页、协作图不开（同为应用范围，用户写的先）。再把 `close_tab` 也录成 `Ctrl+Shift+G`：有聚焦格时关标签页，关到工作区空着再按就开新标签页。
4. 写坏一条（`help = "ctrl+"`）→ 横幅列出、`?` 仍打开帮助；再把文件写成语法错 → 第 1、3 步的自定义键照样生效。
5. 手改 `zoom_in = []` → 终端里按 `Ctrl+=`：字号不变、整页也不缩放。
6. macOS 上提示与帮助显示 `Cmd`、`Cmd+Q` 等菜单键与 Windows 的 `Win+…` 是否收得到（定系统名单两级）；Windows 开着输入法录 `Ctrl+K Ctrl+\`；WebView2 上 `help = "ctrl+p"` 不弹打印框（缺真机时列为未验证项）。

#### 4.39.10 实施拆分

| 步 | 内容 | 谁 | 依赖 | 交付前检查 |
|---|---|---|---|---|
| KB1 | `keymap/` 的命令表、固定行、`HOST_GESTURES`、`chord.ts`（候选与规范形）、`resolve.ts`（只用默认，含 `defaultsFor`；另有 `buildKeymap(platform, overrides)` 把写法变成键表、`pick` / `pickSecond` 按四条顺序挑命令、`refusalsOf` 给默认表自查用——KB2 的 `resolveKeymap` 在它前面加 `[keys]` 的校验与报告）；`keys/bindings.ts` 与 `keys/browser.ts` 改查表（4.39.2 的七处有意变化）；`HelpDialog`、`Hint` / `aria-keyshortcuts` 调用方、`App.tsx` 空工作区提示改从命令表取（顺带修好 macOS 显示 Ctrl 的问题）；§4.26 规则表与快捷键表、`arch.test.ts` | senior-fe | 本节获批 | `make check-web`、`make check` |
| KB2 | `prefs/store.ts` 的 `edit` / `keys`；`App.tsx` 接 `[keys]`；`resolve.ts` 的校验、冲突、警告与横幅；`clipboardChords`；`prevents` 看键的来源；外壳补一条单测 | senior-fe（外壳测试 senior-be） | KB1 | 同上 + `cargo test -p crew-desktop` |
| KB3 | 设置页一节、`#settings/keys`、录制（`recording.ts` 与 `keys/` 的接收、写入规则）、共用键的标记与「只看共用键」、i18n；KB2 评审（`~/.crew/reports/keys-kb2-review.md`）留下的四条：P2-2 坏值原因结构化（`{ written, reason }`）、固定句进词典，横幅与录制框共用；P2-3 `keys/bindings.test.ts` 加一条测试，断言 `resolve.ts` 的 `scopeApplies` 与分发的范围判断在五种处境下一致；P2-5 `refusalsOf` 的 `reserved` 改成必填；P2-6 横幅里字段与 `[keys]` 的问题合并排序（先坏值后忽略），写进 4.39.7。**已实现（2026-12-10）**：四条都做了（P2-2 的原因是 `chord.ts` 的 `Reason`，`KeyProblem.reasons` 是 `{ written, reason }[]`，解析错误也成了带占位符的模板、一并进词典） | senior-fe | KB2 | 同上 |
| KB4 | verify-crew 实测（4.39.9 六步）、按实测改系统名单的两级、`references/features/` 与 skill `version` | 维护 verify-crew 的人 | KB3 | 实测报告 |

- 每步能单独合并：KB1 行为只有 4.39.2 列出的七处变化；KB2 合并后手写 `[keys]` 就能用；KB3 加界面。
- 估算（不是实测）：KB1 2.5 人日、KB2 1.5、KB3 3、KB4 0.5，共 7.5 人日（第一版 5 人日；评审估 6–7，另加宿主手势表、候选与规范形、默认表按平台过滤的测试）。
- 回滚：每步单独 revert。`[keys]` 留在文件里无人读、不报错；没有数据迁移。

#### 4.39.11 已定（2026-12-09）

| # | 问题 | 决定 | 谁定 |
|---|---|---|---|
| Q1 | 终端常用键（`Ctrl+C/D/Z/R/W`…）被绑给 app | 只警告、允许（4.39.5「终端」） | 用户 |
| Q2 | 录到已被别的命令占用的键 | **允许并存**（照 VS Code / Obsidian），不改派；按下时跑哪条按 4.39.5 的四条顺序，设置页标出共用键 | 用户（没取架构师推荐的「改派」） |
| Q3 | 首版范围 | 只改键：不开放 `when` / 「只在终端里透传」，复制粘贴等固定行不可改 | 用户 |
| Q4 | 设置页位置 | 设置页新加一节，路由 `#settings/keys` | 用户 |
| Q5 | 编号与 DESIGN | ADR 0010、本节 §4.39 暂定，合并时按当时 main 让号；DESIGN 第 35 条加一句（ADR 0010 末节的原文） | Commander |

### 4.40 CH：改动视图——实例 worktree 的未提交改动与本分支历史（只读）

依据：`docs/adr/0011-changes-view-backend.md`（**已接受**，2026-12-10；2026-12-10 按 be-review 的评审修订，逐条处理见 ADR §9；方案对比、实测、边界情形、失败模式都在 ADR，这里只写契约和验收）。需求是 crew-rs#327：用户 2026-12-04 提出，2026-12-09 demo 定稿。demo 在 `feat/changes-demo`，报告 `~/.crew/reports/changes-demo.md`。DESIGN 第 38 条的修改稿见 ADR 附录 A。

#### 4.40.1 已定

- 用户已定：只看本分支（未提交的改动 + `git log HEAD`，带提交图）；不和任何分支比较；永远只读；图片能预览；整页改动页全局最多一个；右栏粘住上一个 agent；左栏实例行不显示改动文件数徽标。
- 用户 2026-12-10 定（Commander 转达，ADR §8）：
  1. 显示左栏里的全部实例，每个实例按它自己的 `crew.project` 核对；
  2. `/mnt/c` 不特殊处理，作为已知限制；
  3. diff 原样显示，不对凭据打码。
- 任务默认：不做 `crew changes` CLI。
- 架构已定：
  - `API_LEVEL` 不升：只加 GET 路由和回复字段，页面对 404 会退化；
  - 带期限的子进程搬进 `infra/proc.rs`，base64 搬进 `infra/base64.rs`；
  - git 带 `core.fsmonitor=false` 和 `GIT_NO_LAZY_FETCH=1`；
  - 历史照 demo：加大 `limit` 从头重取，没有钉住 HEAD 的参数；
  - 一个请求一个截止时间；改动视图同时最多 2 个请求；
  - 这组接口的 409 一律是 `Refused`。

#### 4.40.2 库：`src/changes/`（L3，只依赖 L0 与 `hc`）

- **实例判定** `changes::target`：
  - 必须在 `hc ls --label crew=1` 里（本机、live）；`hc get` 的 label 有 `crew=1` 和 `crew.project`；前台认领没有失效（`hc::Claim`）。
  - 两次 hc 调用都带期限：`hc::get_terminal_within`，以及新加的 `src/hc/` 的 `list_crew_instances_within`。
  - 目录：带 `crew.interactive=1` 的用 `foreground.cwd`，其余用 `cwd`。
  - 主仓库根（`infra::project::main_root_of`，从 `main_root` 抽出来的）的 key（`infra::project::key_on`）要等于 `crew.project`，否则是 `other_project`。
- **git 只在 `changes/git.rs` 里起**（`SPAWN_ALLOWED` 加这一行）：
  - 子命令只能是 `enum Sub` 里的 7 个：`rev-parse`、`status`、`diff`、`show`、`log`、`merge-base`、`cat-file`；
  - 共同前缀：`git --no-pager -c core.fsmonitor=false -c core.quotePath=false -c diff.noprefix=false -c diff.mnemonicPrefix=false -c diff.suppressBlankEmpty=false -C <dir>`；
  - 环境：去掉 `git rev-parse --local-env-vars` 列出的变量，以及 `GIT_EXTERNAL_DIFF`、`GIT_DIFF_OPTS`、`GIT_PAGER`；再设 `GIT_OPTIONAL_LOCKS=0`、`GIT_LITERAL_PATHSPECS=1`、`GIT_NO_LAZY_FETCH=1`、`GIT_TERMINAL_PROMPT=0`、`LC_ALL=C`；
  - 每条命令的完整 argv 见 ADR §3.3 的表，由单测逐条断言；
  - 索引那一侧一律写 `:0:<path>`。
- **一个请求一个截止时间**（`changes::Deadline`）：每次 hc / git 调用的期限，取 5 秒和剩余时间里小的那个。
- **读工作区文件**（`changes/worktree_file.rs`）：
  - 路径必须在这一次 `git status` 里；
  - 最后一段不跟随符号链接；
  - 中间各段解析后必须还在 worktree 里；
  - 最多读 1 MiB。
- **只读**由 `Sub` 白名单保证（单测见 4.40.7），不靠 grep。
- **图片**：按文件头判断格式；base64 用 `infra/base64.rs`。

#### 4.40.3 serve：路由（都是 GET，走读线程池）

| 路由 | 回复 |
|---|---|
| `/api/changes` | `{worktrees: ChangesSummary[]}` |
| `/api/changes/<addr>` | `ChangesDetail` |
| `/api/changes/<addr>/log?limit=[&skip=]` | `{commits, has_more}` |
| `/api/changes/<addr>/files?commit=` | `{sha, commit, files, files_truncated}` |
| `/api/changes/<addr>/diff?path=[&orig=][&staged=1][&commit=]` | `FileDiff` |
| `/api/changes/<addr>/image?path=&side=old\|new[&orig=][&staged=1][&commit=]` | `ImageBlob` |

- 字段名和含义同 demo 的 `web/src/api/types.ts`，只多一个 `FileDiff.unmerged`（冲突中的文件，此时 `hunks: []`）。二进制、`too_large` 时，`FileDiff.additions` / `deletions` 是 0。各字段从哪来见 ADR §3.5。
- **路由切分**：去掉 `/api/changes/` 之后，最后一段是 `log`、`files`、`diff`、`image` 之一就是子路径，否则整段都是地址；地址为空或含 `/`，回 404。
- **查询参数**：由 `serve/body.rs::query_value` 做百分号解码，非法编码、非 UTF-8、含 NUL 都回 400。
  - `commit` 只收 40 / 64 位十六进制；
  - `limit` 1–1000，默认 30；`skip` 0–1000000，默认 0。
- **并发名额**：`/api/changes*` 同时最多 2 个（`CHANGES_SLOTS`），多的回 503。message 是 `crew serve is already answering 2 changes requests`，hint 是 `changes are still loading; the page retries on the next refresh`。
- **错误码**：
  - 不是 live crew 实例：404；
  - 实例的 `state` 不是 `ok` / `unborn` 时，`log` / `files` / `diff` / `image` 回 409；
  - 不是能预览的图片：409；
  - 中间某段是通到 worktree 外的符号链接：409；
  - 以上的 409 一律是 `Refused`，回复里没有 `conflict`；
  - 路径不在 `status` 里、sha 不在本分支历史里：404；
  - git、hc 超时，或 git 没装：502。

#### 4.40.4 期限与上限

| 项 | 值 |
|---|---|
| 单个实例的请求（详情、`log`、`files`、`diff`、`image`）的总期限 | 8 秒 |
| 单个 hc / git 调用 | 5 秒，再取和剩余时间的较小值 |
| 摘要：每个实例 / 整次 | 2 秒 / 4 秒，都包括 hc 调用；超出记 `budget`；上一轮慢的实例这一轮排最后 |
| 改动视图的并发 | 2 个请求 |
| `status` 输出 | 4 MiB，超出是 `overflow` |
| `file_list`、提交的 `files` | 200 行 |
| 单个文件的 diff | 400 KB、5000 行、单行 2000 字符 |
| 未跟踪的文件 | 读 1 MiB；一次详情请求只数 `file_list` 里的（最多 200 个），累计 4 MiB |
| 图片 | 5 MiB |
| 历史 | `limit` 默认 30，最多 1000；stdout 上限 64 KiB + 1 KiB × `limit` |

`state` 的取值是 `ok`、`unborn`、`gone`、`not_git`、`other_project`、`budget`、`overflow`、`no_git`、`error`，判断顺序和 `reason` 文案见 ADR §3.7。

#### 4.40.5 页面（demo 合入时改，ADR §3.11）

- `FileDiff` 加 `unmerged`，为真时显示冲突提示；`CommitLog` 不变。
- **历史**：`useCommitLog` 不再定时轮询，缓存键加上这个实例详情的 `head`：HEAD 变了，或者 `limit` 变大，才重取。
  - 键里放的是最近一次成功拿到的 `head`。
  - 详情失败、还在载入、或者没取（实例记了 `budget`）时，沿用上一次的，不让历史来回重取。
- **限流**：`changes/source.ts` 加 `limitedSource(source, 2)`：
  - 同时最多 2 个请求；
  - 轮询类的请求排在 diff、图片前面；
  - 同一个 URL 已经在飞时，合并成一个；
  - 回 503 时：轮询保留上一次的数据，不显示错误行；diff、图片隔 1 秒重试，最多 3 次；
  - 名额等底层回复到达才释放：不把调用方的 `signal` 往下传，abort 时只丢结果（serve 收不到取消，名额要一直占到请求完成或到期）；合并的请求一方 abort，不影响另一方；
  - 排队中的请求，abort 时直接出队、不再发出。
- 图片接口回 409 时，只显示文本 diff。
- 32 处「ADR 0005 / ADR §x」改成 0011；`ChangesRail.tsx` 的「of this project」改成「in a git worktree」。
- 页面隐藏时停止轮询，demo 已经做了，不用改。
- **真机反馈（crew-rs#435，用户 2026-12-10）**：
  - 提交里的文件 `staged` 为假（`parse::commit_files`）；页面拼 diff / 图片的 query 走 `web/src/api/changesQuery.ts::changesFileQuery`，有 `commit` 时不带 `staged`。原来后端给的是真，mock 给的是假，所以只在真后端上点开历史文件才回 400。
  - 历史去掉「加载更早的提交」按钮：列表底部放一个哨兵（`IntersectionObserver`），看得见就把 `limit` 加 30；上一批回来之前不再发，`has_more` 为假或到 1000 条后不再发；占位高度固定，不写「载入中」。
  - 整页里取回的 diff、图片按（地址、路径、旧路径、commit、暂存与否，图片再加哪一侧）缓存在页面里（`changes/diffCache.ts`），只用来显示：后端没有内容版本，状态列与增删数相同不代表内容相同，所以未提交的改动每次展开、版本变了、点「刷新」都重取，回来之前先显示缓存里的那份（不缩成占位、不跳），回来后就地换掉；提交里的文件命中就不再取。总字节数有上限（diff 16 MiB、图片 48 MiB，最久没用的先丢），标签页关掉或换 agent 时随页面释放。第一次取时只占一块空白，不写「载入中」。
  - 分支按钮 `#rail-branch` 收进右栏顶部那一行，右栏收起时跟着收起，顶栏只留 `#rail-toggle`。那一行放不下时标题、收起按钮、窗口按钮不让：分支名先省略，最窄只剩图标；带窗口按钮、连图标都放不下时不画（容器查询，`web/src/arch.test.ts` 检查）。
  - 鼠标点右栏的 `#rail-branch` / `#rail-toggle`、左栏底部的设置 / 协作图 / lint / 帮助后，焦点交回内容区，不留焦点框；键盘按的照旧留在按钮（或跟到替换按钮）上。
  - 右栏顶部那一行的底色、下边线与顶栏、左栏顶部同为 `--chrome` / `--chrome-line`（`web/src/arch.test.ts` 检查）。
  - 顶栏一行的东西都在各自那一段里垂直居中、中线一致；「+」跟开关与分支按钮走，不跟贴底的标签走（crew-rs#440 返工，规则见 §4.26「顶栏一行的对齐」）。
- **同一个 worktree 的实例之间切换（crew-rs#438，用户 2026-12-10）**：右栏换到另一个实例时，若已知两者在同一个 worktree，新实例的详情回来之前接着显示上一份的内容（不进「载入中」、不清空，滚动位置与「改动 | 历史」不动），并按新实例改写（地址、名字、文件数取改动列表里新实例的），标题、「打开整页」、点文件 / 提交、历史请求都跟新实例走；后台照常轮询，回来后就地换成新实例的。「已知同一个」只认这个地址上次详情给的 `worktree`（`loadState.ts::worktreeRoot` 只抹掉分隔符与盘符大小写的写法差异，不按 cwd 前缀猜）；还没取过详情时照旧「载入中」：左栏列所有项目的实例，分支名相同不代表同一个 worktree（两个仓库都在 `main`），而改动列表的摘要里没有项目，按不同处理（`loadState.ts::heldDetail`、`railHold`）。历史的请求键、已加载条数、列表的挂载键按 worktree 走（`loadState.ts::railScope`），同 worktree 切换不重取、不缩回 30 条。测试：`loadState.test.ts::heldDetail keeps the shown content under the new instance inside one worktree`、`loadState.test.ts::heldDetail does not take the same branch name in two projects for one worktree`、`loadState.test.ts::railHold remembers the worktree of each fresh detail and holds by it`。整页改动页仍按地址重新挂载（`panes/changes.tsx`，用户 2026-12-09），不变。
- **顶部增删合计（crew-rs#441，用户 2026-12-10）**：整页概要栏写这一页的新增 / 删除行数，样式同文件行（`.chg-num`）。未提交的改动是列出的所有文件（未暂存 + 已暂存）的 numstat 之和（同一文件既已暂存又未暂存时两行各算一次，不是 `git diff HEAD` 的净值）；文件表被截到 200 条（`files_truncated`）时只算列出的那些，数字后加「+」表示下限，说明里写「只计入前 N 个列出的文件」（N 按路径去重，与旁边的文件数同一口径：`changes/model.ts::listedPaths`）。看提交时用后端那个提交的 `insertions` / `deletions`（`--shortstat`，同为相对第一个父提交，不受文件表 200 条截断影响，不加「+」；截断时说明二进制只在列出的文件里数）；后端标了截断的文件按它给的 numstat 计，不数画出来的 diff 行。二进制文件、没算出行数的文件不计入。有任何一条说明时在合计旁放一个淡色说明图标，悬停 / 聚焦显示（`changes/model.ts::totalsNotes`）。文件表还没回来时不画合计。右栏不加。算法在 `changes/model.ts::lineTotals`，测试：`web/src/changes/model.test.ts::lineTotals sums the listed files of both groups and sets binaries aside`、`web/src/changes/model.test.ts::lineTotals takes the commit totals from the backend, not the listed files`、`web/src/changes/model.test.ts::totalsNotes shows a lower bound and a note when the uncommitted list is cut`、`web/src/changes/model.test.ts::totalsNotes keeps commit totals exact and only qualifies the binary count when the list is cut`、`web/src/changes/model.test.ts::listedPaths counts a file staged and unstaged once, like the file count beside it`。

#### 4.40.6 刷新与开销

- **轮询者**（按 demo 代码核对，ADR §3.8）：
  - 摘要：页面可见时一直在跑；
  - 右栏详情、整页详情：各 10 秒一次，同一个地址时由限流层合并；
  - 历史：改成 HEAD 变了才重取；
  - diff、图片：展开时才取，不轮询。
- **实测**：
  - 8 个实例的摘要 82 ms；一次详情 61–85 ms；
  - 历史 `limit` 31 / 301 / 1001 分别是 0.26–0.33 s / 2.08 s / 2.04 s（crew-rs，1128 个提交）。
- 8 个实例、没有新提交时，每 10 秒起约 31 个进程，约占读线程 0.15 秒。
- 改动视图任何时候最多占 2 个读线程，`/api/instances` 一直有线程可用。
- `/mnt/c` 上一次 `status` 实测要 1.6–7.7 秒：这类实例常记 `budget`；右栏粘在它上面时，详情可能 8 秒后回 502。

#### 4.40.7 验收

CH1 单测与 CH2 集成测试均列完整名称，由 `make test-lib M=arch_tests` 核对。

| 文件 | 测试 |
|---|---|
| `tests/serve_changes.rs` | 只读与安全：`tests/serve_changes.rs::status_does_not_rewrite_the_index`、`tests/serve_changes.rs::reads_while_index_lock_is_held`、`tests/serve_changes.rs::repo_config_programs_are_not_run`、`tests/serve_changes.rs::repo_config_does_not_change_the_diff_format` |
| | 期限与并发：`tests/serve_changes.rs::detail_has_one_deadline_for_all_git_calls`、`tests/serve_changes.rs::summary_budget_counts_hc_calls`、`tests/serve_changes.rs::summary_marks_slow_instances_budget_and_keeps_others`、`tests/serve_changes.rs::third_changes_request_is_503_with_hint_and_leaves_workers_for_others` |
| | 页面与后端的 query 契约（crew-rs#435）：`tests/serve_changes.rs::commit_files_open_with_the_query_the_page_builds`（提交文件行上 `staged` 为假，逐行回填成 `/diff` 与 `/image` old / new，含重命名的 `orig`），页面有 `commit` 不带 `staged` 由前端一侧守：`web/src/api/changesQuery.test.ts::a commit file never sends staged, even when its row says staged` |
| | 路由与参数：`tests/serve_changes.rs::route_split_reads_sub_paths_and_refuses_slashes`、`tests/serve_changes.rs::changes_query_errors_match_across_transports`（含路径越界、状态列表外路径、短 SHA 和超限分页）、`tests/serve_changes.rs::http_changes_routes_return_repository_data`（含百分号编码路径）、`tests/serve_changes.rs::pathspec_magic_is_literal`、`tests/serve_changes.rs::index_side_reads_stage_zero`、`tests/serve_changes.rs::commit_outside_branch_is_404`、`tests/serve_changes.rs::branch_named_like_a_sha_is_not_used`、`tests/serve_changes.rs::refusals_are_409_without_conflict_flag` |
| | 历史：`tests/serve_changes.rs::log_pages_with_has_more`、`tests/serve_changes.rs::log_limit_over_100_is_accepted`、`tests/serve_changes.rs::log_is_in_date_order_children_before_parents`、`tests/serve_changes.rs::merge_commit_lists_parents_and_files_against_first_parent` |
| | 内容：`tests/serve_changes.rs::unmerged_file_diff_is_flagged`、`tests/serve_changes.rs::image_sides_follow_the_diff_sides`、`tests/serve_changes.rs::untracked_lines_are_counted_only_for_listed_files` |
| | 状态：`tests/serve_changes.rs::state_gone`、`tests/serve_changes.rs::state_gone_when_pruned`、`tests/serve_changes.rs::state_not_git`、`tests/serve_changes.rs::state_other_project`、`tests/serve_changes.rs::state_unborn`、`tests/serve_changes.rs::state_overflow`、`tests/serve_changes.rs::state_no_git` |
| | 形状：`tests/serve_changes.rs::list_json_shape`、`tests/serve_changes.rs::detail_json_shape`、`tests/serve_changes.rs::log_json_shape`、`tests/serve_changes.rs::files_json_shape`、`tests/serve_changes.rs::diff_json_shape`、`tests/serve_changes.rs::image_json_shape` |
| | 截断与上限：`tests/serve_changes.rs::diff_truncates_at_5000_rows`、`tests/serve_changes.rs::long_line_is_cut_at_2000_chars`、`tests/serve_changes.rs::untracked_over_1_mib_is_too_large`、`tests/serve_changes.rs::image_over_5_mib_has_no_data`、`tests/serve_changes.rs::file_list_stops_at_200` |
| `src/changes/git.rs` 单测 | `changes::git::tests::only_read_subcommands_exist`、`changes::git::tests::locate_argv_is_exact`、`changes::git::tests::status_argv_is_exact`、`changes::git::tests::numstat_argv_is_exact`、`changes::git::tests::log_argv_is_exact`、`changes::git::tests::verify_argv_is_exact`、`changes::git::tests::ancestor_argv_is_exact`、`changes::git::tests::commit_info_argv_is_exact`、`changes::git::tests::commit_files_argv_is_exact`、`changes::git::tests::diff_argv_is_exact`、`changes::git::tests::blob_size_argv_is_exact`、`changes::git::tests::blob_argv_is_exact`、`changes::git::tests::each_read_subcommand_has_exact_environment`、`changes::git::tests::git_gives_up_after_the_deadline` |
| `src/changes/parse.rs` 单测 | `changes::parse::tests::porcelain_v2_reads_headers_and_all_changed_record_types`、`changes::parse::tests::numstat_reads_renames_and_binary_files`、`changes::parse::tests::commit_files_joins_raw_and_numstat_records`、`changes::parse::tests::log_reads_record_metadata_and_shortstat`、`changes::parse::tests::diff_reads_hunks_and_binary_marker`、`changes::parse::tests::diff_truncation_keeps_full_numstat`、`changes::parse::tests::diff_file_headers_do_not_extend_previous_hunk` |
| `src/changes/worktree_file.rs` 单测 | `changes::worktree_file::tests::only_listed_relative_paths_are_read`、`changes::worktree_file::tests::a_linked_middle_directory_is_refused`、`changes::worktree_file::tests::final_symlink_is_read_as_link_text` |
| `src/changes/target.rs` 单测 | `changes::target::tests::eligibility_requires_local_live_project_and_non_stale_claim`、`changes::target::tests::interactive_instance_uses_foreground_cwd` |
| `src/changes/mod.rs` 单测 | `changes::tests::deadline_caps_each_call_and_exhausts_the_total_budget`、`changes::tests::slow_instances_go_last_next_time` |
| `src/changes/image.rs` 单测 | `changes::image::tests::recognizes_supported_headers_and_svg_prologues`（含 LFS 指针不算图片） |
| `src/infra/base64.rs` 单测 | `infra::base64::tests::base64_pads_and_matches_the_rfc_4648_vectors` |
| `web/src/changes/source.test.ts`（CH3） | 同时最多 2 个、轮询优先、同 URL 合并、503 时轮询保留旧数据、diff 重试 3 次、abort 不提前释放名额、合并后一方 abort 另一方照样拿到结果、排队中的请求 abort 后不再发出；另有一条：历史的键在详情失败时不变（纯函数） |
| `web/src/changes/diffCache.test.ts`（crew-rs#435） | `diffCache.test.ts::an uncommitted file is fetched again even when the cache has the same version, showing the cached copy meanwhile`、`diffCache.test.ts::a file in a commit is not fetched again once cached, and a refresh does not refetch it`、`diffCache.test.ts::the cache keeps one copy per file and drops the least recently used past its byte budget` |
| 只在 unix 上跑 | 使用 shell 脚本或 Windows 禁用的文件名的用例标 `#[cfg(unix)]`。其余用例使用真实 Git。 |
| 现有测试不改 | hc 的期限测试（`hc::tests::invoke_gives_up_after_the_deadline_and_kills_the_child` 等，证明搬进 `infra/proc.rs` 前后行为一样）；`arch_tests::desktop_expects_the_served_api_level`（仍是 8）；`arch_tests::only_allowlisted_files_spawn_processes`（`SPAWN_ALLOWED` 多一行） |
| 检查 | `git grep -n 'Command::new' -- src/infra/proc.rs` 无输出 |

实现用 `--patch`（与 Git 的 `-p` 等价），避免与 agent 参数的架构检查重名。

#### 4.40.8 拆分（估算 7 人日）

| 步 | 内容 | 派谁 | 估算 | 合并后能看到什么 |
|---|---|---|---|---|
| CH1 | 搬家（`infra/proc.rs`、`infra/base64.rs`）；`main_root_of`；`src/hc/` 的 `list_crew_instances_within`；`src/changes/`（含 `Deadline`、`Sub`、`worktree_file`）；`LAYERS` / `SPAWN_ALLOWED` 登记 | senior-be | 3.5 人日 | `make test-lib M=changes`、`make test-lib M=hc`、`make test-lib M=serve::ws` 通过 |
| CH2 | serve 路由、路由切分、`query_value`、并发名额、`tests/serve_changes.rs` | senior-be（或 junior-be，由 senior-be 复核） | 1.5 人日 | 用 HTTP 调试端口能拿到 JSON |
| CH3 | demo 合入并接线（4.40.5，含限流层与历史按 HEAD 重取） | senior-fe | 1.5 人日 | app 里出现右栏与整页改动页 |
| CH4 | 真机：WSL 的 app、`/mnt/c` 上的 worktree（左栏不卡）、原生 Windows（要有 Windows 版 git）；verify-crew 加 `references/features/changes.md` | verify / Commander | 0.5 人日 | 证据写在仓库外 |

CH1 → CH2 有先后。CH3 可以和 CH1、CH2 并行，任意顺序合并：页面对 404 会退化。architect 评审 CH1、CH2。

### 4.41 UP：发布、一键安装与自更新

依据：`docs/adr/0012-release-install-update.md`（**已接受**，2026-12-14；Q1–Q8 的决定、日期与出处见 ADR 第 8 节）；DESIGN 第 39 条。已定：许可证 MIT；app 启动时查一次新版本、之后每 24 小时一次，只显示入口，CLI 不自动查；本轮不出 macOS 产物与 Linux app；不签名；Linux / macOS 缺省装到 `~/.local/bin`；`crew mcp` 不自动换新版；自更新做完、真机验收过之后才发第一个公开版本 0.1.0。用户 2026-12-14：发布由人工执行、没有人工同意不推送；不做 GitHub Actions，所有产物本机（WSL）构建；macOS 尽力而为。本节写的验收测试名都是**尚未实现**的短名（不带 `模块::tests::` 或 `文件::` 前缀，`arch_tests::plan_test_names_exist_in_code` 不查）；实现时改成完整写法（同 §4.37）。

#### 4.41.1 产物与清单

- 每个 release：`crew-<v>-x86_64-unknown-linux-musl.tar.gz`；`crew-<v>-x64-setup.exe`（`x86_64-pc-windows-gnu`，app + 同版本 `crew.exe`）；macOS CLI `crew-<v>-{aarch64,x86_64}-apple-darwin.tar.gz` 本轮不出（不放 SDK；`make dist-macos` 照写，缺 SDK 报 `MISSING`）；`install.sh`、`install.ps1`、`sha256.sum`、`crew-release.json`。Linux app、macOS app 不出。
- `crew-release.json` 的字段与语义以 ADR 0012 §3.2 为准（`schema` = 1；`assets[]` 的 `name kind os arch target size sha256`；`missing[]`）；读的一方忽略不认识的字段，`schema` 不认识就拒绝。`sha256.sum` 是 `sha256sum` 格式。
- **`notes`**（2026-12-14 用户决定，ADR 0012 §3.2、Q9，看板 #476）：清单加可选字符串 `notes` = 本版 CHANGELOG 小节的 Markdown 原文（无 `## [x.y.z] - 日期` 标题行，首尾空行去掉；含 `### Added` 等子标题与 `Upgrade notes`；**不含**脚本追加的「Install」「Missing platforms」，那两段只在 `notes.md`；「Install」段的平台名按本次实际资产写，有 macOS CLI 包写 `Linux and macOS`，没有只写 `Linux`，与「Missing platforms」一致）。上限 16384 字节（UTF-8），超了发布脚本在预检拒绝并给 hint。schema 仍为 1；旧 crew 的 `Manifest` 不拒收未知字段、`install.sh` 不解析 JSON、`install.ps1` 只取用到的字段，所以旧版本忽略它。
- 产物目录 `$CARGO_TARGET_DIR/release-dist/<v>/`（干跑 `<v>-dry-run/`，带 `DRY-RUN` 文件），不入库。
- 发布构建带编译期环境变量 `CREW_BUILD_CHANNEL=release`；其余都是「源码构建」，自更新不替换。

#### 4.41.2 版本与 CHANGELOG

- 版本只能是 `x.y.z` 三段数字（NSIS 的 `VIProductVersion` 只收数字）。`Cargo.toml`、`desktop/Cargo.toml`、`desktop/tauri.conf.json` 三处相等，由新测试 `release_versions_match`（arch_tests）检查。tag `v<x.y.z>`，annotated。
- `CHANGELOG.md`（仓库根，英文，Keep a Changelog）：`## [Unreleased]` 为空时拒绝发布；发布时改成 `## [x.y.z] - YYYY-MM-DD`，这一节就是 release 说明。

#### 4.41.3 发布脚本

- `scripts/release.sh [--dry-run|--resume|--abort] <x.y.z>`，判断与 git / gh 调用在 `scripts/release/lib.sh`；make 入口 `make dist V=<v>`（= `--dry-run`）、`make publish V=<v>`；新增构建目标 `make dist-linux`、`make dist-windows`、`make dist-macos`（都走构建锁与 `disk-guard`，编完在同一次加锁里把产物复制到 `$(BIN_DIR)/release/`，第 5 阶段只读这份副本）。`dist-windows` 包着 `scripts/desktop-installer.sh`：先生成 Windows 版 `THIRD-PARTY-LICENSES.txt`，经环境变量 `CREW_INSTALLER_LICENSES`（目录）交给脚本，脚本把它和仓库根的 `LICENSE` 拷进 stage，`crew.nsi` 装进安装目录；不设该变量的 `make desktop-installer`（源码构建）只带 `LICENSE`。
- 九个阶段、闸门、撤销与重来的规则见 ADR 0012 §3.4。阶段 3 在 WSL 里跑 `make check-all`（含 `install-test-win`）与 `make win-test`；非 WSL 时改跑 `make check-release-native`（`check-all` 从它派生：`check-all: check-release-native install-test-win`，不会不同步）并跳过 `win-test`，摘要里写 `install-test-win: not run (not WSL)` 与 `win-test: not run (not WSL)`。闸门只从 `/dev/tty` 读，回答必须逐字等于版本号；打不开终端或答错 exit 1、打印 `nothing was pushed`。闸门之前对远端只读（`git fetch`、`git ls-remote`、`gh auth status`、`gh repo view`）。
- 发布顺序：push main → push tag → 草稿 release → 上传 → 核对 → 公开 → 从 `releases/latest/download/sha256.sum` 回读核对。
- 缺的平台在摘要里每个单独一行 `MISSING: <平台> — <原因>`，同时写进清单 `missing` 与 release 说明。

#### 4.41.4 安装脚本

- `CREW_RELEASES_URL`（`install.sh`、`install.ps1`、`crew update`、外壳共用）换掉的是 `https://github.com/singlebase-us/crew/releases` 这一整段，其下的布局固定：最新版 `<URL>/latest/download/<资产>`，指定版本 `<URL>/download/v<版本>/<资产>`（两处都放 `sha256.sum`、`crew-release.json`、各平台产物与安装脚本）。`release-dist/<v>/` 是平铺目录，当本地 release 用时要由发布脚本或验收步骤在临时目录里搭出这两层（`download/v<v>/` 放产物、`latest/download` 指向它）。
- `install/install.sh`（Linux、macOS）：`--version`、`--dir`、`--quiet`；环境 `CREW_INSTALL_DIR`、`CREW_RELEASES_URL`。目录顺序：`--dir` > `CREW_INSTALL_DIR` > PATH 上已有的 crew 所在目录（可写时）> 缺省目录 `~/.local/bin`。读 `sha256.sum`、校验、同目录 `mv -f` 原子替换、装完核对 `--version`；不改 shell 配置、不装 hc（只提示）。
- `install/install.ps1`（Windows）：`-Version`、`-InstallDir`（缺省 `%LOCALAPPDATA%\Programs\crew`）、`-NoModifyPath`、`-WaitPid`、`-Relaunch`、`-DryRun`（用法错误 exit 2，`install.sh` 同）；读 `crew-release.json`，用 .NET `SHA256` 校验（`Get-FileHash` 在 PowerShell 7 拉起 5.1 时会失败），载荷全部文件（`crew.exe`、`crew-desktop.exe`、`WebView2Loader.dll`）只要存在就一律改名为 `<名>.<旧版本>.old`（旧版本取自 `crew-desktop.exe` 的 FileVersion；不论是否在运行；运行中的 exe 与已加载的 dll 能改名、不能覆盖；改名的文件就是回滚用的备份），成功后删掉能删的 `*.*.old`，`setup.exe /S /D=<目录>`，任何一步失败都把全部改名的文件改回；安装成功后不再回滚；把安装目录加进用户 PATH（`-NoModifyPath` 不加；出错只警告）。
- `desktop/installer/crew.nsi`：卸载时删 `$INSTDIR\*.*.old`；安装 / 卸载 `LICENSE` 与 `THIRD-PARTY-LICENSES.txt`（stage 里有才装，`!if /FileExists`；由 `release.sh` 放进 stage）。

#### 4.41.5 CLI `crew update`

- `crew update [--check] [--json] [--version <x.y.z>]`。退出码：0 成功 / 已是最新 / `--check` 不论有无新版；1 不能替换（源码构建、目录不可写、Windows 上不在 app 安装目录）或清单 `schema` 不认识；2 用法错误；3 下载、安装脚本失败或装完版本没变。
- `--check --json` 输出 `UpdateCheck`，更新时 `--json` 输出 `UpdateResult`；字段见 ADR 0012 §3.6。`UpdateCheck.notes: string|null` 来自清单，清单没有就是 `null`；`--check` 的人读输出在有新版且 `notes` 非空时，结论行（与源码构建的 `note:` 行）之后空一行、打印 `notes`（stdout；除换行、制表符外的控制字符先去掉，防终端转义序列）；没有新版不打印。
- 新环境变量 `CREW_RELEASES_URL`（换下载前缀，只认 `https://`、`file://`）与 `CREW_BUILD_CHANNEL`（编译期；调试构建也在运行时读，给测试用）登记进 `hc::CREW_ENV_VARS`（`arch_tests::crew_env_literals_are_listed`）。
- 更新 = 用 `infra::fetch` 下载 `v<目标>` 的安装脚本到私有临时文件，带 `--dir <当前程序所在目录>`（Windows `-InstallDir`）运行，期限 10 分钟，装完 `<exe> --version` 必须是目标版本。

#### 4.41.6 serve 与外壳

| 路由 | 线程 | 回复 |
|---|---|---|
| `GET /api/update` | 读池，不联网 | 200 `UpdateView`（`build`、`current`、`exe`、`updatable`、`problem`、`job`） |
| `GET /api/update/latest` | 读池（最长约 25 秒） | 200 `UpdateCheck`（与 `crew update --check --json` 逐字段相同）；网络或清单错误 502 `{error, hint}` |
| `POST /api/update` | 写线程判断并启动 `infra::job`，立即返回 | 202 `UpdateView`；body 只能是 `{}`；不能替换、已有任务、serve 在 app 安装目录里（本机模式）都是 409 带 hint |

- 事件 `{"topic":"update"}`；`API_LEVEL` 按 §4.31.3 升一号。2026-12-14 `UpdateCheck.notes` 只是 `GET /api/update/latest` 回复里加字段，按 §4.31.3「回复里只加字段不升」**不升** `API_LEVEL`（请求体没变；旧页面不读这个字段，新页面打旧 serve 拿到的 `notes` 缺省，按 `null` 处理）。
- **给页面的契约（`notes`，由 fe-impl 另做）**：`GET /api/update/latest` 的 `notes` 是 `string | null`，缺省或 `null` = 没有日志，页面只显示 `notes_url` 链接；只在 `newer = true` 时显示，且只有这一版（最新版）的日志，不拼中间版本。字符串 ≤ 16384 字节，Markdown 子集：`### ` 三级子标题（`Added` / `Changed` / `Fixed` / `Removed` / `Upgrade notes`）、`- ` 无序列表（可续行缩进）、行内代码 `` `x` ``、`**粗体**`、`[文本](url)` 链接、段落；**其余语法（HTML、图片、表格等）一律按纯文本显示**（发布脚本不检查 CHANGELOG 用了什么语法），渲染器不要启用原始 HTML；链接只认 `https://`，点击交给外壳在外部浏览器打开（与 `notes_url` 同一条路，不在 app 页面内跳转），其他协议（`javascript:`、`file:` 等）当纯文本显示（CSP：不用 `innerHTML`，用 React 元素渲染或纯文本回退）。外壳不解析也不转发特别处理，照常搬运 JSON。英文原文，不翻译。
- 外壳 `desktop/src/update.rs`（外壳与 `install.ps1` 也认 `CREW_RELEASES_URL`，给发布前用本地产物做真机验收）：`get_desktop` 加 `appVersion`、`appUpdatable`；新命令 `update_app({version})`（只给 `crew` 窗口）：版本三段数字，System32 `curl.exe` 下载该版 `install.ps1`，脱离地运行 `-Version <v> -InstallDir <外壳目录> -WaitPid <pid> -Relaunch`，起来后按托盘「退出」的路径退出；外壳只允许已安装的发布构建更新，拒绝并发启动，失败后允许重试；`update_app` 失败返回含 `message`、`hint` 和 `stderr` 的 `Problem`。外壳不解析清单。`get_backend` 的 API 不一致失败包含 `apiMismatch: { appApi, serveApi, serveVersion }`，版本不存在时为 null，其他失败省略该字段。
- 页面 `web/src/shell/update.ts`（纯函数）定顺序：本机模式只 `update_app`；WSL 模式先 `POST /api/update` 成功再 `update_app`。检查时机：拿到 serve（`ready` 与每次 `backend-restarted`）后查一次 `GET /api/update/latest`，之后每 24 小时一次，只显示入口、不自动安装；CLI 不自动查。

#### 4.41.7 验收（短名，实现时改完整写法）

- `make release-test`（`scripts/release-test.sh`，临时仓库 + bare 远端 + 假 gh / 假 curl / 记录 push 的 git 包装；已实现）：`scripts/release-test.sh::gate_refuses_without_a_tty`、`scripts/release-test.sh::gate_refuses_a_wrong_answer`、`scripts/release-test.sh::gate_accepts_the_typed_version_then_publishes_in_order`、`scripts/release-test.sh::release_script_gate_refuses_without_a_tty`、`scripts/release-test.sh::release_script_gate_does_not_read_the_answer_from_stdin`、`scripts/release-test.sh::release_script_gate_publishes_only_for_the_typed_version`、`scripts/release-test.sh::release_script_gate_ignores_a_piped_answer_when_a_tty_exists`、`scripts/release-test.sh::an_interrupt_at_the_gate_keeps_the_local_commit_and_tag`、`scripts/release-test.sh::resume_after_an_upload_failure_reuploads_with_clobber`、`scripts/release-test.sh::resume_skips_what_the_remote_already_has`、`scripts/release-test.sh::a_failed_check_undoes_the_local_commit_and_tag`、`scripts/release-test.sh::a_signal_during_the_checks_undoes_the_local_commit_and_tag`、`scripts/release-test.sh::a_build_that_changes_tracked_files_is_refused`、`scripts/release-test.sh::abort_refuses_once_the_tag_is_pushed`、`scripts/release-test.sh::abort_undoes_what_was_never_pushed`、`scripts/release-test.sh::abort_refuses_when_origin_cannot_be_read`、`scripts/release-test.sh::preflight_points_at_abort_when_an_earlier_run_left_its_commit`、`scripts/release-test.sh::version_must_be_three_numbers_and_newer`、`scripts/release-test.sh::versions_in_the_five_places_must_agree`、`scripts/release-test.sh::bump_changes_exactly_five_files`、`scripts/release-test.sh::empty_unreleased_refuses_to_publish`、`scripts/release-test.sh::preflight_for_publish_needs_main_public_and_in_sync`、`scripts/release-test.sh::make_environment_cannot_change_the_stages`、`scripts/release-test.sh::wsl_is_decided_by_the_kernel`、`scripts/release-test.sh::missing_platform_is_listed_in_the_summary_manifest_and_notes`、`scripts/release-test.sh::fixture_release_matches_the_checked_in_copy`、`scripts/release-test.sh::verify_rejects_tampered_and_dynamic_products`、`scripts/release-test.sh::verify_refuses_an_installer_without_the_license_files`、`scripts/release-test.sh::release_tree_has_the_github_layout`、`scripts/release-test.sh::macho_info_reads_cpu_and_code_signature`、`scripts/release-test.sh::script_usage_errors_exit_2`、`scripts/release-test.sh::manifest_notes_are_the_changelog_section_without_the_install_text`、`scripts/release-test.sh::notes_over_the_limit_are_refused_in_preflight`、`scripts/release-test.sh::notes_with_control_characters_are_refused_in_preflight`、`scripts/release-test.sh::crlf_changelog_gives_notes_without_carriage_returns`、`scripts/release-test.sh::checks_skip_install_test_win_outside_wsl`、`scripts/release-test.sh::dry_run_summary_records_the_install_test_win_skip`、`scripts/release-test.sh::check_all_is_check_release_native_plus_install_test_win`、`scripts/release-test.sh::install_notes_list_only_the_platforms_this_release_has`。`checks_skip_install_test_win_outside_wsl` 断言 WSL 下阶段 3 跑 `make check-all`/`make i18n-release-check`/`make win-test`，非 WSL 下跑 `make check-release-native`/`make i18n-release-check` 并在 checks 里写 `install-test-win: not run (not WSL)` 与 `win-test: not run (not WSL)`；`dry_run_summary_records_the_install_test_win_skip` 用假 make 走完整干跑，核对摘要里出现该行、退出码 0、HEAD 与 tag 复原。`check_all_is_check_release_native_plus_install_test_win` 断言 `check-all` 的依赖正好是 `check-release-native install-test-win`（`check-release-native` 不含 `install-test-win`），两边依赖不同步时变红。`install_notes_list_only_the_platforms_this_release_has` 断言没有 macOS 资产时 `notes.md` 的「Install」段只写 `Linux`（与「Missing platforms」列的 macOS 一致），有 macOS CLI 资产时写 `Linux and macOS` 且无「Missing platforms」段。`manifest_notes_*` 断言（含经 `rel_assemble` 走一遍第 5 阶段）清单的 `notes` 等于 CHANGELOG 本版小节（无标题行、无首尾空行）、不含「Install」「Missing platforms」、而 `notes.md` 含两者；`scripts/release-test.sh::notes_with_control_characters_are_refused_in_preflight` 断言 CHANGELOG 小节里除换行、制表符外的控制字符（含 ESC，C1）预检 exit 1 并给 hint（`crew update --check` 把 `notes` 打到终端，`UpdateCheck::render()` 同样过滤这些字符；`--json` 与 serve 原样透传），`scripts/release-test.sh::crlf_changelog_gives_notes_without_carriage_returns` 断言 CRLF 的 CHANGELOG 取出的正文无 `\r`、无首尾空行。`notes_over_the_limit_*` 断言 16384 字节通过、16385 字节 exit 1 且 hint 指向 `notes_url`。`release_script_gate_*` 三条跑 `release.sh --resume`：无终端、stdin 给对答案但无终端（都 exit 1，远端 refs 不变、push 日志空、gh 只被问了 `auth status` 与 `repo view`）、伪终端里答错 / 答对（顺序与 argv）；删掉 release.sh 的 `rel_gate` 调用或让闸门改读 stdin，这几条都会红。闸门拒绝的 lib 级用例同样断言 refs、push 日志、gh 日志。runner 要求本文件里的测试、PLAN 这一行列的名字与实际跑过的条数三者一致，漏跑即失败。`fixture_release_matches_the_checked_in_copy` 比对 `tests/fixtures/release/`，重写用 `bash scripts/release-test.sh --update-fixture`；`release_tree_has_the_github_layout` 对应 `rel_stage_release_tree`。
- `make install-test`（`scripts/install-test.sh`，`file://` 假 release；`CREW_RELEASES_URL` 换掉的是 `https://github.com/singlebase-us/crew/releases` 这一段，其下 `latest/download/<资产>`、`download/v<版本>/<资产>` 不变）：`scripts/install-test.sh::installs_into_an_empty_dir`、`scripts/install-test.sh::reinstall_replaces_atomically`、`scripts/install-test.sh::installs_a_given_version`、`scripts/install-test.sh::sha256_mismatch_leaves_the_target_untouched`、`scripts/install-test.sh::unsupported_platform_lists_the_supported_ones`、`scripts/install-test.sh::upgrades_the_crew_already_on_path`、`scripts/install-test.sh::warns_when_another_crew_comes_first`、`scripts/install-test.sh::installs_into_the_default_dir`、`scripts/install-test.sh::upgrades_falls_back_to_the_default_dir_when_the_path_crew_is_not_writable`、`scripts/install-test.sh::installs_when_piped_to_sh`、`scripts/install-test.sh::help_prints_usage_even_when_piped`、`scripts/install-test.sh::installs_into_crew_install_dir`、`scripts/install-test.sh::a_release_without_this_platform_is_reported`、`scripts/install-test.sh::a_downloaded_crew_that_does_not_run_leaves_the_target_untouched`、`scripts/install-test.sh::other_schemes_are_refused`；`make install-test-win`（WSL 里经 interop 调 `powershell.exe`，不装东西，完整安装在真机清单）：`scripts/install-test-win.sh::dry_run_prints_the_plan`、`scripts/install-test-win.sh::sha256_mismatch_is_refused`、`scripts/install-test-win.sh::unknown_manifest_schema_is_refused`、`scripts/install-test-win.sh::a_release_without_the_windows_app_is_reported`、`scripts/install-test-win.sh::a_missing_release_exits_3`、`scripts/install-test-win.sh::a_failing_setup_puts_every_old_file_back`、`scripts/install-test-win.sh::setup_that_wrote_new_files_and_failed_is_rolled_back`、`scripts/install-test-win.sh::a_setup_that_leaves_a_crew_that_does_not_report_its_version_is_rolled_back`、`scripts/install-test-win.sh::missing_option_values_are_usage_errors`。`install-test`、`release-test` 进 `make check`（只要 sh、git、curl、tar、`script`，几秒），`install-test-win` 进 `make check-all`；非 WSL 时发布脚本改跑 `make check-release-native`（`check-all` 去掉 `install-test-win`），摘要写 `install-test-win: not run (not WSL)`。
- 单测（`src/update/`）：`update::manifest::tests::manifest_picks_the_asset_for_this_platform`、`update::manifest::tests::manifest_refuses_an_unknown_schema`、`update::plan::tests::plan_refuses_a_source_build_with_a_hint`、`update::plan::tests::plan_refuses_an_unwritable_dir`、`update::plan::tests::plan_refuses_windows_outside_the_app_dir`、`update::tests::installer_argv_is_exact`（unix 与 windows 两份完整 argv）；`infra::job` 的期限：`infra::job::tests::deadline_ends_the_script_and_its_children_in_a_pgid_group`、`infra::job::tests::deadline_ends_the_script_and_its_children_in_a_setsid_group`；`infra::fetch::tests::curl_argv_is_https_only`、`infra::fetch::tests::file_urls_only_from_the_override`。
- 集成 `tests/cli_update.rs`（`file://` 假 release + 假安装脚本，真 curl，不联网；`tests/cli_update.rs::check_reports_newer_and_exits_0` 断言有新版时结论后空一行打印 `notes`，`tests/cli_update.rs::check_without_notes_prints_only_the_verdict` 断言没有 `notes` 时只有结论、`--json` 里是 `null`）：`tests/cli_update.rs::check_reports_newer_and_exits_0`、`tests/cli_update.rs::check_json_has_the_documented_fields`、`tests/cli_update.rs::update_runs_that_versions_installer_into_the_exe_dir`、`tests/cli_update.rs::source_build_is_refused_with_a_hint`、`tests/cli_update.rs::network_failure_exits_3_with_hint`、`tests/cli_update.rs::installer_that_leaves_the_old_version_exits_3`。
- 集成 `tests/serve_update.rs`：`tests/serve_update.rs::latest_matches_cli_json`（含 `notes`）、`tests/serve_update.rs::latest_has_null_notes_when_the_manifest_has_none`、`tests/serve_update.rs::post_starts_a_job_and_sends_update_events`、`tests/serve_update.rs::post_is_409_for_a_source_build`、`tests/serve_update.rs::post_is_409_inside_the_app_dir`、`tests/serve_update.rs::post_body_with_fields_is_400`。
- 外壳单测：`update::tests::update_app_argv_is_exact`、`update::tests::update_app_takes_only_three_numbers`、`update::tests::installer_is_started_without_a_window_and_never_detached`（创建标志只有 `CREATE_NO_WINDOW`；`make install-test-win` 的 `the_updater_flags_really_run_a_powershell_script` 从 `update.rs` 读 `SPAWN_FLAGS`，用同一个值真起 `powershell.exe -File`，探针必须写出文件）、`update::tests::app_updatable_only_for_an_installed_release_build`、`update::tests::update_start_rejects_concurrent_calls_and_retries_after_failure`；现有 `tests::capabilities_grant_the_windows_the_least_they_need` 加 `update_app`。
- 前端（`update.test.ts`）：`web/src/shell/update.test.ts::wsl mode updates crew in the distro before the app`、`web/src/shell/update.test.ts::a failed distro update leaves the app alone`、`web/src/shell/update.test.ts::native mode only updates the app`、`web/src/shell/update.test.ts::a source build shows the reason instead of a button`、`web/src/shell/update.test.ts::a lost job or a restarted serve means the outcome is unknown`、`web/src/shell/update.test.ts::the blocked reason names the side that cannot update`、`web/src/api/update.test.ts::an update view with a wrong shape is refused`、`web/src/shell/update.test.ts::starting to follow a job voids a refresh that was already in flight`。
- arch_tests：新增 `arch_tests::release_versions_match`（已实现）；已有 `arch_tests::desktop_expects_the_served_api_level`。
- 真机（verifier）：Windows 上 app 与员工 `crew mcp` 开着时从 app 更新；从 CLI 更新；卸载后安装目录删干净；WSL 模式两侧一起升；断网；sha 不符；第一次公开后在新发行版与新 Windows 用户上跑一行命令。

#### 4.41.8 实施拆分（估算，不是实测）

| 步 | 内容 | 谁 | 依赖 | 验收 | 估算 |
|---|---|---|---|---|---|
| UP0 | 本节、ADR 0012（已接受）、DESIGN 第 39 条合入 | Commander | — | `make test-lib M=arch_tests` | — |
| UP-R | #460：`scripts/release.sh`、`scripts/release/lib.sh`、`make dist` / `publish` / `dist-linux` / `dist-windows` / `dist-macos`、`CHANGELOG.md`、`LICENSE`（MIT）、`THIRD-PARTY-LICENSES.txt` 生成、`release_versions_match`、`make release-test` | be-impl → be-review | UP0 | `make release-test`、`make dist V=<v>` 完整跑通、`make check` | 2.5 人日 |
| UP-I | #461：`install/install.sh`、`install/install.ps1`、NSIS 删 `*.old`、`make install-test` / `install-test-win` | be-impl → be-review | UP0（只依赖清单格式，与 UP-R 并行） | `make install-test`、`make install-test-win` | 2 人日 |
| UP1 | #462a：抽 `infra::fetch`、`infra::job`（hc 的测试名随之改，PLAN §4.37.6 同步） | be-impl → be-review | UP0 | `make test-lib M=hc`、`make test-file T=serve_hc`、`make check` | 1 人日 |
| UP2 | #462b：`src/update/`、`crew update`、三条路由、`API_LEVEL` / `EXPECTED_API` | be-impl → be-review | UP1；端到端联调等 UP-I | `make test-file T=cli_update`、`make test-file T=serve_update`、`make check` | 2 人日 |
| UP3 | #462c（新卡）：外壳 `update_app`、`get_desktop` 两个字段、capability | be-impl → be-review | UP2 的路由形状 | `cargo test -p crew-desktop`、`make check-all` | 1 人日 |
| UP4 | #463：设置页、左栏入口、失败屏按钮（先 demo 给用户看） | fe-impl → fe-review | UP2、UP3 的形状（可先用 mock） | `make check-web`、`make check` | 2 人日 |
| UP5 | #464：README 一行安装与更新、「许可证」一节改为 MIT、`docs/dev/release.md` 发布手册、teamup 合并步骤加 CHANGELOG、`crew update` 进 teamup | Commander / docs | UP-R、UP2 | `make i18n-release-check` | 1 人日 |
| UP6 | 真机清单（新卡）：两次 `make dist` 的产物当本地 release（`CREW_RELEASES_URL=file://…`），走一行安装与 0.1.0 → 0.1.1 自更新 | verifier | UP4 | 截图、日志，逐条通过 / 不通过 | 1 人日 |
| UP7 | 用户把仓库改为公开，本人执行 `make publish V=0.1.0`；UP5 同时合入 | 用户 | UP6 | `releases/latest/download/sha256.sum` 与本地相同；新 WSL 发行版与新 Windows 用户上一行命令装成 | — |

合计约 12.5 人日。第一次 `make publish` 由用户本人执行，在 UP6 通过之后（第一个公开版本 0.1.0 就带自更新）；评审与验收阶段只跑 `make dist`。**回滚**：各提交独立 revert，`API_LEVEL` 跟着退；已公开的 release 只改回草稿、不删 tag。


## 5. 测试策略

### 5.1 组织

| 层 | 位置 | 测什么 | 约束 |
|---|---|---|---|
| 单元测试 | 各模块内的 `#[cfg(test)] mod tests` 或同名目录下的 `tests.rs` | 纯函数：路径匹配、project-key、凭据、标题平移、argv 拼接、TOML 转义、额度 | 不启动进程；需要文件的用 `tempfile::TempDir` |
| 集成测试 | `tests/cli_<命令>.rs`、`tests/serve_*.rs` | 编译出来的 `crew` 二进制：参数、退出码、stdout/stderr、`--json` 的结构、文件副作用 | 只能通过 `tests/common` 的 `Sandbox` 启动 |
| 并发测试 | `tests/cli_mem_concurrency.rs` | 多进程写同一员工 | 同上 |
| 前端单元测试 | `web/src`、`desktop/ui/src`、`pi-extension/src` 下的 `*.test.ts` | 纯函数 | `make web-test`（`node --test`，不经打包） |
| 联调 | `scripts/e2e-run.sh`、`scripts/e2e-mcp.sh`、`scripts/e2e-history.sh`（只验 hc 的 `history` 语义，§4.26） | 真实 hc + 假 agent | 独立的 HC_SESSION，不进 `cargo test` |
| Windows 测试 | `scripts/win-test.sh`、`scripts/win-e2e.sh`（§4.11）、`scripts/win-shell-e2e.sh`（§4.26 WB1-Win） | 交叉编译的测试二进制、真实 hc.exe + 假 agent | 在 WSL 里运行；不进 `cargo test`；只删自己建的目录和终端 |
| 试点 | 人工 | 真实 agent + 模型 | 用户批准后才做 |

每个子命令至少覆盖三种情况：成功路径、一条拒绝路径（exit 1 且有 `hint: `）、`--json` 的结构（如果该命令支持）。

### 5.2 隔离（不碰真实 home）

`Sandbox::new()` 创建一个 TempDir，在里面建 `home/`、`crew/`、`repo/`（`git init`）。之后启动的所有 `crew` 子进程都：

- `env_clear()` 后只放回 `PATH`，并设置 `HOME=<tmp>/home`、`CREW_HOME=<tmp>/crew`、`CREW_HC=<target>/debug/examples/fake-hc`、`FAKE_HC_LOG=<tmp>/hc.log`、`GIT_CONFIG_NOSYSTEM=1`、`GIT_CONFIG_GLOBAL=/dev/null`；测 hc 查找与安装（§4.37）的用例用 `without_hc()` 去掉 `CREW_HC`、用 `path(…)` 覆盖 PATH（宿主 PATH 上可能有开发者自己的 hc）；
- `current_dir` 指向 `<tmp>/repo`；
- unix 上再设 `TMPDIR=<tmp>/tmp`（用来检查 Linux 不写提示文件）；Windows 上（W0 的实测事实）设 `TEMP`、`TMP`（提示文件落在沙箱里，§3.6），另加 `SystemRoot`、`USERPROFILE`、`PATHEXT`，`GIT_CONFIG_GLOBAL=NUL`；
- `crew` 和假 hc / 假 agent 的位置按 `current_exe()` 定位（§4.11）。

这样代码里的 `std::env::home_dir()` 拿到的也是临时 home。集成测试只能通过 `Sandbox` 启动 crew，测试里不得直接调用 `Command::new(env!("CARGO_BIN_EXE_crew"))`。

### 5.3 假 hc、假 agent

- `tests/fixtures/fake_hc.rs`（Rust `[[example]]`，构建为 `target/debug/examples/fake-hc`，Linux 与原生 Windows 共用）：把 argv 用 NUL 分隔追加到 `$FAKE_HC_LOG`，每次调用之后再写一个分隔标记 `__CALL__`。
  - `run`：输出 `$FAKE_HC_RUN_REPLY`，默认 `{"address":"t9","name":"<--name 的值>","state":"live"}`。
  - `ls`：输出 `$FAKE_HC_LS_REPLY`，默认 `{"terminals":[]}`；带 `--label` 且设了 `$FAKE_HC_LS_LABEL_REPLY` 时输出它；带 `--all` 且设了 `$FAKE_HC_LS_ALL_REPLY` 时输出它。
  - `get <addr>`：输出 `$FAKE_HC_GET_DIR/<addr>.json`，没有这个文件就 exit 1。
  - `connect`：逐行读 stdin 上的 JSON-RPC 请求，每行原样作为一个记录追加在 argv 之后（读到 EOF 才写 `__CALL__`）；`hello` 回 `{}`，`terminal.run` 先发一条没有 id 的通知，再回 `$FAKE_HC_RUN_REPLY`，设了 `$FAKE_HC_RUN_ERROR` 时回 `{"error": <它的值>}`。
  - 设了 `FAKE_HC_EXIT` 就按它的值退出；同时设了 `FAKE_HC_EXIT_ON=<子命令>` 时只在该子命令上退出。
  - `--version` / `-V`：输出 `hc ${FAKE_HC_VERSION:-0.1.21}`（§4.37）。
- 测试读 `hc.log`，按 NUL 切开，**断言完整 argv**，包括系统提示原文。不用「包含某子串」这类弱断言。
- `tests/fixtures/fake_agent.rs`（构建为 `target/debug/examples/fake-agent`）：把 argv 用 NUL 分隔写到 `$FAKE_AGENT_LOG`，环境写到 `$FAKE_AGENT_LOG.env`，工作目录写到 `$FAKE_AGENT_LOG.cwd`，然后挂起 600 秒；`FAKE_AGENT_NO_WAIT` 非空时记录完就退出，退出码取 `FAKE_AGENT_EXIT`。提示文件参数后面是已存在的文件时（原生 Windows，§3.6），把内容复制到 `$FAKE_AGENT_LOG.prompt`，并在 stderr 打 `fake-agent: prompt <字节数> bytes fnv1a64=<十六进制>`。通过 `CREW_PI` 等变量注入。
- 单跑一个集成测试前要先 `cargo build --examples`。
- argv 拼接是 `run::plan()` 的结果，大多数断言在单元测试层完成；集成测试只验证「plan 的结果原样交给了 hc」。

### 5.4 端到端联调

联调脚本必须：使用独立的 `HC_SESSION` 和临时 XDG 目录；只 kill、rm 自己启动的终端；`hc server stop` 只停本脚本用隔离 `HC_SESSION` 起、并确认过是自己的那个 core（AGENTS.md「测试」末条；Windows 脚本的确认见 `scripts/lib/win-hc-session.sh`）；不调用模型。真实 agent 的试点由用户批准、Commander 主持。

### 5.5 发布前检查

`make release` 之前必须这些全部 exit 0：

```bash
make check-all              # 主 crate + 前端 + Windows 交叉 clippy + 桌面外壳
make i18n-release-check     # README.md 的英文译本不得过期（docs/i18n/README.md）
```

`i18n-release-check` 只看 `README.md` 第一行记的 `README.zh-CN.md` 哈希：它是安装入口，过期就不发。`docs/` 下只有中文，没有译本（DESIGN 第 21 条）。

### 5.6 开发期构建（2026-12-02）

所有 worktree 共用一个 cargo target（`$HOME/.cache/cargo-target/crew-rs`），开发中只编用到的（`make cli`、`dev-install`、`test-file`、`test-lib`、`check-web`），交付前才跑 `make check` / `check-all`；重型目标前有磁盘护栏（`MIN_FREE_GB`，默认 20）。规则与命令以 AGENTS.md「构建与磁盘」为准。共用 target 的正确性：`.cargo/config.toml` 的 `[env] BUILD_WORKTREE_ROOT`（`relative = true`，每个 worktree 一个值）加 `build.rs` / `desktop/build.rs` 的 `rerun-if-env-changed`，由 `scripts/shared-target-check.sh`（`make shared-target-check`，在 `make check` 里）检查；依据与实测在 `crew-rs-work/reports/2026-12-02-architect-build-hygiene.md`。worktree 里缺这份 `.cargo/config.toml` 时会继承主仓库那份，值就与主仓库相同、防护静默失效；仓库里这份已入库，基于 `main` 建的 worktree 自带（AGENTS.md「构建与磁盘」）。

## 6. 与旧版 crew 的关系（已删除）

旧版 `crew` 已废弃，本节不再保留。
