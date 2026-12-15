# crew-rs 工程约定

crew-rs 是 coding agent 团队编排器（命令 `crew`）：招聘员工、派活、汇报树与通信规则、验收、记忆，终端交给 herdr 的 `hc` 跑；crew app（`desktop/` + `web/`）是它的 Agentic IDE。设计见 `docs/DESIGN.md`，实施计划见 `docs/PLAN.md`，待定问题见 `docs/QUESTIONS.md`。改接口或数据格式之前，先改 DESIGN / PLAN，并取得 Commander 同意。

## 目录归属

| 路径 | 内容 | 规则 |
|---|---|---|
| `src/lib.rs` 及其下的库模块 | 核心逻辑（crate `crew`） | 所有业务判断都写在这里；按领域分目录，层号见 `docs/PLAN.md` §1，由 `src/arch_tests.rs` 检查（新增顶层模块要登记层号） |
| `src/main.rs`、`src/cli/` | CLI 薄壳 | 只做解析参数 → 调库 → 格式化输出，不写业务判断 |
| `src/mcp/` | stdio MCP 薄壳 | 同上；工具实现只调用库函数 |
| `src/serve/` | `crew serve` 的薄壳：`--stdio` 给桌面 app（PLAN §4.31），HTTP 只给测试和调试（PLAN §4.6–§4.9） | 同上；只做传输、安全校验、路由、序列化，接口 JSON 复用对应命令的 `--json` 结构，两种传输共用 `App::dispatch`；HTTP 每个请求先过 `serve::guard`（只绑 127.0.0.1、带 `Origin` 一律拒绝、token 只认 `X-Crew-Token`）；不提供网页、不嵌入前端产物（`arch_tests::main_crate_embeds_no_web_assets`） |
| `web/` | 员工界面（Vite + React + TypeScript；`src/` 是源码；`make web` 构建进 `desktop/ui/dist/`、由 crew app 打包，主 crate 不嵌入；只经 Tauri IPC 与外壳说话，PLAN §4.31） | **组件非必要不新建**：菜单、下拉、提示、开关、标签、折叠这类交互部件先用已引入的 `@radix-ui/react-*` 原语（样式只写在 `app.css`、挂 `data-state`），Radix 里没有的新包先在 PLAN §2 写理由，终端 / 分屏 / 协作图这类领域部件才手写；图标一律用 `lucide-react`，不手画（窗口按钮、`PinGlyph`、`FullscreenGlyph`，以及 `web/src/widgets/agentIcon.tsx` 里 pi / claude / codex 的品牌图标除外：用户 2026-12-08 要求，lucide 没有品牌标志，形状拷自 herdr-app 的 `defaults/icons/`（LobeHub icons 的 ClaudeCode / Codex 与 pi 项目，MIT），声明在 `web/NOTICE-agent-icons.txt`，由 `make web` 接进 `web/LICENSES.txt`；`web/src/arch.test.ts` 用 `<svg>` 出现即拦的方式盯住这张名单，协作图图例的连线 swatch 也在名单里，它不是图标；`web/src/widgets/CrewLogo.tsx` 是 crew 自己的 logo，用户 2026-12-09 定为项目 logo，源文件 `desktop/icons/crew-logo.svg`，与网页的块坐标由 `crewLogo.test.ts` 比对）；`web/src/arch.test.ts` 拦手写的 `role="tooltip"|"switch"|"tablist"|"tab"|"menu"|"menuitem"` 与成套组件库依赖，并要求 `DropdownMenu.Root` 一律 `modal={false}`、`@radix-ui/react-dropdown-menu` 一律 `import * as DropdownMenu`（模态那条路注入 `<style>`，严格 CSP 下被拦；实名导入会让检查看不见根节点）；构建走 `make web`（pnpm）；产物文件名固定（`app.html` / `app.js` / `app.css`）；CSP 不放宽：无内联脚本 / 样式、无 CDN、不拆 chunk、不用 `innerHTML`；`web/LICENSES.txt` 由 `make web` 从模块图生成、入库，不手改；源码结构与三人分工见 `docs/PLAN.md` §4.14；开发调试（热更新、mock、各平台）见 `docs/dev/frontend.md`（`make app-dev` / `app-mock` / `web-mock`），mock 代码只在 `web/dev/`、正式构建不得带（`web/bundle.test.ts`） |
| `web/src/i18n/` | 前端 i18n：`core.ts`（语言检测、复数、占位符、查词回退、`Intl` 格式化，不引词典）、`messages.ts`（网页的查词）、Provider、中文词典 `zh-CN.ts`；`desktop/ui/src/i18n/` 只共用 `core.ts`、带自己的 `zh-CN.ts`，桌面打包不带网页词典（DESIGN 第 21 条） | 英文是源，直接写在 `t("…")` 里；中文词典以英文原句为 key，缺了显示英文、不报错；改英文原句时顺手改词典 key；界面代码不写汉字、不用无参 `toLocale*()`，由 `scripts/i18n.mjs check` 检查（在 `make web-test` 里）；做法见 `docs/i18n/README.md`，英文写法与术语见 `docs/i18n/style.md`、`docs/i18n/glossary.md` |
| `web/src/workspace/`、`web/src/panes/`、`web/src/term/session/`、`web/src/keys/` | 工作区（标签页 + 分屏）的模型、注册表与视图；把页面注册成面板内容；终端会话服务（xterm、WebGL、WebSocket）；全局按键分发（PLAN §4.26） | import 方向按 PLAN §4.26 的依赖方向表，由 `web/src/arch.test.ts` 检查（`make web-test`）；`keydown` / `wheel` 监听只在 `keys/`，`new WebSocket` / `new Terminal` 只在 `term/session/`；例外表只能删不能加 |
| `desktop/` | Tauri 桌面外壳（独立 crate `crew-desktop`，workspace 成员，不在 `default-members`；PLAN §4.12、§4.31） | 管窗口、托盘、选运行位置、启动 `crew serve --stdio`，并**转发页面的 `/api/*` 请求与终端流**（只搬运，不解析所搬的 JSON，2026-12-03 用户决定）；不写业务判断，不依赖主 crate，不调用 hc，不读写 `~/.crew`；接口版本 `backend::EXPECTED_API` 与主 crate 的 `API_LEVEL` 必须相等（`arch_tests::desktop_expects_the_served_api_level`）。`desktop/ui/` 是同一个 pnpm 项目的入口，选择页与员工界面都构建进 `ui/dist/`（不入库），由 `tauri.conf.json` 的 `frontendDist` 指向 |
| `package.json`、`pnpm-lock.yaml`、`tsconfig.json`（仓库根） | 前端的 pnpm 项目与类型检查配置 | 新增前端依赖先写 `docs/PLAN.md` §2，再改 `package.json`；`pnpm-lock.yaml` 必须和 `package.json` 一起提交；`packageManager` 锁 pnpm 版本；`node_modules/` 不入库 |
| `src/agent/` | 各 agent 的启动适配 | 只有这里可以出现 pi、claude、codex 的参数名 |
| `src/hc/` | hc 客户端 | 只有这里可以调用 `hc` |
| `src/infra/fsutil.rs` | 原子写、追加、文件锁 | 只有这里可以写受管数据文件 |
| `prompts/` | 内置模板（`include_str!`） | 改占位符时同步修改 `src/launch/prompt.rs` 和测试；`template/<cn|en>/profile/*.md`（员工档案模板，按语言选，DESIGN 第 31 条）只许 `{name}` 一个占位符：头衔、agent、模型、推理强度、评审线、skill、MCP 由 crew 从 `profile.toml` 现算成「关于你」段（DESIGN 第 30 条），模板与 `PROFILE.md` 里都不许再写一份 |
| `tests/` | 集成测试、`common/`（Sandbox）、`fixtures/`（假 hc、假 agent） | 见“测试” |
| `install/` | 一键安装脚本 `install.sh`（Linux、macOS）、`install.ps1`（Windows），随 release 发（ADR 0012 §3.5，PLAN §4.41.4） | 不改用户的 shell 配置、不装 hc（只提示）、不替用户结束进程；下载必须校验 sha256，不符就拒绝、目标不动；错误带 `hint:`；测试是 `scripts/install-test.sh`、`scripts/install-test-win.sh`（`make install-test` 在 `make check` 里，`install-test-win` 在 `make check-all` 里），不联网、不碰真实 `~`（用 `CREW_RELEASES_URL=file://…`） |
| `scripts/` | 联调脚本 | 不进入 `cargo test` |
| `pi-extension/` | crew 自带的 pi 扩展（pi package）：Commander 模式（PLAN §4.20） | 只读 crew 自己的数据（`crew staff`、`crew brief`，以及 crew 从 teamup 手册切出的铁律段），不调用 hc、不读写 `~/.crew`、不拦截工具；判断写成 `src/commander.ts` 里的纯函数并在 `make web-test` 里测；`src/pi-shim.d.ts` 只放用到的 pi 类型 |
| `skills/teamup/` | Commander 操作手册（teamup skill）；由用户自行安装（例如 skillshare），crew 不安装、不管理（DESIGN 第 18 条，2026-11-24 撤销原方案） | 改 CLI 或数据格式时同步修改；命令和字段必须与 `crew --help` 一致；改了内容就升 `SKILL.md` 的 `version` |
| `.claude/skills/verify-crew/` | 项目内验证 skill：启动隔离的 crew、按 Feature Map 驱动 CLI 与网页、留证据（不进二进制，也不由 crew 安装） | 验证步骤随 UI 变化维护；证据一律写仓库外；pi 读它要显式 `--skill`（见其 `SKILL.md`） |
| `docs/` | DESIGN、PLAN、QUESTIONS、`arch/`（架构图，一图一文件）与以后的 ADR | 定稿后的 DESIGN 只能由用户或 Commander 修改 |
| `docs/coding_agents/` | 面向用户的 agent 支持手册：总览 `README.md` 与 `pi.md`、`claude.md`、`codex.md`（支持情况、MCP、skill、局限、注意事项） | 改 `src/agent/`、`crew agents` 的输出、MCP 或 skill 的落地方式时同步修改，并更新各文件顶部的「最后核对：<日期> / <commit>」 |
| `.crew/`（项目根的，不入库） | git worktree 的存放处：`.crew/worktrees/<slug>`（DESIGN 第 4 条） | 只放 worktree，不放任务、报告、证据、日志或员工数据（DESIGN 第 10 条）；必须写在项目的 `.gitignore` 里 |

