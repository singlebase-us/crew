# ADR 0009：crew app 的 color scheme 系统（类 Zed theme）

状态：**已接受，按评审修订**（用户 2026-12-09 经 Commander 拍板；本版并入两次补充：用户主题文件 + 终端主题文件进本版、颜色变量最少化；§5 的两条也已确认。同日按 senior-fe 评审 `~/.crew/reports/color-scheme-review.md`（7 个 P1、9 个 P2）修订，逐条对照见 §8）。编号 0009 暂定：0007 已在 main（hc-install），0008 被在途的 `docs/opencode-adapter` 占用，合并时以 Commander 分配为准。

- 任务：`/home/p3g4s/.crew/tasks/color-scheme-design.md`、返工 `/home/p3g4s/.crew/tasks/color-scheme-rework.md`；作者：architect-color-scheme；日期：2026-12-09
- 入库稿（未 commit）：`/home/p3g4s/crew-rs/.crew/worktrees/color-scheme/docs/adr/0009-color-scheme.md`（分支 `docs/color-scheme`）
- 本任务只调研与设计，没有改 `src/`、`web/`、`desktop/`。「实测」= 本次跑过命令或读过源码；「估算」= 我的估计。

---

## 0. 结论

**用户已定（2026-12-09）**：
1. 终端配色默认跟随界面主题，仍可单独选。
2. **本版就支持用户主题文件**，终端配色也走同一种主题文件（用户放的终端配色文件也能选）。
3. 内置界面主题只有 crew Dark / crew Light。
4. 选择页保持现状不改；不做对比度检查，也不做对比度警告。
5. 颜色变量能少就少：现有的能复用就复用，新增的逐个写理由（§3.3–§3.7）。

**方案**：
- **格式**：主题文件用 **Zed 主题 JSON（v0.2.0 主题族格式）**，内置和用户的都是这一种；crew 只读用得到的 32 个 Zed 键，外加 2 个 `crew.` 键。
- **CSS 变量**：**不改名**，沿用 `app.css` 现有的变量名（`--bg`、`--fg`……）；颜色变量从 **22 个减到 13 个**：删 10 个（8 个 `--flow-*`、`--scroll-thumb`、`--i`），新增 1 个（`--shadow`）。
- **怎么写进页面**：`web/src/theme/` 把选中的主题解析成这 13 个变量，用 CSSOM（`style.setProperty`）一次写到 `<html>` 上，`app.css` 里不再出现任何颜色定义。写 DOM 的只有一处：`main.tsx` 启动的模块级订阅（`shell/theme.ts` 的 `watchTheme`），骨架屏期间也在跑（§3.11）。
- **JS 里要颜色**（canvas、xterm）一律从 `resolve()` 的结果取、作为依赖传进去，不回读 CSS 变量（§3.11、检查 6）。
- **终端**：终端配色是同一主题里的 `terminal.*`，没写就复用界面的 `--bg` / `--fg`；现有 9 套终端配色转成同一种文件。`app.toml` 的 `terminal.theme.*` 四个键全部保留，`dark` / `light` 的默认改成 `"ui"`（跟随界面主题的终端段）。
- **外壳**：新增一个只搬字节的 IPC `get_themes` 和事件 `themes-changed`，监听 app 配置目录下的 `themes/`（及链接文件指向的目录），改了文件即时生效。外壳不解析主题内容。文件这次读不出来（解析失败、Windows 上编辑器锁着文件、暂时超限……）时，只要它还在目录里，就继续用它上次读成功的版本，主题不会突然换掉。
- **检查**：`web/src/arch.test.ts` 拦截颜色字面量和回读颜色变量，例外只有 3 类：品牌图标、alpha 遮罩、Windows 关闭按钮。
- **要改 DESIGN 第 15 条**：外壳新增「只读并监听 `themes/`、原样搬字节」，修改稿见 §6.1，由 Commander 改。

**工作量（估算，按评审重估）**：约 **9 人日**（上一版 7 人日）。外壳 1.75 人日，从第一天起和页面并行；页面 7.25 人日。与在途分支 #327、#296、#411、#414 的先后见 §3.15。

**两条确认（用户 2026-12-09）**：现有 9 套终端配色继续内置（转成 Zed JSON）；`--i` 并入 `--faint`（暗色下空闲的灰从 `#8B949E` 变成 `#80868F`）。

---

## 1. Zed 的做法（一手资料）

来源：浅 clone `https://github.com/zed-industries/zed` 到 `/tmp/zed-ro`（只读、sparse），commit `c6e642ca02a6442954dfb352d7b23ea243aa257b`（2026-12-09）。路径相对该仓库。

### 1.1 文件格式与 schema
- **主题族**：`crates/theme_settings/src/schema.rs:25-37`：`ThemeFamilyContent { name, author, themes: Vec<ThemeContent> }`，`ThemeContent { name, appearance: light|dark, style }`。一个文件就是一个族，例如 `assets/themes/one/one.json`（`"$schema": "https://zed.dev/schema/themes/v0.2.0.json"`，族 `One`，含 `One Dark` / `One Light`）。内置只有 `one`、`ayu`、`gruvbox` 三个族，文件 27–82 KB（实测 `wc -c`）。
- **`style`**：`crates/settings_content/src/theme.rs:528-548`，字段有 `background.appearance`、`accents[]`、`colors`（flatten）、`status`（flatten）、`players[{cursor, background, selection}]`、`syntax`。键是扁平的点分名，`#[serde(rename)]` 共 **190 个**（实测）。分组如下：
  - 边框：`border*`
  - 表面：`background`、`surface.background`、`panel.background`、`editor.background`……
  - 元素状态：`element.{background,hover,active,selected,disabled}`
  - 文字：`text`、`text.muted`、`text.placeholder`、`text.accent`
  - 状态：`error`、`warning`、`success`、`info`、`hint`、`created`、`modified`、`deleted`……，每个带 `.background` / `.border`
  - 版本控制：`version_control.*`
  - 终端：`terminal.{background,foreground,bright_foreground,dim_foreground}`、`terminal.ansi.{black…white}`，每色另有 `bright_` / `dim_` 变体
  - 其他：`vim.*`、`editor.*`、`scrollbar.*`
- **颜色值**：只收十六进制，正则 `^#([0-9a-fA-F]{3}|[0-9a-fA-F]{4}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})$`（`theme.rs:116-131`）。值可以是 `null`（字段是 `Option<String>`）：one / ayu / gruvbox 里有 `pane.focused_border` 等写成 `null`（评审实测）。
- **未知键**：忽略（`#[serde(default)]`，没有 `deny_unknown_fields`）。用户文件用 `serde_json_lenient` 解析（`crates/theme_settings/src/theme_settings.rs:252`）。

### 1.2 深浅与选择
- `theme.rs:329-345`：`theme` 可以是一个主题名，也可以是 `{mode, light, dark}`；`mode` 取 `light | dark | system`，默认 `system`（`:406-417`）。默认主题 `One Light` / `One Dark`（`:344-345`）。
- 找不到选中的主题：退回这个明暗的默认主题，再不行退回 `One Dark`（`theme_settings.rs:164-183`）。

### 1.3 缺省回退
- `theme_settings.rs:294-330` `refine_theme`：先按 `appearance` 取一整套默认值（`ThemeColors::dark()` / `light()`），再用文件里有的键覆盖。所以只写几个键的主题也是完整主题。
- 少量派生规则：
  - 状态色没给背景时，背景 = 前景色 25% 透明度（`crates/theme/src/fallback_themes.rs:29-44`）。
  - `version_control.added` 缺省取 `created`（`schema.rs:289-298`）。
- 默认值本身取自 Radix 12 级刻度（`crates/theme/src/default_colors.rs:205-220`、`scale.rs`）。**主题文件里不写刻度**。

### 1.4 用户覆盖
- `"theme_overrides": {"<主题名>": {...}}` 与 `"experimental.theme_overrides"`（`theme.rs:238-245`）。应用顺序见 `crates/theme_settings/src/settings.rs:525-561`。

### 1.5 加载与热加载
- **内置主题**：列出 `themes/*.json`，逐个解析，失败的只记日志、跳过（`theme_settings.rs:218-241`）。
- **用户主题**：放在 `~/.config/zed/themes/*.json`（Windows 是 `%USERPROFILE%\AppData\Roaming\Zed\themes\`，见 `docs/src/themes.md`「Local Themes」）。扩展的 `themes/` 目录也遵守同一 schema（`docs/src/extensions/themes.md`）。
- **热加载**：`crates/zed/src/main.rs:2400-2431` `watch_themes` 监听 themes 目录（去抖 100 ms），改了的文件重新读：
  - 解析成功：`load_user_theme` 插进注册表（同名的后插入者胜），再 `reload_theme`。
  - 解析失败：只 `log_err`，注册表里还是旧版本，相当于「保留上次读成功的版本」。
  - 删掉的文件：`metadata` 取不到就跳过，注册表里的主题留到重启。

### 1.6 UI 怎么取色
- 组件用 `crates/ui/src/styles/color.rs:19-118` 的 `Color` 枚举，映射到 `cx.theme().colors().text` / `.status().error` 等。
- 写死的颜色走 `Color::Custom`，只靠注释劝阻：「It is highly, HIGHLY recommended not to use this!」（`:33-36`）。**没有机械检查**：`clippy.toml` 不拦颜色构造（实测）。
- 终端没有单独的主题设置（`settings_content/src/terminal.rs` 里没有 theme，实测 grep）。终端光标、选区取 `players[0]`。

## 2. 对照项目

| 项目 | 取色结构 | 用户覆盖 | 回退 | 出处 |
|---|---|---|---|---|
| VS Code | `colors` 里是点分 id（如 `terminal.ansiRed`），`type` 是 dark / light / hc | `workbench.colorCustomizations` | 缺的 id 取注册时的默认值，默认值可以指向另一个 id（文档：`terminal.border` 缺省取 `panel.border`） | <https://code.visualstudio.com/api/references/theme-color>；crew 现有 `term/themes.ts` 的 `toXtermTheme` 照它回退 |
| Obsidian | 三层 CSS 变量：基础色板（`--color-base-00…100`、`--accent-h/s/l`）→ 语义变量（`--background-primary`、`--text-normal`）；用 `.theme-dark` / `.theme-light` 分两套 | 主题和 CSS 片段直接改变量值 | 一层层 `var()` 引用 | <https://docs.obsidian.md/Reference/CSS+variables/About+styling>、`…/Foundations/Colors` |
| Radix Colors | 每个色相 12 级：1–2 背景，3–5 元素底色，6–8 边框，9–10 实色，11–12 文字 | — | — | <https://www.radix-ui.com/colors/docs/palette-composition/understanding-the-scale> |

借鉴到 crew：组件只用语义名（三家都是），主题可以只写一部分（Zed、VS Code）。Obsidian 直接拿 CSS 变量当主题接口，和 crew 最接近。**不借鉴**刻度层：Zed 自己也不把刻度放进主题文件，而用户要求变量越少越好。

---

## 3. crew 的设计

### 3.1 问题与约束

**现状（实测，main 21a9d7c）**：
- `web/src/app.css` 的 `:root` 里有 34 个自定义属性：13 个基础颜色、8 个协作图颜色（`--flow-*`）、13 个非颜色（字体、尺寸、`--flow-motion`）。另外还有 `--scroll-thumb`（`app.css:732-735`）。**颜色变量共 22 个**。
- 13 个基础颜色的深浅两套写了三遍：`:root`、`[data-theme="light"]`、`@media (prefers-color-scheme: light)`，共 39 个十六进制值。
- 主题块外写死的颜色：
  - 十六进制 13 处：遮罩渐变 `#000` ×8（`:82-83`、`:520`），关闭按钮悬停 `#c42b1c` / `#fff`（`:74`），`--scroll-thumb` 三遍（值与 `--line2` 相同）。另有 3 处在注释里：`#380`、`#395` 是 issue 号，`#757575` 是说明文字。
  - `rgb()` / `rgba()` 7 处：6 处阴影（`#ctx-menu`、`.toast`、`.inst-st::after`、`.tooltip`、`.term-notice`、`.font-pop`）、1 处对话框背景（`dialog.dlg::backdrop`），全是黑色带透明度（`app.css:409,441,481,528,546,694,751`）。
  - `term/themes.ts:66-67` 的 6 个 VS Code 缺省值。
  - `widgets/agentIcon.tsx` 的 4 个品牌色。
