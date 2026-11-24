# crew-rs 设计

crew-rs 是自部署、轻量的 Agent 员工管理工具，定位为 **herdr 的团队层**：herdr 管终端和进程，crew-rs 管员工是谁、会什么、记得什么、怎么上岗。命令行入口是 `crew`。

状态：设计已定（2026-11-20）；2026-11-23 增补网页、桌面外壳与跨平台（改写第 1 条，新增第 12–16 条）；同日按 W0 实测定下原生 Windows 上的系统提示传法（新增第 17 条，改写第 16 条与「目录」一节的系统提示规则，用户决定）；2026-11-24 定下 codex 在原生 Windows 上按命令行长度放行（改写第 16 条，用户决定）；同日增补 crew 自带 skill 的安装（新增第 18 条，Commander 同意；三项待拍板按推荐定：标记格式 schema 1、开发机保留 skillshare 软链、不提供 --force）；2026-11-24 定下网页与桌面选择页改用 React + TypeScript + Vite（新增第 19 条，用户决定；只换实现方式，不改第 12 条的行为约定）。

架构图（一图一文件）：[入口](arch/01-entry.md) · [库往下：数据与进程](arch/02-lib-data-process.md) · [部署](arch/03-deploy.md) · [网页改记忆](arch/04-flow-edit-memory.md) · [桌面外壳启动](arch/05-flow-desktop-start.md) · [前端构建](arch/06-web-build.md)

## 决定

