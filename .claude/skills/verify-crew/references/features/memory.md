# 记忆

员工记忆是跨任务仍成立的经验：一行标题写清「什么时候用、要做什么」，正文写细节和原因。可以新增、编辑、退役（从记忆里删掉）、撤销，全部变更进日志。网页和 CLI 改的是同一份 `staff/<name>/memory.toml` + `memory.log`。

## Sub-features

- `mem-add` 在“记忆”标签页填标题和正文，Ctrl+Enter 或点“添加”，toast 给出新 id。标题框回车只把焦点移到正文，不提交。
- `mem-similar` 新增的条目和已有条目相似时服务端返回 409（带 `similar`），什么都不写；表单下方列出候选（id / 标题 / 相似度 / `更新这条`），另有 `仍然新增`（把全部候选 id 作为 `not_same_as` 重新提交）。
- `mem-edit` 行内“编辑”弹层改标题和正文，保存后 toast 给出 id；从候选的 `更新这条` 打开时弹层顶部多一段「你刚写的草稿」，保存后清掉新增表单。
- `mem-retire` 行内“退役”弹层确认后从记忆删掉（日志保留原文）。
- `mem-log` “日志”标签页列最近 50 条变更（新的在上），操作列是中文（`新增` / `修改` / `退役` / `撤销`）后面跟英文 id；每行可“撤销”，撤销本身也进日志。
- `mem-cli` `crew mem <staff> list|search|show|add|update|retire|undo|log`，`list`/`show`/`log` 支持 `--json`。
- `mem-limits` 上限取 `/api/meta` 的 `limits`：`memory_title_chars` 60、`memory_entry_chars` 800（有标题的正文）、`memory_untitled_chars` 300（没有标题的旧条目）、`memory_inject_chars` 6000（注入成本合计）、`memory_entries` 80。输入框旁的计数 `n / 上限` 超限时带 `over` 类，最终由服务端拒绝。

## How to get to it (user POV)

- 网页：员工页 → `记忆` 标签（标题框 + 正文框 + 选项 + 用量 + 条目表）、`日志` 标签（变更表）。
- CLI：`crew mem <staff> add --title "<一行标题>" "<正文>" [--source …] [--project …] [--until …] [--pinned] [--not-same-as <id>]…`（`--not-same-as` 每个 id 写一次）、`crew mem <staff> list [--all] --json`、`crew mem <staff> log --json`、`crew mem <staff> update <id> ["<新正文>"] [--title …]`、`crew mem <staff> retire <id>`、`crew mem <staff> undo [op]`。

## Driving it with crew-verify

Preconditions:

- `crew-verify doctor` 全绿；网页驱动已启动；`alice` 至少可再加两条。
- **界面是中文。** 驱动的 Chromium 不带系统语言，首次打开是英文。下面的文案都按中文写：先跑 `crew-verify web click --selector '#lang'` 切到中文（选择记在 cookie 里，同一次驱动会话里 `web open` 之后仍是中文）。确认方法：`crew-verify web eval --js 'document.documentElement.lang'` 是 `"zh-CN"`。

- **打开记忆页。** 跑 `crew-verify web click --selector '#staff .row[data-name="alice"]'` 与 `crew-verify web click --role tab --name '记忆'`。`crew-verify web text --selector 'main .mem-add'` 里有两个计数 `0 / 60`（标题）、`0 / 800`（正文）和用量 `共 0 / 80 条，注入成本 0 / 6000 字`。
- **新增。** 跑 `crew-verify web fill --selector 'main .mem-add input[aria-label="标题"]' --value '网页验证：提交前先跑 make check'`、`crew-verify web fill --selector 'main .mem-add textarea' --value '提交前在后台终端跑 make check，全部 exit 0 再提交。'`，再 `crew-verify web click --name '添加' --exact --in 'main .mem-add'`（或点正文框后 `crew-verify web press --key Control+Enter`）。toast 是 `已新增记忆 <id>`，表里多一行（id / 标题 / 内容 / 标签 / `编辑 退役`），用量变成 `共 1 / 80 条，注入成本 <标题字数> / 6000 字`（有标题、没置顶的条目只算标题）。
- **相似 409。** 再填一条只改了几个字的标题和正文，点 `添加`。`crew-verify web text --selector 'main .mem-add [role="alert"]'` 是「和已有的记忆很像，没有新增。…」加候选表（id / 标题 / 相似度 / `更新这条`）和 `仍然新增` 按钮；条目表不变。两条分支各走一次：
  - `crew-verify web click --name '更新这条' --exact --in 'main .mem-add [role="alert"]'`：弹层标题 `编辑记忆 <候选 id>`，顶部是「你刚写的草稿：把这条缺的内容并进来」，焦点在 `#memory-edit-title`。改 `#memory-edit` 后点 `保存`（见下一步），toast 是 `已修改记忆 <id>`，新增表单两个计数回到 `0 / 60`、`0 / 800`。
  - 重新填相似的草稿、点 `添加`，再 `crew-verify web click --name '仍然新增' --exact --in 'main .mem-add'`：toast 是 `已新增记忆 <新 id>`，表里多一行。