- JS 回读颜色变量：main 上没有（`grep getComputedStyle|getPropertyValue web/src` 无输出，实测）。
- 终端：`web/src/term/themes/` 有 11 个 VS Code 格式文件。`crew-dark` / `crew-light` 的背景、前景与 `--bg` / `--fg` 相同（实测）。
- 终端配色的设置：`app.toml` 的 `terminal.theme.auto_detect`（布尔，默认 `true`）、`.dark`（默认 `crew-dark`）、`.light`（默认 `crew-light`）、`.fixed`（默认 `crew-dark`）（`prefs/appToml.ts:167-170`）；读取时用静态白名单 `Validators.isThemeId` 校验（`:172-174`，`main.tsx:113` 传入 `term/themes.ts:138` 的实现），认不出的报「坏值」并换成默认。设置页是一个开关 `#term-theme-auto` 加三个下拉框 `#term-theme-dark` / `-light` / `#term-theme`。
- 运行时：
  - `shell/theme.ts` 写 `<html data-theme>`；「跟随系统」时不写，交给 `app.css` 的 `@media (prefers-color-scheme: light)`。系统明暗的 `matchMedia` 监听在 hook `useTheme()` 里，只有 `App` 调用它（`App.tsx:145`）；`set_ui_theme` 也由 `App` 调（`App.tsx:148`）。serve 没连上时 `Boot` 只渲染 `Skeleton`（`shell/Boot.tsx:49-50`），`App` 不挂载。
  - `main.tsx` 在 `render` 之前就 `await store.load()`；窗口隐藏到 `page_ready` 才显示。
  - CSP 是 `style-src 'self'`，`web/bundle.test.ts:65-68` 断言 CSP 里没有 `unsafe-inline`。
  - 有颜色过渡的元素：`.sash::after`、`.node`、`.flow-rf .edge.tree`（`app.css:156,618,652`）。
- 第三方样式里的颜色（实测 `node_modules`）：
  - `@xterm/xterm/css/xterm.css:79-83` `.xterm .composition-view { background:#000; color:#FFF }`（输入法拼写中的那段），`app.css` 没覆盖。
  - `@xyflow/react/dist/base.css` 的 `--xy-*-default`：`app.css` 已覆盖 `--xy-background-color`、`--xy-edge-stroke`、`--xy-node-border`、`--xy-node-color`、`--xy-handle-background-color`、`--xy-attribution-background-color`；没覆盖的 `--xy-edge-stroke-selected`、`--xy-connectionline-stroke`、`--xy-selection-*`、`--xy-minimap-*`、`--xy-resize-*`、`--xy-background-pattern-*` 在 crew 里画不出来：`FlowCanvas.tsx:527,530` 设了 `nodesConnectable={false}`、`elementsSelectable={false}`，也没用 MiniMap、背景图案、NodeResizer。
  - CodeMirror：crew 只装了 `drawSelection`、`history`、`placeholder` 与 markdown 语言（`HighlightStyle` 只挂 class，`editor/markdown.ts:21-34`）；baseTheme 里会画出来的颜色（光标、选区、当前行、占位符、特殊字符）都已被 `app.css` 的 `.cm-*` 规则覆盖。搜索面板、自动补全、tooltip 没装。
- **在途分支（实测各 worktree 未提交的 diff，2026-12-09）**：

| 分支 | 和本设计相关的改动 |
|---|---|
| #327 `feat/changes-demo` | `app.css` 新增 2 处 `rgb(0 0 0 / .35)`（`.rail-scrim` 背景、`#rail` 阴影）；`web/src/changes/CommitGraph.tsx:19` `FALLBACK = ["--w","--d","--accent","--i"]` 经 `getPropertyValue` 取色，`:37` 两处 `"#888"`、`:58` 一处 `"#111"`；canvas 只在 React 重渲染时重画；`App.tsx` 用 `lanePalette` 从终端主题取泳道色 |
| #296 `feat/flow-demo` | `app.css` 新增 `.node .state { color: var(--i) }`，删掉 `.node .rail`、`.node .glyph` 两处 `--i`（`--i` 净数由 3 变 2）；新增 `--flow-lit` 2 处、`--flow-node` 1 处、`--flow-node-line` 1 处 |
| #411 `feat/obsidian-tabs` | `:root` 的 `--tab-h` 改值；新增组件变量 `--tab-on: var(--panel2)`（页面模式 `var(--bg)`）与标签的 `transition`；没有颜色字面量 |
| #414 `feat/tooltip` | 删掉 `.inst-st::after`（带一处阴影），改写 `.tooltip` 那一行（阴影仍在）；`main.tsx`、`arch.test.ts`（新增规则 8）也改了 |

**不能动的约束**：
- CSP 不放宽。
- 外壳只搬运、不解析它搬的 JSON（2026-12-03），不读写 `~/.crew`。DESIGN 第 15 条逐项列了外壳读写的文件，本设计要在那里加一句（§6.1）。
- `app.toml` 的规则不变（§4.36）。
- 界面代码不写汉字。
- 选择页（`desktop/ui/`）不动（用户 2026-12-09）。

### 3.2 方案对比

| 方案 | 做法 | 代价（估算） | 风险 | 回滚 |
|---|---|---|---|---|
| A 什么都不改 | 继续手写 `app.css` 三块 | 0 | 需求不满足；写死的颜色没人拦 | — |
| B 纯 CSS 多套 class | 每个主题一个 `[data-scheme]` 块，切换 class | 1–2 人日 | 用户主题文件加载不了（CSP 不许注入 `<style>`）；xterm、canvas 要 JS 颜色值，只能回读 CSS | revert |
| **C Zed JSON → 解析 → CSSOM 写现有变量（选定）** | 见 §0 | 约 9 人日 | 首帧前必须先应用主题（§3.11） | 每步 revert |
| C′ 同 C，但变量改名成 `--c-*` 语义名 | 上一版提议 | C + 约 1 人日（约 330 处改名） | 和 4 条在途分支冲突；违背「能复用就复用」 | revert |

**选 C**，放弃了：
- B 的「零 JS」：做不到用户主题文件，终端也不能和界面同源。
- C′ 的「变量名自说明」：现有名字已经在 330 处使用，改名带不来新能力。名字和用途的对应写在 `web/src/theme/tokens.ts` 的表里（§3.3）。

### 3.3 ① 最小语义 token 清单（CSS 变量 13 个）

`app.css` 与组件只能用这 13 个颜色变量（以及用它们做的 `color-mix`）。「Zed 键」是主题文件里对应的键，crew 自己的主题也用这些键写。

| 变量 | Zed 键 | 暗 / 亮（= 现值） | 哪些地方用（实测 `app.css` 选择器） |
|---|---|---|---|
| `--bg` | `editor.background` | `#0B0C0E` / `#F6F7F9` | 页面主区（`body`）；输入框与只读文本区（`.text`、`.hc-cmd`、`.hc-log`、`.doc-bar`）；协作图画布（`.flow-rf`、`#flow.full`）；主按钮文字（`.btn.primary`）；开关圆点；#411 页面模式的 `--tab-on`；**终端背景缺省** |
| `--panel` | `panel.background` | `#111316` / `#FFFFFF` | 顶栏、左栏、格子标题栏；对话框、右键菜单、toast、提示、字体弹层、终端提示；协作图节点（并入 `--flow-node`）、控件条；输入法拼写段（`.xterm .composition-view`，§3.12） |
| `--panel2` | `element.hover` | `#171A1E` / `#EEF1F4` | 悬停与选中底色（标签、行、按钮、菜单项、`tr:hover`）；聚焦格标题栏；代码底色（`.md-code`、`.cm-codeblock`、表头）；开关轨道、骨架条；协作图根节点（并入 `--flow-node-root`）、隔行泳道（并入 `--flow-lane`，经 `color-mix`）；#411 的 `--tab-on` |
| `--line` | `border.variant` | `#23262B` / `#E1E4E8` | 分隔线（顶栏下沿、左栏底、格子标题、标签条、表格、分屏拖条）；面板边框（`.finding`、`.diff`、设置行） |
| `--line2` | `border` | `#2E3238` / `#CDD3DA` | 交互件边框（输入框、按钮、`kbd`、标签、开关）；弹层边框（对话框、菜单、toast、提示）；协作图节点边框（并入 `--flow-node-line`）；**滚动条滑块**（并入 `--scroll-thumb`） |
| `--fg` | `text` | `#E7E9EC` / `#1F2328` | 正文；悬停或选中时的文字；协作图节点文字；输入法拼写段文字 |
| `--muted` | `text.muted` | `#9BA1A9` / `#57606A` | 次级文字、图标按钮、标签名、Markdown 引用 / 删除线、表单标签；滚动条滑块悬停 |
| `--faint` | `text.placeholder` | `#80868F` / `#636C76` | 占位符；第三级文字（表头、种类、cwd）；禁用的菜单项；已离岗实例（并入 `--flow-gone`）；**空闲状态**（并入 `--i`，用户 2026-12-09 已同意，见 §3.4）；协作图连线（并入 `--flow-edge`，经 `color-mix`） |
| `--accent` | `text.accent` | `#E5A44C` / `#9A5B00` | 焦点环；选中标记（当前标签下沿、选中行左边）；拖放指示；主按钮；编辑器光标；开关打开 |
| `--w` | `info` | `#58A6FF` / `#0969DA` | 「工作中」状态；链接（`a`、`.md-link`、wikilink）；编辑器选区（`color-mix`）；协作图点亮的边与节点（并入 `--flow-lit`） |
| `--b` | `error` | `#F0883E` / `#B04600` | 「阻塞」状态；危险按钮与菜单项；错误（横幅、`.finding`、`.toast.err`、lint 警告、终端失败提示）；diff 删除；超限计数；协作图警告（并入 `--flow-warn`） |
| `--d` | `success` | `#3FB950` / `#17733A` | 「完成」状态；成功标记（toast 左边、hc 安装 ok / new）；diff 新增 |
| `--shadow` **（新增）** | `crew.shadow` | `#000000` / `#000000`（**写进 `crew.json`**） | 菜单、toast、提示、终端提示、字体弹层的 `box-shadow`；对话框背景；#327 的 `.rail-scrim` 与 `#rail` 阴影。透明度仍写在 CSS 里：`color-mix(in srgb, var(--shadow) 35%, transparent)` |

