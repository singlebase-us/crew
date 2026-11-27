# 招聘与归档

用户从网页或终端新招一个员工（写 `staff/<name>/profile.toml` + `PROFILE.md`），或者把不要的员工归档（整目录移进 `archive/staff/`，不删文件）。

## Sub-features

- `hire-open` 顶栏 `＋ 招聘` 打开招聘弹层。
- `hire-create` 填员工名/agent/头衔等并提交，列表里出现新员工。
- `hire-cli` `crew hire <name> --agent … --json` 从终端招同一个人。
- `hire-archive` 员工页“归档…”要求输入员工名确认，整目录移到 `archive/staff/<name>-<时间戳>`。
- `hire-refuse` 名字不合法、重名、scope = project 却没给 `--project` 时拒绝（exit 1，带 `hint: ` 行）。

## How to get to it (user POV)

- 网页：顶栏 `＋ 招聘`；员工页右上“归档…”。
- CLI：`crew hire [NAME] --agent pi|claude|codex [--title …] [--scope …] [--reviews-to …] [--json]`。

## Driving it with crew-verify

Preconditions:

- `crew-verify doctor` 全绿；网页驱动已启动。
- 没有叫 `carol` 的员工（基线只有 `alice`、`bob`）。

- **打开招聘弹层。** 跑 `crew-verify web click --selector '#hire'` 与 `crew-verify web wait --selector 'dialog[open]'`。弹层标题 `招聘新员工`，字段依次是 员工名 / agent / 头衔 / scope / projects / model / reviews_to / skills / mcp / args。
- **填写并提交。** 跑 `crew-verify web fill --label '员工名' --value carol --in 'dialog[open]'`、`crew-verify web fill --label '头衔' --value '网页招聘样例' --in 'dialog[open]'`、`crew-verify web click --name '招聘' --exact --in 'dialog[open]'`。弹层关闭，toast 文本是 `已招聘 carol`，左侧列表多一行 `carol`。
- **确认落盘。** 跑 `crew-verify cli -- staff carol --json`。`agent` 是 `pi`（弹层默认）、`title` 是 `网页招聘样例`；再跑 `crew-verify cat staff/carol/profile.toml`，文件里有 `name = "carol"`。
- **CLI 入口。** 跑 `crew-verify cli -- hire dave --agent pi --title 'CLI 样例' --json`。退出码 0，JSON 里 `name` 是 `dave`；`crew-verify cli -- staff --json` 里出现 `dave`。
- **拒绝路径。** 跑 `crew-verify cli -- hire Carol --agent pi`。退出码 1，stderr 里有 `hint: ` 行（名字必须小写字母开头）。
- **归档。** 选中 `dave` 后点“归档…”，输入名字确认：`crew-verify web click --selector '#staff .row[data-name="dave"]'`、`crew-verify web click --name '归档…' --exact`、`crew-verify web fill --selector 'dialog[open] input' --value dave`、`crew-verify web click --name '归档' --exact --in 'dialog[open]'`。toast 是 `已归档到 <CREW_HOME>/archive/staff/dave-<时间戳>`。
- **确认归档副作用。** `crew-verify cli -- staff --json` 里没有 `dave`；`ls $(crew-verify path --crew-home)/archive/staff` 里有 `dave-<时间戳>` 目录；原 `staff/dave` 不存在。
- **证据。** `crew-verify web shot --out hire/after-submit.png`、`crew-verify web shot --out hire/after-archive.png`，命令输出 `tee` 到 `evidence/logs/hire.log`。

## Gotchas

- 招聘弹层和员工页「高级」标签里的 profile.toml 表单共用字段渲染，但只有招聘有 员工名 / agent 两个字段。
- 弹层里的“招聘”按钮要加 `--in 'dialog[open]'`：页面上同时可能有别的同名按钮。
- 归档要求**手工输入员工名**确认，只点按钮不会生效；输入不匹配时确认按钮保持禁用。
- 有在岗实例时归档会被拒绝（假 hc 下没有实例，不会遇到）。
- 归档是移动不是删除：报告里不要写“删除了员工”，要写“移到 archive/staff/”。
- 用 `--reviews-to ghost` 招人**不会**被拒绝，而是留一个 lint 问题（基线 `bob` 就是这么来的）；`crew hire` 只校验格式，不校验引用存在。
