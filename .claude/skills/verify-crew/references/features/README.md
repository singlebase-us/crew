# crew-rs 验证地图

这个目录是验证 crew 用户可见行为的维护来源。先读索引，再按对应功能文件里的步骤驱动。

## 基线前置

- 一个 run 由 `crew-verify launch` 建立：临时 `HOME`/`CREW_HOME`、假 `CREW_HC`/假 agent、`crew serve --port 0 --no-open`、基线员工 `alice` 与 `bob`（bob 的 `reviews_to = "ghost"`，故意留一个 lint 问题）。
- 所有命令都在 run 目录里执行；下面用 `$VERIFY` 代表 `<仓库根>/.claude/skills/verify-crew/scripts/crew-verify`。
- `crew-verify doctor` 必须全绿才驱动。**不要驱动不是本次 run 启动的实例**（看 `run.env` 里的 `SERVE_PID`）。
- 网页驱动要先 `crew-verify web start`（需要 `PLAYWRIGHT_DIR`，见 SKILL.md）。一次 run 一个浏览器会话，跑完 `crew-verify web stop`。
- **网页处在 React 重写的阶段 0**：只有员工列表和档案标签（只读）可用，其余页面是占位组件。下面功能文件里的网页步骤要等第 1 阶段；在那之前用 CLI 入口驱动，并在报告里写明“网页入口未驱动：阶段 0 占位”。

## 驱动约定

- 从基线状态开始；功能文件里写了前置条件时按它先补状态。
- 优先稳定句柄：`data-name`、字段标签、`#id`、ARIA role + name；不用坐标和 Tab 顺序。
- 命令按字面执行，引号与参数不要改写。
- 网页动作走 `crew-verify web …`，终端动作走 `crew-verify cli -- …`，读受管文件走 `crew-verify cat …`。
- 变更类旅程做完后，用只读的第二视角（`staff --json`、`mem list --json`、`cat` 文件）确认落盘，而不是只看页面提示。
- 清理只删本次 run 的临时状态（`crew-verify stop`），证据一律保留。

## 证据与跳过报告

- 采“动作 + 结果状态”，不只最终画面。
- 网页证据：`web shot --out <功能>/<步骤>.png`，必要时 `web aria --out <功能>/<步骤>.txt`，页面 console 用 `web console` 记录（应为 `[]`）。
- CLI 证据：完整命令、stdout、stderr、退出码。
- 变更证据：`crew-verify cat` 或对应 `--json` 的第二次读取。
- 每个证据文件在报告里写明功能 ID 与入口。
- 入口到不了就报告失败：写清尝试过的命令和没满足的前置条件，**不要用另一个入口的成功冒充**。

## 功能入口契约

每个功能文件以 H1 标题 + 一段用户可见行为说明开头，然后恰好四个 H2，顺序固定：

1. `Sub-features`：短 ID + 一行行为说明。
2. `How to get to it (user POV)`：所有用户入口（CLI 子命令、网页按钮/标签页）。
3. `Driving it with crew-verify`：以 `Preconditions:` 开头，每条是“用户动作 → 确切命令 → 可观察结果”。
4. `Gotchas`：会浪费或作废一次验证的坑。

## 功能索引

| 功能 | 文件 | 主要入口 | 状态 |
|---|---|---|---|
| 员工列表与员工页 | `staff.md` | 网页左侧列表 / `crew staff` | 已驱动 |
| 招聘与归档 | `hire.md` | 网页 `＋ 招聘` / `crew hire` | CLI 已驱动；网页待第 1 阶段 |
| 记忆 | `memory.md` | 员工页「记忆」「日志」标签 / `crew mem` | CLI 已驱动；网页待第 1 阶段 |
| 交接 | `handoff.md` | 员工页「交接」标签 / `crew handoff` | CLI 已驱动；网页待第 1 阶段 |
| lint | `lint.md` | 顶栏 `#lint-badge`（有问题才出现）/ 详情页 `.lint-warn` 警告条 / `crew lint` | 徽章与警告条在阶段 0 已驱动；弹层待第 1 阶段 |
| Skill 安装 | `skills.md` | 顶栏 `Skill` / `crew skills` | CLI 已驱动；网页待第 1 阶段 |
| serve 生命周期 | `serve.md` | `crew serve`（token、`--exit-on-stdin-close`） | 已驱动（Linux CLI） |
| 桌面外壳 | `desktop.md` | `setup.exe` → 选择页 → 「启动」 | Windows 实机，`crew-verify` 不驱动，用 `scripts/windows/*.ps1` |

## 桌面外壳

`desktop/` 不经过 `crew-verify launch`：要真窗口和 Windows。安装包、选择页、本机自带 crew、WSL 自动探测、强杀无残留的验证步骤与 PowerShell 辅助脚本见 `desktop.md`。外壳依赖的 `crew serve --exit-on-stdin-close` 在 Linux 上就能验证，见 `serve.md`。
