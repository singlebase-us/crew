# crew

[English](README.md) | 简体中文

**herdr 的团队层：让 `hc` 起的每个 coding agent 都是带着档案、记忆和交接上岗的员工。**

`0.0.1` 早期版本，命令和 `--json` 结构都可能变 · 需要 herdr-core（`hc`） · Linux / Windows / WSL2（macOS 未实测）

herdr<!-- 链接：herdr 公开地址待用户提供 -->（`hc`）管终端和进程，crew 管员工：是谁、会什么、记得什么、怎么上岗。

<!-- 截图：协作图，待重截 -->

## 亮点

- **起的是员工，不是裸进程**：带着档案、固定 skill 和回报规则上岗。
- **记忆和交接跟着员工走**：按项目注入，重启后用 `crew revive` 接回原会话。
- **纯文件，不碰项目**：数据都在 `~/.crew`，项目仓库里不放任何文件。
- **一个二进制，没有常驻服务**：命令行、MCP 和本机网页都在 `crew` 里。

和只用 `hc` 比多了什么、crew 不做什么、它怎么工作，见[常见问题](docs/faq.md)。

## 快速开始

### 1. 准备

- herdr-core 的 `hc`：派活和接回都经它，已在 0.1.21 / 0.1.22 上验证。
- pi、claude、codex 至少装一个：pi 是一等公民，claude、codex 尽力兼容，见 [docs/coding_agents/](docs/coding_agents/README.md)。
- Rust ≥ 1.89，Node ≥ 22.12，pnpm 10。

### 2. 从源码安装

```bash
make web                 # pnpm install --frozen-lockfile && pnpm build，生成 web/dist/
make release             # 可选：只构建，产物 target/release/crew
cargo install --path .   # 装到 ~/.cargo/bin/crew
crew --version           # crew 0.0.1
```

PATH 上如果还有早期的 Python 版 `crew`，先移走它，或用绝对路径调用。

### 3. Windows 安装包

在 Linux 或 WSL 里交叉编译，前置条件见[安装细节](docs/faq.md#安装细节)：

```bash
make desktop-installer   # 产出 target/installer/crew-<版本>-x64-setup.exe
```

### 4. 第一个员工

想先试用、不动 `~/.crew`，就先 `export CREW_HOME=$(mktemp -d)`。

```bash
crew hire reviewer --agent pi --title 代码评审
# 已 hire reviewer（代码评审，agent=pi，scope=global）

crew staff                                   # reviewer  代码评审  pi  global  0
crew run reviewer --task task.md --dry-run   # 只打印完整的 hc 命令和系统提示，不启动
crew run reviewer --task task.md             # 在新的 hc 终端里上岗，任务文件全文作首条消息
crew run reviewer                            # 不带 --task：在当前终端开交互会话
crew serve                                   # 打印带 token 的 http://127.0.0.1:7878/?token=… 并打开浏览器
```

## 命令一览

| 命令 | 作用 |
|---|---|
| `crew hire` | 新建员工 |
| `crew staff [name]` | 列出或查看员工 |
| `crew run <staff>` | 上岗 |
| `crew revive` | 重启后接回员工 |
| `crew mem <staff> …` | 查看和修改记忆 |
| `crew handoff <staff>` | 保存交接 |
| `crew agents` | 支持的 agent |
| `crew lint` | 检查数据目录 |
| `crew mcp` | stdio MCP |
| `crew serve` | 本机网页 |

参数看 `crew <命令> --help`。列表和查看类命令都支持 `--json`。退出码：`0` 成功，`1` 校验失败或拒绝，`2` 用法错误，`3` 外部命令失败。

## 文档

- [docs/faq.md](docs/faq.md)：常见问题，和只用 `hc` 的对比
- [docs/comparison.md](docs/comparison.md)：和其他工具的对照
- [docs/DESIGN.md](docs/DESIGN.md)：设计决定
- [docs/PLAN.md](docs/PLAN.md)：模块与验收
- [docs/arch/](docs/arch/)：架构图
- [docs/QUESTIONS.md](docs/QUESTIONS.md)：待定问题
- [AGENTS.md](AGENTS.md)：开发约定

## 许可证

待定。
