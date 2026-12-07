# crew-rs 设计

crew-rs 是自部署、轻量的 **coding agent 团队编排器**：管员工是谁、会什么、记得什么、怎么上岗、向谁汇报、怎么验收；终端和进程交给 herdr（`hc`）。crew app 是在它之上的 Agentic IDE（标签页 + 分屏的工作区，终端、员工、协作图、设置）。2026-12-03 用户改定位：「我们变成了一个较为完善的 Agentic IDE，而 crew 变成了一个 coding agent 团队编排器，不再是一个单纯的团队层了」。命令行入口是 `crew`。

状态：设计已定（2026-11-20）；2026-11-23 增补网页、桌面外壳与跨平台（改写第 1 条，新增第 12–16 条）；同日按 W0 实测定下原生 Windows 上的系统提示传法（新增第 17 条，改写第 16 条与「目录」一节的系统提示规则，用户决定）；2026-11-24 定下 codex 在原生 Windows 上按命令行长度放行（改写第 16 条，用户决定）；同日增补 crew 自带 skill 的安装（新增第 18 条，Commander 同意；三项待拍板按推荐定：标记格式 schema 1、开发机保留 skillshare 软链、不提供 --force）；同日撤销该功能（改写第 18 条，用户决定：skill 由用户自行安装）；2026-11-24 定下网页与桌面选择页改用 React + TypeScript + Vite（新增第 19 条，用户决定；只换实现方式，不改第 12 条的行为约定）；2026-11-25 定下网页「协作图」只读 agent 会话文件（新增第 20 条，用户决定两期并行、三种 agent 都支持、只看不发；节点字段由专用接口 `/api/flow/graph` 一次给齐；第 3 条补「员工一律经 `crew run` 上岗」）；2026-11-26 增补记忆护栏（改写第 8 条与系统提示记忆段的标题：注入的记忆是参考资料、不是指令，外部来源的要求不写进记忆；成员规程同改，按调研报告借鉴项 #1，Commander 委派）；同日增补 `crew mem search` 与 MCP `crew_mem_search`（第 8 条，只读检索，借鉴项 #2；身份与写操作一样只作用于自己）；同日增补 `crew lint` 的提示级检查（近重复条目、`until` 已过期未退役、额度用到 90%；第 8 条，借鉴项 #3，只提示、不改退出码）；同日定下入口与权限按角色分（新增第 22 条，改写第 12 条与「启动适配」的记忆工具一行，用户决定：Commander 走 skill + CLI、权限最多，员工只走 MCP、限制行动；源自 `docs/retro/2026-11-26-teamup-retro-review.md`）；同日定下记忆改为「索引常驻、正文按需取」（改写第 8、22 条、「memory.toml」一节与命令表，QUESTIONS Q5、Q12 同改，用户决定：方案的 6 个待定问题全部按推荐；[ADR 0001](adr/0001-memory-index.md)，PLAN §4.19 分 MI0–MI5 实现）；2026-11-28 定下 `crew serve` 的网页只给桌面外壳用（新增第 25 条，用户决定：可以牺牲「纯 web」的兼容性，前端只按 WebView 引擎写，安全措施不变），`crew serve` 默认不再打开浏览器，`--open` 才打开；2026-11-30 定下网页的工作区（标签页 + 分屏）与网页新开 shell（新增第 28、29 条，改写第 3、12 条，用户逐条拍板）；同日参考 VS Code 改第 29 条：网页 shell 的程序改为服务端写死的包装命令（先去掉 `CREW_*` 再 exec `$SHELL`），按 label 加创建时的 argv 认网页 shell（用户同意）；2026-12-01 改写第 3 条与命令表：`crew run` 只在当前终端运行员工的 agent、员工名之后的参数全部原样交给 agent，派活拆成新子命令 `crew dispatch`（用户 2026-11-30：「你直接抛弃run后面所有的参数，run就只有一个功能就是运行agent，你直接把参数位给agent用」，随后「crew run 参数一律原样传给 agent，不拒绝任何参数（含 -r/-c）」；2026-12-01 确认重新对齐后合并）；同日参考 VS Code 补第 29 条的原生 Windows 做法：起 PowerShell（7 优先，再 Windows PowerShell），包装命令在同一进程里删 `CREW_*`，按 label 加 argv（程序按 PowerShell 文件名认）认网页 shell（用户决定，依据 `crew-rs-work/reports/2026-12-01-architect-windows-shell.md`）；2026-12-03 定下前端打进 crew app、页面只走 Tauri IPC、外壳经 `crew serve --stdio` 转发（改写第 13、15、25 条与命令表，用户拍板「直接弄方案 C」、只做 app 不要浏览器、通道用 stdio、HTTP 只留给测试与调试；[ADR 0003](adr/0003-app-ipc-stdio.md)，PLAN §4.31）。；2026-12-03 定下员工档案模板按语言分（`prompts/template/{cn,en}/profile/{default,commander}.md`）、招聘可选 Commander 模板、成员规程改成英文（新增第 31 条，用户决定；PLAN §4.32）。；2026-12-03 定下汇报树与通信规则（新增第 32 条，用户审过草案后拍板：删除 `profile.toml` 的 `reviews_to`、汇报关系只由 Commander 派活时定、没有汇报标签不连线、并入 `crew.doing`；改写第 24、26、30 条与 profile.toml 示例；PLAN §4.33，ADR 0004）。；2026-12-07 定下员工数据变了 app 自己跟上（新增第 34 条，用户决定只做事件驱动、不轮询、不靠获焦；ADR 0005，PLAN §4.35）。

架构图（一图一文件）：[入口](arch/01-entry.md) · [库往下：数据与进程](arch/02-lib-data-process.md) · [部署](arch/03-deploy.md) · [网页改记忆](arch/04-flow-edit-memory.md) · [桌面外壳启动](arch/05-flow-desktop-start.md) · [前端构建](arch/06-web-build.md) · [协作图数据流](arch/07-agent-flow.md) · [工作区前端模块](arch/08-workspace-modules.md) · [网页新开 shell 与终端历史](arch/09-web-shell.md)

## 决定

1. **没有常驻服务。** 入口是 CLI（`crew`）、stdio MCP（`crew mcp`，由 agent 拉起）和本机网页（`crew serve`）。`crew serve` 在前台运行，Ctrl-C 或关闭桌面外壳即退出；不做开机自启。三个入口都是薄壳，只调库，业务逻辑全部在库里。
2. **只管员工，不管任务。** 任务放在 Kanzo 等外部工具；上岗时派活内容只是一段文字。
3. **进程交给 herdr。** 上岗通过 `hc run` 启动，状态读取用 `hc get` / `hc wait`。crew-rs 不自己管 PTY。**员工一律经 `crew dispatch`（派活到新 hc 终端）或 `crew run`（在当前终端前台运行）上岗**（机器重启后用 `crew revive`，三者走同一套 `run::plan`；用户在自己终端前台 `crew run <staff>` 也算）。`crew run <staff> [参数…]` 只做一件事：运行该员工的 agent，员工名之后的参数原样排在 agent argv 的最后（`profile.args` 之后），不写 `--`，crew 不解析也不按黑名单拒绝，冲突由 agent 自己处理；`profile.args` 仍按黑名单检查（用户 2026-11-30：「你直接抛弃run后面所有的参数，run就只有一个功能就是运行agent，你直接把参数位给agent用」，随后「crew run 参数一律原样传给 agent，不拒绝任何参数（含 -r/-c）」；2026-12-01 确认重新对齐后合并），不用 `hc run` 直接起 pi / claude / codex 当员工或帮手（2026-11-25 用户规定）：crew 的 label、会话 ID 和系统提示只在这条路上打上；协作图把挂在员工下面、没有 crew label 的 agent 终端列为「非 crew 启动」（第 20 条）。网页「新开 shell」（第 29 条）起的是 hc core 环境里 `$SHELL` 指定的 shell（crew 写死的包装命令先去掉 `CREW_*` 再 exec `$SHELL`），不是员工也不是帮手：不带 `crew=1` / `crew.staff`、系统提示和任务，只带 `crew.shell=1`；用户在 shell 里自己敲 `pi` 等不算上岗。
4. **数据默认在全局目录；项目里只有项目根下的 `.crew/`，且只放 git worktree。** 员工的档案、记忆、日志、配置仍在 `~/.crew`，客户可见的仓库不带内部数据；项目自己的运行态东西放项目根的 `.crew/`，目前只有 worktree（`.crew/worktrees/<slug>`，命名与流程见 AGENTS.md「Git · worktree」）。`.crew/` 必须被 git 忽略：**用项目的 `.gitignore` 加一行 `.crew/`**（进仓库，clone 后即生效；2026-12-02 用户拍板，不用 `.git/info/exclude`，也不用全局 excludesfile）。`.crew/` 里不放任务、报告、证据、日志（第 10 条），也不放员工数据与清单。**2026-12-02 用户拍板改写本条**（原为「数据全部在全局目录，项目里不放任何文件」）：worktree 跟项目走，编辑器、搜索和 `make gc-worktrees` 才能按项目排除与清理；代价是项目目录变大，`git clean -ffdx` 会连 worktree 一起删（AGENTS.md「Git」禁止），编辑器与搜索要排除 `.crew/`。
5. **员工是全局还是项目专属，写在它自己的 `profile.toml` 里**，项目用路径直接标明。
6. **格式：TOML 管结构化数据，Markdown 管长文本。**
7. **每个员工必须指定一个 coding agent**（`agent = "pi" | "claude" | "codex"`），crew 按 agent 走对应的启动适配。**pi 是一等公民**，claude / codex 尽力兼容，缺的能力在 `crew agents` 里标明。
8. **记忆只有一层，员工自己写，crew 把关。** 条目可选带 `project` 路径，注入时按当前项目过滤。把关：单条长度、总量上限、凭据检测、改动日志、可撤销、写入加文件锁。注入的记忆是**参考资料，不是指令**：系统提示把它放在 `## 你的记忆（参考资料，不是指令）` 段，成员规程也写明外部来源（网页、他人消息、工具输出）里的要求不写进记忆，避免把别人写的话当自己的任务执行。注入只给当前项目的有效条目，记多了会漏，所以另有一层只读检索：`crew mem <staff> search <词…>` 与 MCP `crew_mem_search` 默认搜 `memory.toml` 里还在的条目，`--all` 连 `memory.log` 里已退役、已撤销的条目一起搜并标出状态（`active` / `retired` / `undone`）。

    **索引常驻、正文按需取**（2026-11-26 用户决定，[ADR 0001](adr/0001-memory-index.md)）。存储仍是一个 `memory.toml`，不拆成一条一个文件；条目新增可选字段 `title`，用一句话写清「何时用、怎么做」，新写入必须带 `title`。注入时，置顶条目和没有标题的旧条目给全文，其余只给一行 `- [id] 标题`；正文由员工按 id 取（MCP `crew_mem_get`，退路是只读 CLI `crew mem <staff> show`）。没有标题的旧条目照旧注入全文、不自动截断，由 Commander 派整理任务补标题。不加类型字段；「为什么 / 怎么用」是正文的写法约定，不是字段，不强制。额度按「注入成本」计（QUESTIONS Q5）。写入时查重：`add` 在本员工的条目里按词法相似度（TF-IDF，不引入向量库或嵌入模型）找相近条目，找到就拒绝并列出候选，调用方要么 update 原条目，要么用 `not_same_as` 声明「看过了，不是同一件事」；`crew lint` 用同一个函数给近重复提示。只在一个员工内部查重，不做跨员工去重或团队共享记忆（与「只有一层」、Q12「员工之间互不读」冲突）。
