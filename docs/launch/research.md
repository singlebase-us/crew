# 首发参考与决策

2026-12-15 由 Eagle Search 抓取 X、Reddit 样本，以 HN 原帖补充对照。数字为抓取时的快照。X 浏览量会受账号和分发影响，Reddit 数据来自第三方接口。样本按相关性选取，不能用来估算 crew 的曝光量或归因。

| 渠道与帖子 | 观察到的数据 | 对 crew 的启发 |
|---|---:|---|
| [X · Worktrees for Buzz 首发](https://x.com/pyus13/status/2131046006393598134) | 42,035 浏览、66 赞、10 转发、4 回复 | 一句话给具体使用场景：在一处看见分支、PR 与会话。crew 的第一张图也应该让读者立即看见任务、负责人和汇报去向。 |
| [X · Worktrees for Buzz 后续更新](https://x.com/pyus13/status/2132521382831694006) | 17,838 浏览、36 赞、4 转发、1 回复 | 后续帖单独讲「从哪创建的 worktree」，避免重复整份产品介绍。crew 可以一次只展示一次交接或一次记忆恢复。 |
| [Reddit · Orca 与 Claude Code Projects 的比较](https://www.reddit.com/r/ClaudeCode/comments/1yl1y73/do_i_actually_need_orca_if_im_already_using/) | 2 分、8 评论 | 用读者已有的工作方式作起点。解释多开终端之外，如何知道谁接了任务、谁要验收。 |
| [Reddit · Agent Orchestration Station](https://www.reddit.com/r/ClaudeCode/comments/1yioxii/the_agent_orchestration_station_a_solution_to/) | 13 分、12 评论 | 跨 agent 是可讨论的切入点，适合让同一个例子里实际出现两个 agent，而非只列支持清单。 |
| [HN · Foremerge](https://news.ycombinator.com/item?id=49789356) | 45 分、20 评论 | 作者指出 worktree 之外的具体协作问题。crew 聚焦「派给谁、向谁汇报、谁验收」。 |
| [HN · ChatML](https://news.ycombinator.com/item?id=47303711) · [Shikigami](https://news.ycombinator.com/item?id=48966140) | 分别 6 分、12 评论和 7 分、2 评论 | 并行会话和 worktree 已是读者熟悉的描述，放在演示里解释它的用途即可。 |

首发演示用公开样例仓库做一次小改动。Commander 派任务到开发角色，交回结果后安排评审，最后在协作图和终端中展示接受结果。为开发和评审各用一个真实 agent。记录实际步骤和耗时后，才考虑写数字。

用一张协作图加终端的实拍做主图。下一个帖子截取评审交接，第三个帖子再演示角色记忆。素材包里的两张已有截图可用于静态首发，短视频分镜对应一次尚待录制的实际运行。
