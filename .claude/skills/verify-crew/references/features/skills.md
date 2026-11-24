# Skill 安装

crew 自带一个 skill（`teamup`，编进二进制的 `skills/teamup/`），可以装到本机各个 agent 的 skill 目录：`~/.agents/skills/teamup`（pi 与 codex 共读）和 `~/.claude/skills/teamup`（claude）。网页 `Skill` 页显示每个目录的状态（未装 / 已装最新 / 可升级 / 被改过 / 被其他来源占用 …），可逐行安装、卸载，也能一键装到检测到的 agent；CLI 是 `crew skills`。

## Sub-features

- `skills-status` 页面列出 `host`（os/label/home）、检测到的 agent（pi/claude/codex + 来源 PATH/目录）、每个安装目录的状态行。
- `skills-install-one` 单行“安装”只装那一个目录。
- `skills-install-all` “一键安装到检测到的 agent”只装“读这个目录的 agent 至少有一个被检测到”的目标；没有目标时按钮置灰，`title` 与正文给出原因。
- `skills-uninstall` 已装最新/可升级/更新版本（带 crew 标记且没被改过）的行有“卸载”。
- `skills-cli` `crew skills status|install|uninstall [--agent pi|claude|codex] [--json]`。
- `skills-dot` 顶栏 `Skill` 按钮上的圆点表示“有可升级的目录”。

## How to get to it (user POV)

- 网页：顶栏 `Skill` 按钮 → `#skills` 视图。
- CLI：`crew skills`（等于 `status`）、`crew skills install --json`、`crew skills uninstall --json`。

## Driving it with crew-verify

Preconditions:

- `crew-verify doctor` 全绿；网页驱动已启动。
- `crew-verify path --home` 给出本次 run 的临时 home；两个安装目录都还不存在（新 run 的初始状态）。

- **打开 Skill 页。** 跑 `crew-verify web click --selector '#skills'` 与 `crew-verify web text --selector 'main .body'`。能看到 `自带版本 2.3.0`、两个目录路径（`<run>/tmp/home/.agents/skills/teamup`、`<run>/tmp/home/.claude/skills/teamup`）、各自对应的 agent（`pi、codex` / `claude`）、状态 `未装`，以及每个 `安装` 按钮。
- **单行安装 `.agents`。** 跑
  `crew-verify web click --selector '.skill-row:has(.spath:text-is("<run>/tmp/home/.agents/skills/teamup")) button'`
  然后 `crew-verify web wait --text '已装最新'`（toast 是 `已安装`）。那一行状态变 `已装最新` 并出现 `卸载`；`.claude` 那行仍是 `未装`。
- **确认副作用。** 跑 `ls $(crew-verify path --home)/.agents/skills/teamup` → `SKILL.md`、`teamup`；`ls $(crew-verify path --home)/.claude/skills/teamup` → 不存在。
- **CLI 视角。** 跑 `crew-verify cli -- skills status --json`。`skills[0].targets` 里 `.agents` 那项 `status: "current"`、`installed_version: "2.3.0"`；`.claude` 那项 `status: "missing"`。
- **CLI 安装 / 卸载。** 跑 `crew-verify cli -- skills install --json`：`results[0]`（`.agents`）是 `action: "unchanged"`（网页刚装过），`results[1]`（`.claude`）是 `action: "installed"`。再跑 `crew-verify cli -- skills uninstall --json`，两条都是 `action: "removed"`、`status: "missing"`。之后 `crew-verify cli -- skills status --json` 两个 `targets` 都回到 `missing`。
- **证据。** `crew-verify web shot --out skills/installed.png`、`crew-verify web shot --out skills/uninstalled.png`，`skills status --json` 的前后输出存到 `evidence/skills/*.json`。

## Gotchas

- **两个“安装”按钮同名**：`--name '安装' --exact` 会命中两个而报 strict violation；用 `.skill-row:has(.spath:text-is("<绝对路径>")) button` 定位。
- 路径要用**本次 run 的临时 home**（`crew-verify path --home`），不要写死 `/home/<user>`；写死会打到真实家目录，违反隔离。
- 安装目标目录里如果已有**不是 crew 装的**同名 skill，状态是 `被其他来源占用`（`foreign`），不会被覆盖；换一个空 home 的 run 再验证。
- 状态为 `current`/`outdated`/`newer` 才能卸载；`missing`/`foreign`/`modified` 没有卸载按钮。
- 一键安装的可用性完全由服务端 `status` + `detected` 决定，网页不自己判断；按钮置灰时读它的 `title` 拿原因。
- **别用 `main button.primary` 定位一键安装**：只要有行还显示“安装”，这个选择器会命中两个（一键安装 + 那行的安装）而报 strict violation。用 `crew-verify web click --name '一键安装到检测到的 agent' --exact`，再用 `crew-verify web eval --js "(() => { const b = [...document.querySelectorAll('main button')].find((x) => x.textContent === '一键安装到检测到的 agent'); return JSON.stringify({ disabled: b.disabled, title: b.title }); })()"` 读置灰原因。
- 装完的 skill 目录在 `crew-verify stop` 时随 `<run>/tmp` 一起删掉（那是临时 home），所以**先截证据再清理**。