**终端配色**不出 CSS 变量，只交给 xterm。crew 主题自己写 17 个值：16 个 `terminal.ansi.*` 加选区；其余能复用的都复用：

| xterm 字段 | 主题键 | 没写时 |
|---|---|---|
| `background` | `terminal.background` | 复用 `--bg` 的值 |
| `foreground` | `terminal.foreground` | 复用 `--fg` 的值 |
| `cursor` | `players[0].cursor`（Zed 的做法） | = 终端前景 |
| `cursorAccent` | `crew.terminal.cursor_accent` | = 终端背景 |
| `selectionBackground` | `players[0].selection`（Zed 的做法） | crew 同明暗主题的值（`#264F78` / `#ADD6FF`） |
| 16 色 | `terminal.ansi.{black,red,green,yellow,blue,magenta,cyan,white}` 及 `bright_*` | crew 同明暗主题的 16 色（= 今天 `crew-dark.json` / `crew-light.json` 的值） |

提交图泳道（#327）复用终端 16 色，不另设 token；合并提交空心点的填充用 `--panel` 的值。两者都从 `resolve()` 的结果取（§3.11 末条）。

### 3.4 ② 现有变量 → 新 token 映射

| 现有 | 去向 | 依据 |
|---|---|---|
| `--bg` `--panel` `--panel2` `--line` `--line2` `--fg` `--muted` `--faint` `--accent` `--w` `--b` `--d` | **保留**（12 个），值不变，改由主题文件提供 | — |
| `--i` | **合并 → `--faint`** | 用途相同（降调的灰）。main 上 3 处：`.st.i`、`.node .rail`、`.node .glyph`；#296 合并后是 2 处 CSS（`.st.i`、`.node .state`）；#327 另有 1 处 JS（`CommitGraph.tsx:19` 的 `FALLBACK`，S2 随检查 6 一起删掉）。亮色值本来就和 `--faint` 相同（`#636C76`）；暗色从 `#8B949E` 变成 `#80868F`，用户 2026-12-09 已同意（§5） |
| `--flow-node` = `var(--panel)` | **删**，直接用 `--panel` | 别名，值和用途都相同。处数以 S6 动手时的 main 为准（#296 合并后会多 1 处） |
| `--flow-node-root` = `var(--panel2)` | **删**，用 `--panel2` | 同上 |
| `--flow-node-line` = `var(--line2)` | **删**，用 `--line2` | 同上（#296 多 1 处） |
| `--flow-lit` = `var(--w)` | **删**，用 `--w` | 同上（#296 多 2 处） |
| `--flow-warn` = `var(--b)` | **删**，用 `--b` | 同上 |
| `--flow-gone` = `var(--faint)` | **删**，用 `--faint` | 同上 |
| `--flow-edge` = `color-mix(--faint 75%, --bg)` | **删**，就地写这个 `color-mix` | main 上只用 2 次，就地写比多一个变量简单 |
| `--flow-lane` = `color-mix(--panel2 70%, transparent)` | **删**，就地写 | 只用 1 次 |
| `--scroll-thumb`（三遍 `#2E3238` / `#CDD3DA`） | **删**，用 `--line2` | 深浅两套的值都和 `--line2` 相同 |
| 阴影与背景 `rgb(0 0 0 / .25~.55)`：main 7 处；#414 合并后 6 处；#327 再加 2 处 | → `--shadow` + `color-mix` | 见 §3.5 |
| 遮罩 `#000` ×8 | 不是颜色，留在原处，按属性列入例外 | `mask-image` 只看 alpha |
| 关闭按钮 `#c42b1c` / `#fff` | 留在原处，列入例外 | Windows 平台惯例，不随主题变（同品牌色）。替代做法是复用 `--b`，但关闭按钮悬停就不再是红色 |
| `term/themes.ts` 的 6 个 VS Code 缺省值 | **删** | 缺省值改为复用 crew 主题（见上表） |
| `term/themes/crew-dark.json`、`crew-light.json` | **删**，16 色和选区并进 `crew.json` | 背景、前景本来就等于 `--bg` / `--fg` |
| 另外 9 个终端配色文件 | 转成 Zed 格式的「终端配色文件」（§3.8），值不变 | 用户要求终端配色也走主题文件 |
| #327 `CommitGraph.tsx` 的 `getPropertyValue("--…")` 与 `"#888"` / `"#111"` | **删**：泳道色与填充色作为 props 从 `resolve()` 结果传进来 | §3.11 末条、检查 6；不再回读 CSS，就不需要兜底值 |
| `agentIcon.tsx` 的 4 个品牌色 | 保持现有例外 | 用户 2026-12-08 |
| #411 的 `--tab-on` | 不是主题 token，是组件里的切换变量（取 `--panel2` 或 `--bg`），保留 | 只引用 token，不含字面量 |
| `--chrome`、`--chrome-line`、`--tab-edge`（#411，本 ADR 写成后合并；深浅两套公式不同） | **保留为组件变量**，用 `light-dark(浅, 深)` 按所选主题的 `appearance`（写进 `color-scheme`）选公式；`--chrome` 深色公式里的 `#000` 换成 `var(--shadow)`；不加 token | Commander 2026-12-10（S1）：颜色变量能少就少；`light-dark()` 在 xyflow 的 base.css 里已经在用 |
| `--logo-lead`（新 logo，本 ADR 写成后合并；`#6AA3FF` / `#2F6FD6`） | **删**，`.crew-logo .lead` 直接写 `light-dark(#2F6FD6, #6AA3FF)`，列入检查 1 的例外 | Commander 2026-12-10（S1）：logo 强调色是品牌色（用户 2026-12-09 定的项目 logo），同 agent 品牌图标，不随主题换、不加新键 |
| `--i` 在 S1–S6 之间 | S1 临时留在 `:root`：`--i: light-dark(var(--faint), #8B949E)`（深色仍是原值，像素差为 0），不进 `crew.json`；S6 按上面那行并入 `--faint` 时删掉，例外表里同时删 | Commander 2026-12-10：不让主题格式里出现一个马上要删的键 |

### 3.5 ③ 新增的 token 与理由

| 新增 | 理由（为什么没有可复用的） |
|---|---|
| CSS 变量 `--shadow` | 阴影在深浅两套里都是黑色，13 个现有变量里没有一个在两套里都是深色（`--bg` 在亮色下接近白色，拿它当阴影会变成白影）。main 7 处、#327 2 处字面量收成这一个；主题可以改阴影色（深色主题常用更深的色相）。内置值 `#000000` 写进 `crew.json`（不放代码里当缺省值，否则会被检查 2 拦下，评审 P2-3） |
| 主题键 `crew.terminal.cursor_accent`（只给终端，不出 CSS 变量） | Zed 没有「光标下的文字色」这个键。现有 Rosé Pine 三套的 `terminalCursor.background` 等于前景（如 `#e0def4`），不等于背景；如果回退到背景，这三套光标下的字会从浅色变深色。为了保留上游的原值才加它，其余配色不写这个键。 |

除此之外不新增。上一版提议过的 `element.selected`、`tab.active_background`、`elevated_surface.background`、`version_control.*`、`accents`、`crew.status.*`、`crew.overlay.background`、`crew.window.close.*`，这一版全部撤销：值相同，或者可以复用现有变量。

### 3.6 ④ 与 Zed 190 个键的对照（只取用得到的）

- **界面**：12 个键（§3.3 表中的「Zed 键」列，不含 `crew.shadow`）。
- **终端**：`terminal.background`、`terminal.foreground`、16 个 `terminal.ansi.*`、`players[0].cursor`、`players[0].selection`，共 20 个。
- **合计**：读 Zed 的 **32 个键**，外加 crew 的 2 个键（`crew.shadow`、`crew.terminal.cursor_accent`）。其余 Zed 键（`syntax`、`vim.*`、`editor.*`、`version_control.*`、`dim_*` 等）一律忽略。没有为了「对齐 Zed」多加 token。
- **映射时的取舍**（读 Zed 主题时的观感，不是验收条件）：
  - `--panel2` 对应 `element.hover`：Zed 的悬停底色，crew 的悬停和选中共用它。
  - `--b` 对应 `error`：crew 把阻塞、错误、危险合成了一种颜色，在 Zed 主题里会显示成红色。
  - 「工作中」用 `info`，「完成」用 `success`，「空闲」用 `text.placeholder`。
  - 有的 Zed 主题两个键同值（评审实测 One Dark：`text.accent` = `info` = `#74ade8`，`element.hover` = `border.variant` = `#363c46`），在 crew 里焦点环与「工作中」同色、悬停底色与分隔线同色。写用户文档时提一句，不作为验收条件。
- **缺键**：Zed 文件里没写的键、以及写成 `null` 的键，用 crew 内置的同明暗主题的值补（照 Zed 的 refine，基准换成 crew）。`null` 不记问题（Zed 自己的主题里就有）。

### 3.7 ⑤ 迁移前后的数量

| 项 | 迁移前（实测 main） | 迁移后 |
|---|---|---|
| `app.css` 颜色变量 | 22（13 基础 + 8 `--flow-*` + `--scroll-thumb`） | **13**（12 保留 + `--shadow`） |
| `app.css` 全部自定义属性 | 35（`:root` 34 + `--scroll-thumb`） | 26（非颜色 13 个不在本次范围；#411 / #327 新增的非颜色变量不计） |
| `app.css` 里的主题定义块 | 3 块，共 39 个十六进制 | 0 |
| 内置颜色值所在 | `app.css` 39 个 + `crew-dark/light.json` 2×19 个 = 77 个 | `crew.json` 2×(13 界面 + 17 终端) = **60** 个 |
| 主题块外的颜色字面量（`web/src`） | 30（CSS 13 hex + 7 `rgb()`，TS 6 + 4 品牌）；#327 合并后再加 CSS 2 + TS 3 | 14，全部在例外表里（遮罩 8、关闭按钮 2、品牌 4） |
| JS 回读颜色变量 | 0（#327 合并后 2 处） | 0，由检查 6 保持 |
| 内置终端配色文件 | 11（VS Code 格式） | 9（Zed 格式；crew 两套并进 `crew.json`） |

### 3.8 文件格式、位置与 `app.toml` 字段

**格式**：只有一种，就是 Zed 主题族 JSON：

