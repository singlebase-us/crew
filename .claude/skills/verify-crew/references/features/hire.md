# 招聘与删除员工

用户从网页或终端新招一个员工（写 `staff/<name>/profile.toml` + `PROFILE.md`），或者把不要的员工删除（整个 `staff/<name>/` 删掉，不可恢复，DESIGN 第 26 条）。

## Sub-features

- `hire-open` 左栏「员工档案」节标题行右端的招聘按钮（`#hire`，用户 2026-12-09 从顶栏挪来）打开招聘弹层；左栏收起时点不到，先展开左栏。
- `hire-create` 填员工名/agent/头衔等并提交，列表里出现新员工。
- `hire-cli` `crew hire <name> --agent … --json` 从终端招同一个人。
- `hire-delete` 员工页“删除…”要求输入员工名确认，整个员工目录删掉。
- `hire-delete-cli` `crew delete <name> --confirm <name> [--json]` 从终端删除。
- `hire-refuse` 名字不合法、重名、scope = project 却没给 `--project` 时拒绝（exit 1，带 `hint: ` 行）。

## How to get to it (user POV)

- 网页：左栏「员工档案」节标题行右端的招聘按钮（`#hire`，左栏收起时先展开）；员工页右上“删除…”，与左栏员工行右键「删除…」是同一个确认弹层（`staff.md` 的 `staff-row-menu`）。
- CLI：`crew hire [NAME] --agent pi|claude|codex --title … [--scope …] [--mcp …] [--json]`；`crew delete <name> --confirm <name> [--json]`。

## Driving it with crew-verify

Preconditions:

- `crew-verify doctor` 全绿；网页驱动已启动。
- 没有叫 `carol` 的员工（基线只有 `alice`、`bob`）。

- **打开招聘弹层。** 跑 `crew-verify web click --selector '#hire'` 与 `crew-verify web wait --selector 'dialog[open]'`。弹层标题 `招聘新员工`，字段依次是 员工名 / agent / 头衔 / scope / projects / model / skills / mcp / args（没有 reviews_to：汇报关系由 Commander 派活时定，DESIGN 第 32 条）。
- **填写并提交。** 跑 `crew-verify web fill --label '员工名' --value carol --in 'dialog[open]'`、`crew-verify web fill --label '头衔' --value '网页招聘样例' --in 'dialog[open]'`、`crew-verify web click --name '招聘' --exact --in 'dialog[open]'`。弹层关闭，toast 文本是 `已招聘 carol`，左侧列表多一行 `carol`。
- **确认落盘。** 跑 `crew-verify cli -- staff carol --json`。`agent` 是 `pi`（弹层默认）、`title` 是 `网页招聘样例`；再跑 `crew-verify cat staff/carol/profile.toml`，文件里有 `name = "carol"`。
- **CLI 入口。** 跑 `crew-verify cli -- hire dave --agent pi --title 'CLI 样例' --json`。退出码 0，JSON 里 `name` 是 `dave`；`crew-verify cli -- staff --json` 里出现 `dave`。
- **拒绝路径。** 跑 `crew-verify cli -- hire Carol --agent pi`。退出码 1，stderr 里有 `hint: ` 行（名字必须小写字母开头）。
- **网页删除。** 选中 `dave` 后点“删除…”，输入名字确认：`crew-verify web click --selector '#staff .row[data-name="dave"]'`、`crew-verify web click --name '删除…' --exact`、`crew-verify web fill --selector 'dialog[open] input' --value dave`、`crew-verify web click --name '删除' --exact --in 'dialog[open]'`。toast 是 `已删除员工 dave`。
- **确认删除副作用。** `crew-verify cli -- staff --json` 里没有 `dave`；`staff/dave` 不存在，`<CREW_HOME>` 下也没有新出现 `archive/`。
- **CLI 删除。** 先 `crew-verify cli -- hire erin --agent pi --title 'CLI 删除样例'`，再跑 `crew-verify cli -- delete erin --confirm erin --json`：退出码 0，JSON 是 `{"name": "erin", "dir": "<CREW_HOME>/staff/erin"}`；`--confirm eri` 退出码 1、stderr 有 `hint: `、目录还在。
- **证据。** `crew-verify web shot --out hire/after-submit.png`、`crew-verify web shot --out hire/after-delete.png`，命令输出 `tee` 到 `evidence/logs/hire.log`。

## Gotchas

- 招聘弹层和员工页「高级」标签里的 profile.toml 表单共用字段渲染，但只有招聘有 员工名 / agent 两个字段。
- 弹层里的“招聘”按钮要加 `--in 'dialog[open]'`：页面上同时可能有别的同名按钮。
- 删除要求**手工输入员工名**确认，只点按钮不会生效；输入不匹配时确认按钮保持禁用。
- 有在岗实例、或是最后一个 `role = "commander"` 时删除会被拒绝（假 hc 下没有实例）。
- 删除不可恢复：只删验证环境里自己招的员工（`dave`、`erin`），别删基线员工。
- 用 `--mcp ghost` 招人**不会**被拒绝，而是留一个 lint 问题（基线 `bob` 就是这么来的）；`crew hire` 只校验格式，不校验引用存在。
