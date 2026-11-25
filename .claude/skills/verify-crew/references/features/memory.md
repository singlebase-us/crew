# 记忆

员工记忆是跨任务仍成立的经验（一句话一条），可以新增、编辑、退役（从记忆里删掉）、撤销，全部变更进日志。网页和 CLI 改的是同一份 `staff/<name>/memory.toml` + `memory.log`。

## Sub-features

- `mem-add` 在“记忆”标签页输入一句话、回车或点“添加”，toast 给出新 id。
- `mem-edit` 行内“编辑”弹层改文本，保存后 toast 给出 id。
- `mem-retire` 行内“退役”弹层确认后从记忆删掉（日志保留原文）。
- `mem-log` “日志”标签页列最近 50 条变更（新的在上），操作列是中文（`新增` / `修改` / `退役` / `撤销`）后面跟英文 id；每行可“撤销”，撤销本身也进日志。
- `mem-cli` `crew mem <staff> add|list|update|retire|undo|log`，`list`/`log` 支持 `--json`。
- `mem-limits` 单条与总量上限（`/api/meta` 的 `limits.memory_entry_chars` / `memory_total_chars` / `memory_entries`），到上限时先退役旧条目。

## How to get to it (user POV)

- 网页：员工页 → `记忆` 标签（输入框 + 条目表）、`日志` 标签（变更表）。
- CLI：`crew mem <staff> add "<一句话>" [--source …] [--project …] [--until …] [--pinned]`、`crew mem <staff> list [--all] --json`、`crew mem <staff> log --json`、`crew mem <staff> update <id> "<新文本>"`、`crew mem <staff> retire <id>`、`crew mem <staff> undo [op]`。

## Driving it with crew-verify

Preconditions:

- `crew-verify doctor` 全绿；网页驱动已启动；`alice` 记忆为空或至少可再加一条。

- **打开记忆页。** 跑 `crew-verify web click --selector '#staff .row[data-name="alice"]'` 与 `crew-verify web click --role tab --name '记忆'`。正文出现输入框（placeholder `一句话：跨任务仍成立、能改变以后做法的经验`）与计数 `0 / 300`。
- **新增。** 输入并回车。跑 `crew-verify web fill --selector 'main .mem-add input[placeholder^="一句话"]' --value '网页上添加的验证记忆'` 与 `crew-verify web press --selector 'main .mem-add input[placeholder^="一句话"]' --key Enter`。toast 是 `已新增记忆 <id>`，表里多一行（id + 文本 + `编辑 退役`）。
- **改文本。** 跑 `crew-verify web click --selector 'main table tr:has(td:text-is("<id>")) button:text-is("编辑")'`、`crew-verify web fill --label '记忆内容' --value '网页上改过的验证记忆'`（弹层输入框是 `.field > .lbl` + `#memory-edit`，`--label` 靠这个结构定位；`--selector 'dialog[open] input'` 也可以）、`crew-verify web click --name '保存' --exact --in 'dialog[open]'`。toast 是 `已修改记忆 <id>`。
- **退役。** 跑 `crew-verify web click --selector 'main table tr:has(td:text-is("<id>")) button:text-is("退役")'`、`crew-verify web click --name '退役' --exact --in 'dialog[open]'`。toast 是 `已退役记忆 <id>`，表里那一行消失。
- **看日志并撤销。** 跑 `crew-verify web click --role tab --name '日志'`。表里从上到下是 `退役 <id>`、`修改 <id>`、`新增 <id>`（操作列是中文，后面跟英文 id），时间列形如 `2026-11-24 10:35:57`，谁列是 `human`。点第一行“撤销”：`crew-verify web click --selector 'main table tbody tr:first-child td:last-child button'`（有多行时用 `--name 撤销` 会 strict violation），确认弹层里“撤销”，toast 是 `已撤销 <op>`，被撤销那行变成 `已撤销` 并出现一条新的 `撤销 <新op>` 行。
- **CLI 入口 + 副作用。** 跑 `crew-verify cli -- mem alice add "CLI 加的记忆" --source verify-run`（stdout 打印 op id，如 `20261124-103822-1b71`），再 `crew-verify cli -- mem alice list --json`。数组里有 `text: "CLI 加的记忆"`、`source: "verify-run"`、`injected: true`；`crew-verify cli -- mem alice log --json` 里能看到 `action: "add"`。
- **证据。** `crew-verify web shot --out memory/after-add.png`、`crew-verify web shot --out memory/log.png`，并把 `mem list --json` / `mem log --json` 的输出重定向到 `evidence/memory/*.json`。

## Gotchas

- **`mem add` 的 id 在 stderr**：`crew: added memory 154d (op …)` 走 stderr，stdout 只有 op id。脚本里要 id 就解析 stderr，或用 `mem list --json`。
- **`mem add` 没有 `--json`**，只有 `list`/`log` 有；要结构化结果就事后读 `list --json`。
- 记忆表只列**当前项目注入**的条目；`--project` 限定的条目在别的目录看不到，用 `mem list --all`。
- 撤销生成一条新日志（`undo_of` 指向被撤销的 op），不会删掉历史行。
- 计数到上限时输入框变红、保存被服务端拒绝（`提示：` 里有怎么处理）；不要为了过验证去改上限。
- 网页改完记忆后表会自己刷新；用 CLI 改的不会，重新点员工行或 `crew-verify web open`。
- 记忆文本超过单条上限时服务端拒绝（`memory is N characters, over the per-entry limit of 300`，提示行是 `shorten it, keeping only the points that change what you do next time`），这是 `mem-limits` 的正向行为，不是缺陷。
- 编辑弹层里的输入框是 `#memory-edit`，外面包着 `.field` + `.lbl`（文案「记忆内容」）才能被 `web fill --label` 定位到。
- 记忆编辑弹层里的改动也登记进了全局未保存检查（`useDirty`，键 `memory:<staff>:<id>`），但弹层是模态的、页面被遮住，正常操作走不到那条确认；它防的是以后把弹层改成非模态的情况。
- 记忆写入同样要过凭据扫描：文本里出现疑似 token/密钥会被拒绝，这不是缺陷。