只改分配给你的文件；需要改别的目录时，先回报 Commander。员工数据与运行产物只能在 `~/.crew`；项目仓库里只有 `.crew/worktrees/`（DESIGN 第 4、10 条）。

## 代码

### 依赖

- 只引入标准库做不好、或手写容易出错的 crate。允许的依赖和理由列在 `docs/PLAN.md` §2；新增依赖要先在 §2 写明理由和不选的替代方案，再改 `Cargo.toml`。
- 主 crate（`crew-rs`）不引入异步运行时（tokio 等）。不为一个函数引入一个 crate。测试专用的放进 `[dev-dependencies]`。
- **前端依赖不走 `Cargo.toml`**：react / react-dom / vite / typescript / `@codemirror/*` 等写在根 `package.json`，理由与不选的替代在 `docs/PLAN.md` §2。主 crate 不嵌入前端产物（打进 crew app），编译 crew 不需要 Node。
- **例外：`desktop/` 可以使用 tokio 和 Tauri；主 crate 仍然不行。** `desktop/` 的依赖同样先写进 PLAN §2 再改 `desktop/Cargo.toml`。验证：`cargo tree -p crew-rs -e normal | grep tokio` 无输出。
- 提交时 `Cargo.lock` 要和 `Cargo.toml` 一起提交。