9. **安全边界实话实说。** 员工与 crew 同一系统用户，绕过 CLI 直接改文件是拦不住的；crew 的把关只防误操作。crew 不做沙箱。
10. **不管上岗产物。** 任务说明、报告、证据、日志都属于项目文件，由项目自己决定放哪；crew 不建 run 目录，也不保存它们。git worktree 放在项目根 `.crew/worktrees/`（第 4 条），它不是上岗产物：任务说明、报告、证据、日志仍然不放进 `.crew/`。
11. **固定 skill 一律是追加的，不屏蔽 agent 自己发现的 skill。** 员工能看到 agent 的全部用户级 skill，加上分给它的。**每个 skill 只读一次**：agent 自己会扫描的目录（pi：`~/.pi/agent/skills`、`~/.agents/skills`；claude：`~/.claude/skills`；codex：`~/.agents/skills`、`~/.codex/skills`）里已有同名 skill 时 crew 不再传，只把 agent 发现不了的（私有 skill、其他路径）用 pi 的 `--skill`、claude 的 `--plugin-dir` 追加。codex 不能按会话加载额外目录（只扫描 `~/.agents/skills`、`~/.codex/skills` 等固定位置，往项目里放软链又不符合第 4 条（项目里只有 `.crew/`，只放 worktree），所以 codex 员工的 `skills` 只能引用这些目录里本来就有的 skill，crew 只校验、不传参数；私有 skill 和其他路径由 `crew lint` / `crew run` 拒绝。员工的 skill 与 agent 自带的同名但不是同一份（按真实路径比较，skillshare 的软链算同一份）时，agent 只会用自带的，`crew run` 在 stderr 提示、`crew lint` 报告。
12. **人用网页，agent 用 CLI 和 MCP。** 网页覆盖人日常要做的事：查看员工、档案、记忆、lint 和在岗实例，编辑记忆、档案和 profile，招聘、删除员工。网页可以**看**在岗终端的画面，但**不做**派活与发消息；终端查看分三档——M0 只读快照（`hc read`）、M1 实时画面（xterm；app 里经外壳的 Channel 转发 serve 的终端流，PLAN §4.31，终端按网页面板的尺寸排版：网页开着时 herdr 窗口里的同一终端也跟着变，关掉网页恢复，用户 2026-11-28 接受这个代价）、M2 在网页里键入（打开终端页就能输入，没有接管 / 释放这一步，用户 2026-11-28；网页 30 秒没有回应会自动断开、还回尺寸；不抢 herdr 窗口的输入，两边键入并存）；M3（网页上岗）不在本期；网页可以新开一个普通 shell（第 29 条），那不是上岗。网页可以结束在岗终端（右键实例行或组头的上级终端「退出」，直接 `hc kill`、不确认，只限左栏列得出的本机终端；用户 2026-11-30），不做派活与发消息。做法与验证见 PLAN §4.23。CLI 是 Commander 和人的接口，保持完整；员工只走 MCP（第 22 条）；`crew mcp` 只走 stdio，不提供 HTTP MCP，因为 HTTP 分不出调用者是哪个员工。左栏「在岗」的实例行（含组头的上级终端，通常是 Commander）与协作图上的节点，点开的是这个终端：已在工作区里开着就切过去，否则在聚焦的面板里换成它（第 28 条，用户 2026-11-30）；终端面板上方一律有一条标题栏（名字 · cwd · 状态 · 分屏 / 关闭，第 28 条，用户 2026-11-30，取代 11-29 的「终端页只有终端、没有顶栏」），面板内容区里连接正常时不显示状态，断开、连不上或实例已退出时才在终端上盖一层提示，说明原因和下一步，恢复后自动消失（用户 2026-11-29）。设置页可以查看 config.toml 的内容（只读，env / headers 的值打码）与切换界面语言、主题（这两项只在设置页，顶栏不放按钮，用户 2026-11-29），以及终端的字体、字号、行高、字间距、字重、光标与配色（参考 VS Code 的 `terminal.integrated.*`；配色是 VS Code 颜色主题格式的预装主题，按主题名选，默认跟随界面明暗、分首选暗色 / 亮色）；Ctrl/Cmd + `=` / `-` / `0` 和 Ctrl/Cmd + 滚轮缩放终端字号（所有终端面板一起），不缩放整页；左栏宽度可以拖动（双击恢复默认），在左栏切换实例时复用同一个终端画面，不闪白、不跳尺寸（用户 2026-11-29）。这些和工作区布局（第 28 条）都是浏览器偏好，存 cookie（桌面外壳每次换端口，localStorage 会丢），不写 crew 的数据。
13. **serve 不开给网页。**（2026-12-03 改写）桌面 app 经子进程的 stdin / stdout 与 `crew serve --stdio` 通信（PLAN §4.31.2）：不开端口、没有 token，管道只有父进程持有，拿到管道就等于鉴权。HTTP 监听只留给测试和调试：只绑 127.0.0.1，启动时生成随机 token 打印在 stdout，token 只认请求头 `X-Crew-Token`（不进 URL、不下发 cookie）；校验 `Host` 白名单，**带 `Origin` 的请求一律拒绝**（浏览器的跨源请求和 WebSocket 握手都带它，所以没有网页能用这个接口）。写操作走库里已有的锁、凭据扫描和日志，命中凭据不回显原文。
14. **crew 必须和数据、hc 在同一个系统里运行。** 浏览器或桌面外壳可以在别处（例如 Windows 上的外壳访问 WSL2 里的 `crew serve`），但不跨文件系统直接读写 `~/.crew`：9P（`\\wsl.localhost`）上文件锁和原子替换都不可靠（cc-switch 在这条路径上遇到过 `ReplaceFileW` 错误 50、SQLite 拿不到锁）。
15. **桌面 App 只是外壳。** 放在本仓库 `desktop/`（独立 crate），负责窗口、托盘、更新、选运行位置（本机 / 某个 WSL 发行版；运行中在网页设置页里查看和切换，托盘不放这一项，2026-11-29 用户决定）；员工界面（原 `web/`）和选择页都打进 app；外壳启动 `crew serve --stdio`，**转发页面的 `/api/*` 请求与终端流**（2026-12-03 用户决定：只搬运、不解释所搬的内容，PLAN §4.31）。外壳不含业务逻辑，不依赖库 crate `crew`，不调用 hc，也不读写 `~/.crew`；hello 帧的接口版本 `api` 与 app 编进去的不相等就不开员工界面，选择页说明哪一边要更新。**窗口不用系统边框**（2026-12-02 用户拍板）：`crew` 窗口 `decorations: false`，标题栏、窗口按钮由网页自己画（跟随 crew 的深浅色，✕ 走「关到托盘」），外壳给它的 capability 只含窗口控制、它自己的转发命令与事件监听（PLAN §4.12「窗口控制」、§4.31.1）。WSL 模式下外壳保证发行版里有一个带 `crew-keep-awake` 标记的常驻客户端：退出外壳也不停（否则 WSL 空闲约 15 秒后把发行版连同 hc core 与员工终端一起关掉），切回本机模式启动时才停止；它不调用 hc。**用户不需要填 crew 的路径**：安装包自带同版本的 crew 可执行文件，本机模式直接用它；WSL 模式自动在发行版里找 crew-rs（登录 shell 的 PATH 和常见安装目录，用 `serve --help` 排除不合格的二进制），找不到才提示安装。手填路径只作为「高级」选项保留。
16. **支持的平台**：Linux、macOS、Windows 原生、Windows + WSL2。原生 Windows 的数据目录是 `%USERPROFILE%\.crew`；同一台机器上原生和 WSL 是两份独立数据，外壳让用户选，不做同步。**codex 员工在原生 Windows 上按长度放行**：codex 没有读提示文件的参数，系统提示只能走 argv，而 Windows 整条命令行只有 32767 个 UTF-16 码元（W0 实测单参数约 32 KB）。原生 Windows 上可以招聘 codex 员工；上岗时整条命令行在预算（30000 个 UTF-16 码元）以内就照常启动，超出就拒绝（exit 1，提示去 WSL2 里用或精简记忆、档案），**绝不截断**系统提示。`crew lint` 不检查预算：超预算在 `crew run` 调 hc 之前就失败、什么都没发生，报错已说明怎么办，lint 再算一遍只是重复，而且算不准带任务的派活。
17. **原生 Windows 上，pi、claude 的系统提示写临时文件，argv 只传路径；其他平台仍以文本参数传。** 文件放在 `%TEMP%\crew\`，靠用户临时目录的权限只给当前用户读写；`%TEMP%` 不在用户目录下时在 stderr 警告，照常启动。写之前过凭据扫描，命中就拒绝、什么都不写。文件的寿命跟实例走：实例结束后由下一次 `crew run` 清理（前台交互模式由 crew 在 agent 退出后立即删除）。它不是上岗产物（第 10 条），也不放进 `~/.crew` 或项目目录（第 4 条：项目里只有 `.crew/`，只放 worktree）。Linux、macOS（含 WSL2）的传法、argv 和 `--dry-run` 输出都不变；codex 在所有平台都以文本参数传（第 16 条）。由 PLAN §4.11 的 W1b 实现。
18. **crew 不安装、不管理 agent 的用户级 skill。** crew 自带的 skill（第一版是 teamup，Commander 手册）由用户自己用 skillshare 等方式安装；crew 不往 `~/.agents/skills`、`~/.claude/skills` 等目录写任何东西，也不提供安装状态查询、安装、升级或卸载的命令与网页。成员规程仍在上岗时注入系统提示（见「启动适配」），不做成全局 skill。员工的固定 skill（`profile.toml` 的 `skills`、`crew hire --skill`、员工私有 `skills/`）不受影响，仍按第 11 条只读一次。

    **本条于 2026-11-24 由用户撤销原方案。** 原方案是 crew 把 teamup 编进二进制，提供 `crew skills` 和网页 Skill 页，只在用户明确操作时装进 agent 的用户级 skill 目录，并用 `.crew-skill.json` 标记自己装的目录。撤销起因：网页提示用户去 skillshare 里停用 teamup，而 skillshare 不在 crew 的控制范围内；用户决定「直接把一键安装 skill 的这个功能删了，skill 由用户自行安装」。PLAN §4.13 标注已撤销。
19. **网页和桌面选择页用 React + TypeScript + Vite 写，构建产物不入库。** 后面要加 agent 协作图这类复杂视图，手写 DOM（原来的 `web/app.js` 1700 行）已经维护不动，这是重写的起因。pnpm 项目在仓库根；`web/dist/`、`desktop/ui/dist/`、`node_modules/` 都进 `.gitignore`；`make build` / `test` / `check` 先跑 `make web`，所以**编译 crew 需要 Node（≥ 22.12）和 pnpm**，缺产物时 `build.rs` 报错提示。产物仍由 `include_str!` 嵌进二进制，CSP 仍是 `default-src 'self'`（首页另加 style nonce），产物里没有内联脚本、没有 CDN。终端页复用首页已有的 `style-src 'self' 'nonce-…'`；`@xterm/xterm` 会插无 nonce 的 `<style>`，前端在终端页挂载期间给 `document.createElement` 打补丁补 nonce、卸载还原；指令集不变。桌面外壳的 Rust 仍不依赖主 crate，`desktop/ui/` 只是同一个 pnpm 项目的第二个入口，`tauri.conf.json` 的 `frontendDist` 指向它的产物。页面清单与三人分工见 PLAN §4.14。
20. **网页的「协作图」只看 hc 的父子关系与状态，不读 agent 的会话文件。** 节点与「谁派给谁」来自 hc（父子、状态、label），页面只读 crew 自己的数据；employee 之间的消息往来留在各 agent 的会话文件里，crew 不解析。边界：
    - **只读、只看。** 不发消息、不读屏幕（第 12 条不变）；接口 `GET /api/flow/graph` 和其他接口一样过 token / Host / Origin 校验（第 13 条）。
    - **不写缓存文件、不调 hc 以外的东西。** 只放进程内存里的 label 缓存；不在 `~/.crew`、项目目录、临时目录写任何东西（第 4、10 条）。
    - **员工一律经 `crew run` 上岗**（第 3 条）：hc 的 `agent` 能识别为 pi / claude / codex 但没有 `crew=1` 的终端，在图上标成「非 crew 启动」的违规提示。
    **本条 2026-11-27 由用户决定收窄**：原先还有 `GET /api/flow/activity`，读三种 agent 的私有会话格式，画消息连线与活动日志。它要按格式解析、按 cwd 猜会话、随 agent 升级维护并可能误报，而图上的父子关系已经够用；接口、解析代码、前端消息线与日志、测试夹具一并删除（PLAN §4.17 标注已删除）。
    PLAN §4.16（`/api/flow/graph` + 页面）。
21. **Rust 源码里只写英文，界面语言只由前端决定。** CLI、`crew mcp`、`crew serve` 返回的错误、桌面外壳的 Problem 与 stderr 一律英文，没有语言包，也不读语言环境变量（2026-11-25 用户决定「cli 只需要英文」）。网页和桌面选择页的文案以英文为源，直接写在代码里；中文词典以英文原句为 key，缺哪条就显示英文，不报错（2026-11-26 用户决定「给 i18n 减负」，照 Kanzo 的做法，取代原来的「中文为源、英文为译文」加 lock 哈希与过期检测）；语言选择：cookie `crew-lang` > `navigator.languages` > en。服务端文案按原样显示。桌面托盘菜单跟界面语言：译文由选择页经 `set_tray_texts` 交给外壳，外壳按网页的 `crew-lang` cookie 选用，Rust 自带的只有英文缺省；`crew serve` 的页面仍然没有任何 IPC。面向 agent 的规程和系统提示本轮保持中文。对外文档以中文为源，只有 README 有英文译本：根目录 `README.md` 是英文译本、中文源是 `README.zh-CN.md`；`docs/` 下只有中文，不再维护 `docs/en/`（2026-11-26 同一决定）。验证：`arch_tests::user_text_has_no_han`、`cli_english::help_texts_have_no_han`、`cli_english::usage_and_success_outputs_have_no_han`、`cli_english::refusals_have_no_han`、`scripts/i18n.mjs check`（经 `make web-test`，只查界面代码不新增写死的汉字和托盘文案长度）、`crew-desktop` 的 `tray::` 测试与 `capabilities_grant_main_window_only`、发布前 `make i18n-release-check`（只查 README 译本是否过期）。前端不再检查译文过期，也不做词典结构的逐条校验。
22. **入口与权限按角色分：Commander 走 skill + CLI，员工只走 MCP。**（2026-11-26 用户决定）判断依据是调用者需不需要被约束，不是哪种技术更好。
    - **Commander 与人：控制面，权限最多。** 用 CLI（`crew`）加 hc、git 以及用户自选的任务工具组合完成派活、读屏、验收、合并和记忆管理；Commander 规程只写在 teamup skill 一处。pi 上另有 crew 自带的扩展增强（2026-11-27 用户决定：在岗状态不进上下文，Commander 需要时自己跑 `crew brief`；扩展只在状态栏显示在岗数），其他 agent 用 skill。crew 不绑定任何任务工具：程序、内置规程和 teamup skill 都不引用某个具体看板（2026-11-26 用户明确，Kanzo 只是用户侧自己加的）。
    - **员工：自助面，只走 MCP。** 三种 agent 的员工都在上岗时按会话注册 `crew mcp --staff <名字>`（pi 经 crew 生成的 `-e` 扩展里的 `pi.registerMcpServer`，claude 经 `--mcp-config`，codex 经 `-c mcp_servers.crew`），不改用户自己的 agent 配置。工具只作用于自己（QUESTIONS Q12）。工具共 10 个：`crew_profile`、`crew_mem_list`、`crew_mem_search`、`crew_mem_get`、`crew_mem_add`、`crew_mem_update`、`crew_mem_retire`、`crew_mem_undo`、`crew_mem_log`、`crew_doing`（`crew_doing` 是 2026-12-03 随第 32 条新增的，只改自己终端的 `crew.doing` 标签；`crew_mem_get` 是 2026-11-26 为第 8 条的按需取正文新增的；原来的 `crew_handoff_write` 随第 23 条删除）。
    - **身份在上岗时固定。** 员工身份来自 `crew mcp --staff` 和终端的 hc label `crew.staff`；环境变量 `CREW_STAFF` 只作提示，不作凭据（`env -u CREW_STAFF` 不能变回「人」）。
    - **前台交互也打这批 label。**（2026-11-30）`crew run <staff>`（前台交互）在 hc 终端里启动时，crew 启动 agent 前给当前终端打上 `crew=1`、`crew.staff`、`crew.project` 再加 `crew.interactive=1`（前三个和派活给新终端时一致），agent 退出后（含被 Ctrl-C 打断）再摘掉：终端回到用户的 shell 上时不能继续算成该员工（`role = staff` 的会话里写命令会被拒，同上一条）。摘不掉时 stderr 给出能手动执行的 `hc label` 命令。`crew brief` 不把带 `crew.interactive=1` 的实例当孤儿（标 `[interactive]`，不会被别的会话接手），也不列调用者自己的终端。hc 没有给已存在终端改名的能力，所以这种终端没有实例名（网页左栏仍显示「（未命名）」，由前端另做）。验证：PLAN §3.4 与 §4.20 的验收测试。
    - **前台认领要能自证，残留不算数。**（2026-12-01 用户确认，依据 `crew-rs-work/reports/2026-12-01-senior-be-orphan-commanders.md` §5）crew 被 SIGKILL、或 core / WSL 重启后 herdr 把 tab 换成新 shell 时，上一条的 label 会留在用户的 shell 上。所以前台认领时多打 `crew.pid`（crew 自己的 pid；unix 上只在 crew 是自己进程组的组长、即被作业控制 shell 当作一个作业直接启动时才认领，`bash -c`、包装脚本里启动的不认领，否则外层在 crew 死后仍是前台组长、残留会一直对得上，2026-12-01 评审 G1），读的一方用 `hc get` 的 `foreground.pid` 核对：对得上才算认领有效；没有 `crew.pid` 的旧认领看 `foreground.argv` 是不是 `crew run …`。只读 hc 给的字段、不读 `/proc`，原生 Windows 的 serve 读 `wsl/` 终端也判得出。失效的认领：网页和 `crew brief` 不当实例，CLI 的身份判定不当员工会话（stderr 给出摘 label 的 `hc label` 命令）；同一终端里新的前台 `crew run` 直接覆盖它，有效的外层认领仍不覆盖。serve 不替人摘别人终端的 label（读接口不变成写）。有效认领、自己又没有父终端的（通常是前台 Commander）在网页左栏和协作图里自己当组头，它派出的实例挂在下面。验证：PLAN §3.4、§4.8 的验收测试。
    - **员工会话里 CLI 只读。** `crew` 的写命令（记忆、招聘、档案等）在识别为员工会话时一律拒绝，提示改用 MCP 工具；读命令照常可用。
    - **边界照实说（第 9 条）。** 这防的是顺手绕过和误操作，不防有意对抗：同一系统用户下直接改 `~/.crew` 的文件仍拦不住。
    - **Commander 也是员工**（2026-11-26 用户决定）：放在 `~/.crew/staff/<名字>/`，和其他员工一样有档案、记忆，经 `crew run` 上岗，或在 pi 上直接 `pi --commander`：crew 在 Commander 的数据写入后把它的系统提示预渲染到缓存，crew 自带的扩展（由用户自己装进 pi；`crew run` 不再写扩展副本，2026-11-27 用户决定，PLAN §4.20）读文件放进系统提示，不在运行时调用 crew；同一份缓存带着它档案里的额外 MCP 服务器，扩展照着注册（与 `crew run` 的相同；不注册 `crew` 记忆服务器，直接模式下身份是人，2026-11-27 用户要求，PLAN §4.20 第四步）；Commander 的系统提示不含成员规程，规则只来自 teamup（2026-11-27 用户决定）；`profile.toml` 用 `role = "commander"` 标出，缺省 `role = "staff"`。身份判断仍看上岗时固定的 `crew.staff` label，再查该员工档案的 `role`：`commander` 的会话不受「CLI 只读」限制，可以管理其他员工的记忆和档案；`staff` 的会话只能经 MCP 写自己的数据。`role` 只能由人或 Commander 改，员工经 MCP 改不了。
    - 由此改写 QUESTIONS Q11（pi 员工原定走 CLI）。实测前提：pi 员工能经扩展调到 `crew_mem_add`；codex 员工在 `workspace-write` 沙箱里经 MCP 能写 `~/.crew`。
23. **不做交接（handoff）。**（2026-11-27 用户决定「ok，可以删了」，取代原来的「按员工 × 项目存一份交接、上岗时注入系统提示」）crew 不再保存、注入或解析交接：没有 `crew handoff`、MCP `crew_handoff_write`、系统提示的「上次交接」段、网页的交接页，`crew accept` 只判结论、打 label。
    - **理由**（Commander 查过真实数据）：`~/.crew/staff/*/handoffs/` 的 30 份交接里约 28 份的「剩余步骤」写的是别人的事（Commander 验收、用户拍板），全是任务做完时经 `crew accept` 存的，没有一份是干到一半的断点；交接只在 `crew run` 开会话时注入一次，派活多是往在跑的会话 `hc send` 任务文件，读不到；读到的常是已合并任务的过期内容，反而误导。
    - **替代**：上下文满了靠 agent 自己的压缩；会话断了用 `crew revive` 接回原会话；派活靠任务文件；汇报靠报告 + `hc send`；长期教训写记忆（第 8 条）；当前状态用 `crew brief` 现查。
    - **代价（接受）**：用户不经 Commander 直接启动员工时，员工不知道上次做到哪，要让它读上次的报告。
    - **旧数据**：已有的 `staff/<name>/handoffs/` 由 Commander 手工备份归档，crew 不写迁移代码、不删这个目录，也不读它：`crew lint` 遇到残留目录不报错、不提示。删代码的提交整个 revert 就能恢复功能，数据不受影响。
24. **名字分层：地址给机器，员工名给数据，title 给人，显示名给人改。**（2026-11-27 用户决定；显示名优先级 2026-12-03 Commander 同意）一个在岗实例有五个名字：hc 地址（`t1hf`，hc 分配，重启后会变）、实例名（`crew dispatch --name`，即 hc 终端名，用来区分同一员工的多个实例）、员工名（profile 的 `name`，`[a-z0-9-]`，用在命令参数、label、路径里）、title（profile 的 `title`，可以用用户的语言写，是给人看的名字）、显示名（`crew alias` / 网页改名写的 label `crew.alias`，用户当场给某个实例起的名字，`crew.alias` 只是显示层，实例名与地址都不变）。给人看的地方（网页、协作图、`crew brief` 的人读输出、Commander 对用户的汇报）按 **显示名 > title > 员工名** 取主名；显示名与 title 都不用时，同一员工有多个实例时用实例名区分（实例名始终留在括号里，Commander 要用它 `crew revive`）；员工名只作次要信息；地址只出现在悬浮提示、`--json` 里，或者用户需要亲自敲命令的时候（`crew brief` 的人读输出把它放在行尾，Commander 要拿它去 `hc send`）。前台 `crew run` 认领的终端退出时把 `crew.alias` 恢复成认领前的值（原来没有就摘掉）：会话期间的名字归会话，不能留在用户的 shell 上。title 必填：招聘时缺了就拒绝，`crew lint` 对空 title 报错；旧档案没有 title 仍然读得出来，由 lint 报出。员工名可以改（`crew rename`、员工页「重命名…」；用户 2026-12-02 提出，Commander 2026-12-02 同意方案）：改名把 crew 管的数据里的这个身份整体换掉——员工目录、`name`、`crew revive` 要接回的旧终端的 `crew.staff` label；有在岗实例时拒绝；历史日志（`memory.log` 的 `by`）和人写的文字保留旧名（PLAN §4.28）。

25. **前端只在 crew app 里。**（2026-11-28 用户决定 serve 的网页只给外壳用，原话：「注意你可以牺牲掉一些"纯web"的东西，我们的crew serve只给app用」；2026-12-03 用户决定把前端整体打进 app，原话：「我需要crew serve充当后端, 前端统一都放到crew app里面来」「我不再需要浏览器的了，我们只做 app」）页面随 app 打包、只经 Tauri IPC 说话，`crew serve` 不再提供网页（`GET /` 只回一张提醒旧版 app 更新的说明）。运行环境只有桌面外壳的系统 WebView：Windows 的 WebView2、Linux 的 webkit2gtk、macOS 的 WKWebView（PLAN §2 选的 Tauri 自带这三个引擎）。前端按这些引擎写，**不支持任何浏览器**，也不设体积预算：跨浏览器兜底、老引擎 polyfill、包大小优化都可以不做。验证：`arch_tests::main_crate_embeds_no_web_assets`。
    - **没有浏览器入口。**（2026-12-03）`crew serve` 不提供网页，`--open` 已删除；`--no-open` 保留但不起作用，只为让旧版 app 靠 `serve --help` 认出 crew、打开地址后看到「请更新 crew app」的说明页（第 15 条）。
    - **安全措施不在可以放弃的范围里。** app 走 stdio（不开端口）；HTTP 调试接口只绑 127.0.0.1、token 只认 `X-Crew-Token` 头、Host 白名单、带 `Origin` 一律拒绝（第 13 条）；app 内的页面照旧 CSP 严格、不拆 chunk、产物文件名固定（第 19 条）：本机任何进程和任何浏览器标签都能访问 127.0.0.1 的端口，这个威胁模型不变。
    - 验证方式见下节。
26. **删除员工就是真删除，没有「归档」。**（2026-11-30 用户决定，原话：「真删除，而且"归档"这个概念也废弃，直接就是删除」）`crew delete` 和网页的删除对话框把 `staff/<name>/` 整个删掉（档案、记忆、日志、私有 skill 与 mcp.toml），不可恢复，crew 不留副本、不提供恢复命令。取代原来「移到 `archive/staff/`」的归档。
    - **确认**：必须再输入一遍员工名。网页是对话框里的输入框；CLI 是必填的 `--confirm <员工名>`（不做交互提问：调用方多是 agent，交互提问在非终端里没法答）。名字不符就拒绝、什么都不删。
    - **拒绝的情形**（什么都不删；exit 1 + hint，hc 查询失败是 exit 3 + hint）：还有在岗实例（先让它下岗）；hc 查询失败（判断不了是否在岗，exit 3）；员工目录是符号链接或 junction；它是最后一个 `role = "commander"` 的员工（Commander 可以删，但至少留一个，以后会有多个 Commander）。
    - **只删员工目录**：路径先取绝对路径并核对它的上级就是 `<CREW_HOME>/staff/`。先把目录整体改名进 `<CREW_HOME>/cache/deleting/` 再删：改名是原子的，删到一半失败（例如 Windows 上有文件被占用）也不会在 `staff/` 下留半个员工，残余只在可随时清掉的缓存区。员工目录以外，只按其他写操作的做法刷新 Commander 预渲染提示（删掉该员工在 `cache/` 下的那份）。
    - **旧的归档目录**：已有的 `<CREW_HOME>/archive/` 是旧数据，crew 不读、不删、不迁移，`crew lint` 不报错不提示（同第 23 条交接的旧数据）。
27. **推理强度是员工的一等字段 `effort`，统一五档。**（2026-11-30 用户决定：「推理强度怎么表示？」选「统一档位 effort」；「设置在哪」选员工页的设置与招聘对话框）`profile.toml` 可选写 `effort = "low" | "medium" | "high" | "xhigh" | "max"`，缺省不传、用 agent 自己的默认；适配层按 agent 翻成 pi `--thinking`、claude `--effort`、codex `-c model_reasoning_effort`（见「启动适配」）。
    - **档位核对**（2026-11-30，本机）：pi 1.6 接受 off..max，claude 2.1 接受 low..max，codex-cli 0.169 内置模型目录里 11/12 个模型支持 low..max（gpt-5.5 只到 xhigh）。三家都接受五档，所以 crew 不按 agent 拒绝档位；某个模型不支持时由 agent 自己报错（Commander 2026-11-30 同意 codex 五档全放行）。以后某家不支持某档时，在 `src/agent/` 加按 agent 的拒绝。
    - **一处定档**：`args` 里写 pi `--thinking`、claude `--effort`、codex `model_reasoning_effort` 按「适配层控制的参数」拒绝（`crew lint` 报、`crew run` 拒绝、网页招聘与改档案拒绝写入），hint 指向 `effort`；pi 的 `model = "<模型>:<thinking>"` 后缀与 `effort` 同时出现也拒绝。
    - **网页能改 agent**：员工页的设置可以改 `agent` 与 `effort`（取代原来「agent 不可改，换 agent 走招聘」）；换 agent 后 skills、args、model 与 effort 的组合按新 agent 重新校验（codex 发现不了的 skill 拒绝，与 `crew run` 同一条），不成立就什么都不写。

28. **网页主区域是工作区：标签页 + 分屏。**（2026-11-30 用户逐条拍板，原话：「我希望从基座上改变我的终端布局，我希望实现 split view 和 tab」；六个选项答「1. C 2. B 3. B, 能 4. 点实例的时候就是切换的这个实例。新开标签页用 ctrl+shift+t 5. 放顶栏 6. 要保留」；另：「注意你正在往一个ADE的软件形态进行开发，开发的时候必定要注意模块之间的耦合性」）
    - **标签页与面板**：标签栏和顶栏合成一行。终端标签页里的面板可以向右 / 向下任意嵌套分屏，分隔条可拖；协作图也可以作为面板和终端并排；员工页（**每个员工一个**，2026-12-01 起，取代「员工页全工作区一个」）、设置（一个）是整页标签页（不分屏）。同一份内容（同一个终端地址、协作图、同一个员工的员工页、设置）在整个工作区里最多出现一次，再打开就切过去——两个面板看同一终端会互相抢 hc 的尺寸（PLAN §4.23 第 6 条）。
    - **面板标题栏**：每个分屏格子（终端、协作图）上方一律有一条标题栏（名字 · cwd · 状态图标 · 分屏 / 关闭按钮），一个格子时也有（用户选 C）；员工页、设置是整页标签页，没有标题栏（用户 2026-11-30 对话框确认）。
    - **关闭的后果分两种**（用户 2026-11-30 对话框；2026-12-01 用户确认「同意，但关 shell 格子仍结束 shell」）：网页新开的 shell（第 29 条）关掉它所在的格子、或关掉含它的标签页时一起结束（标签页里有员工时只断开、不结束，2026-12-04 用户）；员工实例、组头（Commander）和其它终端、协作图的格子与标签关闭只断开查看，终端和 agent 照常运行，结束仍然只有右键「退出」（第 12 条）。网页 shell 里前台 `crew run` 着员工时按员工实例算：关格子 / 关标签页只断开查看，员工与 shell 都继续运行；agent 退出、员工 label 摘掉后它回到 shell 身份，再关就结束 shell（2026-12-03 用户：「当关闭员工 tab 的时候，员工不退出」）。标题栏让两种看得出区别：shell 格名字前有「shell」标签，关闭按钮是「结束」图标并提示「关闭并结束这个 shell」，查看格是「×」并提示「终端继续运行」。**关闭一律不弹确认**，关含 shell 的标签页也不问（2026-12-01 用户：「任何退出的都是直接退出，不需要提示」；取代 2026-11-30「关闭含 shell 的标签页先确认」）；唯一保留的对话框是员工页有未保存修改时的未保存检查（防丢数据，不是结束进程）。
    - **打开不替换，已开着就跳过去（右键分屏除外）**（2026-12-01 用户对交互模型 v2 的拍板，依据架构师 `crew-rs-work/reports/2026-12-01-architect-interaction-v2.md`；用户反馈原话「点员工或者shell的时候不应该直接替换当前的pane或者tab，应该新开一个tab……关闭tab不代表关闭终端或者agent」「如果tab已经打开，就直接跳转到该tab，而不是新开」「任何退出的都是直接退出，不需要提示」）：点左栏实例行、组头（每个前台 Commander 自当组头）、Shell 行、员工行，点协作图节点，地址栏 hash，搜索框回车，招聘成功、lint 弹层里点员工——已经开着就切到它所在的标签页并聚焦那一格（在分屏里也一样）；没开就新开一个标签页。任何单击都不替换已有格子的内容（取代 2026-11-30「否则在聚焦面板里替换」）；分屏只由显式操作产生（标题栏分屏按钮、右键「向右 / 向下打开」、拖到格子边上），已经开着的内容这样打开时，右键「向右 / 向下打开」是把那一格搬到目标格的那一侧、焦点跟着过去（搬空的那页关掉；满 8 格、整页标签页、拆到自己身上时退回跳过去），拖到格子边上仍是跳过去——都不复制，两个 viewer 会抢 hc 的尺寸（2026-12-03 用户报「焦点在 A、右键 B 向右打开却只是跳过去」后改）。左栏 `j` / `k` 的键盘导航（只移动高亮、`Enter` 才打开）已删除（2026-12-03 用户：按 j / k 会带出 legacy 的空心焦点框）；员工行只用鼠标点击打开（行仍可 Tab 聚焦，行拿到焦点时 `Enter` / 空格等于点一下，与在岗实例行一致）。标签页数量不设上限，刷新后恢复最近用过的 12 个（用户 2026-12-01 Q1，取代「满 12 个关掉最久没看的」）。Ctrl+Shift+T（macOS Cmd+Shift+T）新开标签页（里面是一个新 shell，第 29 条）；格子标题栏的分屏按钮也是新开 shell。另有 Ctrl+Tab / Ctrl+Shift+Tab 切标签页、Ctrl+Shift+W 关闭聚焦格子所在的整个标签页（2026-12-04 用户；后果同上条）。工作区的快捷键在捕获阶段拦下、不发给终端里的程序——终端聚焦时 Ctrl+Shift+T 也由工作区处理（2026-11-30 用户对话框确认），清单见 PLAN §4.26。员工搜索框放在左栏底部（同一对话框）。
    - **退出即移除**（2026-12-01 用户对交互模型 v2 的拍板，依据架构师 `crew-rs-work/reports/2026-12-01-architect-interaction-v2.md`；用户反馈原话「点员工或者shell的时候不应该直接替换当前的pane或者tab，应该新开一个tab……关闭tab不代表关闭终端或者agent」「如果tab已经打开，就直接跳转到该tab，而不是新开」「任何退出的都是直接退出，不需要提示」）：终端里的程序自己退出（shell 里 `exit`、agent 退出、在别处被 `hc kill`）、从 crew 右键「退出」、恢复布局时发现已经不在了、停放在看不见的标签页里时退出——它所在的格子都直接移除（兄弟补位，标签页空了就关），不留最后画面、不盖提示层（取代 2026-11-30「实例自己退出时保留最后画面的提示层」）。只有一个例外：退出码非零时右下角弹一条几秒后自动消失的提示「<名字> 退出了（退出码 n）」，不阻塞操作（用户 2026-12-01 Q2，参考 VS Code `terminal.integrated.showExitAlert`）。终端还在、只是实时连接断了（serve 或 hc 抖动）不算退出：静默重连，1 秒后还没连上才显示提示。
    - **停放与历史**：看不见的标签页里的终端断开实时连接、交还尺寸给 herdr 窗口；切回来重连时带上滚动历史（用户选「要保留」），所以终端流的握手多一个 `history` 参数（PLAN §4.23 第 5 条）。
    - **布局持久化**：标签页、分屏树、聚焦存在页面本地（2026-12-03 起 localStorage，页面来源固定；带版本号，解析失败回到空工作区），按运行位置分开；不写 `~/.crew`、不写项目仓库（第 4、10 条）。
    - **模块边界（ADE 方向，耦合是重点）**：工作区模型是纯数据 + 纯函数，与 React 视图分开；面板内容经注册表接入，工作区不 import 具体页面；终端的 xterm、实时连接、尺寸、停放、历史归一个会话服务，面板只持有句柄；全局按键只在一处分发。依赖方向由前端的 import 方向测试检查（PLAN §4.26「模块边界」），违反即 `make web-test` 失败。
    - **与 herdr app 的关系**：只学交互形态（标签、分屏、路径条、焦点），不复刻外观、命令名、布局文件格式；不做 Spaces、pane zoom、peek、mod 面板。
29. **网页可以新开 shell。**（2026-11-30 用户选「B, 能」）工作区的「+」和 Ctrl+Shift+T 在一个新标签页里起 hc core 环境里 `$SHELL` 指定的 shell；启动用的是 crew 写死的包装命令：先去掉 `CREW_*`，再 exec `$SHELL`（2026-11-30 用户对话框同意，依据架构师调研 `crew-rs-work/reports/2026-11-30-architect-vscode-terminal-research.md` §4–5，参考 VS Code）。原生 Windows 上起 PowerShell（照 VS Code：先 PowerShell 7，再系统自带的 Windows PowerShell；按固定位置找、不查 PATH、不提供设置），包装命令是 `<exe> -NoLogo -NoExit -Command Remove-Item -Path Env:CREW_… -ErrorAction SilentlyContinue; <crew 的 prompt 钩子>`，在同一个 PowerShell 进程里删掉 crew 的变量、装上钩子后停在提示符；钩子在每次显示提示符前把 .NET 的当前目录同步到 `cd` 之后的位置（PowerShell 的 `cd` 不改它，不同步时 `[IO.File]::…` 等按起点目录解析相对路径；hc 自己起的 PowerShell 也装同类钩子），`hc get` 的 `cwd` 是启动目录，`foreground.cwd` 是实时目录（随 `cd` 变）；Windows 上 PowerShell 要有这个 prompt 钩子，`foreground.cwd` 才跟上 `Set-Location`（2026-12-01 复审 R2 与复核 K2 实测，依据 `crew-rs-work/reports/2026-12-01-architect-review-wb1-windows.md`；网页经 PLAN §4.26 WK4-cwd 的 `GET /api/terminals/<addr>/cwd` 读它）；三处都找不到 PowerShell 时拒绝（409）（2026-12-01 用户决定参考 VS Code，依据 `crew-rs-work/reports/2026-12-01-architect-windows-shell.md`）。起点目录默认是聚焦终端的 cwd，没有时用 `crew serve` 的项目根。这是网页的一项写能力，安全边界：
    - 只有网页能起：`POST /api/terminals` 先过第 13 条的全部校验和 PLAN §4.7 的写请求校验（同源 `Origin`、`X-Crew-Request: 1`、JSON）；CLI、MCP 都没有对应入口（员工不能经 crew 起 shell；Commander 和人在终端里本来就能 `hc run`）。
    - 只带用户给的目录，不带程序、参数、环境变量和首条消息：请求体里只有 `cwd`，没有 argv 字段，所以网页不能借它上岗或派活（第 3、12 条不变）；程序是服务端常量，不来自请求。`cwd` 必须是本机已存在目录的绝对路径，不跨机器（不带 `--on`）。
    - 起的终端只带 label `crew.shell=1`、不带父终端（`--no-parent`；原生 Windows 走 `hc connect` 的 `terminal.run`、不传 `caller`，不随 `crew serve` 或别的终端结束）；它出现在左栏的「Shell」一组，可以右键「退出」（与员工实例同一条 `hc kill` 路径）。是不是网页 shell，要同时看 label `crew.shell=1` 和创建时的 argv（crew 的包装命令）；原生 Windows 上，argv 的程序是 `pwsh.exe` / `powershell.exe` 的绝对路径（文件名不分大小写）、其余参数和包装命令逐字一致就认——PowerShell 升级后路径会变，旧的网页 shell 照样认得（2026-12-01，同上）；只打了 label 的终端不认，网页不列出它、也不结束它（参考 VS Code 只结束自己 pty host 起的进程）（2026-11-30 用户对话框同意，依据架构师调研 `crew-rs-work/reports/2026-11-30-architect-vscode-terminal-research.md` §4–5，参考 VS Code）。
    - **环境来源**（2026-11-30 用户对话框同意，依据架构师调研 `crew-rs-work/reports/2026-11-30-architect-vscode-terminal-research.md` §4–5，参考 VS Code）：shell 的环境 = hc core 的环境（由第一个拉起 core 的进程决定，和 VS Code 第一个实例的环境决定后续实例一样），减去 `CREW_*`，再加上 hc 自己的 `HC_*`、`TERM` 等；crew 不删其它变量（含密钥），也不接受请求里给的变量；需要隔离时用独立的 `HC_SESSION`。原生 Windows 同样去掉 `CREW_*`（在 PowerShell 里删；用户的 PowerShell profile 在删之前运行，所以 profile 里还看得到 `CREW_*`，用户 2026-12-01 接受）。
    - 关掉它所在的格子、或关掉含它的标签页（不含员工的标签页；含员工时只断开，第 28 条）= 结束这个 shell（用户 2026-11-30 对话框；2026-12-01 用户确认保留，且不弹确认，第 28 条），走同一条 `hc kill` 路径；原生 Windows 上 shell 里起的子进程（前台程序、`Start-Process` 起的后台程序）随 `hc kill` 一起结束（2026-12-01 hc 0.1.22 实测，`scripts/win-shell-e2e.sh` T6）；换下格子内容、移动、停放都不结束（第 28 条）。
    - **shell integration：提示符出现时报目录**（2026-12-01 用户对交互模型 v2 Q4 选「要像 VS Code 那样注入脚本」，依据同一份架构师报告「定稿」节）：包装命令按 `$SHELL` 的文件名给 bash（`--init-file`）、zsh（`ZDOTDIR` 指向 crew 的目录，里面的 `.zshenv` / `.zshrc` 先还原并加载用户自己的再装钩子）、fish（`--init-command`）挂上 crew 的脚本，原生 Windows 在现有的 PowerShell prompt 钩子里一起做；脚本先照常加载用户自己的配置，再在每次显示提示符前发 `OSC 633 ; P ; Cwd=<目录>`（VS Code shell integration 的序列与转义），网页在 xterm 上直接读，标题栏当场更新。其它 shell（sh、dash、nushell…）不注入，照旧 exec。脚本内容是 crew 二进制里的常量，写到 `<CREW_HOME>/cache/shell-integration/<内容哈希>/`（缓存区，可随时删，删了就在下次起 shell 时重写；目录不在时包装命令退回不注入，不会让 shell 起不来）；路径作为包装命令的参数出现在 argv 里。归属判定同时认旧的包装命令（注入前起的 shell）和新的（参数是任意一个 `…/cache/shell-integration/<16 位十六进制>` 绝对路径）。员工的 agent 终端不是 crew 包的 shell，不注入，仍走「回车后读 `/cwd`」与聚焦格 2 秒轮询（PLAN §4.26 V3）。新 shell 的起点目录仍以 `/cwd`（hc 的 `foreground.cwd`）为准：`OSC 633` 只用于显示，不带 nonce（被程序输出伪造时最多让标题栏暂时显示错的目录）。
    - 每次起 shell 在 stderr 记一行 `crew: opened shell <address> in <cwd> (hc run, requested from the page)`；请求体不写任何受管文件，所以不过凭据扫描。业务判断在库（`src/shell.rs`），调用 hc 只在 `src/hc/`。

30. **PROFILE.md 不重复 `profile.toml` / `config.toml` 能编辑的内容。**（2026-12-02 用户决定，原话：「在config.toml里能编辑的东西，不要出现在员工的profile.md，避免数据漂移」）结构化配置只有一个来源：`profile.toml` 的 `title`、`agent`、`model`、`effort`、`skills`、`mcp`，以及 `config.toml` 的 `[mcp.*]`。`PROFILE.md` 只写职责、擅长、工作方式、验收习惯这类没有配置字段的东西；`prompts/template/<cn|en>/profile/*.md` 模板同样不带这些字段（新招聘的员工不会再写出漂移）。给 agent 看的头衔、agent、模型、推理强度、评审线、自动加载的 skills、额外 MCP 服务器由 crew 在拼系统提示时从 `profile.toml` 现算，写成「关于你（来自 profile.toml，自动生成）」一段；这样「从档案里删掉」不会让 agent 少知道东西。判定只认三种可解释的形状，宁可漏报：行首的字段标签（`- 头衔：…`、`使用的 agent：…`、`模型：…`、`推理强度：…`、`评审线：…`，中英标签都认）、标题里带 skill / 技能 / mcp 的段落、单独列 `profile.toml` 里某个 skill / mcp 名字的条目；正文里顺口提到的词不算。`crew lint` 给提示级 note（不改退出码），网页保存 `PROFILE.md` 时在响应里带 `warnings`（只提示、不拒绝）。旧数据不自动改写，报告里列建议删掉的行。
31. **档案模板按语言选，招聘不带语言参数。**（2026-12-03 用户决定，原话：「每次 fresh install 的时候，默认携带一个 Commander profile…按语言选模板」，随后改为「直接在 app 侧边栏里面加一个按钮，如果没有员工的话，就提示要不要新建 commander」「招聘的时候，不需要提供语言参数」「模板语言按 app 语言来吧」）模板在 `prompts/template/{cn,en}/profile/{default,commander}.md`；`crew hire --template commander` / 网页招聘的 `template: "commander"` 用 Commander 模板并写 `role = "commander"`。模板语言：网页招聘跟 app 的界面语言（请求带 `ui_lang`，界面上没有语言选项）；命令行按系统语言（`LC_ALL` > `LC_MESSAGES` > `LANG`，原生 Windows 用系统 UI 语言），判断不出用英文。语言不合适时由负责招聘的 agent 招聘后改写 PROFILE.md。crew 不判断「首次安装」、不自动建员工。成员规程 `prompts/protocol.md` 改为英文（报告首部的键 `结论` / `未验证项` 不变，`crew accept` 解析它们）。验证：`staff::template::tests::*`、`tests/cli_hire.rs::commander_template_follows_the_system_language`、`tests/serve_write.rs::hire_takes_the_template_and_the_page_language`。
32. **汇报关系与启动关系分开记，通信沿汇报链；终端标出「在干什么」。**（2026-12-03 用户拍板，原话：「删除汇报树在 toml 里面的硬设置，汇报关系交给 commander 也就是 orchestrator 管，汇报应该是不应该写死的」；调研见 `crew-rs-work/reports/2026-12-03-scout-agent-hierarchy.md` §1、§6）
    - **两种关系**：启动关系（谁开了这个终端，hc 的 `parent`）只用于排查；**汇报关系**（结果交给谁、谁评审、谁向上汇总）决定协作图的连线、默认收件人和通信规则。员工不能派生 agent，启动树只有两层，不能拿它当汇报树。
    - **数据放在 hc 标签上，不写 `~/.crew`**：`crew.reports_to=<实例名>`（汇报对象）、`crew.liaison=<实例名>[,…]`（本任务的同级对接人，只记在被派活的一端）、`crew.doing=<短语>`（在干什么，≤ 32 列、汉字算 2 列，超长拒绝；2026-12-03 用户：员工只需要简单写 doing）。存**实例名**不存地址：revive 换地址不换名字，`hc send` 收名字；目标是本项目的 Commander 时存符号 `^commander`（Commander 的终端常常没有实例名，用户 2026-12-03 拍板），读的时候按项目现找；别的没有名字的目标存 `@<地址>`。标签是运行期关系，终端结束随之消失；hc 标签可以随时改（`hc label <t> k=v`，`k=` 删除），crew 每次现读。
    - **汇报关系不写死**：`profile.toml` 删掉 `reviews_to`（旧文件里还有就拒绝解析并给 hint，`crew lint` 同样报）。汇报对象只由 Commander 派活时用 `--report-to` 指定，不指定就是派活人（派活人是本项目的 Commander 时就是 `^commander`）。
    - **谁写、怎么改**：`crew dispatch` 写三个标签（`crew.doing` 默认取任务文件的标题行，`--doing` 覆盖）；`crew revive` 沿用旧终端的标签；`crew report-to <实例> <目标>` 改汇报对象并通知那个实例；`crew doing <实例> <文本>` 由 Commander 改；员工只能经 MCP 工具 `crew_doing` 改**自己**终端的 `crew.doing`；`crew accept` 清掉 `crew.liaison` 和 `crew.doing`。
    - **读的时候**：有标签且指向的实例在岗 → 它；`^commander` → 本项目当前的 Commander 终端（有几个时取启动这个实例的那个，否则取最近启动的）；指向的实例不在了 → 本项目的 Commander → 启动者（树不断开）。回退解析出的汇报边和标签直指的一样画普通实线。**没有汇报标签的旧实例不连线、不维护**（用户 2026-12-03：「虚线直接不要，旧的数据不维护」），左栏与 `crew brief` 照常列出。
    - **通信规则**（写进成员规程，软约束）：派活向下、汇报向上，只沿同一条汇报链；同级默认不通信，只有 Commander 在任务里指定的对接人可以直连（只在该任务内有效）；向下可以跳级传产物，但要抄送被跳过的人；向上跳级只限停手线，并抄送直属上级；决定与审批不跳级；评审意见发给作者，由作者向上报，每个任务只报一次。
    - **残余风险**：`hc send` 没有权限控制，员工可以绕过规则直接发；`crew msg` 网关（按汇报关系校验、审计、再 `hc send`）以后再做，做了也只是可审计的约束，不是安全边界（第 9 条）。
    - 验证：PLAN §4.33.6 的测试（`dispatch` 的完整 `hc label` argv 与默认值、`^commander` 的写入与解析（含同项目多个 Commander）、`report-to` / `doing` / MCP `crew_doing` 的成功与拒绝、`brief --json`、协作图按标签连线、revive 沿用标签、`reviews_to` 被拒、规程字节上限）。

33. **光敲 `crew` 打开员工选择器，回车就是 `crew run`。**（2026-12-03 用户拍板，原话：「我现在希望给 crew 命令行加一个 TUI 用来快速选择员工然后启动，就像是我机器上的 sshm 一样」；入口、回车行为、排序三点由用户选定）
    - **入口**：只在光敲 `crew`、且 stdin 与 stdout 都是终端时打开。被脚本或 agent 调用（不是终端）时输出不变（帮助文字、exit 2），`crew --help` 不变。
    - **回车只做 `crew run <员工>`**：工作目录是当前目录，与手敲 `crew run <员工>` 走同一个函数（bin 的 `cli::run::launch`），不另拼参数；不做派活。选择器只给人用。
    - **排序**：最近启动过的员工排前面（新的在前），其余按 `crew staff` 的顺序。不在本项目可用范围的员工也列出、置灰，回车不启动，状态行给出原因（规则同 `crew run`）。
    - **最近启动记录**：每次 `crew run`（手敲或选择器）在启动 agent 之前写 `<CREW_HOME>/recent.json`，只记员工名与时间，每个员工只留最近一次，最多 50 条；`recent.lock` 里读、改、原子写（`infra/fsutil`）。它只是排序提示：文件坏了按空表读、下次整个重写；写不进只在 stderr 提醒，不挡启动。不写进项目仓库。
    - **依赖**：只加 `crossterm`（raw mode、备用屏、按键），不用 TUI 框架；列表、过滤、按键状态、画面都是库里的纯函数（`crew::picker`），PLAN §2、§4.34。
    - 验证：PLAN §4.34 的测试。

34. **员工数据变了，app 自己跟上：serve 监听数据目录、经 stdio 推事件；不轮询、不靠窗口获焦。**（2026-12-07 用户拍板，看板 crew-rs#336：「只做事件驱动方案 A，不要定时轮询，也不要『窗口获焦刷新』兜底」；同日用户按架构师建议拍板其余五项：收不到事件不兜底、`/api/meta` 不加字段，`API_LEVEL` 升号，加 `/api/events/ws`，本次不刷新已打开的员工页、不监听用户级 skill 目录，批准 `notify` 8.2；ADR 0005，PLAN §4.35）用 CLI、MCP 或 app 终端里的 Commander 招聘、改名、删除员工、写记忆之后，左栏员工列表与 lint 不用重开 app 就更新。
    - **谁发现变化**：`crew serve` 用系统文件事件（`notify`：inotify / ReadDirectoryChangesW / FSEvents）监听 `<CREW_HOME>/staff/`（递归）与 `config.toml`；读文件、持锁这类事件不算数，一阵事件合成一次，再比一遍文件指纹（名字、长度、修改时间），真变了才推。不定时走目录，不写任何新文件（第 4、10 条）。
    - **怎么送到页面**：stdio 新帧 `EVENT`，payload 只有 `{"topic":"staff"}`，不说改了谁；外壳原样转成窗口事件 `serve-event`、不解析（第 15 条）；页面一律静默重取（数据相同不重画、失败留旧数据），重取在途时又来事件就回来后补一次。HTTP 调试口另有 `/api/events/ws` 给测试替身用（第 13 条的校验不变）。接口版本升一号（PLAN §4.31.3）。
    - **收不到事件的地方照实说**：数据放在 9P / drvfs（例如 WSL 的 `/mnt/c`）或网络盘上时系统不报事件（2026-12-07 实测 `/mnt/c` 一条都没有），这本来就违反第 14 条；监听起不来（例如 inotify 上限）时同样只在 serve 的 stderr 说明，不退回轮询，左栏回到今天的行为（app 自己的写入、serve 重启、重开 app 时更新）；页面不提示，`/api/meta` 不加字段。
    - **这次不做**：打开着的员工页（档案、记忆）不跟着刷新；在岗实例仍是 3 秒轮询，以后可走同一通道（PLAN §4.35.11）。
    - 验证：PLAN §4.35.9。

### 第 1、3、8、12–30 条的验证方式

| 决定 | 验证 |
|---|---|
| 1 三个入口都是薄壳 | `src/serve/` 不写业务判断：接口返回的 JSON 与对应 CLI 的 `--json` 逐字段一致（`tests/serve_api.rs` 的 `*_matches_cli_json`、`tests/serve_write.rs` 的 `*_match_cli` / `*_listed_by_cli`） |
| 1 前台运行、不常驻 | `crew serve --help` 没有 daemon / 自启类参数；`serve_prints_single_url_line` 起服务后杀掉子进程即结束 |
| 3 员工一律经 `crew dispatch` / `crew run` 上岗；`crew run` 参数全透传 | 透传：`cli_run::run_passes_every_arg_after_staff_to_agent`、`cli_run::run_passes_resume_short_flag_to_a_commander`、`cli_run::run_passes_reserved_looking_args_to_claude`（完整 argv）、`cli_run::run_refuses_old_crew_run_flags_with_a_dispatch_hint`（旧用法给 hint）、`cli_run::run_and_dispatch_help`；PLAN §4.16 验收：`flow::tests::others_flags_agent_without_crew_label`、`serve_flow::flow_graph_full_json`（挂在员工下、没有 `crew=1` 的 agent 终端在 `others` 里 `kind = "agent_not_crew"`）；规程侧见 §4.16「规则落地」的 `grep` 检查 |
| 8 索引常驻、正文按需取、写入查重 | PLAN §4.19 各步验收：旧数据照读、undo 不坏（`memory::tests::entry_without_title_parses_and_roundtrips`、`memory::log::tests::old_record_without_title_still_undoes`）；注入格式（`prompt::tests::memory_section_titled_entries_as_index`、`untitled_entries_injected_in_full`、`pinned_entries_full_text_first`）；额度保证记忆段不超限（`prompt::tests::inject_quota_bounds_memory_section`）；查重（`memory::tests::add_refused_when_similar_lists_candidates`、`memory::similar::tests::paraphrase_pair_scores_at_least_candidate_threshold`）；员工会去取正文：MI3 之后 pi、claude、codex 三家真实演示（§4.19「MI3」） |
| 12 网页不派活、不读屏、不发消息 | PLAN §4.0「S3 不做」的 `git grep` 检查无输出 |
| 12 MCP 只走 stdio | `crew mcp --help` 没有端口参数；`src/mcp/` 只读写 stdin / stdout（`mcp::tests::stdout_only_protocol_lines`） |
| 13 serve 不开给网页 | `tests/serve_stdio.rs`（`hello_carries_the_api_level_and_build`、`a_request_round_trips_like_http`、`stdin_eof_stops_the_server`）；`tests/serve_api.rs`：`missing_token_returns_401`、`bad_host_rejected`、`any_origin_rejected`；`tests/serve_write.rs`：`write_with_any_origin_rejected`、`write_without_token_rejected`、`memory_secret_refused_without_echo`；`tests/serve_term.rs::stream_refuses_any_origin_and_accepts_the_token_header`；`serve::guard::tests::*` |
| 14 不跨文件系统读写数据 | 外壳源码里没有数据目录路径：`git grep -n '\.crew\|wsl.localhost\|wsl\$' -- desktop/` 无输出（D1 验收） |
| 15 外壳不含业务逻辑 | `cargo tree -p crew-desktop -e normal --prefix none --format '{p}' \| grep '^crew-rs '` 无输出（外壳不依赖库 crate）；外壳拉起的命令行在 D1 测试里断言完整 argv |
| 16 支持的平台 | Linux：根目录三条检查命令；Windows 原生：W1 验收（PLAN §4.11：在 WSL 里交叉编译 `x86_64-pc-windows-gnu`，`cargo clippy --target x86_64-pc-windows-gnu --all-targets -- -D warnings` exit 0，`bash scripts/win-test.sh` 把 `cargo test --no-run` 的测试二进制拷到 Windows 临时目录运行全绿；`home::tests` 有 `%USERPROFILE%\.crew` 用例）；codex 在原生 Windows 上按长度放行：`run::tests::codex_prompt_within_windows_budget_allowed`、`run::tests::codex_prompt_over_windows_budget_refused_with_hint`（Linux 上也跑的纯函数测试），Windows 上的 `cli_hire::codex_hire_allowed_on_windows`、`cli_run::codex_within_budget_starts_on_windows`、`cli_run::codex_over_budget_refused_on_windows_no_hc_call`；WSL2：D1 在 Windows 上实际打开一次（截图）；macOS：暂无专门验证，见 PLAN §4.0。真实 agent 在原生 Windows 上上岗不在 W1 验证范围（见「以后再说」） |
| 17 原生 Windows 上系统提示写临时文件 | PLAN §3.6 的测试：`agent::tests::prompt_file_only_for_pi_claude_on_windows`、`promptfile::tests::*`（文件名、清理规则、`%TEMP%` 警告，纯函数，Linux 上也跑）；Windows 上的 `cli_run::windows_pi_prompt_file_matches_system_prompt`、`cli_run::windows_secret_in_prompt_refused_no_file_no_hc_call`、`cli_run::windows_hc_failure_removes_prompt_file`；Linux 不变：现有 `agent::pi::tests::argv_exact`、`agent::claude::tests::argv_exact`、`cli_run::*` 的期望值不改，另加 `cli_run::linux_run_writes_no_prompt_file`；`scripts/win-e2e.sh` 用真实 hc.exe 检查文件在实例结束后的下一次 `crew run` 被删 |
| 18 自带 skill 的安装（已撤销） | 无：2026-11-24 用户决定撤回该功能，相关模块、命令、接口与测试一并删除 |
| 19 前端用 React，构建产物不入库 | `git ls-files web/dist desktop/ui/dist node_modules` 无输出；从零构建：`git clean -xdf web desktop/ui node_modules && make check` exit 0；缺产物时 `cargo build` 报错并提示 `make web`（`build.rs`）；`tests/web_bundle.rs::index_html_has_no_inline_script`；`tests/serve_api.rs::app_js_served_with_js_content_type`（CSP 仍是 `default-src 'self'`）；`pnpm exec tsc --noEmit` exit 0 |
| 20 协作图只看父子关系与状态、不读会话文件 | PLAN §4.16 验收：`tests/serve_flow.rs`（`flow_graph_full_json`、`flow_graph_all_list_failure_keeps_nodes`、`flow_graph_hc_failure_returns_502_with_hint`、`flow_graph_requires_token`）、`src/flow/tests.rs`（`node_set` 的展平、防环、`others` 标「非 crew 启动」）、`web/src/flow/*.test.ts`（`make web-test`）；`git grep -nE 'transcript|session_files' -- src/` 无输出；`git grep -n 'api/flow/activity' -- src/ web/src/` 无输出 |
| 21 Rust 只写英文，界面语言由前端决定 | `arch_tests::user_text_has_no_han`（生产代码里含汉字的字符串字面量只能出现在 `AGENT_FACING` 登记处；C7 起不再有 `PENDING_FILES`）；`cli_english` 的三个测试：`help_texts_have_no_han`、`usage_and_success_outputs_have_no_han`、`refusals_have_no_han`（C7）；`scripts/i18n.mjs check`（经 `make web-test`；2026-11-26 起只查界面代码不新增写死的汉字、托盘文案长度）；`crew-desktop` 的 `tray::` 测试与 `capabilities_grant_main_window_only`；发布前 `make i18n-release-check`（只查 README 英文译本是否过期）。方案：`/home/p3g4s/crew-rs-runs/i18n/proposal.md` |
| 22 入口与权限按角色分 | 员工只走 MCP：`agent::pi::tests::extension_file_always_has_crew_server`、`extension_file_registers_crew_then_extra_servers`、`no_extensions_flag_loads_builtin_mcp_back`，`cli_run::extra_mcp_pi_extension`（pi 扩展第一行注册 `crew mcp --staff <名字>`，`"exposure":"direct"`），`crew agents` 三家 `memory_tool=MCP (crew mcp)`；工具清单为 9 个：`mcp::tests::tools_list_has_mem_get`、`mcp::tests::mem_get_returns_full_entries_only_for_self`（PLAN §4.19 MI2）；身份与只读：`tests/cli_session.rs` 的 `staff_session_mem_write_on_other_refused`（含自己的写命令、读命令照常）、`staff_session_refused_without_crew_staff`（只剩 hc label，`CREW_STAFF` 改成 Commander 名也被拒；hire / run / revive / serve 同拒）、`commander_session_writes_other_staff`、`staff_session_mcp_serves_only_itself`、`terminal_of_other_crew_home_is_not_a_session`、`role_defaults_to_staff_and_lint_rejects_unknown`；`hc::caller::tests::*`（祖先进程找上岗终端、伪造的近处地址盖不住真实终端）、`staff::session::tests::*`；直接 `pi --commander`（PLAN §4.20 第三步）：`cli_prompt::prompt_file_equals_run_dry_run`、`arch_tests::commander_data_writes_refresh_prompt_cache`。实测前提（pi 经扩展调 `crew_mem_add`、codex `workspace-write` 下经 MCP 写 `CREW_HOME`）：`/home/p3g4s/crew-rs-runs/v2-mcp-staff/report.md` |
| 23 不做交接 | PLAN §4.22 各提交的验收：`git grep -nIiE 'handoff\|交接' -- src prompts web/src pi-extension` 无输出；`tests/` 里只剩 `cli_lint::residual_handoffs_dir_is_ignored`；`crew --help` 没有 `handoff`；`mcp::tests::tools_list_has_mem_get` 断言 9 个工具；`cli_accept::accept_pass_labels_without_kill`（报告没有 `## 交接` 也能验收，什么文件都不写）；`prompt::tests::section_order_fixed` 只有规程 → 档案 → 记忆 |
| 24 名字分层，title 必填，显示名优先 | 员工名可改：PLAN §4.28 验收（`tests/cli_rename.rs`、`tests/serve_write.rs` 的 `rename_via_api_*`）；`crew brief`：`brief::tests::render_lists_paths_under_each_instance`（整行：title 在前、地址在行尾）、`brief::tests::render_puts_the_display_name_first_and_keeps_the_instance_name`（显示名在 title 前、实例名仍在括号里）、`tests/cli_brief.rs` 的 `brief_json_shape`（`--json` 含 `title`）、`brief_shows_the_display_name_first_and_keeps_the_instance_name`；前台退出恢复名字：`tests/cli_run.rs` 的 `unix_foreground_restores_the_name_the_shell_had`、`label_clear_call`（`crew.alias=` 在摘 label 的命令里）；显示名校验：`src/hc/instances.rs::tests::a_display_name_with_invisible_characters_is_refused`、`src/hc/instances.rs::tests::a_display_name_is_trimmed_and_blank_clears_it`；title 必填：`tests/cli_hire.rs` 的 `missing_title_exits_1_with_hint`、`from_dir_without_title_exits_1_with_hint`，`tests/cli_lint.rs` 的 `reports_empty_title`，`tests/serve_write.rs` 的 `hire_and_profile_edit_refuse_an_empty_title`；网页：`web/src/naming.test.ts`、`web/src/flow/label.test.ts`（节点文字不含地址）、`web/src/widgets/staffTitle.test.ts`（`make web-test`） |
| 25 前端只在 crew app 里 | `arch_tests::main_crate_embeds_no_web_assets`（主 crate 不嵌入前端产物）；`tests/cli_serve.rs::open_is_gone_and_no_open_stays_for_old_apps`；`tests/serve_api.rs::root_is_a_notice_for_old_apps`、`tests/serve_api.rs::any_origin_rejected`；安全措施照第 13、19 条验证，不因本条放宽 |
| 27 推理强度 `effort` | PLAN §4.25 验收：适配完整 argv `agent::tests::effort_maps_to_each_agent_flag`；冲突 `agent::tests::effort_conflict_only_for_pi_model_suffix`、`agent::tests::effort_args_hint_points_to_effort_field`；lint / run 拒绝 `cli_lint::reports_effort_args_and_model_suffix_conflict`、`cli_run::effort_args_refused_no_hc_call`、`cli_run::effort_conflict_refused_no_hc_call`；网页改 agent 与 effort `serve_write::profile_edit_changes_agent_and_effort`、`serve_write::profile_edit_effort_conflicts_refused` |
| 26 删除员工是真删除 | PLAN §4.24 验收：`tests/cli_delete.rs`（成功、在岗拒绝、最后一个 commander 拒绝（含 profile 的 name 与目录名不符）、符号链接拒绝、两个 commander 删其一、确认名不符、越界名字、`--json`）、`tests/serve_write.rs` 的 `delete_*`；`git grep -nIi 'archive' -- src web/src` 无输出 |
| 28 工作区：标签页 + 分屏、内容唯一、关闭不结束、模块边界 | PLAN §4.26 各期验收：模型纯函数单测（`web/src/workspace/model/*.test.ts`：内容键唯一、关闭后兄弟补位、序列化往返与版本迁移、cookie 预算）；import 方向测试 `web/src/arch.test.ts`（违反依赖表、在 `keys/` 以外挂 `keydown` / `wheel`、在 `term/session/` 以外 `new WebSocket` / `new Terminal` 都失败）；verify-crew 的工作区流程（分屏后各面板 `data-cols` 与面板尺寸一致、拆分后原面板不重连、关闭面板后 `hc ls` 里终端仍在线）；交互模型 v2（打开不替换、已开就跳、退出即移除、关闭不确认、每个员工一个标签）按 PLAN §4.26「交互模型 v2」V1、V2 的验收 |
| 29 网页可以新开 shell | PLAN §4.26 WB1 验收：`tests/serve_shell.rs`（完整 hc argv、写请求校验缺一条即 403 且不调 hc、相对 / 不存在 / 非目录的 cwd 400 且不调 hc、请求体有 `argv` 等未知字段 400、stderr 审计行、只打了 label 的终端 kill 得 409 且不进 `shells`（`kill_refuses_a_terminal_that_only_carries_the_shell_label`、`instances_lists_shells_and_survives_a_failed_shell_listing`）、hc 调用序列里多出的 `get`（`kill_ends_a_shell_opened_from_the_page`））；`kill` 放行 label 与 argv 都对得上的网页 shell；包装命令逐字 `hc::tests::shell_argv_is_exact`；`CREW_*` 清单 `arch_tests::crew_env_literals_are_listed`；S3 检查 `git grep -nE 'run::launch\|hc::run\(' -- src/serve/` 仍无输出；原生 Windows：`scripts/win-shell-e2e.sh`（T1–T7：删变量、argv 原样回读、cwd、label 与父终端、子进程随 kill 结束、端到端 201 / 伪造 label 409）、`hc::tests::page_shell_argv_accepts_both_powershells_on_windows`、`shell::tests::windows_shell_prefers_pwsh_then_windows_powershell`、`tests/serve_shell.rs` 的 `open_shell_on_native_windows_runs_powershell_through_hc_connect`（`scripts/win-test.sh`）；shell integration 按 PLAN §4.26「交互模型 v2」V3、V4 的验收（新旧包装 argv 都认、各 shell 的注入、提示符出现后标题栏更新） |
| 30 档案不重复配置 | PLAN §3.7 验收：单测 `staff::profile_md::tests::label_lines_that_repeat_profile_toml_are_reported`、`a_stale_value_is_named_on_both_sides`、`a_model_written_next_to_the_agent_is_compared_too`、`skill_sections_and_skill_items_are_reported`、`prose_that_mentions_the_same_words_is_left_alone`（误报边界）、`the_template_has_no_structured_fields`；系统提示 `launch::prompt::tests::the_facts_section_is_generated_from_profile_toml`、`the_facts_section_skips_what_profile_toml_does_not_set`；`tests/cli_lint.rs::hints_profile_md_that_repeats_profile_toml`、`hints_leave_profile_md_prose_alone`；`tests/serve_write.rs::profile_md_put_reports_lines_that_repeat_profile_toml`；`web/src/widgets/driftNotice.test.ts` |
| 34 员工数据变了 app 自己跟上 | PLAN §4.35.9：`tests/serve_stdio.rs` 的事件用例（招聘 / 改名 / 删除 / 写记忆各推一次、读与被拒的写不推）、去抖与指纹单测、外壳转发单测、页面补跑合并单测；verify-crew 替身与真 app（窗口不在前台）逐步截图 |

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
```

旧版本留下的 `staff/<name>/handoffs/` crew 不读不写，`crew lint` 也不管（第 23 条）。

系统提示：上岗时由 crew 现算，不进 `~/.crew`、不进项目目录（第 4、10 条）。Linux、macOS（含 WSL2）以文本参数传给 agent。原生 Windows 上 pi、claude 写成 `%TEMP%\crew\` 下的文件，argv 只传路径（第 17 条）；codex 在所有平台都以文本参数传。文件名、写入顺序和清理规则见 PLAN §3.6。

`project-key`：当前目录所在 git 仓库根路径的规范化形式（例如 `home-p3g4s-habimotion`），用于 hc label `crew.project` 和预渲染的 Commander 提示文件名。

## profile.toml

```toml
name = "fe-dev"
title = "前端工程师"
agent = "pi"                      # 必填：pi | claude | codex
model = "magpie/group/ds-group"   # 可选，交给适配层翻译成对应 agent 的参数
effort = "high"                   # 可选：推理强度 low | medium | high | xhigh | max；缺省用 agent 自己的默认（第 27 条）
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
title = "写 shell 脚本时 ls 用 command ls（本机 ls 是失效的 lsd 别名）"   # 可选；新写入必填，≤ 60 字、单行
text = "本机 zsh 的 ls 被别名成不存在的 lsd，脚本里用 command ls。"
project = ""                      # 空 = 所有项目；否则为路径（规则同 projects）
source = "fe-dev, habimotion, 2026-11-20"   # 自由文本：谁在什么情况下记的
created = 2026-11-20
until = ""                        # 可选过期日期
pinned = false                    # true 时员工不能改，只有人能改
```

上岗时注入：未过期、`project` 为空或匹配当前目录的条目。注入格式（第 8 条）：先是「全文」组（置顶条目在前，然后是没有标题的条目，原文），再是「索引」组（有标题、没有置顶的条目，每条 `- [id] 标题`），两组内部都按文件顺序；某组为空就省略它的小标题，全部为空时写 `（暂无记忆）`。

`title`：没有就省略；有标题的条目正文上限 800 字，没有标题的仍是 300 字（它要全文注入）。额度见 QUESTIONS Q5。未知字段仍报错（`deny_unknown_fields`），所以加 `title` 之前的旧二进制读不了带 `title` 的文件，上线顺序见 PLAN §4.19。

## 启动适配

| 能力 | pi | claude | codex |
|---|---|---|---|
| 档案 + 记忆进系统提示 | `--append-system-prompt <文本>`；原生 Windows：`--append-system-prompt <提示文件路径>` | `--append-system-prompt <文本>`；原生 Windows：`--append-system-prompt-file <提示文件路径>` | `-c developer_instructions=<文本>`（原生 Windows 上整条命令行超预算时拒绝上岗） |
| 推理强度 `effort`（第 27 条） | `--thinking <档位>` | `--effort <档位>` | `-c model_reasoning_effort="<档位>"` |
| 固定 skill（追加） | 每个 `--skill <dir>` | `--plugin-dir <插件目录>` | 不传参数；只允许 codex 本来就扫描的目录里的 skill |
| 运行中改提示 / 工具 | pi 扩展 | 不支持 | 不支持 |
| 记忆工具 | `crew mcp`，经扩展里的 `pi.registerMcpServer` 按会话注册（第 22 条；实现前仍是 CLI `crew mem`，QUESTIONS Q11 方案 C） | `crew mcp`（员工会话里 CLI 只读，第 22 条） | `crew mcp`（员工会话里 CLI 只读，第 22 条） |
| 额外 MCP（追加） | crew 生成的扩展里 `pi.registerMcpServer`，`-e` 加载 | 并入 `--mcp-config` | `-c mcp_servers.<名字>.*` |

本次任务作为首条消息发送；档案、规程、记忆进系统提示，压缩上下文不会丢。

**额外 MCP 是追加式的，结构与 skill 对应**：`config.toml` 的 `[mcp.<名字>]` 是共享池（对应 skill 搜索路径）；员工私有的 `staff/<name>/mcp.toml`（同样写 `[mcp.<名字>]`）自动加载（对应私有 `skills/`）；`profile.toml` 的 `mcp` 按名字引用。员工最终拿到的是 agent 自己的全局配置（例如 `~/.pi/agent/mcp.json`）加上 crew 追加的这些，crew 不屏蔽前者——只给少数员工用的服务器应放进 crew 的池子，不放进 agent 的全局配置。服务器字段：stdio 写 `command`、`args`、`env`；HTTP 写 `url`、`headers`；两种都可选写 `exposure`（`codemode` / `deferred` / `direct` / `hidden`，对齐 pi `registerMcpServer` 的同名字段，只有 pi 用，claude、codex 忽略；2026-11-27 用户要求，是「crew 不检查 MCP 配置内容」的唯一例外：只校验取值）和 `toolExposure`（工具名或 `*` 模式 → 上述取值之一，按工具覆盖 `exposure`；pi 按声明顺序首个匹配，crew 原样保序；2026-11-27 用户要求，同样只校验取值与键非空）。名字 `crew` 保留给记忆工具。

## 命令（第一版范围）

| 命令 | 作用 |
|---|---|
| `crew staff [name]` | 列出当前目录可用的员工 / 看单个员工 |
| `crew hire` | 新建员工（生成 profile.toml 与 PROFILE.md；`--template commander` 用 Commander 模板，模板语言按系统，第 31 条） |
| `crew rename <old> <new> [--json]` | 改员工名（第 24 条，PLAN §4.28）：目录、`name`、revive 要用的 label 一起换；在岗、新名已占用时拒绝 |
| `crew delete <staff> --confirm <staff> [--json]` | 删除员工：整个员工目录删掉，不可恢复（第 26 条）；`--confirm` 必须再写一遍员工名 |
| `crew`（不带参数，在交互终端里） | 员工选择器：列表、输入即过滤、最近启动的排前面，回车即 `crew run <员工>`（第 33 条）；不是终端时照旧打印帮助、exit 2 |
| `crew run <staff> [agent 参数…]` | 在当前终端前台以该员工身份运行 agent：现算系统提示、按适配层拼参数，员工名之后的参数原样接在 argv 最后（第 3 条）；不发首条消息 |
| `crew dispatch <staff> --task <file> [--cwd] [--report-to] [--liaison]... [--doing] [--name] [--dry-run] [--json]` | 派活：现算系统提示，按适配层拼参数，经 `hc run` 在新终端上岗，任务文件作为首条消息（2026-12-01 前是 `crew run --task`）；汇报对象、对接人、「在干什么」记成终端标签（第 32 条） |
| `crew report-to <实例> <目标> [--json]` / `crew doing <实例> <文本> [--json]` | 改在岗实例的汇报对象（并 `hc send` 通知它）/「在干什么」（第 32 条，PLAN §4.33） |
| `crew revive [<实例>...] [--all]` | 机器 / WSL 重启后，把 `stopped_by_restart` 的员工按原员工、原 cwd、原实例名重新上岗并接回原会话（会话 ID 存在 hc label 上，PLAN §4.15） |
| `crew mem <staff> list/search/show/add/update/retire/undo/log` | 记忆读写与只读检索（带把关）；`search` 默认搜当前有效条目，`--all` 连日志里已退役、已撤销的条目一起搜；`show <id>…` 按 id 取完整条目（只读）；`add` 必须带 `--title`，与已有条目相似时拒绝并列出候选，`--not-same-as <id>…` 确认不是同一件事；`update` 可改正文、`--title`、`--project`、`--until` |
| `crew brief [--all] [--json]` | 只读：列出在岗实例（hc 里带 `crew=1` label 的终端）的显示名、title、员工、实例名、状态、cwd、`orphan` 标记、地址（人读输出以显示名或 title 开头、实例名在括号里、地址在行尾，第 24 条），以及 `crew.task` / `crew.report` / `crew.branch` label；默认只列本终端派出去的实例（hc 终端的 `parent`），`--all` 列全部（PLAN §4.20） |
| `crew alias <地址> [<显示名>] [--clear] [--json]` | 给一个实例起显示名（label `crew.alias`，第 24 条）：实例名与地址不变，网页、协作图、标签页与 `crew brief` 一起改；`--clear` 恢复默认；长度上限 40 字符，拒绝控制字符、不可见字符（Cf、U+2028/U+2029）与凭据（PLAN §4.8） |
| `crew prompt [--write] [--json]` | Commander 的预渲染系统提示：不带 `--write` 只读，列出 `<CREW_HOME>/cache/pi-commander/prompts/` 里每份文件的员工、项目根、字数和是否过期；`--write` 按当前数据重新渲染全部 `role = "commander"` 员工（PLAN §4.20） |
| `crew lint` | 检查数据目录：字段、引用的 skill 是否存在、记忆超限、凭据；另有提示级检查（近重复条目：与写入查重同一个相似度函数、阈值更高；`until` 已过期未退役；额度用到 90%），只写 stderr、不改退出码 |
| `crew agents` | 列出支持的 agent 与各自能力 |
| `crew mcp` | stdio MCP：员工读自己的档案 / 记忆，检索自己的记忆，按 id 取记忆正文，写记忆（9 个工具，第 22 条） |
| `crew serve --stdio`；`crew serve [--port N] [--no-open] [--exit-on-stdin-close]` | **不出现在 `crew --help` 里，供 app 内部使用**（2026-12-03 用户决定；`crew serve --help` 照常可看）。员工、记忆、终端的接口（只绑 127.0.0.1，不提供网页，第 25 条）。`--stdio` 给桌面 app：stdin / stdout 上收发帧（PLAN §4.31.2），stdin 关闭即退出。HTTP 模式只给测试和调试：默认端口 7878，`--port 0` 由系统分配，stdout 只打印一行带 token 的地址，token 只认 `X-Crew-Token` 头，带 `Origin` 的请求一律拒绝（第 13 条）；`--exit-on-stdin-close` 时 stdin 关闭即退出；`--no-open` 不起作用，只为让旧版 app 认出 crew 并看到说明页 |

## 与旧版 teamup 的关系

早期版本的 `crew` 数据在 `~/.config/teamup`。两者命令同名，不要同时放进 PATH；迁移脚本放到后续阶段。

## 以后再说

任务分级（`crew ask`）；`crew request` 申请帮手；从 teamup 迁移现有员工；字体打包进二进制；原生 Windows 和 WSL 两份数据之间的迁移 / 同步；原生 Windows 上超出命令行预算的 codex 员工（等 codex 有读提示文件的参数，或实测 `model_instructions_file` 配置键之后再议）；Linux / macOS 也改成文件传参（现在系统提示原文会出现在 `/proc/<pid>/cmdline`、`ps` 和 `hc get` 的 argv 里，见 PLAN §4.11 风险）；在原生 Windows 上实测真实 pi / claude 上岗（W1 只验证编译和测试，Windows 上没有装这三个 agent）；网页全文搜索的持久索引（现在的 `/` 只过滤员工列表；做全文搜索时，第一版在内存里按 mtime 重读，不落盘索引）。