1. **没有常驻服务。** 入口是 CLI（`crew`）、stdio MCP（`crew mcp`，由 agent 拉起）和本机网页（`crew serve`）。`crew serve` 在前台运行，Ctrl-C 或关闭桌面外壳即退出；不做开机自启。三个入口都是薄壳，只调库，业务逻辑全部在库里。
2. **只管员工，不管任务。** 任务放在 Kanzo 等外部工具；上岗时派活内容只是一段文字。
3. **进程交给 herdr。** 上岗通过 `hc run` 启动，状态读取用 `hc get` / `hc wait`。crew-rs 不自己管 PTY。
4. **数据全部在全局目录，项目里不放任何文件。** 不污染项目上下文，也不会让客户可见的仓库带上内部数据。
5. **员工是全局还是项目专属，写在它自己的 `profile.toml` 里**，项目用路径直接标明。
6. **格式：TOML 管结构化数据，Markdown 管长文本。**
7. **每个员工必须指定一个 coding agent**（`agent = "pi" | "claude" | "codex"`），crew 按 agent 走对应的启动适配。**pi 是一等公民**，claude / codex 尽力兼容，缺的能力在 `crew agents` 里标明。
8. **记忆只有一层，员工自己写，crew 把关。** 条目可选带 `project` 路径，注入时按当前项目过滤。把关：单条长度、总量上限、凭据检测、改动日志、可撤销、写入加文件锁。
9. **安全边界实话实说。** 员工与 crew 同一系统用户，绕过 CLI 直接改文件是拦不住的；crew 的把关只防误操作。crew 不做沙箱。
10. **不管上岗产物。** 任务说明、报告、证据、日志都属于项目文件，由项目自己决定放哪；crew 不建 run 目录，也不保存它们。
11. **固定 skill 一律是追加的，不屏蔽 agent 自己发现的 skill。** 员工能看到 agent 的全部用户级 skill，加上分给它的。**每个 skill 只读一次**：agent 自己会扫描的目录（pi：`~/.pi/agent/skills`、`~/.agents/skills`；claude：`~/.claude/skills`；codex：`~/.agents/skills`、`~/.codex/skills`）里已有同名 skill 时 crew 不再传，只把 agent 发现不了的（私有 skill、其他路径）用 pi 的 `--skill`、claude 的 `--plugin-dir` 追加。codex 不能按会话加载额外目录（只扫描 `~/.agents/skills`、`~/.codex/skills` 等固定位置，往项目里放软链又违反第 4 条），所以 codex 员工的 `skills` 只能引用这些目录里本来就有的 skill，crew 只校验、不传参数；私有 skill 和其他路径由 `crew lint` / `crew run` 拒绝。员工的 skill 与 agent 自带的同名但不是同一份（按真实路径比较，skillshare 的软链算同一份）时，agent 只会用自带的，`crew run` 在 stderr 提示、`crew lint` 报告。
12. **人用网页，agent 用 CLI 和 MCP。** 网页覆盖人日常要做的事：查看员工、档案、记忆、交接、lint 和在岗实例，编辑记忆、档案、交接和 profile，招聘、归档。派活、看屏幕、发消息不进网页，仍由 Commander 用 `crew run` 和 hc 完成。CLI 是 Commander 和 pi 员工的接口，保持完整；`crew mcp` 只走 stdio，不提供 HTTP MCP，因为 HTTP 分不出调用者是哪个员工。
13. **网页只监听 127.0.0.1。** 启动时生成随机 token，打印在 URL 里（首次访问后换成 HttpOnly cookie）；每个请求校验 token、`Host`、`Origin`，写请求另有同源和自定义头校验。写操作走库里已有的锁、凭据扫描和日志，命中凭据不回显原文。
14. **crew 必须和数据、hc 在同一个系统里运行。** 浏览器或桌面外壳可以在别处（例如 Windows 上的外壳访问 WSL2 里的 `crew serve`），但不跨文件系统直接读写 `~/.crew`：9P（`\\wsl.localhost`）上文件锁和原子替换都不可靠（cc-switch 在这条路径上遇到过 `ReplaceFileW` 错误 50、SQLite 拿不到锁）。
15. **桌面 App 只是外壳。** 放在本仓库 `desktop/`（独立 crate），负责窗口、托盘、更新、选运行位置（本机 / 某个 WSL 发行版）；启动 `crew serve --port 0 --no-open`，用 WebView 打开它在 stdout 打印的地址。外壳不含业务逻辑，不依赖库 crate `crew`，也不读写 `~/.crew`。**用户不需要填 crew 的路径**：安装包自带同版本的 crew 可执行文件，本机模式直接用它；WSL 模式自动在发行版里找 crew-rs（登录 shell 的 PATH 和常见安装目录，用 `serve --help` 排除 Python 版），找不到才提示安装。手填路径只作为「高级」选项保留。
16. **支持的平台**：Linux、macOS、Windows 原生、Windows + WSL2。原生 Windows 的数据目录是 `%USERPROFILE%\.crew`；同一台机器上原生和 WSL 是两份独立数据，外壳让用户选，不做同步。**codex 员工在原生 Windows 上按长度放行**：codex 没有读提示文件的参数，系统提示只能走 argv，而 Windows 整条命令行只有 32767 个 UTF-16 码元（W0 实测单参数约 32 KB）。原生 Windows 上可以招聘 codex 员工；上岗时整条命令行在预算（30000 个 UTF-16 码元）以内就照常启动，超出就拒绝（exit 1，提示去 WSL2 里用或精简记忆、交接），**绝不截断**系统提示。`crew lint` 不检查预算：超预算在 `crew run` 调 hc 之前就失败、什么都没发生，报错已说明怎么办，lint 再算一遍只是重复，而且算不准带任务的派活。
17. **原生 Windows 上，pi、claude 的系统提示写临时文件，argv 只传路径；其他平台仍以文本参数传。** 文件放在 `%TEMP%\crew\`，靠用户临时目录的权限只给当前用户读写；`%TEMP%` 不在用户目录下时在 stderr 警告，照常启动。写之前过凭据扫描，命中就拒绝、什么都不写。文件的寿命跟实例走：实例结束后由下一次 `crew run` 清理（前台交互模式由 crew 在 agent 退出后立即删除）。它不是上岗产物（第 10 条），也不放进 `~/.crew` 或项目目录（第 4 条）。Linux、macOS（含 WSL2）的传法、argv 和 `--dry-run` 输出都不变；codex 在所有平台都以文本参数传（第 16 条）。由 PLAN §4.11 的 W1b 实现。
18. **crew 自带的 skill 由 crew 自己装进 agent 的用户级 skill 目录：只在用户明确操作时写，只动带 crew 标记的目录。** 第一版自带的只有 teamup（Commander 手册），内容编译进二进制，不依赖仓库路径；成员规程仍在上岗时注入系统提示（见「启动适配」），不做成全局 skill。装到哪：pi、codex 共用 `~/.agents/skills`，claude 用 `~/.claude/skills`；crew 不写 `~/.pi/agent/skills`、`~/.codex/skills`，那里已有同名 skill 时拒绝新装，保证每个 agent 只读到一份（第 11 条）。怎么装：复制目录，不建软链；先写进同一目录下的临时目录，再 rename 到位；目录里写 `.crew-skill.json` 标记，记版本和内容哈希，据此判断已装最新、可升级、被改过。同名目录没有 crew 标记（skillshare 的软链、用户自己的副本）时一律不碰，只显示「被其他来源占用」；卸载只删带标记且内容没被改过的。只装到 crew 所在系统里的 agent（第 14 条）：WSL 里的 crew 装 WSL 里的，原生 Windows 的 crew 装 `%USERPROFILE%` 下的，不跨文件系统写；网页标明当前是哪个系统。不需要 `~/.crew`，也不在 `crew run`、`crew serve` 启动时自动安装。入口是 `crew skills` 和网页的 Skill 页，MCP 不加。由 PLAN §4.13 实现。
19. **网页和桌面选择页用 React + TypeScript + Vite 写，构建产物不入库。** 后面要加 agent 协作图这类复杂视图，手写 DOM（原来的 `web/app.js` 1700 行）已经维护不动，这是重写的起因。pnpm 项目在仓库根；`web/dist/`、`desktop/ui/dist/`、`node_modules/` 都进 `.gitignore`；`make build` / `test` / `check` 先跑 `make web`，所以**编译 crew 需要 Node（≥ 22.12）和 pnpm**，缺产物时 `build.rs` 报错提示。产物仍由 `include_str!` 嵌进二进制，CSP 仍是 `default-src 'self'`（首页另加 style nonce），产物里没有内联脚本、没有 CDN。桌面外壳的 Rust 仍不依赖主 crate，`desktop/ui/` 只是同一个 pnpm 项目的第二个入口，`tauri.conf.json` 的 `frontendDist` 指向它的产物。页面清单与三人分工见 PLAN §4.14。

### 第 1、12–19 条的验证方式

| 决定 | 验证 |
|---|---|
| 1 三个入口都是薄壳 | `src/serve/` 不写业务判断：接口返回的 JSON 与对应 CLI 的 `--json` 逐字段一致（`tests/serve_api.rs` 的 `*_matches_cli_json`、`tests/serve_write.rs` 的 `*_match_cli` / `*_listed_by_cli`） |
| 1 前台运行、不常驻 | `crew serve --help` 没有 daemon / 自启类参数；`serve_prints_single_url_line` 起服务后杀掉子进程即结束 |
| 12 网页不派活、不读屏、不发消息 | PLAN §4.0「S3 不做」的 `git grep` 检查无输出 |
| 12 MCP 只走 stdio | `crew mcp --help` 没有端口参数；`src/mcp/` 只读写 stdin / stdout（`mcp::tests::stdout_only_protocol_lines`） |
| 13 只监听 127.0.0.1 + 校验 | `tests/serve_api.rs`：`missing_token_returns_401`、`bad_host_rejected`、`foreign_origin_rejected`；`tests/serve_write.rs`：`write_without_origin_rejected`、`write_without_custom_header_rejected`、`memory_secret_refused_without_echo`；`serve::guard::tests::*` |
| 14 不跨文件系统读写数据 | 外壳源码里没有数据目录路径：`git grep -n '\.crew\|wsl.localhost\|wsl\$' -- desktop/` 无输出（D1 验收） |
| 15 外壳不含业务逻辑 | `cargo tree -p crew-desktop -e normal --prefix none --format '{p}' \| grep '^crew-rs '` 无输出（外壳不依赖库 crate）；外壳拉起的命令行在 D1 测试里断言完整 argv |
| 16 支持的平台 | Linux：根目录三条检查命令；Windows 原生：W1 验收（PLAN §4.11：在 WSL 里交叉编译 `x86_64-pc-windows-gnu`，`cargo clippy --target x86_64-pc-windows-gnu --all-targets -- -D warnings` exit 0，`bash scripts/win-test.sh` 把 `cargo test --no-run` 的测试二进制拷到 Windows 临时目录运行全绿；`home::tests` 有 `%USERPROFILE%\.crew` 用例）；codex 在原生 Windows 上按长度放行：`run::tests::codex_prompt_within_windows_budget_allowed`、`run::tests::codex_prompt_over_windows_budget_refused_with_hint`（Linux 上也跑的纯函数测试），Windows 上的 `cli_hire::codex_hire_allowed_on_windows`、`cli_run::codex_within_budget_starts_on_windows`、`cli_run::codex_over_budget_refused_on_windows_no_hc_call`；WSL2：D1 在 Windows 上实际打开一次（截图）；macOS：暂无专门验证，见 PLAN §4.0。真实 agent 在原生 Windows 上上岗不在 W1 验证范围（见「以后再说」） |
| 17 原生 Windows 上系统提示写临时文件 | PLAN §3.6 的测试：`agent::tests::prompt_file_only_for_pi_claude_on_windows`、`promptfile::tests::*`（文件名、清理规则、`%TEMP%` 警告，纯函数，Linux 上也跑）；Windows 上的 `cli_run::windows_pi_prompt_file_matches_system_prompt`、`cli_run::windows_secret_in_prompt_refused_no_file_no_hc_call`、`cli_run::windows_hc_failure_removes_prompt_file`；Linux 不变：现有 `agent::pi::tests::argv_exact`、`agent::claude::tests::argv_exact`、`cli_run::*` 的期望值不改，另加 `cli_run::linux_run_writes_no_prompt_file`；`scripts/win-e2e.sh` 用真实 hc.exe 检查文件在实例结束后的下一次 `crew run` 被删 |
| 18 自带 skill 的安装 | 内容进二进制：`bundled::tests::teamup_files_match_repo_dir`（清单与 `skills/teamup/` 的文件一致）、`bundled::tests::version_read_from_frontmatter`；只装一份：`skillinstall::tests::pi_and_codex_share_agents_dir`、`cli_skill_install::install_once_into_agents_dir_for_pi_and_codex`、`cli_skill_install::install_refused_when_pi_dir_has_same_name`；原子安装与标记：`cli_skill_install::install_writes_files_and_marker`、`cli_skill_install::install_leaves_no_temp_dirs`；不碰外来内容：`cli_skill_install::install_refuses_foreign_dir_untouched`、`cli_skill_install::install_refuses_symlink_untouched`、`cli_skill_install::uninstall_leaves_foreign_untouched`、`cli_skill_install::install_refuses_modified_crew_copy`；不需要 `~/.crew`：`cli_skill_install::install_does_not_create_crew_home`；原生 Windows：`cli_skill_install::windows_installs_under_userprofile`（经 `scripts/win-test.sh`）；网页同 CLI：`serve_write::skills_install_matches_cli`、`serve_api::skills_status_matches_cli_json`；完整清单见 PLAN §4.13「验收」 |
| 19 前端用 React，构建产物不入库 | `git ls-files web/dist desktop/ui/dist node_modules` 无输出；从零构建：`git clean -xdf web desktop/ui node_modules && make check` exit 0；缺产物时 `cargo build` 报错并提示 `make web`（`build.rs`）；`tests/web_bundle.rs::index_html_has_no_inline_script`；`tests/serve_api.rs::app_js_served_with_js_content_type`（CSP 仍是 `default-src 'self'`）；`pnpm exec tsc --noEmit` exit 0 |

## 目录

```
~/.crew/                          （可用 CREW_HOME 覆盖）
  config.toml                     全局设置（含共享的 MCP 服务器池 [mcp.<名字>]）
  staff/<name>/
    profile.toml                  启动方式、范围、skill、评审线
    PROFILE.md                    档案正文（岗位、职责、做事方式）
    memory.toml                   记忆条目
    memory.log                    记忆改动日志（追加写，供撤销）
    skills/<skill>/SKILL.md       员工私有 skill
    mcp.toml                      员工私有 MCP 服务器（自动加载）
    handoffs/<project-key>.md     按项目的交接
