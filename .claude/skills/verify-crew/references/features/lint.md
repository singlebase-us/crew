# lint

lint 检查整个数据目录（profile.toml、PROFILE.md、memory.toml、config.toml、mcp 引用等）的一致性：引用不存在的员工、字段超限、格式错误。徽章常驻左栏底部图标行（视觉稿 2026-12-01，三态同宽，图标行不左右跳；图标是 lucide，2026-12-07）：警告图标 + `N`（`--b`，有问题）/ 勾图标（`--d`，干净）/ 警告图标 + `?`（`--b`，检查失败）；点开弹层列全部问题。员工详情页顶部的警告条、左栏员工行末尾的警告图标仍然只在出问题时出现。CLI 的 `crew lint` 检查同一批数据。

## Sub-features

- `lint-badge` 左栏底部 `#lint-badge`：读到 lint 结果后常驻，形态是警告图标 + 数字 / 勾图标 / 警告图标 + `?`（文本只剩数字或 `?`，图标在 `svg` 里；`aria-label` 说清是哪一种，`data-state` 是 `problems` / `ok` / `error`），点开弹层列出全部问题（包括不属于任何员工的 `config.toml` 等），员工条目带“打开 <name>”跳转。
- `lint-warn` 员工详情页顶部（标签栏之上）的 `.lint-warn` 警告条：图标 + `这个员工有 N 个 lint 问题` + 每条的文件路径、问题、`提示：`；切换标签仍然可见。
- `lint-row-mark` 左栏员工行末尾的警告图标（悬停提示 `.tooltip` 与 `aria-label` 是 `N 个 lint 问题`，图标在行内 `span.st.b` 的 `svg` 里）。
- `lint-error` `/api/lint` 读取失败时徽章显示 `lint ?`（悬停提示 `.tooltip` 与 `aria-label` 是「lint 检查失败，点开看原因」），点开弹层显示错误，不会静默隐藏。
- `lint-clean` 没有任何问题时徽章显示勾图标（`--d`、`data-state="ok"`），警告条与左栏员工行的警告图标不出现；lint 结果还没读到时 `#lint-badge` 整个不渲染（不是 `hidden`）。
- `lint-cli` `crew lint`：干净时 stdout `lint ok`、exit 0；有问题时列出问题、exit 1、每条带 `; hint: `；`--json` 是数组。

## How to get to it (user POV)

- 网页：左栏底部的 lint 徽章（三态）；员工详情页顶部的警告条；左栏员工行末尾的警告图标。
- CLI：`crew lint`、`crew lint --json`。

## Driving it with crew-verify

Preconditions:

- `crew-verify doctor` 全绿；网页驱动已启动。
- 基线员工 `bob` 的 `mcp = ["ghost"]` 故意写了一个没定义的 MCP 服务器，这是本旅程的素材；`alice` 健康。

- **徽章出现。** 跑 `crew-verify web open` 与 `crew-verify web text --selector '#lint-badge'`。文本是 `1`（基线只有 bob 一个问题；`data-state` 是 `problems`，图标在 `#lint-badge svg` 里）；`crew-verify web eval --js "document.querySelector('#lint-badge').hidden"` 是 `false`。
- **左栏标记。** `bob` 那行末的 `span.st.b` 里有警告图标（`svg`），`alice` 那行没有：`crew-verify web eval --js "!!document.querySelector('#staff .row[data-name=\"bob\"] span.st.b svg')"` → `true`；把查询里的 `bob` 换成 `alice` → `false`（`innerText` 拿不到图标，别再比对符号）。
- **员工警告条。** 跑 `crew-verify web click --selector '#staff .row[data-name="bob"]'` 与 `crew-verify web text --selector 'main .lint-warn'`。文本含 `这个员工有 1 个 lint 问题`、`staff/bob/profile.toml`、`MCP server "ghost" is not defined`、`提示：add [mcp.ghost] to config.toml, or write it into the staff-private mcp.toml, or remove it from mcp in profile.toml`。**不应出现 `[object HTMLDivElement]`**（这是 815db4b 之前渲染嵌套数组的旧缺陷）。
- **切标签警告条仍在。** 跑 `crew-verify web click --role tab --name '记忆'` 后 `crew-verify web eval --js "!!document.querySelector('main .lint-warn')"` → `true`。
- **弹层列全部问题。** 跑 `crew-verify web click --selector '#lint-badge'`、`crew-verify web wait --selector 'dialog[open]'`、`crew-verify web eval --js "document.querySelector('dialog[open] h2').textContent"` → `"lint 问题 1"`；弹层里有 `打开 bob` 按钮。
- **CLI 同一事实。** 跑 `crew-verify cli -- lint`。退出码 1，stdout 里有 `staff/bob/profile.toml` 与 `; hint: `。
- **修掉它。** 点「高级」标签，清空 `mcp`，保存：`crew-verify web click --role tab --name '高级'`、`crew-verify web fill --label 'mcp' --value '' --in '#main'`、`crew-verify web click --selector '#advanced-save'`。toast 是 `profile.toml 已保存`。
- **确认全绿。** 跑 `crew-verify web eval --js "document.querySelector('#lint-badge').dataset.state"` → `"ok"`（按钮里只剩勾图标、没有文字）；`crew-verify web eval --js "!!document.querySelector('main .lint-warn')"` → `false`；`crew-verify cli -- lint` exit 0、stdout `lint ok`；`crew-verify cli -- lint --json` 是 `[]`。
- **证据。** `crew-verify web shot --out lint/bob-warning.png`（警告条）、`crew-verify web shot --out lint/badge-dialog.png`（弹层）、`crew-verify web shot --out lint/after-fix.png`（徽章消失），并把 `crew lint` 两次的 stdout/stderr 与退出码写进 `evidence/logs/lint.log`。

## Gotchas

- **没有 lint 标签页**了（815db4b 之后）：`--role tab --name 'lint'` 会超时；员工的 lint 在详情页顶部警告条里，全部问题在徽章弹层里。
- 徽章和警告条是两套范围：徽章 N 是**全部**文件的问题数，警告条只列**这个员工**的。修掉 bob 后徽章仍可能显示别人（或 `config.toml`）的问题。
- 徽章三态的文字只剩 `N` / 空 / `?`，图标在 `svg` 里、文本拿不到符号：判态用 `data-state`（`problems` / `ok` / `error`）或 `aria-label`，不要用 `web text` 比对图标；lint 结果没读到时元素整个不存在，`document.querySelector('#lint-badge').hidden` 会抛 TypeError——先 `!!document.querySelector('#lint-badge')` 判断在不在。
- 修复要走员工页「高级」标签或直接改文件后重载页面；网页不会因为 CLI 改了文件而自动刷新，`crew-verify web open` 一次。
- **`crew lint` 有问题时 exit 1**，`crew-verify cli -- lint` 会透传；脚本里要显式判断，别当成环境坏了。
- 基线故意留了这个 lint 问题。修掉之后 bob 不再有问题；别的旅程需要它时用 `crew hire bob2 --agent pi --title 'lint 样例' --scope global --mcp ghost` 再种一个，或开新 run。
- 警告条在详情页头部，`main .body` 里读不到；用 `--selector 'main .lint-warn'`。
