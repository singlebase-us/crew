# crew 首发素材包

GitHub About：**An IDE for teams of coding agents. Dispatch work, see who’s doing it, and review the results.**

推荐 topics：`coding-agents`、`developer-tools`、`agent-orchestration`、`git-worktree`、`claude-code`、`codex`。

以下帖子是可编辑草稿。带下载链接的首发帖等 0.1.0 可匿名下载后再发。主链接统一使用 https://github.com/singlebase-us/crew 。

[真实帖子与指标快照](research.md)

## X 首发短帖

Claude Code 写实现，Codex 审改动，谁来接报告？

crew 给 coding agent 团队一个工作区。Commander 派活，协作图显示谁在做什么，做完交回验收。员工的项目记忆会跟到下次开工。

https://github.com/singlebase-us/crew

配图：协作图与终端同屏。字幕顺序为「派活」「回报」「验收」，每幕只指向一个可见动作。

## 中文首发帖

**Claude Code 写实现，Codex 审改动，谁来接报告？**

开两个 agent 终端很容易。真正难的是过十分钟还知道：谁在改哪个分支？谁该回报给谁？上次定好的项目约定，重启以后谁还记得？

所以我做了 crew。给 Commander 一个需求，它可以把活派给不同角色。每个员工有独立终端，可以用独立 Git worktree。协作图显示大家在做什么，做完沿汇报树交回验收。下次开工，档案和项目记忆还在。

crew 0.1.0 已发布。Windows 有桌面版，Linux 有 CLI。装好 crew 和 teamup skill，就可以从一个 Commander 开始。

https://github.com/singlebase-us/crew

如果你也开着多个 agent，最容易丢掉的是任务边界、工作进度，还是项目上下文？

配图：`team-workspace.jpg`。图片说明：crew 工作区上方展示员工能力，下面的协作图与两个 agent 终端并排。

## 英文首发帖

**Show HN: crew – dispatch work to coding agents and review what comes back**

I built crew because I kept opening more coding agent terminals and losing track of who owned which task. A terminal shows what one agent is doing. I wanted a workspace that shows what the team is doing.

In crew, a Commander can dispatch work to pi, Claude Code, or Codex in separate terminals and Git worktrees. The team graph shows who reports to whom. Staff can hand work back for review, and their profiles and project memory carry over to the next session.

The desktop app is available on Windows, with a CLI for Linux. The repo includes a short setup for the teamup skill that gives Commander its workflow.

https://github.com/singlebase-us/crew

If you already work with multiple agents, I’d love to know how you handle task ownership today.

配图：`team-workspace.jpg`。Alt: Crew’s team graph next to two coding agent terminals.

## 后续帖 1 · 一次真实派活

**两个 agent 可以同时干活。它们也能同时踩进同一个目录。**

我在 crew 里用这个流程：先把实现和评审拆成两个任务，再给实现任务指定 Git worktree。协作图上能看到任务分给了谁，结果会交回 Commander 验收。

如果你已经在用 worktree 隔离 agent，想看看这个流程哪里能少敲几条命令，欢迎拿一个实际任务试试。

https://github.com/singlebase-us/crew

配图或短视频：选一个可公开的样例需求，录下分配 worktree、协作图出现任务、报告返回的三个画面。用一次真实运行录制，画面只保留测试仓库路径和测试数据。

## 后续帖 2 · 会话结束后的团队记忆

**评审习惯这类事，我不想每次开新会话都重新解释一遍。**

crew 的员工有自己的档案和记忆。通用约定可以随员工走，项目约定只在对应项目加载。比如在一个项目里记住「测试断言完整 argv」，下一次派活时就能带上这条规则。

你会把什么留在仓库的说明文件里，什么留给某个角色自己记？

https://github.com/singlebase-us/crew

配图：`staff-profile.jpg`。发布时可加第二张实拍，展示一条项目记忆和它的适用范围。

## 发布节奏与复盘

- **首发当天**：先用未登录环境打开仓库、README 和 Releases，并验证安装与 teamup。再发一条主帖，集中回复实际使用问题。
- **第 2–3 天**：发 worktree 派活实录，评论里链接到可复现的示例或命令。
- **第 5–7 天**：发角色记忆图文。把首周最常见的安装问题补进 README，把可复现的反馈整理为 issues。
- **首周复盘**：记录 GitHub 的访问、克隆和 Release 下载，结合评论看哪些渠道带来了真实试用。每篇只测试一个主卖点，便于判断读者对哪部分有兴趣。

素材目录中的图片来自仓库已有的真实 UI 截图。发布前打开原图检查用户名、目录和终端内容，确认可以公开。