```json
{
  "$schema": "https://zed.dev/schema/themes/v0.2.0.json",
  "name": "crew", "author": "crew",
  "themes": [
    { "name": "crew Dark", "appearance": "dark",
      "style": {
        "editor.background": "#0B0C0E", "panel.background": "#111316", "element.hover": "#171A1E",
        "border.variant": "#23262B", "border": "#2E3238",
        "text": "#E7E9EC", "text.muted": "#9BA1A9", "text.placeholder": "#80868F", "text.accent": "#E5A44C",
        "info": "#58A6FF", "error": "#F0883E", "success": "#3FB950",
        "crew.shadow": "#000000",
        "terminal.ansi.black": "#000000", "…": "其余 15 色",
        "players": [{ "selection": "#264F78" }]
      } },
    { "name": "crew Light", "appearance": "light", "style": { "…": "…" } }
  ]
}
```

- **值**：只收 `#rgb/#rgba/#rrggbb/#rrggbbaa`。`null` 视为没写、不记问题；其他格式不对的值当作没写，并记一条问题。
- **未知键**：忽略。所以 Zed 的完整主题可以直接放进来用；crew 的文件放进 Zed 也能读（`crew.*` 键 Zed 会忽略）。
- **分类**（纯函数，有单测）：
  - **界面主题**：`style` 里至少有一个 §3.3 的界面键。出现在「界面主题」下拉框里，按 `appearance` 分进深色、浅色两个下拉框。
  - **终端配色**：`style` 里至少有一个 `terminal.ansi.*`。出现在终端配色下拉框里。
  - Zed 的完整主题两边都出现；只写了终端键的文件只出现在终端那边。
- **JSON 方言**：严格 JSON（`JSON.parse`）。Zed 接受带注释的宽松 JSON；带注释的文件在 crew 里会报解析错误、不加载。Zed 官方和扩展里的主题都是严格 JSON。为一种少见情况引入 JSONC 解析器不划算，以后真有人需要再加。

**位置**：

| 来源 | 路径 | 说明 |
|---|---|---|
| 内置界面主题 | `web/src/theme/schemes/crew.json` | 静态 import，打进单个 chunk |
| 内置终端配色 | `web/src/theme/schemes/terminal/*.json`（9 个，由现有文件转来） | 出处与许可证从 `term/themes/README.md` 挪到同目录的 `README.md`。转换只改键名和结构：VS Code 的 `terminal.ansiBrightRed` → `terminal.ansi.bright_red`，`terminal.selectionBackground` → `players[0].selection`，`terminalCursor.foreground` / `.background` → `players[0].cursor` / `crew.terminal.cursor_accent`；`toXtermTheme` 按回退算出来的背景（如 Rosé Pine 取 `panel.background`）写成显式的 `terminal.background`。每个文件保留 `$source`、`license`（Zed 会忽略这两个未知键） |
| 用户主题（界面和终端都放这里） | `<app 配置目录>/themes/*.json`：Windows `%APPDATA%\dev.herdrcrew.desktop\themes\`；Linux `~/.config/dev.herdrcrew.desktop/themes/`；macOS `~/Library/Application Support/dev.herdrcrew.desktop/themes/` | 和 `app.toml` 同目录（PLAN §4.36.2），跟运行 app 的那台机器走。开发版用 `CREW_DEV_APP_DIR/themes/`，开发和验证不碰用户的文件。外壳启动时 `create_dir_all`，让用户找得到这个目录 |

**`app.toml` 字段**（PLAN §4.36.2 加 2 个键，`terminal.theme.*` 四个键全部保留，只改 `dark` / `light` 的默认值和三个名字键的校验）：

| 键 | 类型 | 默认 | 取值与校验 |
|---|---|---|---|
| `ui.theme`（已有，不改） | string | `"system"` | `system` / `dark` / `light`（明暗模式，外壳的首帧也读它） |
| `ui.scheme.dark`（新） | string | `"crew Dark"` | 一个界面主题名（Zed 用名字选主题，这里一样） |
| `ui.scheme.light`（新） | string | `"crew Light"` | 同上 |
| `terminal.theme.auto_detect`（已有，不改） | bool | `true` | `true`：按界面明暗用 `dark` / `light`；`false`：用 `fixed` |
| `terminal.theme.dark` / `.light`（已有） | string | 由 `"crew-dark"` / `"crew-light"` **改为 `"ui"`** | `"ui"`（跟随当前界面主题的终端段）或一个终端配色的键（见下） |
| `terminal.theme.fixed`（已有） | string | `"crew-dark"`（**不改**） | 一个终端配色的键；**不接受 `"ui"`**：`fixed` 就是「不跟随」，`"ui"` 在这里当作找不到的名字处理 |

- **校验（评审 P1-1）**：`ui.scheme.dark/light`、`terminal.theme.dark/light/fixed` 在 `prefs/appToml.ts` 里只校验「非空字符串、UTF-8 ≤ 128 字节」，通过就**原样保存**，不报坏值。名字找不找得到、旧 id 的别名，都挪到 `theme/resolve.ts`：找不到的名字由 resolve 记一条问题（显示在设置页「外观」一节的问题列表里），用 crew 同明暗的主题，`app.toml` 不改；名字后来出现了（文件放回来、热加载晚到）就自动生效。`Validators.isThemeId` 与 `main.tsx` 里传它的那一处删掉；`term/settings.ts:174-177` 迁移旧 cookie 时改用别名表的键集合判断。
- **终端配色的键**：内置的 11 套用旧文件 id（`crew-dark`、`crew-light`、`dracula`、`rose-pine`……，一张只读的别名表映射到主题名，`crew-dark` / `crew-light` 映射到 `crew.json` 里 crew Dark / crew Light 的终端段）；用户文件里的配色用主题名。**写回时内置的也写旧 id**：这样回退 S3、或用旧版 app 打开同一份 `app.toml`，只用内置配色的用户颜色不变（可逆优先）。下拉框 `<option value>` 与 `.term-stage[data-theme-id]` 都是这个键，verify-crew 现有的 `--value rose-pine` 写法不用改。
- `ui.scheme.*` 的路径是 3 段，符合 §4.36.5 的 1–4 段限制。`prefs/appToml.ts:195` 的 `KNOWN_TABLES` 加 `["ui","scheme"]`，否则 `[ui.scheme]` 会被报成「此版本忽略」。外壳不解释这些键：§4.36.3 的「外壳只解释 `[location]`、`ui.theme`、`ui.lang`」不变。
- 这一版**不做** `theme_overrides`（逐色覆盖）：有了用户主题文件，复制一份 `crew.json` 改几个值就能做同样的事，少一种机制。

**重名**：用户文件里的主题和内置主题同名时，用户的生效（照 Zed：用户主题后插入，同名覆盖）。用户文件之间同名时，按文件名字节序，后面的生效。被盖掉的那个记一条问题。回退用的 crew 基准值直接取内置常量，不走注册表查找，所以用户写坏一个叫 crew Dark 的文件，也影响不到回退。

### 3.9 外壳：新 IPC `get_themes` 与事件 `themes-changed`

| 命令 | 参数 | 返回 |
|---|---|---|
| `get_themes`（**async** 命令，不在主线程读文件：同步命令跑在主线程上，读文件会卡窗口，2026-12-08 评审 AT1 实测） | — | `ThemesView { dir, revision, files, error }` |

- `dir`：themes 目录的绝对路径（设置页显示、可复制）。
- `revision`：外壳每看到一次目录内容变化就加一，从 1 开始。
- `files`：`[{ name, text, problem }]`，按文件名字节序；**目录里现有的每个符合条件的文件都有一项**（包括有 `problem` 的），页面据此区分「这次没读出来」和「文件没了」。
  - `name` 是文件名。
  - `text` 是 UTF-8 原文；有 `problem` 时为 `null`。
  - `problem` 取 `null` / `"too_large"` / `"not_utf8"` / `"unreadable"` / `"over_limit"`。
- `error`：目录本身读不了时是英文的原因，`files` 为空；其他情况为 `null`。
- **规则**（外壳的纯函数 `themedir::scan`，可在 Linux 上单测）：
  - 只看目录下第一层、文件名以 `.json` 结尾（ASCII 不分大小写）、不以 `.` 开头的普通文件（跟随符号链接）。
  - 单个文件 ≤ 1 MiB（Zed 最大的内置主题 82 KB，实测）；超过记 `too_large`。
  - 总量 ≤ 8 MiB、≤ 64 个文件；超出的记 `over_limit`，不读内容。
  - **读失败重试一次（评审 P1-3）**：某个文件读出 `unreadable`（Windows 上编辑器保存时短暂锁文件，读会报共享冲突）时，等 100 ms 再读这一个文件一次，还失败才记 `unreadable`。重试只发生在去抖之后的那次扫描里，每个文件最多一次。
  - **外壳不解析 JSON**（只搬运）。
- **状态**：外壳持有 `Mutex<ThemeDir>`（上次的快照和 `revision`），不和 `AppFile`、`inner`、`Cache` 的锁同时持有（沿用 §4.36.4 的锁规则）；重试的 100 ms 等待不持锁。

| 窗口事件 | 载荷 | 发给 | 何时 |
|---|---|---|---|
| `themes-changed` | 无 | `crew` 窗口 | 监听到变化，去抖后重扫，结果与快照不同时 |

- **监听**：复用 `desktop/src/appwatch.rs`，起第二个监听线程，去抖、重挂、盲区告警与 `app.toml` 共用。
  - `Targets` 已支持多个名字和多个目录（`Targets::of` 就是为符号链接的 `app.toml` 加上目标所在目录，`appwatch.rs:55-92`）。目录模式：名字 = `themes/` 下所有 `*.json`；目录 = `themes/` 本身，加上**其中每个符号链接文件的目标所在目录**（去重；评审 P2-5：用 dotfiles 管主题的人会用链接，只挂 `themes/` 时改链接目标不出事件）。每次扫描后重算 `Targets`，变了就重挂。目标所在目录里别的文件的事件不算（按名字过滤）。
  - 算数的事件：上面那些文件的创建、修改、删除、改名；`themes` 目录自身被删除或移走（挂在配置目录上的监听能看到，然后重挂）。
  - `Access` 事件一律不算：外壳在 `get_themes` 里读文件会产生 `Access(Open)`，不过滤就会自己触发自己（2026-12-07 用 notify 8.2 实测）。
  - 目录在不出事件的文件系统上（如 WSL 的 `/mnt/c`）：沿用现有的 `blind_reason` 告警，改了要重启 app 才生效，不轮询。链接目标落在这种文件系统上时同样告警。
- **capability**：`desktop/capabilities/crew.json` 加 `allow-get-themes`（事件监听权限已有），`desktop/build.rs` 声明这条命令。选择页不加。
- **不升 `API_LEVEL`**：这是外壳和页面之间的 IPC，不经过 `crew serve`。§4.31.1 的 IPC 表加这两行。

### 3.10 页面：注册表、选择、热加载、出错时的退路

- `web/src/api/themes.ts`（新）：`getThemes`、`onThemesChanged`，并校验返回的形状。
- `web/src/theme/registry.ts`（新，纯函数）：输入是内置文件、`ThemesView.files` 和上一次的注册表，输出 `{ ui: Theme[], terminal: Theme[], problems, lastGood }`。`lastGood` 按文件名记「上次读成功的版本」。
- **注册表放在外部 store 里**（评审 P1-6）：`shell/theme.ts` 持有一个注册表 store（`subscribe` / `state`），由 `main.tsx` 注入 `getThemes` / `onThemesChanged` 后启动（同 `openAppConfig` 注入 IPC 的写法）。TermPane、设置页、App 都用 `useSyncExternalStore` 读它。`theme/` 仍是叶子层，不持有状态。
- **选择**：
  - 生效的明暗 = `ui.theme` 加上系统明暗（已有逻辑）。
  - 界面主题 = 按明暗取 `ui.scheme.dark` 或 `ui.scheme.light`，找不到用 crew 同明暗的主题。
  - 终端配色 = `auto_detect` 为 `true` 时按**生效的明暗**取 `terminal.theme.dark` / `.light`，为 `false` 时取 `.fixed`；值是 `"ui"` 就用界面主题的终端段，界面主题没有终端段时用 crew 同明暗主题的终端段；值是键就按别名表或名字找，找不到用 crew 同明暗主题的终端段（`fixed` 找不到时用 crew Dark，同今天 `resolveTheme` 的回退）。
- **启动**：`main.tsx` 的 `Promise.all` 里加上 `getThemes()`，**1 s 超时**（评审 P2-6）：超时就先用内置主题渲染，结果到了再交给注册表 store（按 `revision` 规则）。`get_themes` 失败时只用内置主题，设置页显示 `error`。
- **热加载**：收到 `themes-changed` 就调 `get_themes`，`revision` 只增不减（旧的结果丢掉），重建注册表，订阅者（§3.11 的 `watchTheme`）resolve 和 apply。
- **出错时的退路**（评审 P1-3；规则只看「文件还在不在 `files` 里」）：

| 情况 | 行为 |
|---|---|
| 文件还在 `files` 里，但这次读不出来：解析失败、形状不对、`unreadable`、`not_utf8`、`too_large`、`over_limit` | 本次运行期间读成功过：继续用 `lastGood` 那一版，问题列表写「使用上次读成功的版本」和原因。从没读成功过：不加载，只记问题 |
| 文件不在 `files` 里了（删掉、改名） | 从注册表移除（比 Zed 的「留到重启」直接）。选中的主题因此不见了：用 crew 内置的同明暗主题，`app.toml` 里的选择不改；文件放回来就自动恢复 |
| 选中的名字不存在（拼错、文件还没放） | 同上：用内置 crew，记一条问题（由 resolve 记，不是 `app.toml` 的坏值） |
| 单个值不是颜色 | 这个键当作没写（补 crew 的值），记一条问题；`null` 不记 |

  评审原建议 `over_limit` 也移除；这里改成和其他读不出的情况一样保留：`over_limit` 只说明目录里文件太多，不说明这个文件坏了，规则少一个分支。

- **设置页「外观」一节**：深色、浅色界面主题各一个下拉框（`ui.scheme.dark` / `.light`）；themes 目录的路径（可复制）；问题列表（文件名 + 原因）。**终端配色保留现有控件**（评审 P1-2 选 (a)）：`#term-theme-auto` 开关加 `#term-theme-dark` / `-light` / `#term-theme` 三个下拉框，位置不动（仍在「终端」一节）；`-dark` / `-light` 的第一项是「跟随界面」（值 `"ui"`），`#term-theme` 没有这一项；后面都是全部终端配色（crew Dark、crew Light、9 套内置、用户文件里的）。下拉框选中就生效（写 `app.toml`）。下拉框里的值找不到对应的配色时（文件被删），下拉框仍显示这个值，标「（找不到）」，不自动改写。

