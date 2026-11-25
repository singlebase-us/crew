# 交接

交接（handoff）是“上一个 agent 交给下一个 agent 的说明”，每个项目一份，存在 `staff/<name>/handoffs/<项目key>.md`。网页在员工页的“交接”标签里编辑（CodeMirror + 实时预览），CLI 用 `crew handoff <staff> --from <文件>` 一次写入，可以清空（旧内容改名 `.prev.md`）。

## Sub-features

- `handoff-view` “交接”标签显示当前项目的交接，没有时提示“当前项目还没有交接，直接输入，保存后新建”。
- `handoff-write` 在编辑器里写内容并“保存”，toast 是 `交接已保存`。
- `handoff-clear` “清空…”确认后当前交接改名 `.prev.md`，doc-bar 回到 `交接` / `0 / 8000 字`，编辑器显示 placeholder。“交接”标签本身固定存在（不存在“交接（无）”这种标签文案）。
- 交接标签与档案标签共用同一块文档面板（`web/src/widgets/DocPane.tsx`）：编辑、保存（`#save-btn`）、409 冲突弹层、清空都由它负责，页面只传字数上限与刷新回调。
- `handoff-cli` `crew handoff <staff> --from <文件> [--cwd DIR] [--json]`，JSON 里有 `written`/`chars`/`path`/`project`/`prev`/`rotated`/`cleared`。
- `handoff-rotate` 覆盖一份已有交接时，旧内容滚到 `<file>.prev.md`（只留最近一次），JSON 的 `rotated: true`。

## How to get to it (user POV)

- 网页：员工页 → `交接` 标签（标签固定叫 `交接`；没有交接时编辑器显示 placeholder）。
- CLI：`crew handoff alice --from /tmp/handoff.md --json`。

## Driving it with crew-verify

Preconditions:

- `crew-verify doctor` 全绿；网页驱动已启动；`alice` 当前没有交接（有就先按下面“清空”步骤清掉）。

- **CLI 写入（先写一份，网页才有的可看）。** 准备一个文件：
  `printf -- '- 做到哪：CLI 写交接\n- 剩余步骤：无\n' > /tmp/handoff-src.md`
  跑 `crew-verify cli -- handoff alice --from /tmp/handoff-src.md --json`。JSON 里 `written: true`、`cleared: false`、`chars: 22`、`project: "home-p3g4s-crew_rs"`、`path: ".../staff/alice/handoffs/home-p3g4s-crew_rs.md"`、`prev: "….prev.md"`；`rotated` 在第一次写入时是 `false`，覆盖已有交接时是 `true`（旧内容滚到 `.prev.md`）。
- **打开交接标签。** 跑 `crew-verify web open`、`crew-verify web click --selector '#staff .row[data-name="alice"]'`、`crew-verify web click --role tab --name '交接'`、`crew-verify web wait --selector '.cm-host[data-kind="handoff"] .cm-content'`。`crew-verify web text --selector '.cm-host[data-kind="handoff"] .cm-content'` 读到 `• 做到哪：CLI 写交接`（实时预览把 `-` 渲染成项目符号，源码里仍是 `-`）。
- **网页改并保存。** 一次插入整段：`crew-verify web type --selector '.cm-host[data-kind="handoff"] .cm-content' --replace --value $'## 交接\n- 做到哪：网页改过\n- 剩余步骤：无'`，然后 `crew-verify web click --selector '#save-btn'`。toast 是 `交接已保存`，`#doc-count` 的字数变化。
- **确认副作用。** 跑 `crew-verify cli -- staff alice --json`，`handoff: true`、`handoff_file: "staff/alice/handoffs/home-p3g4s-crew_rs.md"`；`crew-verify cat staff/alice/handoffs/home-p3g4s-crew_rs.md` 里能看到 `做到哪：网页改过`，文件以 `<!-- crew:project … -->` 开头。
- **清空。** 跑 `crew-verify web click --name '清空…' --exact`、确认弹层里 `crew-verify web click --name '清空' --exact --in 'dialog[open]'`。toast 是 `交接已清空`；`crew-verify cli -- staff alice --json` 里 `handoff: false`；`ls $(crew-verify path --crew-home)/staff/alice/handoffs/` 只剩 `home-p3g4s-crew_rs.prev.md`。
- **证据。** `crew-verify web shot --out handoff/editor.png`、`crew-verify web shot --out handoff/cleared.png`，并把两次 `crew staff alice --json` 的输出重定向到 `evidence/handoff/*.json`。

## Gotchas

- **两个编辑器同时挂在 DOM 里**：档案与交接的 `DocPane` 都常驻（切标签只切 `hidden`），`.cm-content` 会命中两个，Playwright 的 strict 模式会报错。交接旅程的选择器一律带 `.cm-host[data-kind="handoff"]` 前缀；`#save-btn` / `#doc-count` 只挂在可见面板上，不用加前缀。
- **一次插入整段文本**：CodeMirror 逐段输入（先写 `## 交接`、回车、再写下一行）会让内容错位，并可能被服务端拒绝（`来源文本含 ## 标题，但没有「## 交接」节`）。用 `--replace --value $'…\n…'`。
- **`--replace` 会留一条 CSP console 记录**：`web type --replace` 内部是 Ctrl+A + `insertText`，等于“选中文字后输入字符”；在带 `- ` 列表/`**粗体**` 等实时预览标记的文档上，Blink 会把被选元素的 typing style 写成内联 style 属性，被 `style-src-attr` 拦掉，`web console` 里就多一条 `Applying inline style violates …`（复现与对照见 `phase1-b/logs/csp.log`）。要采“console 为 `[]`”的证据时，改用 `web press --key` 逐键输入（或先 `web stop`/`web start` 重开驱动再采）。
- **写盘后的文件没有 `## 交接` 标题**：服务端把标题当分节标记，写入时去掉、读回时补上。所以 `cat` 出来以 `<!-- crew:project … -->` 开头，别以为保存失败。
- 交接的“保存”按钮是 `#save-btn`，与“编辑 profile”弹层里的“保存”同名；前者用 `--selector '#save-btn'`，后者必须 `--in 'dialog[open]'`。
- **项目 key 取主仓库根**：在 worktree 里启动 serve，交接仍落在 `home-p3g4s-crew_rs.md`（主仓库 `/home/p3g4s/crew-rs`），不是 worktree 的路径。这是 `src/infra/project.rs` 的设计（worktree 与主仓库共用一份交接）。
- `crew handoff` 必须给 `--from`；stdin 不行。`--cwd` 只影响项目 key 的判定，不改变写入位置。
- 清空是改名成 `.prev.md`，不是删除；`.prev.md` 只保留最近一次。
- 确认弹层里的按钮是 `取消` / `清空`，用 `crew-verify web click --selector 'dialog[open] button.danger'` 点最稳（`--name '清空' --exact` 偶尔会点到外层的“清空…”）。
- 清空 toast 是 `交接已清空（旧内容在 .prev.md）`；判定用 `web wait --text '交接已清空'`。
- 标签名在有/无交接时不同（`交接` vs `交接（无）`）；用 `--role tab --name '交接'`（不加 `--exact`）两种状态都能命中。