- **超限计数。** 往标题框 fill 61 个字：`crew-verify web eval --js '[...document.querySelectorAll("main .mem-add .count")].map(e=>[e.className,e.textContent,e.title])'` 里标题那个是 `["count over","61 / 60","超过标题上限 60 字，保存会被拒绝"]`。此时点 `添加`，`#mem-msg` 显示服务端的拒绝（英文，见 Gotchas）。测完把两个框 fill 成空串。
- **改标题和正文。** 跑 `crew-verify web click --selector 'main table tr:has(td:text-is("<id>")) button:text-is("编辑")'`，弹层里标题是 `#memory-edit-title`、正文是 `#memory-edit`（各自有 `<label for>`：`标题`、`记忆内容`，旁边各有计数）。`crew-verify web fill --selector '#memory-edit-title' --value '…'` / `--selector '#memory-edit' --value '…'`，再 `crew-verify web click --name '保存' --exact --in 'dialog[open]'`（标题框回车、正文框 Ctrl+Enter 也会保存）。toast 是 `已修改记忆 <id>`。
- **退役。** 跑 `crew-verify web click --selector 'main table tr:has(td:text-is("<id>")) button:text-is("退役")'`、`crew-verify web click --name '退役' --exact --in 'dialog[open]'`。toast 是 `已退役记忆 <id>`，表里那一行消失，用量的条数减一。
- **看日志并撤销。** 跑 `crew-verify web click --role tab --name '日志'`。表里从上到下是 `退役 <id>`、`修改 <id>`、`新增 <id>`（操作列是中文，后面跟英文 id；内容列只显示正文），时间列形如 `2026-11-26 22:09:24`，谁列是 `human`。点第一行“撤销”：`crew-verify web click --selector 'main table tbody tr:first-child td:last-child button'`（有多行时用 `--name 撤销` 会 strict violation），确认弹层里“撤销”，toast 是 `已撤销 <op>`，被撤销那行变成 `已撤销` 并出现一条新的 `撤销 <新op>` 行。
- **CLI 入口 + 副作用。** 跑 `crew-verify cli -- mem alice add --title 'CLI 验证：来源字段' 'CLI 加的记忆，带来源。' --source verify-run`（stdout 打印 op id，如 `20261126-220931-ef50`），再 `crew-verify cli -- mem alice list --json`。数组里有 `title: "CLI 验证：来源字段"`、`source: "verify-run"`、`injected: true`；网页上加的、没填来源的条目是 `source: null`。`crew-verify cli -- mem alice log --json` 里能看到 `action: "add"`，撤销那条是 `action: "undo"` 且 `undo_of` 指向被撤销的 op。
- **来源显示。** `crew-verify web open` 后重新进记忆页，`crew-verify web eval --js '[...document.querySelectorAll("main table tbody tr")].map(r=>[r.cells[0].textContent, r.cells[2].innerHTML])'`：带来源的那行内容格是 `正文<div class="faint">verify-run</div>`，没有来源的只有正文、没有空 div。
- **证据。** `crew-verify web shot --out memory/similar-409.png`（候选列表展开时）、`crew-verify web shot --out memory/after-add.png`、`crew-verify web shot --out memory/log.png`，并把 `mem list --json` / `mem log --json` 的输出重定向到 `evidence/memory/*.json`。

## Gotchas

- **CLI 的 `mem add` 必须带 `--title`**，没有就是用法错误（exit 2）。
- **`mem add` 的 id 在 stderr**：`crew: added memory 154d (op …)` 走 stderr，stdout 只有 op id。脚本里要 id 就解析 stderr，或用 `mem list --json`。
- **`mem add` 没有 `--json`**，只有 `list`/`show`/`log` 有；要结构化结果就事后读 `list --json`。
- **CLI 的相似拒绝**：stderr 是 `crew: memory not added: these entries look like the same thing`，下面每行一个候选 `[id] 标题 (分数)`，exit 1；确认是另一件事就对每个候选各写一次 `--not-same-as <id>` 重新 add。提示行写成 `--not-same-as e0fa 8e1e`（一个参数跟多个 id），照抄会 exit 2（`unexpected argument`），这是已知的 CLI 缺陷，不是验证步骤错了。
- **相似和超限都是 409**：浏览器把每个非 2xx 记成 console error，所以走过相似 / 超限步骤后 `web console` 里每次拒绝各有一条 `response 409 …/memory` 和 `Failed to load resource … 409`，这是预期的；要采「console 为 `[]`」的证据就在这些步骤之前采，或 `web stop` / `web start` 重开后再采。
- **服务端的拒绝原文是英文**（DESIGN 第 21 条），中文界面里 `#mem-msg` 显示的也是英文原文加 `提示：`，例如 `title of memory <id> is 61 characters, over the limit of 60` / `提示：shorten the title …`；正文超限是 `memory is N characters, over the per-entry limit of 800`，没有标题的旧条目是 `… has no title, over the limit of 300`。这些是 `mem-limits` 的正向行为，不是缺陷。
- 标题框和正文框的选择器靠 `aria-label`（`标题`）和 `textarea`，不靠 placeholder；切到英文后 `aria-label` 是 `Memory title`。
- 「标题」在界面上有两个：记忆标题的英文原句是 `Memory title`，员工头衔是 `Title`（中文「头衔」），词典里是两条，别混用。
- 相似候选的 `更新这条` 只在条目表里已有那一条时打开弹层；表还没刷新时会提示「列表里还没有记忆 <id>；已重新载入，请再点一次。」，再点一次即可。
- 记忆表只列**当前项目注入**的条目；`--project` 限定的条目在别的目录看不到，用 `mem list --all`。
- 撤销生成一条新日志（`undo_of` 指向被撤销的 op），不会删掉历史行。
- 不要为了过验证去改上限。
- 网页改完记忆后表会自己刷新；用 CLI 改的不会，重新点员工行或 `crew-verify web open`。
- 记忆编辑弹层里的改动也登记进了全局未保存检查（`useDirty`，键 `memory:<staff>:<id>`），但弹层是模态的、页面被遮住，正常操作走不到那条确认；它防的是以后把弹层改成非模态的情况。
- 记忆写入同样要过凭据扫描：标题、正文或来源里出现疑似 token/密钥会被拒绝，这不是缺陷。