### 3.11 运行时应用、首帧、xterm、canvas

- **CSP**：只用 `document.documentElement.style.setProperty("--bg", "#…")` 这类 CSSOM 写法。它不受 `style-src` 限制，本仓库 `widgets/uiPrefs.ts:32` 已经这样用。不注入 `<style>`，不用 `setAttribute("style")`，不用 `adoptedStyleSheets`。
- **谁写 DOM（评审 P1-6）**：`shell/theme.ts` 新增 `watchTheme()`，由 `main.tsx` 在 `render` 之前启动（照 `watchUiPrefs()` 的写法），它**独占** `theme/apply` 与 `set_ui_theme` 两件事：
  - 订阅三样：系统明暗（`matchMedia` 的 `change`）、`appConfigStore`、注册表 store。任何一样变了就 `resolve`，结果和上次不同才 `apply`、才调 `set_ui_theme`。
  - 它在模块级跑，不依赖 React 树，所以 serve 没连上、只显示骨架屏或「连不上」时，系统切明暗、改 `app.toml`、热加载主题都照样生效。
  - `useTheme()` 改成只读（从 `watchTheme` 维护的当前结果 store 读），自己不写 DOM；`App.tsx:148` 的 `setUiTheme` 那条 effect 删掉。
  - `<html data-theme>` 由 `apply` 写，值 = 所选主题的 `appearance`（跟随系统时也写）；`app.css` 里以它为条件的只有两行 `:root[data-theme=dark|light] { color-scheme: … }`，不含颜色（S1 实测后改，2026-12-10）。不用内联 `style.colorScheme`：正式构建（lightningcss）把 `light-dark()` 降级成 `var(--lightningcss-light, …) var(--lightningcss-dark, …)`，这两个变量只生成在 CSS 里声明 `color-scheme` 的规则旁，内联写的 `colorScheme` 不触发，`--chrome` 等组件变量与 logo 色在产物里会是无效值（用 `dist/app.css` 截图实测顶栏变透明）；xyflow 的 base.css 构建后也靠 `[data-theme=dark] .react-flow` 跟界面明暗。由 `web/bundle.test.ts` 的 `app.css declares color-scheme per data-theme so lowered light-dark() works` 守住。不选：调 `build.cssTarget` 不降级（抬高最低 WebView 版本：WKWebView ≥ Safari 17.5，老的 webkit2gtk 同样）；JS 直接写 `--lightningcss-*`（绑死构建工具的内部变量名）。
- **`data-theme`（→ `color-scheme`）与 `set_ui_theme`**：都取**所选界面主题的 `appearance`**，不是明暗模式（评审 P2-8）：`app.toml` 可以手写成「深色槽位填了浅色主题」，那时原生控件、滚动条和窗口底色都要按浅色走。
- **切换无闪烁、无拖尾**：
  - 13 个 `setProperty` 加上 `data-theme` 在同一个任务里写完，浏览器只在下一帧重算一次样式。
  - 有 `transition` 的元素（`.sash::after`、`.node`、`.flow-rf .edge.tree`，#411 的标签）会花 120 ms 渐变，其余元素一下子就变（评审 P2-7）。`apply` 在值真的变了时，先在 `<html>` 上设 `data-theme-switching`，写完变量后**隔两帧**（两层 `requestAnimationFrame`）再去掉；`app.css` 加一条 `[data-theme-switching] *, [data-theme-switching] *::before, [data-theme-switching] *::after { transition: none !important; }`。只隔一帧不够：rAF 回调跑在那一帧的样式重算之前，属性会在新颜色生效前就被去掉。去掉之后颜色值不再变，过渡不会再触发。启动时第一次 apply 不设这个属性（窗口还没显示）。
- **首帧**：
  - `main.tsx` 一开始先同步应用内置 crew 的对应明暗（用 `matchMedia` 判断，不经过 IPC）。
  - `app.toml` 和 `get_themes`（≤ 1 s）读到之后，`watchTheme` 启动并应用一次，然后 `render`。窗口在 `page_ready` 之前一直隐藏。
  - `app.css` 删掉三块颜色定义和 `@media (prefers-color-scheme)`；跟随系统由 `watchTheme` 的 `matchMedia` 订阅负责。
  - `reveal::tests::backgrounds_match_the_page_stylesheets` 的员工界面那一半改读 `crew.json` 的 `editor.background`；选择页那一半不动。
- **已知局限（本版不做）**：外壳的窗口底色仍用 crew 的两种颜色（`set_ui_theme` 只收 `dark` / `light`，不变）。用户选了底色不同的主题时，拖动窗口改大小的那一瞬间，边缘可能露出 crew 的底色。要修就得改 `set_ui_theme` 和 `cache.json`，不在本次范围。
- **xterm**：终端配色**真的变了才重设 `options.theme`**（逐键比较）。xterm 6 一重设 theme，就会抹掉程序用 OSC 4/10/11 设的颜色（2026-12-08 实测）；只换界面颜色、或者热加载了一个与当前终端无关的文件，都不应该抹掉终端里的颜色。
- **JS / canvas 取色（评审 P1-5）**：JS 要用颜色，一律从 `resolve()` 的结果取（`css` 记录、`terminal`），作为 props 或 effect 的依赖传进去；不用 `getComputedStyle(...).getPropertyValue("--<token>")` 回读。原因：canvas 只在 React 重渲染时重画，回读的值不会随主题变（#327 的提交图在「只换界面主题、终端配色不变」时，合并点的填充会停在旧主题的 `--panel`）。#327 的 `CommitGraphCell` 改收 `colors`（泳道色）与 `fill`（`css["--panel"]`）两个 props，两者都进 memo 依赖；`"#888"` / `"#111"` 兜底值随之删除。由检查 6 保持。

### 3.12 强制「颜色只从主题取」

在 `web/src/arch.test.ts` 加以下检查（接在现有规则后面编号；#414 合并后现有到规则 8）。它们在 `make web-test` 里跑，每条都配**必失败**和**必通过**两组假输入，证明会失败、也不误报（同文件现有的写法）：

1. **CSS 无颜色字面量**：`web/src/**/*.css` 去掉注释后，声明值里不得出现 `#[0-9a-f]{3,8}\b`、`rgb(`、`rgba(`、`hsl(`、`hsla(`、`hwb(`、`lab(`、`lch(`、`oklab(`、`oklch(`、`color(`，也不得出现 CSS 具名颜色（148 个名字的表）。允许 `transparent`、`currentColor`、`inherit/initial/unset`。
   - 例外只能删不能加：`mask-image` / `-webkit-mask-image` 的值；选择器 `.win-button[data-command="close"]:hover`；选择器 `.crew-logo .lead`（品牌色，用户 2026-12-09 定的项目 logo，Commander 2026-12-10）；选择器 `:root` 的 `--i` 声明（**临时**，S6 删）。
   - 例外按「选择器 + 属性」登记（`:root` 只放行 `--i` 这一条声明，不放行整个 `:root`；`mask-image` 那条不限选择器）。某条例外不再命中任何声明时报出来（同检查 2 的 `HAND_SVG`），S6 删掉 `--i` 后例外表里不会留下死条目。
   - 必通过样例：`color-mix(in srgb, var(--shadow) 35%, transparent)`、注释里的 `#380`。
