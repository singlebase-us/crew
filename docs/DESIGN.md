# crew-rs 设计

crew-rs 是自部署、轻量的 Agent 员工管理工具，定位为 **herdr 的团队层**：herdr 管终端和进程，crew-rs 管员工是谁、会什么、记得什么、怎么上岗。命令行入口是 `crew`。

状态：设计已定（2026-11-20），骨架阶段。

## 决定

1. **没有常驻服务。** 只有 CLI（`crew`）和 stdio MCP（`crew mcp`，由 agent 拉起）。核心逻辑写成库，以后如需网页再加 `crew serve`，不改业务逻辑。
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

系统提示不落盘：上岗时由 crew 现算，以文本参数直接传给 agent。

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
| 档案 + 记忆 + 交接进系统提示 | `--append-system-prompt <文本>` | `--append-system-prompt <文本>` | `-c developer_instructions=<文本>` |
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
| `crew mem <staff> list/add/update/retire/undo` | 记忆读写（带把关） |
| `crew handoff <staff> --from <file>` | 保存当前项目的交接（来源文件由项目自己管） |
| `crew lint` | 检查数据目录：字段、引用的 skill 是否存在、记忆超限、凭据 |
| `crew agents` | 列出支持的 agent 与各自能力 |
| `crew mcp` | stdio MCP：员工读自己的档案 / 记忆，写记忆，写交接 |

## 与旧版 teamup 的关系

旧版是 Python 的 `crew`（`/home/p3g4s/herdr-teampup`，数据在 `~/.config/teamup`）。两者命令同名，切换前不要同时放进 PATH；迁移脚本放到后续阶段。

## 以后再说

网页与 `crew serve`；任务分级（`crew ask`）；`crew request` 申请帮手；从 teamup 迁移现有员工。