### 格式与静态检查

交付前（交给评审、等待合并之前）必须全部 exit 0，用 `make check` 一次跑完；开发过程中只编、只测改到的部分（见下面「构建与磁盘」）：

```bash
make web            # pnpm install --frozen-lockfile && pnpm build；产物 desktop/ui/dist/ 不入库
pnpm exec tsc --noEmit
make web-test       # node --test 跑 web/src、desktop/ui/src、pi-extension/src 下的 *.test.ts（纯函数，不经打包），再跑 scripts/i18n.mjs check（界面代码无汉字、托盘译文长度）
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

- 前三条是前端（`make check` 里是 `web` + `web-check` + `web-test`）；`cargo test` 不读前端产物，只有 `cargo` 的机器也能编、能测主 crate。
- 后三条只检查主 crate，**不编译 `desktop/`**（它不在 `default-members`，Linux 上编译它要 webkit2gtk 系统库）。改了 `desktop/` 的提交另外要通过：

  ```bash
  cargo fmt --check -p crew-desktop
  cargo clippy -p crew-desktop --all-targets -- -D warnings
  cargo test -p crew-desktop
  ```

- 用默认的 rustfmt 配置，不加 `rustfmt.toml`。
- 干净 checkout 后第一次构建需要 Node ≥ 22.12 和 pnpm 10；`pnpm-lock.yaml` 变了就跑 `pnpm install`，不手改锁文件。改了 `desktop/ui/` 的提交也要跑 `make web`（第二个入口一起构建）。
- 不用 `#[allow(...)]` 压警告来让 clippy 通过。确实需要的，写成 `#[expect(lint, reason = "…")]` 并说明原因。
- 库代码不用 `unwrap()` / `expect()` 处理可能失败的 IO 或解析；测试里可以用。