2. **TS/TSX 无颜色字面量**（评审 P2-1）：`web/src/**/*.{ts,tsx}`（不含 `*.test.ts`），用现有的 `code()` 去掉注释后，不得匹配 `#[0-9a-f]{3,8}\b`（不分大小写）和 `\b(?:rgba?|hsla?|hwb|oklab|oklch)\(`。**不查** `color(`、`lab(`、`lch(` 和具名颜色：它们会误中 JS 的同名函数调用（#327 的 `color(lane)`）和终端 ANSI 键（`"red"`、`"black"`）。不用 TypeScript 编译器 API 分词：仓库的 `typescript` 是 7.0.2（原生版），没有 JS 侧的编译器 API（评审实测）。例外：`widgets/agentIcon.tsx`；例外不再需要时报出来（同 `HAND_SVG` 那条）。评审实测这套规则在 main 上只命中 `term/themes.ts:66-67`（S3 删）和 `agentIcon.tsx`（例外）。
   - 必通过样例：`color(lane)`、`{ red: … }`、注释里的 `#327`。
3. **只用 token**（评审 P2-2）：`app.css` 里每个 `var(--x)` 必须属于下面三类之一：
   - `theme/tokens.ts` 的 13 个颜色变量；
   - 在 `app.css` 里有定义（非颜色变量、`--tab-on` 这类组件变量）；组件变量的定义里只能出现 `var()`、`color-mix(` 和 `light-dark(`（第 1 条已经保证没有字面量；`light-dark(` 用于按所选主题明暗换公式的 `--chrome`、`--chrome-line`、`--tab-edge`，§3.4）；必通过样例加 `--chrome: light-dark(color-mix(in srgb, var(--panel2) 55%, var(--line2)), color-mix(in srgb, var(--bg) 55%, var(--shadow)))`；
   - 在 TS/TSX 里以 `"--name"` 字符串字面量设置的（`style={{ "--depth": … }}`、`setProperty("--ui", …)`）：main 上有 `--aside-w`、`--depth`、`--ratio`、`--skel-w`、`--ui`，#327 会加 `--graph-w`、`--rail-w`；这些值由第 2 条保证不含颜色字面量。
   - 必通过样例：`style={{ "--depth": depth }}` 配 `var(--depth)`。
4. **退役名**：`--i`、`--flow-node`、`--flow-node-root`、`--flow-node-line`、`--flow-edge`、`--flow-lit`、`--flow-lane`、`--flow-warn`、`--flow-gone`、`--scroll-thumb` 在 `web/` 里出现就失败（CSS 与 TS 都查，`"--i"` 字符串也算）。
5. **主题完整**：`crew.json` 两个主题都写全了 13 个界面键（12 个 Zed 键 + `crew.shadow`）、16 色和选区（评审 P2-3）。
6. **不回读颜色变量**（评审 P1-5）：`web/src/theme/` 以外，`getPropertyValue(` 的参数是 13 个颜色变量之一（字面量）就失败。
   - 必通过样例：`getPropertyValue("--aside-w")`。

**范围**：
- `desktop/ui/`（选择页）不在检查范围内（用户 2026-12-09：保持现状）。
- **第三方样式不在字面量检查之内**（评审 P2-4），它们的颜色由 `app.css` 用 token 覆盖。已覆盖：xyflow 的 6 个 `--xy-*` 变量（§3.1）、CodeMirror 会画出来的全部颜色（§3.1）。本版新增覆盖：`.xterm .composition-view { background: var(--panel); color: var(--fg); }`（S2）。不覆盖：xyflow 选中 / 连线 / 框选 / 小地图的颜色，crew 里画不出来（§3.1）。以后启用这些功能、或给 CodeMirror 加搜索面板 / 自动补全 / tooltip 时，同一提交里在 `app.css` 补覆盖。

**不选 stylelint**：要的只有 3 条 CSS 规则，却要引入一整棵依赖树，而且它管不到 TS/TSX；手写约 120 行，和 `arch.test.ts` 现有的检查是同一种写法。

**规则增减**：这几条检查取代 `app.css:8` 注释里「颜色全部沿用上面的变量，不新增颜色」那条口头约定（它不会失败，删掉）。

### 3.13 模块边界与依赖方向

```mermaid
flowchart LR
  builtin[theme/schemes/*.json] --> registry[theme/registry.ts]
  tokens[theme/tokens.ts] --> resolve[theme/resolve.ts]
  desktop[desktop themedir + appwatch] -->|get_themes / themes-changed| api[api/themes.ts]
  api --> watch[shell/theme.ts watchTheme + stores]
  prefs[prefs/store] --> watch
  registry --> watch
  resolve --> watch
  watch --> apply[theme/apply.ts]
  watch --> term[term/ 与 changes/ 的 canvas]
```

| 模块 | 职责 | 依赖 |
|---|---|---|
| `web/src/theme/tokens.ts`（新，纯数据） | 13 个变量 ↔ Zed 键；终端字段 ↔ 键与回退；旧 id 别名表 | 无 |
| `web/src/theme/registry.ts`（新，纯函数） | 解析、分类、重名、`lastGood`、问题列表 | `tokens` |
| `web/src/theme/resolve.ts`（新，纯函数） | 选主题（含 `auto_detect`、`"ui"`、别名、找不到时的回退与问题），用 crew 基准补齐 → `{ appearance, css: Record<变量, 颜色>, terminal: ITheme 形状, terminalKey }` | `tokens` |
| `web/src/theme/apply.ts`（新） | 写 CSS 变量、`data-theme`（appearance）、`data-theme-switching` | DOM |
| `web/src/api/themes.ts`（新） | IPC | `api/ipc.ts` |
| `web/src/shell/theme.ts`（改） | 注册表 store、当前结果 store、`watchTheme`（唯一调 `apply` 与 `set_ui_theme` 的地方）、只读的 `useTheme` | `theme/`、`prefs/`；IPC 由 `main.tsx` 注入 |
| `term/themes.ts`、`term/TermPane.tsx`、设置页、#327 的 `changes/` | 使用者：只读 store 与 `resolve` 结果 | `shell/theme.ts`、`theme/` |
| `desktop/src/themedir.rs`（新，纯函数） | `scan`、限额、重读一次、快照比较、链接目标目录 | std |
| `desktop/src/appwatch.rs`（改） | 目录模式、按扫描结果重算 `Targets` | `notify` |

- **依赖方向**：`theme/` 是叶子层（同 `i18n/`），不 import `shell/`、`term/`、`prefs/`、`api/`，选择和文件都由调用方传进来。PLAN §4.26 的依赖方向表加 `theme/`，`TERM_ALLOWED` 加 `theme`（规则表新增一项，不是例外）；`term/` 已允许 import `shell/theme.ts`（`arch.test.ts:51`），注册表 store 放在这个文件里就不用再开新的边。
- **抽象各自挡住的变化**：
  - `tokens.ts` 挡住「主题键名」的变化，`app.css` 只认 13 个变量。
  - `registry.ts` 挡住「主题从哪来（内置还是用户文件）、这次读没读成功」的变化。
  - `watchTheme` 挡住「什么时候要重算」（系统明暗、设置、热加载）的变化：使用者只看结果。
  - `themedir::scan` 挡住「目录规则」的变化，外壳的其余部分不用改。

### 3.14 失败模式

| 情况 | 行为 |
|---|---|
| `get_themes` 失败或返回形状不对 | 只用内置主题；设置页显示原因；收到下一次 `themes-changed` 再试 |
| `get_themes` 启动时超过 1 s 没返回 | 先用内置主题渲染；结果到了再交给注册表 store，`watchTheme` 重新 apply（按 `revision`，比已有的旧就丢） |
| 监听失效（目录被删后重建、文件系统不出事件） | 目录重建由配置目录上的监听发现并重挂（沿用 AT2 的 `sync`）；不出事件的文件系统告警一次，重启 app 才生效，不轮询 |
| 编辑器保存时先截断再写 | 去抖窗口内只回调一次（AT2 实测）；去抖后读到半截文件就按解析失败处理，继续用上次读成功的版本，下一次事件到来时恢复 |
| Windows 上编辑器保存时锁住文件 | 外壳重读一次（100 ms 后）；还读不出就报 `unreadable`，页面继续用上次读成功的版本；之后没有新事件也不会退回 crew |
| 改了符号链接指向的文件 | 链接目标所在目录也在监听里，正常热加载；目标在不出事件的文件系统上时告警，重启生效 |
| 目录里放了大量文件或大文件 | 64 个、8 MiB 封顶，超出的记 `over_limit` / `too_large`；读成功过的继续用旧版本 |
| `app.toml` 里的主题名不存在 | 用内置 crew，记问题，不改文件；名字后来出现就生效 |
| 页面自己写 `app.toml`（换主题） | 和主题文件无关，不触发 `themes-changed` |
| serve 没连上（骨架屏） | `watchTheme` 不依赖 serve，系统明暗、设置、热加载照常生效 |

### 3.15 迁移与回滚（每步可单独合并）