```

系统提示：上岗时由 crew 现算，不进 `~/.crew`、不进项目目录（第 4、10 条）。Linux、macOS（含 WSL2）以文本参数传给 agent。原生 Windows 上 pi、claude 写成 `%TEMP%\crew\` 下的文件，argv 只传路径（第 17 条）；codex 在所有平台都以文本参数传。文件名、写入顺序和清理规则见 PLAN §3.6。

`project-key`：当前目录所在 git 仓库根路径的规范化形式（例如 `home-p3g4s-habimotion`）。

## profile.toml

```toml
name = "fe-dev"
title = "前端工程师"
agent = "pi"                      # 必填：pi | claude | codex
model = "magpie/group/ds-group"   # 可选，交给适配层翻译成对应 agent 的参数
reviews_to = "senior-be"          # 可选：评审线，不是指挥线
scope = "project"                 # global | project
projects = [                      # scope = "project" 时必填；某一级写 * 匹配任意目录名
  "/home/p3g4s/habimotion",
  "/home/p3g4s/habimotion-wt/*",
]
skills = [                        # 员工固定 skill：名字（在 skill 搜索路径里找）或绝对路径
  "code-review",
  "/home/p3g4s/.agents/skills/commit",
]
mcp = ["kanzo"]                   # 额外 MCP 服务器：按名字引用，先找私有 mcp.toml，再找 config.toml 的 [mcp.*]
args = []                         # 追加给 agent 的原样参数（逃生口，尽量不用）
```

规则：
- `scope = "global"` 的员工在任何目录都可上岗；`scope = "project"` 的员工只有当前目录落在 `projects` 某个路径下时才出现在 `crew staff` 里，也只有那时能上岗。
- 未知字段报错。

## memory.toml

```toml
[[entry]]
id = "7f3a"
text = "本机 zsh 的 ls 被别名成不存在的 lsd，脚本里用 command ls。"
project = ""                      # 空 = 所有项目；否则为路径（规则同 projects）
source = "fe-dev, habimotion, 2026-11-20"   # 自由文本：谁在什么情况下记的
created = 2026-11-20
until = ""                        # 可选过期日期
pinned = false                    # true 时员工不能改，只有人能改
```

上岗时注入：未过期、`project` 为空或匹配当前目录的条目。

## 启动适配

| 能力 | pi | claude | codex |
|---|---|---|---|
| 档案 + 记忆 + 交接进系统提示 | `--append-system-prompt <文本>`；原生 Windows：`--append-system-prompt <提示文件路径>` | `--append-system-prompt <文本>`；原生 Windows：`--append-system-prompt-file <提示文件路径>` | `-c developer_instructions=<文本>`（原生 Windows 上整条命令行超预算时拒绝上岗） |
| 固定 skill（追加） | 每个 `--skill <dir>` | `--plugin-dir <插件目录>` | 不传参数；只允许 codex 本来就扫描的目录里的 skill |
| 运行中改提示 / 工具 | pi 扩展 | 不支持 | 不支持 |
| 记忆工具 | `crew mcp` 或 pi 扩展 | `crew mcp` | `crew mcp` |
| 额外 MCP（追加） | crew 生成的扩展里 `pi.registerMcpServer`，`-e` 加载 | 并入 `--mcp-config` | `-c mcp_servers.<名字>.*` |

本次任务作为首条消息发送；档案、规程、记忆、交接进系统提示，压缩上下文不会丢。

**额外 MCP 是追加式的，结构与 skill 对应**：`config.toml` 的 `[mcp.<名字>]` 是共享池（对应 skill 搜索路径）；员工私有的 `staff/<name>/mcp.toml`（同样写 `[mcp.<名字>]`）自动加载（对应私有 `skills/`）；`profile.toml` 的 `mcp` 按名字引用。员工最终拿到的是 agent 自己的全局配置（例如 `~/.pi/agent/mcp.json`）加上 crew 追加的这些，crew 不屏蔽前者——只给少数员工用的服务器应放进 crew 的池子，不放进 agent 的全局配置。服务器字段：stdio 写 `command`、`args`、`env`；HTTP 写 `url`、`headers`。名字 `crew` 保留给记忆工具。

## 命令（第一版范围）

| 命令 | 作用 |
|---|---|
| `crew staff [name]` | 列出当前目录可用的员工 / 看单个员工 |
| `crew hire` | 新建员工（生成 profile.toml 与 PROFILE.md） |
| `crew run <staff> [--task <file>]` | 现算系统提示，按适配层拼参数，经 `hc run` 上岗；不带 `--task` 时在当前终端前台以该员工身份启动交互会话 |
| `crew revive [<实例>...] [--all]` | 机器 / WSL 重启后，把 `stopped_by_restart` 的员工按原员工、原 cwd、原实例名重新上岗并接回原会话（会话 ID 存在 hc label 上，PLAN §4.15） |
| `crew mem <staff> list/add/update/retire/undo` | 记忆读写（带把关） |
| `crew handoff <staff> --from <file>` | 保存当前项目的交接（来源文件由项目自己管） |
| `crew lint` | 检查数据目录：字段、引用的 skill 是否存在、记忆超限、凭据 |
| `crew agents` | 列出支持的 agent 与各自能力 |
| `crew mcp` | stdio MCP：员工读自己的档案 / 记忆，写记忆，写交接 |
| `crew skills status/install/uninstall` | 查看、安装、卸载 crew 自带的 skill（第 18 条） |
| `crew serve [--port N] [--no-open] [--exit-on-stdin-close]` | 本机网页（只绑 127.0.0.1，默认端口 7878，`--port 0` 由系统分配）：stdout 只打印一行带 token 的地址；`--exit-on-stdin-close` 时 stdin 关闭即退出（桌面外壳用，防止外壳被强杀后残留）；人在网页上查看与编辑员工、记忆、交接，招聘、归档 |

## 与旧版 teamup 的关系

旧版是 Python 的 `crew`（`/home/p3g4s/herdr-teampup`，数据在 `~/.config/teamup`）。两者命令同名，切换前不要同时放进 PATH；迁移脚本放到后续阶段。

## 以后再说

任务分级（`crew ask`）；`crew request` 申请帮手；从 teamup 迁移现有员工；字体打包进二进制；原生 Windows 和 WSL 两份数据之间的迁移 / 同步；原生 Windows 上超出命令行预算的 codex 员工（等 codex 有读提示文件的参数，或实测 `model_instructions_file` 配置键之后再议）；Linux / macOS 也改成文件传参（现在系统提示原文会出现在 `/proc/<pid>/cmdline`、`ps` 和 `hc get` 的 argv 里，见 PLAN §4.11 风险）；在原生 Windows 上实测真实 pi / claude 上岗（W1 只验证编译和测试，Windows 上没有装这三个 agent）；网页全文搜索的持久索引（现在的 `/` 只过滤员工列表；做全文搜索时，第一版在内存里按 mtime 重读，不落盘索引）；自带 skill 安装时跟随 `CLAUDE_CONFIG_DIR`、`CODEX_HOME` 等 agent 自己的目录覆盖变量（现在和第 11 条的扫描目录一样写死在 home 下）；一次操作同时装原生 Windows 和 WSL 两边（第 14 条不允许跨文件系统写，现在要在两个系统里各用各的 crew）；接管 skillshare 等其他工具分发的同名 skill。