### 输出约定

- **stdout 只输出结果**（人读文本，或 `--json` 时的 JSON）；进度、警告、错误都写 **stderr**。`crew mcp` 的 stdout 只写协议消息。
- 退出码：`0` 成功；`1` 校验失败 / 拒绝；`2` 用法错误；`3` 外部命令（hc、git、agent 二进制）失败。
- 列表和查看类命令都支持 `--json`，结构变化视为接口变更。

### 错误信息

调用方通常是 agent。每条错误都要说清：出了什么问题、涉及哪个文件或员工、**下一步怎么做**。

```
crew: staff fe-dev is not available in /home/u/kanzo (scope = project)
hint: run crew staff to list staff available here, or add this path to projects in profile.toml
```

Rust 用户可见文案只写英文（DESIGN 第 21 条），由 `arch_tests::user_text_has_no_han` 检查；面向 agent、保持中文的字面量登记在同文件的 `AGENT_FACING`。英文写法（message / hint 的大小写、标点、术语）见 `docs/i18n/style.md` 与 `docs/i18n/glossary.md`。

库的 `crew::Error` 必须带 `hint`，构造时就要传入。凭据命中时只报文件、行号和模式名，**不回显原文**。

### 数据写入

- 受管文件（profile.toml、PROFILE.md、memory.toml、memory.log）只能通过 `fsutil` 写入：同目录临时文件 → fsync → rename → fsync 目录。不得用 `std::fs::write` 直接覆盖。
- 修改某个员工的记忆前，必须先持有该员工的 `StaffLock`，按“读 → 校验 → 写日志 → 写文件”的顺序执行。
- 所有写入路径都要先过凭据扫描，命中就拒绝，什么都不写。
- 路径一律先取绝对路径再使用。系统提示、MCP 注册里出现的 crew 路径用 `std::env::current_exe()`，不依赖 PATH 查找（PATH 上同名的 `crew` 可能是别的程序）。

### 注释

只写“为什么这样做”。不写临时绕过的说明，也不留 TODO 式的应急代码；修根因。

## 构建与磁盘

2026-12-02 用户机器因各 worktree 的私有 cargo 缓存把 WSL 所在的 C: 写满而死机，起改为下面的做法（取代「每个分支开私有 `CARGO_TARGET_DIR`」）：