| 步 | 内容 | 可观测 / 验收 | 回退 | 与在途分支（先后） | 估算 |
|---|---|---|---|---|---|
| S1 页面 | `theme/` 的 tokens、resolve（只有内置 crew）、apply（含 `data-theme-switching`）；`crew.json`（值 = 现值，含 `crew.shadow` 与 17 个终端值）；`app.css` 删三块颜色定义与 `@media (prefers-color-scheme)`，`[data-theme]` 只留两行 `color-scheme`（§3.11），加 `[data-theme-switching]` 那条；`--scroll-thumb` 改成 `var(--line2)`（删媒体查询块时顺手做，值相同）；`shell/theme.ts` 的 `watchTheme` 与只读 `useTheme`，`main.tsx` 在 render 前启动它，`App.tsx` 删 `setUiTheme` effect；`data-theme` / `set_ui_theme` 取 `appearance`；`reveal.rs` 测试改读 JSON；`bundle.test.ts` 守 `data-theme` 的 `color-scheme` 规则 | Playwright 截深、浅、跟随系统三种情况，按 §3.16「迁移不改外观」的口径比较；骨架屏期间切系统明暗，背景跟着变（`make web-mock` + 模拟 serve 不连上）；单测 | revert | **排在 #414 之后**（同改 `main.tsx`）；#411 只在 `:root` 的 `--tab-h` 一行附近可能有文本冲突，先后不限 | 2 人日 |
| S2 页面 | 阴影和背景改成 `--shadow`（main 6 处 + backdrop 1 处，#414 删掉的那处不算，#327 的 2 处一起改）；（`--scroll-thumb` → `--line2` 已在 S1 做了，S2 不用再做；变量本身由 S6 的检查 4 删）；`.xterm .composition-view` 覆盖；#327 `CommitGraph` 改收 `colors` / `fill` props、删 `getPropertyValue` 与兜底值；检查 1、2、3、5、6 | `make web-test` 通过，各配必失败与必通过用例；截图按 §3.16「迁移不改外观」的口径比较；只换界面主题时提交图合并点的填充跟着变（单测：props 变化触发重画） | revert | **排在 #327、#414 之后**（#327 带来要改的 2 处阴影和 `CommitGraph`；#414 改了 `.tooltip` 那行与 `arch.test.ts`） | 0.75 人日 |
| S3 页面 | 终端：9 套配色转成 Zed 格式，删掉 `crew-dark/light.json` 和 VS Code 回退代码；别名表、写回旧 id；`terminal.theme.dark/light` 默认 `"ui"`、`appToml.ts` 名字键只校验字符串、删 `isThemeId`；只在配色变了才重设 theme；#327 的 `lanePalette` 改读 resolve 结果；verify-crew 的 `SKILL.md:159`、`references/features/terminal.md:22,59-60` 同步（`data-theme-id` 不再是文件名，是 §3.8 的键；默认 `"ui"`） | 转换前后每套配色交给 xterm 的值逐键相等；没设过终端主题的用户逐键相等；`auto_detect = false` 且没写 `fixed` 的用户在浅色界面下仍是 crew-dark；只改界面颜色时不重设 xterm theme（单测） | revert；`app.toml` 里写了 `"ui"` 的值在旧版算坏值，按默认 crew-dark / crew-light 处理，界面是 crew 时颜色相同；内置配色写的是旧 id，旧版照常认 | **排在 #327 之后**（改它的 `lanePalette`） | 2 人日 |
| S4 外壳 | `themedir.rs`（含重读一次）、`get_themes`、`themes-changed`、`appwatch` 目录模式与链接目标目录、capability、`build.rs`、启动时建目录 | `cargo test -p crew-desktop`：限额、过滤、快照比较、`unreadable` 重读；真实 inotify 的一次性测试（删目录再重建、改链接目标出事件、`Access` 不算）。当前没有、要新写的测试；按 `make check-all` 的流程过 | revert；目录留着无害 | 不碰在途分支，**从第一天起可以和 S1 并行** | 1.75 人日 |
| S5 页面 | `api/themes.ts`（1 s 超时）、`registry.ts`（分类、重名、`lastGood`、`null`）、注册表 store、`ui.scheme.*` 两键与 `KNOWN_TABLES`、热加载、设置页「外观」一节；`web/dev/mock/install.ts` 给 `get_themes` 加内存版（现在遇到没有的命令在 default 分支 throw，`:435`），否则 `make web-mock` 每次启动都报错 | 放一个 Zed 的 `one.json` 进 themes 目录，不重启就能选中 One Dark；把文件写坏后界面不变、出现问题条目；Windows 上用编辑器锁住文件保存，界面不变；删掉文件后退回 crew；放回后自动恢复 | revert；`ui.scheme.*` 在旧版报「此版本忽略」，不影响颜色 | 需要 S1、S3、S4 | 2 人日 |
| S6 页面 | 删 `--flow-*` 8 个和 `--i`（连同检查 1 例外表里的临时条目）；检查 4 | 截图按 §3.16「迁移不改外观」的口径比较（`--i` 那处除外：暗色空闲灰的变化只出现在 `.st.i` 和协作图节点上） | revert | **排在 #296、#327 之后**（#296 新增 `.node .state` 的 `--i` 和 4 处 `--flow-*`；#327 的 `--i` 已在 S2 去掉） | 0.5 人日 |

合计约 **9 人日**（估算）。外壳（S4，1.75 人日）可以交给一名成员，与页面的 S1→S2→S3→S5→S6（7.25 人日）并行；页面是关键路径。

**与在途分支的先后（汇总）**：#414 → S1；#327、#414 → S2；#327 → S3；#296、#327 → S6；#411 与各步都只有文本相邻，先后不限，后合并的一方 rebase。如果 Commander 希望 S2 不等 #327：把 §3.11 末条和「阴影改用 `color-mix(in srgb, var(--shadow) 35%, transparent)`」交给 #327 的作者在合并前改，那么 S2 就只要等 #414；但 `--shadow` 是 S1 才引入的，#327 先合并时仍要写成 `rgb()`，所以默认按上表排。

**估算变化**（上一版 7 → 9 人日）：S1 +0.5（`watchTheme`、骨架屏、过渡抑制、`appearance`）；S2 +0.25（检查 3 的第三类、检查 6、#327 的 `CommitGraph` 与 2 处阴影、`composition-view`）；S3 +0.5（`auto_detect` 保留、名字键改校验、写回旧 id、verify-crew 文档）；S4 +0.25（重读一次、链接目标目录）；S5 +0.5（注册表 store、`lastGood` 扩到所有读不出的情况、超时、mock、`KNOWN_TABLES`）。评审估约 8 人日，差的 1 人日来自本版多收的 P2-5（链接目标）和 P2-7（过渡抑制）。

### 3.16 验证方式（每个关键决定）

| 决定 | 验证 |
|---|---|
| 迁移不改外观 | Playwright 在深、浅、跟随系统（深 / 浅）下截员工页、设置页、协作图与骨架屏，改前改后比两样（S6 的 `--i` 除外，单独列出）：① 全部元素（含 `::before` / `::after`）的计算样式（color、background-*、各边 border-color、outline、fill、stroke、box-shadow、color-scheme 等 16 个）逐项 0 处不同；② 像素按「任一通道差 > 2/255 的像素数为 0」判定（切换时的过渡抑制会让圆角抗锯齿差 1–2/255，S1 实测；同一构建跑两次协作图也有 7 像素的差）。比较时 dev 页面的 CSS 要换成 `vite build` 的 `app.css`（dev 不降级 `light-dark()`）。工具：`~/.crew/reports/theme-s1/tools/`（`shot.mjs` 截图并导出计算样式，`PRODCSS=` 换正式 CSS；`diff.py` 比较），见 §7 |
| `light-dark()` 跟所选主题，不跟系统（S1） | `web/bundle.test.ts::app.css declares color-scheme per data-theme so lowered light-dark() works`（产物里有降级的 `light-dark()` 时，`:root[data-theme=dark|light]` 必须各带对应的 `--lightningcss-*:initial` 与 `color-scheme`），配 `lightDarkProblems needs both data-theme rules once light-dark() was lowered` 的必失败样例 |
| 颜色只从主题取 | `arch.test.ts` 检查 1–6，每条都有必失败与必通过用例；必通过用例含实测会误报的写法（`color(lane)`、`style={{ "--depth": … }}`、`getPropertyValue("--aside-w")`） |
| 能直接读 Zed 主题 | `registry.test.ts`：Zed `assets/themes/one/one.json`（MIT，Copyright GitHub Inc.，作为测试夹具时附许可证）解析出 2 个界面主题和 2 套终端配色，缺的键和 `null` 用 crew 补、`null` 不记问题 |
| 终端配色转换不变值 | `themes.test.ts`：转换后的 9 套与转换前 `toXtermTheme` 的结果逐键相等（S3 那次提交里跑，之后旧文件删除） |
| 终端默认行为不变 | `resolve.test.ts`：`"ui"` 加 crew 主题算出的配色 = 旧 `crew-dark` / `crew-light` 的配色；`auto_detect = false`、`fixed` 缺省 → crew-dark |
| 未知主题名不当坏值（P1-1） | `appToml.test.ts`：未知主题名原样保留、不报坏值；`resolve.test.ts`：名字晚到（注册表后更新）时选中生效 |
| 旧版能读新文件 | `resolve.test.ts`：选内置配色写回的是旧 id；别名表覆盖 11 个旧 id |
| OSC 颜色不被抹 | `paletteChanged` 单测；终端配色没变时不调用 `options.theme` |
| 外壳只搬字节 | `themedir` 单测：返回的 `text` 和文件字节相同；外壳代码里不对主题文件调用 `serde_json`（`git grep -n serde_json desktop/src/themedir.rs` 无输出） |
| 读不出时不换主题（P1-3） | `registry.test.ts`：成功 → 解析失败 / `unreadable` / `too_large` / `over_limit` 各一条，都仍是旧版本；成功 → 文件不在 `files` 里 → 退回 crew；重名 → 用户的生效并记问题；`themedir` 单测：第一次读失败、第二次成功 → 无 `problem` |
| 链接目标热加载（P2-5） | `appwatch` 真实 inotify 测试：`themes/x.json` 链到别处，改目标文件，收到一次回调 |
| 骨架屏也跟随系统（P1-6） | `theme.test.ts`：`watchTheme` 用替身 `matchMedia` 触发 `change`，`apply` 被调一次，不需要 React；Playwright 在 mock 的「连不上」状态切 `prefers-color-scheme`，背景色变 |
| canvas 随主题刷新（P1-5） | 检查 6；`CommitGraph` 单测：`fill` prop 变化时重画 |
| 启动不被主题卡住（P2-6） | `main` 启动逻辑的单测：`getThemes` 用一个永不返回的替身，1 s 后照常渲染；之后结果到达，apply 一次 |
| 切换没有拖尾（P2-7） | `apply.test.ts`：值变了时设 `data-theme-switching`，两帧后去掉（替身 rAF）；值没变时不设 |
| CSP 不放宽 | `web/bundle.test.ts:65-68` 已有；`grep -rn "adoptedStyleSheets\|setAttribute(\"style\"" web/src` 无输出 |

### 3.17 兼容矩阵

| 调用方 / 数据 | 影响 |
|---|---|
| 页面 `prefs/appToml.ts` 字段表 | 加 `ui.scheme.dark/light`；`terminal.theme.dark/light` 默认改 `"ui"`；三个名字键只校验字符串；`auto_detect` 不变；`KNOWN_TABLES` 加 `ui.scheme` |
| 外壳 | 新命令和新事件；`app.toml` 的解释范围不变；`set_ui_theme` 的参数不变（值改取所选主题的 `appearance`） |
| 旧的 `app.toml` | 全部继续有效：<br>· 没写终端主题：`auto_detect = true`，`dark` / `light` 从 `crew-dark` / `crew-light` 变成 `"ui"` → crew 主题的终端段，值逐键相同（界面主题是 crew 时；`ui.scheme.*` 是新键，旧文件里没有，就是 crew）。<br>· `auto_detect = false` 且没写 `fixed`：仍是 crew-dark（`fixed` 默认不变）。<br>· 写了旧 id（`"dracula"` 等）：经别名表，值逐键相同 |
| 旧版 app 读新文件 | `ui.scheme.*`：旧版认识 `[ui]` 表，报「`ui.scheme` 此版本忽略」，颜色用 crew。<br>`terminal.theme.dark/light = "ui"`：旧版算坏值，用默认 crew-dark / crew-light，界面是 crew 时颜色相同，设置页有一条坏值横幅。<br>内置配色：写的是旧 id，旧版照常认。<br>用户文件里的配色名：旧版算坏值，用默认。<br>`themes/` 目录：不读 |
| verify-crew | `data-theme-id` 的含义从「文件名」变成 §3.8 的键（内置的仍是旧 id）；默认值描述改成 `"ui"`；S3 同步改 |
| `make web-mock` | mock 要有 `get_themes`（S5） |
| 灰度 / 双写 | 不需要：这是单机配置 |

## 4. 风险

