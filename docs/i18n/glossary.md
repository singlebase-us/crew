# 术语表（中文 → 英文）

用户 2026-11-25 确认（Q8；托盘两项 Q12）。CLI、界面英文原句、README 译本都按本表定名；表里没有的词先在报告里提出，不要自己发明新的定名。写法规则见 [`style.md`](style.md)。

| 中文 | 英文 | 说明 |
|---|---|---|
| 员工 | staff member（复数 staff） | 和命令 `crew staff` 一致 |
| 招聘 | hire | `crew hire` |
| 删除（员工） | delete | `crew delete`；真删除、不可恢复，取代已废弃的「归档」（DESIGN 第 26 条） |
| 上岗 | start（a staff member） | 对应 `crew run`；不用 deploy 或 launch，避免和桌面外壳的「启动」混淆 |
| 适配层 | adapter | 拼接 agent 参数与系统提示的部分；文案例 `args contain …, which the adapter controls` |
| 下岗 | stop | 停掉在岗实例，与「删除」delete 区分 |
| 在岗 / 在岗实例 | on duty / running instance | 界面标题用「On duty」 |
| 实例 | instance | |
| 档案 | profile | 即 PROFILE.md |
| 记忆 / 记忆条目 | memory / memory entry | |
| 标题（记忆） | memory title | 界面原句写 `Memory title`，不和员工的 `Title`（头衔，profile.toml 的 `title`）共用一个 key：词典以英文原句为 key，共用就只能有一个中文译法，两处必有一处译错 |
| 退役（记忆） | retire | `crew mem retire` |
| 撤销 | undo | |
| 成员规程 | member protocol | 即 `prompts/protocol.md` |
| 系统提示 | system prompt | |
| 派活 / 任务 | assign / task | |
| 回报 | report back | |
| 评审线 | reviews to | 2026-12-03 起不再是 profile.toml 字段（DESIGN 第 32 条）；汇报关系用 report to |
| 全局 / 项目专属 | global / project-scoped | `scope` 的取值不译 |
| 固定 skill | pinned skill | |
| 协作图 | Team flow | 页面标题；与代码里的 `flow` 一致 |
| 工作路径 | active path | 图上高亮的那串父/子边；图例与边的 aria 必须同一说法 |
| 根终端 / 组头 | root terminal | |
| 非 crew 启动 | not started by crew | |
| 未定位 / ≈ 推测 | not located / ≈ guessed | |
| 格式已变化 | format changed | |
| 凭据 | secret | 和 `secrets.rs` 一致 |
| 白名单 | allowlist | 允许列表；例 `host is not in the allowlist` |
| 员工私有 | staff-private | 员工目录下的 `mcp.toml`、`skills/`；修饰语，例 `the staff-private mcp.toml` |
| 数据目录 | data directory | |
| 桌面外壳 | desktop shell | |
| 安装包 | installer | NI 安装包；`rerun the crew installer` |
| 自带的 crew | the bundled crew | 与 `chooser.crew_note_bundled`、`src/config/skills.rs` 的 bundled 一致 |
| 外壳内部状态损坏 | shell state is corrupted | `Mutex` 中毒；指外壳自身状态，不是 `internal state` |
| 已排除（自动查找时跳过的 crew） | skipped | 例 `skipped /path/to/crew: serve --help has no --no-open` |
| 登录 shell 的 PATH | login shell PATH | 例 `no login shell PATH`；与 `run crew run from a login shell` 同词 |
| 高级（设置区） | Advanced | 选择页的设置区；`chooser.advanced_summary` |
| 运行位置 | run location（This PC / WSL distro） | |
| WSL 环境 | WSL environment | 网页设置页的节名（不分 WSL / 本机）；值是发行版名或「不使用（本机）」 |
| 打开窗口（托盘） | Open window | 托盘菜单项，恢复关窗后隐藏的窗口；也是 Rust 内置的英文缺省，两处必须一致（close-to-tray 新增，待确认） |
| 切换 WSL 环境…（设置页 / 失败屏） | Switch WSL environment… | 打开选择页；2026-11-29 起托盘不再有这一项 |
| 退出（托盘） | Quit | 同上 |
| 提示：（标签） | Hint: | 网页标签首字母大写；CLI 里是 `hint: ` |
| 问题（lint） | problem | 与 CLI 的 `lint found {n} problems` 一致，不用 issue |
| Commander、skill、MCP、hc、herdr、agent、pi、claude、codex、lint | 不译 | |
| 用户 | user | |

## 近义文案的定译

同一件事在不同页面各写了一句时，中文保持原样（改动会让界面文字变化），但英文必须用同一个说法，
否则译员一人一个译法。下表是这几组的唯一译法（review-w A6）。

| 中文 | 英文 | 对应 key | 说明 |
|---|---|---|---|
| 文件已被别处修改 / 记忆已被别处修改 | Changed elsewhere | `docs.conflict_title`、`dialogs.profile_conflict_title`、`memory.conflict_title` | 冲突标题统一用 `Changed elsewhere`，不写 `modified`、`edited`；被改的是文件还是记忆由上下文（弹层正文）说明，标题里不再区分 |
| 重新载入后再改。 / 重新载入后再编辑。 | Reload, then edit again. | `memory.conflict_hint`、`dialogs.profile_conflict_next` | 两句都译成同一句：动作是 reload，之后是 edit；不用 `change`，也不用 `try again` |
| 从托盘菜单退出 crew（没有托盘图标时关闭窗口），再重新打开（各种「外壳出错，重开一次」） | quit crew from the tray menu (or close the window if there is no tray icon), then open it again | `desktop/ui/src/tauri.ts` 的 `asProblem`、`desktop/src/main.rs` 的 `REOPEN_HINT` | 有托盘时关窗只隐藏窗口（PLAN §4.12「关窗缩到托盘」），退出要走托盘「退出」；没有托盘时关窗仍即退出；不用 `reopen`、`restart` |
| 父子关系成环，已在这里断开 / 父子关系成环，已断开 | Parent-child cycle, cut here | `shell.cycle_title`、`flow.chip_cycle_title` | `cycle` 指父子关系成环；`cut here` 只用在能指出断开位置的场合，图上的标记（`chip_cycle_title`，空间小）也用它，保持一致 |