- **所有 worktree 共用一个编译缓存**：`CARGO_TARGET_DIR` 默认 `$HOME/.cache/cargo-target/crew-rs`。`make` 与 `scripts/lib/target-dir.sh`（各联调脚本、verify-crew）都自动用它；直接敲 `cargo` 前先 `export CARGO_TARGET_DIR=$HOME/.cache/cargo-target/crew-rs`，否则会在 worktree 里另建 `target/`。不再给分支开私有 target。
- **共用是安全的**：`.cargo/config.toml` 给每个 worktree 一个不同的 `BUILD_WORKTREE_ROOT`，`build.rs`、`desktop/build.rs` 盯住它，换 worktree 就重编本仓库的 crate（第三方依赖照常共用）。没有它时，cargo 会把别的 worktree 刚编好的产物当成本 worktree 的「已是最新」——不只 `web/dist`，Rust 代码也一样。检查：`make shared-target-check`（在 `make check` 里）。
- **worktree 放在 `<项目>/.crew/worktrees/<slug>`**（DESIGN 第 4 条，流程见「Git · worktree」），并确认它有自己的 `.cargo/config.toml`：仓库里这份已入库，worktree 基于 `main` 检出时自带，`relative = true` 指向它自己的根；只有 worktree 里缺这份时才会继承主仓库的，`relative = true` 解出的 `BUILD_WORKTREE_ROOT` 与主仓库相同，上面那条防护就静默失效（2026-12-02 实测：没有 `.cargo/` 的 worktree 拿到 `<主仓库>/./`）。检查：在该 worktree 里跑 `make shared-target-check`。编辑器与搜索排除 `.crew/`（VS Code：`files.exclude`、`search.exclude`、`files.watcherExclude`；rust-analyzer：`files.excludeDirs`），否则索引和文件监听随 worktree 数量翻倍。
- **编译和测试都用 make 目标，不直接敲 `cargo build` / `cargo test`**：`target/debug/crew`、假程序、测试二进制是各 worktree 共用的同一个文件，别的 worktree 在你编完、还没用完时重编，就会把它换成别的分支的（2026-12-02 实测两次：一次 `make check` 的 `serve_api` 拿到 desktop-wsl 编的 crew，一次网页验证测到旧前端）。make 里每条 cargo 命令都拿同一把锁（`flock`，`$CARGO_TARGET_DIR/.crew-build.lock`），「编」和「用」在同一次加锁里；直接敲 cargo 不拿锁，既可能被别人换掉，也可能换掉别人的。
- **要用 crew 二进制时用本 worktree 的副本**：`make cli` / `make examples` 编完在锁内把 crew 与假程序复制到 `$CARGO_TARGET_DIR/by-worktree/<worktree 名>-<路径 cksum>/`（`make cli` 打印路径；脚本里用 `scripts/lib/target-dir.sh` 的 `worktree_bin_dir`）。`make serve`、`make dev-install`、verify-crew 默认都用这份；不要直接用 `target/debug/crew`。
- **开发中只编用到的**（`make help` 列出全部）：

  | 场景 | 命令 |
  |---|---|
  | 改了 Linux CLI，要用 | `make cli`（只编 `crew`）；装到 `~/.cargo/bin` 用 `make dev-install`（复制调试版，不另编 release） |
  | 跑一个集成测试文件 / 一个模块的单测 | `make test-file T=cli_run` / `make test-lib M=memory::similar` |
  | 只改了前端 | `make check-web`（不编 Rust）；要在 app 里看效果再 `make desktop-check` 或装 app |
  | 要装 Windows 版 crew app | `make install-windows`（只编 Windows 侧的 `crew.exe` 与 `crew-desktop.exe` 并安装，不动 Linux 侧） |
  | 交付前 | `make check`；改了 Windows、桌面外壳、`src/hc/`、路径处理再加 `make check-all`，要在 Windows 上实测才 `make win-test` |

  前端产物按需构建：`desktop/ui/dist` 比前端源码新就不重跑 pnpm；要无条件重建用 `make web`。改前端不再让 crew 重编。
- **磁盘护栏**：重型目标（`check`、`check-all`、`win-*`、`install*`、`desktop-*`、`release`，以及 `cli`、`test-*`）开始前检查 `/`、target 所在的盘、WSL 下的 C:，任一可用空间低于 `MIN_FREE_GB`（默认 20 GB）就失败并给 hint。WSL 的 `/` 显示的是虚拟磁盘的上限，不是 C: 的真实剩余，所以两边都查。空间不够时：`make clean-cache`（只删 crew-rs 自己的编译缓存；`ALL=1` 连同各 worktree 遗留的 `target/`）、`make gc-worktrees`（列出分支已合并、工作区干净的 worktree，`CONFIRM=1` 才删，只删目录、不删分支）。