1. **在途分支冲突**：变量不改名；S1、S2、S3、S6 各自排在相关分支之后（§3.15 汇总）。在途分支合并后若再新增颜色字面量或退役变量，检查 1、2、4、6 会在它们 rebase 到 S2 / S6 之后当场失败，由后合并的一方改。
2. **监听边角**：删目录再重建、符号链接（含链接目标目录）、截断写入、Windows 锁文件，在 AT2 时已经出过问题（2026-12-08 评审），S4 必须用真实 inotify 测前三种；Windows 锁文件靠 `unreadable` 重读与页面的 `lastGood` 兜底，在 S5 的 Windows 实测里过一遍。
3. **Zed 主题的观感**：crew 把阻塞、错误、危险合成一种颜色，在 Zed 主题里显示为 `error`（多为红色）；有的主题两个键同值（§3.6）。这是「能读」而不是「一模一样」，不作为验收条件。
4. **带注释的 JSON 读不了**：会报解析错误并列出文件；Zed 官方的主题不受影响。
5. **8 MiB 一次过 IPC 的耗时没有实测**：限额照 Zed 内置主题的 100 倍定；S4 用 64 个 128 KB 文件测一次 `get_themes` 的往返时间，超过 1 s（启动超时）就把总量上限降到实测能在 1 s 内返回的值。

## 5. 已确认（用户 2026-12-09，经 Commander）

1. **现有 9 套终端配色继续内置**（Rosé Pine 三套、Dracula、Solarized 两套、Tango Dark、Atom Dark），转成 Zed JSON，放进 `web/src/theme/schemes/terminal/`（§3.8、S3）。
2. **`--i` 并入 `--faint`**：暗色下「空闲」的灰从 `#8B949E` 变成 `#80868F`，亮色不变；颜色变量最终 13 个（§3.4、S6）。

**已由用户决定、本设计不做的**：选择页（`desktop/ui/`）的配色与检查；对比度检查与警告；`theme_overrides` 逐色覆盖（被用户主题文件取代，§3.8）；外壳窗口底色跟随主题（§3.11 已知局限）。

**未决**：
- DESIGN 第 15 条的修改（§6.1）：Commander 已同意改，修改稿在 §6.1，由 Commander 落到 `docs/DESIGN.md`（DESIGN 定稿后只能由用户或 Commander 改）。
- 是否让 #327 的作者在合并前先按 §3.11 末条改 `CommitGraph`（§3.15「先后」末段）：Commander 决定，默认不改、由 S2 处理。

## 6. 评审同意后要同步改的文档

### 6.1 DESIGN 第 15 条修改稿（Commander 改）

原句（`docs/DESIGN.md:27`）：

> 外壳不含业务逻辑，不依赖库 crate `crew`，不调用 hc，也不读写 `~/.crew`（外壳读写并监听它自己配置目录里的 `app.toml`（第 35 条），只做格式转换与按键改写，不解释页面设置的含义）；

改为：

> 外壳不含业务逻辑，不依赖库 crate `crew`，不调用 hc，也不读写 `~/.crew`（外壳读写并监听它自己配置目录里的 `app.toml`（第 35 条），只做格式转换与按键改写，不解释页面设置的含义；同目录 `themes/` 下的主题文件（及链接文件指向的文件）外壳只读并监听，按文件名、大小、个数筛选后把原文字节交给页面，不解析、不校验主题内容，ADR 0009）；

边界写明三点：只读（外壳从不写 `themes/` 里的文件，只在启动时建这个目录）；只筛文件不看内容（扩展名、大小、个数、UTF-8，见 §3.9）；解析、分类、选择全在页面。验证：`git grep -n serde_json desktop/src/themedir.rs` 无输出（§3.16）。

### 6.2 其他

- **`docs/PLAN.md`**：
  - 新小节 **§4.38**「界面主题」（§4.37 已被 HI 占用，`docs/PLAN.md:2314`）。写验收测试名时用短名（`arch_tests::plan_test_names_exist_in_code` 会检查 PLAN 里写全的名字）。
  - §4.36.2 的字段表：加 `ui.scheme.*`，改 `terminal.theme.dark/light` 的默认值与三个名字键的校验。
  - §4.36.8：`KNOWN_TABLES` 加 `ui.scheme`。
  - §4.31.1 的 IPC 表：加 `get_themes`、`themes-changed`。
  - §4.26 依赖方向表：加 `theme/`。
  - 第 12 条「终端设置」（`docs/PLAN.md:1005`）：预装主题的目录与格式改成 Zed JSON、默认 `"ui"`；删掉「不做逐色覆盖和用户自定义主题文件（cookie 约 4 KB 上限）」这句，改成指向 §4.38。
- **`docs/DESIGN.md` 第 15 条**：见 §6.1。
- **`AGENTS.md`** 的 `web/` 那一行：加一句「颜色只用 `theme/tokens.ts` 的 13 个变量，JS 取色走 `resolve()` 结果，由 `arch.test.ts` 检查；主题文件在 `web/src/theme/schemes/` 和 app 配置目录的 `themes/`」。删掉 `app.css:8` 注释里的口头约定。
- **`web/src/term/themes/README.md`**：挪到 `web/src/theme/schemes/terminal/README.md`，并记下转换方式（S3）。
- **verify-crew**：`.claude/skills/verify-crew/SKILL.md:159`、`references/features/terminal.md:22,59-60`（S3）；S5 加「外观」一节的验证步骤。
- **`web/dev/mock/install.ts`**：`get_themes` 的内存版（S5）。

## 7. 证据

- **Zed**：`/tmp/zed-ro`（commit c6e642c）。读了 `crates/theme`、`theme_settings`、`settings_content/src/theme.rs`、`ui/src/styles/color.rs`、`zed/src/main.rs:2348-2431`、`assets/themes`、`docs/src/themes.md`、`docs/src/extensions/themes.md`、`clippy.toml`。
- **VS Code / Obsidian / Radix**：用 WebFetch 读了 §2 列出的官方文档（2026-12-09）。
- **crew（main 21a9d7c）**：
  - 用 node 脚本按选择器统计 `app.css` 里每个颜色变量的使用位置（§3.3 的「哪些地方用」就来自这里）。
  - 按行统计主题块外的十六进制（13 处真实使用，3 处在注释里）与 `rgb()` / `rgba()`（7 处）。
  - 读了 11 个终端配色文件的键，以及其中 5 个的 `terminalCursor` 取值。
  - 读了 `desktop/src/appwatch.rs`（`Targets::of`）、`desktop/src/reveal.rs`、`web/bundle.test.ts`、`web/src/{main.tsx, shell/theme.ts, shell/Boot.tsx, prefs/appToml.ts, term/themes.ts, term/settings.ts, widgets/uiPrefs.ts, editor/markdown.ts, arch.test.ts:51-66}`、PLAN §4.36、DESIGN 第 15 条。
  - `grep getComputedStyle|getPropertyValue web/src`：无输出。
  - 第三方样式：`node_modules/@xterm/xterm/css/xterm.css:79-83`、`@xyflow/react/dist/base.css` 的 `--xy-*-default`、`web/src` 里 `@codemirror/*` 的 import 与扩展。
- **在途分支（返工时重测，2026-12-09）**：对 `changes-demo`、`flow-demo`、`obsidian-tabs`、`tooltip` 四个 worktree 跑 `git status`、`git diff -- web/src/app.css`，并 grep `rgb(`、`var(--i)`、`var(--flow-*)`、`getPropertyValue`、颜色十六进制；结果见 §3.1 表。
- 没有改 `src/`、`web/`、`desktop/`；没有 commit，也没有 push。
- **S1 的截图比较工具（2026-12-10，senior-fe-theme-s1）**：`~/.crew/reports/theme-s1/tools/`。`shot.mjs <输出目录> <dev 服务器地址>` 在 `make web-mock` 起的 dev 服务器上截 14 张图，并导出全部元素的计算样式（`PRODCSS=<dist/app.css>` 把 dev 的 CSS 模块换成正式构建的那份）；`diff.py <改前> <改后>` 比像素与计算样式；`skeleton.mjs` 测骨架屏期间切系统明暗；`switching.mjs` 记录 `data-theme-switching` 的帧序。改前的页面用 `git archive <main 提交> web package.json tsconfig.json` 解到临时目录、软链 `node_modules` 另起一个 dev 服务器。S2、S6 照这个做。

## 8. 评审逐条对照（senior-fe，2026-12-09）

| 评审 | 处理 | 落在 |
|---|---|---|
| P1-1 主题名被静态白名单判成坏值 | 收：名字键只校验字符串、原样保存；解析与别名挪到 `resolve.ts`；删 `isThemeId` | §3.8「校验」、§3.16 |
| P1-2 `auto_detect` 没覆盖 | 收，选 (a)：四个键都保留，只改 `dark` / `light` 默认为 `"ui"`，`fixed` 默认不变且不接受 `"ui"`；设置页保留开关 + 三个下拉框 | §3.8 字段表、§3.10、§3.17 |
| P1-3 Windows 读不到文件时退回默认主题 | 收，并放宽：文件还在 `files` 里就用 `lastGood`（含 `over_limit`，理由见 §3.10）；外壳 `unreadable` 重读一次 | §3.9、§3.10、§3.14 |
| P1-4 在途分支的色值与 `--i` 用法 | 收：§3.1 按实测改正（#327、#296、#411、#414）；映射表与计数更新；先后写进 §3.15 | §3.1、§3.4、§3.7、§3.15 |
| P1-5 canvas 取色不随主题刷新 | 收：JS 取色走 `resolve()` 结果；#327 `CommitGraph` 改收 props；检查 6 | §3.11 末条、§3.12、S2 |
| P1-6 骨架屏期间不跟随系统明暗 | 收：模块级 `watchTheme` 独占 `apply` 与 `set_ui_theme`；注册表放 `shell/theme.ts` 的外部 store；`useTheme` 只读 | §3.10、§3.11、§3.13 |
| P1-7 DESIGN 第 15 条 | 收：修改稿 §6.1，外壳仍不解析主题内容 | §6.1、§5 未决 |
| P2-1 TS 检查误报 | 收：`code()` + 两条正则，不查 `color(`/`lab(`/`lch(`/具名色 | §3.12 检查 2 |
| P2-2 TSX 设置的变量 | 收：检查 3 加第三类 | §3.12 检查 3 |
| P2-3 `--shadow` 缺省值是字面量 | 收：写进 `crew.json`，检查 5 改 13 个键 | §3.3、§3.5、§3.12 检查 5 |
| P2-4 第三方样式的颜色 | 收：写明边界与已覆盖项；本版加 `composition-view` 覆盖；CodeMirror 实测已全覆盖、xyflow 未覆盖项画不出来 | §3.1、§3.12「范围」 |
| P2-5 链接目标改动不触发 | 收：监听链接目标所在目录（复用 `Targets` 多目录） | §3.9、§3.14 |
| P2-6 `getThemes` 无超时 | 收：1 s | §3.10、§3.14 |
| P2-7 过渡元素拖尾 | 收：`data-theme-switching`，隔两帧去掉（只隔一帧不够，理由见 §3.11） | §3.11 |
| P2-8 `colorScheme`、`null`、`KNOWN_TABLES` | 全收；`set_ui_theme` 也取 `appearance` | §3.6、§3.8、§3.11 |
| P2-9 同步项与工作量 | 收：PLAN §4.38、verify-crew、mock；重估 9 人日 | §3.15、§6.2 |
| 观感提示（One Dark 同值） | 记进 §3.6，不作验收 | §3.6 |
| 测试方案补充 | 全收 | §3.16 |