## 测试

常用命令都有 `make` 简写（`make help` 列出全部）：`make check` 就是上面「格式与静态检查」的全部命令加共用 target 检查与 `make install-test`（安装脚本测试）；`make check-all` 再加 Windows 交叉 clippy 和桌面外壳的检查，合并前用；`make verify` 用 verify-crew skill 起一个隔离的 crew 环境。

```bash
make test                         # 全部测试（会先按需构建前端与假程序）
make test-file T=cli_run          # 单个集成测试文件：先构建假程序，否则缺失会 panic、改过的假程序可能还是旧的
make e2e                          # 真实 hc + 假 agent 联调（scripts/e2e-run.sh）
```

- **测试隔离**：测试一律使用临时目录作为 `CREW_HOME` 和 `HOME`，绝不碰真实的 `~`、`~/.crew`、`~/.config/teamup`、`~/.pi`、`~/.claude`、`~/.codex`。集成测试只能通过 `tests/common` 的 `Sandbox` 启动 `crew`：它会 `env_clear()` 后只设置白名单变量。不得在测试中直接 `Command::new(env!("CARGO_BIN_EXE_crew"))`。手工验证同样用 `CREW_HOME=$(mktemp -d)`，不碰真实的 `~/.crew`。
- **前端产物**：`cargo test` 不读前端产物、不跑 pnpm、不联网；打包结果由前端的打包测试检查。
- **不调用真实外部程序**：hc 用 `tests/fixtures/fake_hc.rs`、agent 用 `tests/fixtures/fake_agent.rs`（Rust `[[example]]`，cargo 构建到 cargo 的实际输出目录（`cargo metadata` 的 `target_directory`，同时认 `CARGO_TARGET_DIR` 与 `.cargo/config.toml`）下 `debug/examples/fake-hc`、`fake-agent`），分别通过 `CREW_HC` 和 `CREW_PI` / `CREW_CLAUDE` / `CREW_CODEX` 注入。`cargo test` 不访问网络、不调用模型、不连接用户的 hc core。git 可以用，但仓库要建在临时目录里，并设置 `GIT_CONFIG_GLOBAL=/dev/null`。
- 参数拼接要断言**完整 argv**，不要用“包含某个子串”的弱断言。
- 每个子命令至少覆盖：成功路径、一条拒绝路径（exit 1 且 stderr 含 `\nhint: `）、`--json` 的结构（如果该命令支持）。
- 测试名要描述行为（`unknown_name_exits_1_with_hint`），并与 PLAN 中写明的验收测试名一致；PLAN 里写成 `模块::tests::名字`、`tests/<文件>.rs::名字` 的名字由 `arch_tests::plan_test_names_exist_in_code` 检查。前端测试写成 `naming.test.ts::shownName leads with the title and keeps the instance suffix`（路径也可写全成 `web/src/naming.test.ts`），`::` 后半截必须是文件里 `test("…")` 的原句、逐字一致（单引号也认；文件名短写时仓库里只能有一个同名文件，否则报），同一条检查在 `cargo test arch_tests` 里跑；改名要同步改 PLAN。
- 联调脚本必须使用自己的 `HC_SESSION` 和临时 XDG 目录，只清理自己启动的终端；**不得停用户的 core**：`hc server stop` 只允许停脚本自己用隔离 `HC_SESSION` 起的那个 core（`scripts/e2e-run.sh` 的 `cleanup` 就是这样，只看自己设的 `HC_SESSION`／`TEST_SOCKET`，不碰默认 session 和用户的终端；新加联调脚本照这个写），不确定这个 socket 是不是自己的就不停；不得改 pi、claude、codex 的用户配置。

## 文档

- 以中文为主；命令、路径、字段名保持原样。
- 文档中描述的命令和字段，必须与 `crew --help` 和实现一致；改了 CLI 就同步修改 PLAN 中对应的小节。
- 设计决定写进 `docs/`（以后的 ADR 放在 `docs/adr/`）；每个关键决定都要写明验证方式。
- mermaid 图要简单：一张图不超过约 10 个节点。

## Git

- 在分配给你的分支或 worktree 上提交；不 push，不合并到 main（由 Commander 合并），不打 tag。
- Conventional commit 风格（`feat:`、`fix:`、`docs:`、`test:`、`refactor:`、`chore:`）。**提交信息一律用英文**（标题与正文都是），面向英文社区；只有路径、标识符、`PLAN §N` 这类原文才保留汉字。**不要添加 Co-Authored-By 行**（项目的 `.claude/settings.json` 已关掉 Claude Code 的署名；`scripts/commit-trailers-check.sh` 在 `make check` 里查 `origin/main..HEAD`，命中即失败）。
- 一个提交只做一件事；交付的分支上每个提交都必须能通过“格式与静态检查”里的命令（交付前用 `make check` 验最后一个提交；改动跨了 Rust 与前端时，中间提交至少过 `make cli`、所改部分的 `make test-file` / `test-lib` / `check-web`）。
- 沙箱里 `.git` 只读、无法提交时，不要重试，也不要扩大权限：把改动留在工作区，在报告里列出文件，由 Commander 代为提交。

### worktree（标准流程）

一个 worktree 配一个实例、一条分支、一份报告，三处名字用同一个 slug（参考 Zed Delta 的「worktree 与 agent 线程配对」）：分支 `<type>/<slug>`、目录 `.crew/worktrees/<slug>`、实例名 `<staff>-<slug>`。Commander 的操作细节见 `skills/teamup/SKILL.md` §4；下面是所有人必须遵守的规则。

1. **建**：`git worktree add -b feat/<slug> .crew/worktrees/<slug> main`（在别的目录跑时写成 `git -C <主仓库根> worktree add …`）。基于 `main`，不基于当前分支；建之前先 `git check-ignore -q .crew` 确认 `.crew/` 被忽略（没被忽略就先在 `.gitignore` 里加）。路径必须落在 `<项目>/.crew/worktrees/` 下，不再往 `../<项目>-wt/` 放。slug 只用小写字母、数字、`-`（hc 终端名只收 `[a-z0-9_-]`）；`<staff>-<slug>` 超过 32 个字符时缩短 slug，三处一起改，不要只截实例名。
2. **派**：`crew dispatch <staff> --cwd <worktree 绝对路径> --task <任务文件绝对路径> --name <staff>-<slug>`。任务的「工作目录」写这个绝对路径；label 用 `crew.branch=<分支>`（`crew brief` 显示它，按分支找回终端也用这个）。worktree 的绝对路径就是终端的 cwd，不另打 label。
3. **交接 / 重启**：`crew revive` 按 cwd 接回原实例与分支；接不回时按 hint 用 `--cwd` + `--name` 重新派。worktree 被删了就别 revive：分支还在时 `git worktree add .crew/worktrees/<slug> <分支>` 重建同名目录再派。
4. **验收**：`crew accept <地址> --report <绝对路径>`。它不看 cwd，worktree 删了也能验收。
5. **合并**：Commander 合并分支；冲突由后合并的那条分支的成员在自己的 worktree 里 rebase，不在别人的 worktree 里改。
6. **清理**：合并后当次就删，别等下次——`git worktree remove .crew/worktrees/<slug>`（不加 `--force`：有未提交改动时 git 会拒绝，这是想要的），分支 `git branch -d <分支>`（只用 `-d`；未合并的先问 Commander）。不确定哪些能删时先 `make gc-worktrees` 列出「分支已合并、工作区干净」的，再 `CONFIRM=1 make gc-worktrees` 删目录（不删分支）。
7. **失败 / 中途放弃**：worktree 与分支都留着，不改不删；在任务文件里写明原因，交接给 Commander 决定。

- **禁止 `git clean -ffdx`**：`-fdx` 会跳过嵌套仓库，worktree 安全；`-ff` 会删掉整个 `.crew/`，worktree 全变 `prunable`、未提交改动丢失。清理构建产物用 `make clean-cache`，或进各自的 worktree 里删 `target/`。
- **不嵌套**：worktree 里不再建 worktree；一个实例只在自己那一个 worktree 里改。
- 别人的 worktree 只读：要改就派回它的实例，或等它合并后在自己的 worktree 里改。
