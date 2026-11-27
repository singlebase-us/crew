> PLAN §4.14 在 2026-11-27 瘦身前的原文（基于 `0d7c74e`），原样保留作历史记录：不再维护，里面的路径、测试名、行号可能已经过时。现行契约见 `docs/PLAN.md` §4.14。

### 4.14 前端重写：构建、骨架与第 1 阶段分工

背景（用户 2026-11-24 拍板）：网页（`web/`）和桌面选择页（`desktop/ui/`）改用 React + TypeScript + Vite，pnpm 管理；不用组件库，自己写组件，沿用原 `web/app.css` 的暗色高密度风格与配色变量。原因是后面要加 agent 协作图等复杂视图，手写 DOM 维护不动了。这是对 AGENTS.md 旧规则「无 npm、无打包器、无 CDN」的反转；依赖理由与构建规则见 §2。

#### 结构

```
package.json               pnpm 项目（root，private，`packageManager` 锁 pnpm 版本）
pnpm-lock.yaml             入库（单一 package.json，不做 monorepo：两个入口只是两份 vite 配置）
tsconfig.json              strict + noEmit，覆盖 web/src 与 desktop/ui/src
web/
  index.html               Vite 入口：`<div id="root">` + module 脚本；`<meta name="crew-style-nonce">` 占位保留
  vite.config.ts           root=web，outDir=dist，固定文件名，dev 代理 `/api`
  src/
    main.tsx               挂载 React、加载 app.css
    app.css                沿用原 web/app.css 的变量与类名
    api/                   client.ts（fetch、token、错误与 hint 解析）、types.ts（全部 /api/* 响应类型）、endpoints.ts
    shell/                 顶栏、左栏（在岗实例树 + 员工列表）、主区域、主题、toast、对话框、确认框、lint 徽章
    pages/                 每个页面一个文件（含占位）
    editor/                CodeMirror 封装 + nonce
  LICENSES.txt             打进产物的每个 npm 包的许可证原文（入库，make web 生成）
  dist/                    产物（不入库，`include_str!`）
desktop/ui/                同一个 pnpm 项目的第二入口
  index.html  vite.config.ts（base `./`，outDir dist）  src/main.ts  src/app.css
```

`package.json` 的脚本：`build` = 两个入口都构建（先 `web` 再 `desktop/ui`）；`build:web` / `build:desktop` 分别构建；`dev`（5173）/ `dev:desktop`（1420）；`typecheck` = `tsc --noEmit`。Makefile 的 `web`（= `pnpm install --frozen-lockfile && pnpm build`）与 `web-check`（= `pnpm exec tsc --noEmit`）把它们接进来。

#### 约定（三个前端并行时必须一致）

- 路由用 hash（`#staff/<name>`、`#skills`），不引路由库；状态用 `useState` / `useEffect` 加几个小 hook，不引 Redux / zustand / React Query。
- 样式只写在 `web/src/app.css`：不引组件库、不引 CSS-in-JS；新颜色先进 `:root` 变量，新类名的前缀跟现有约定（`.row`、`.btn`、`.doc-*` 等）。React 的 `style={{…}}` 走 CSSOM，CSP 不拦（实测：`style` 属性被拦、`style.setProperty` 生效），但只允许传 CSS 变量这种算出来的值（如实例树的 `--depth`），其余一律写进类里。第三方库内部写的 `style`（例如 React Flow 给节点定位）同样走 CSSOM，不算违反这条；首页的 nonce CSP 下要实测 0 违规（§4.16 FL3）。
- 类型集中在 `web/src/api/types.ts`，页面里不写 `any`；`/api/*` 字段变化先改 `types.ts` 并让 `tsc` 报错，而不是在页面里加可选链遮掉。
- 不用 `innerHTML`（一律 React 子节点 / `textContent`）；不写内联脚本、不引 CDN、不用动态 `import()`（会把产物拆成第二个 chunk，固定文件名就没了）。
- **稳定句柄不能换**：`#staff .row[data-name]`、`#search`、`#hire`、`#skills`、`#lint-badge`、`main .lint-warn`、`dialog[open]`（`.lbl` 字段名不变）、`main .mem-add input[placeholder^="一句话"]`、`.cm-content`、`#save-btn`、`#toast-msg`、`#instances`。verify-crew 与后续的自动化都靠它们（表在 `.claude/skills/verify-crew/SKILL.md`）。

#### 开发时连正在运行的 `crew serve`

`pnpm dev` 起 Vite（5173），`server.proxy` 把 `/api` 转到 `http://127.0.0.1:7878`（`CREW_SERVE` 可覆盖）。token：先开一次 `crew serve` 打印的地址，让浏览器拿下 `crew_token_<port>` cookie（cookie 不区分端口，代理会把它带过去）；`X-Crew-Token` 也可以从 `CREW_TOKEN` 环境变量注入代理。写请求要过 guard 的 Origin 校验，所以代理在转发时把 `Origin` 改写成目标 origin（只限 dev server，生产产物同源、不需要）。这条路径不碰仓库里的任何文件，也不需要改 serve 的安全校验。

#### 第 1 阶段分工（三人不重叠）

| 人 | 范围 | 文件（只能动这些） |
|---|---|---|
| A | 员工详情的档案 / 记忆 / 日志标签：实时预览编辑器（§4.9 全部规则）、保存与 409 冲突流程、记忆增改退、日志与撤销 | `web/src/pages/ProfileTab.tsx`（新，从 `StaffPage.tsx` 里把只读视图换成编辑器）、`MemoryTab.tsx`、`LogTab.tsx`、`web/src/editor/*` |
| B | 招聘、编辑 profile、归档、交接编辑器、lint 弹层与警告条 | `web/src/pages/HireDialog.tsx`、`ProfileEditDialog.tsx`、`ArchiveDialog.tsx`、`HandoffTab.tsx`、`LintDialog.tsx`、`web/src/shell/LintWarn.tsx` |
| C | 桌面选择页（全部重写成 React，含运行位置、高级配置、错误与进度态） | `desktop/ui/**` |

**共享文件**（同一时间只一人改，别人提需求、不直接改）：

- `web/src/api/*`：阶段 0 由 fe-dev 定下全部类型与函数；之后要加/改接口，先在 PLAN 这里记一笔，由 Commander 指派一人改，其余人 rebase。
- `web/src/shell/*`、`web/src/app.css`、`web/src/editor/nonce.ts`、`web/index.html`、两个 `vite.config.ts`、`package.json`/`pnpm-lock.yaml`/`tsconfig.json`：由 fe-dev（A）维护。样式只许追加，不许重命名已有类名和变量（别的页面在引用）。新增依赖要先在 §2 写理由、Commander 同意后由一人改 lockfile。
- 页面内部要复用别的页面的组件：提到 `web/src/widgets/`（只追加新文件），不要去改对方的文件。
- `web/src/pages/StaffPage.tsx`（详情页骨架：头部、meta、标签切换）由 fe-dev（A）维护，因为三个标签都在它下面；B 的交接标签只改 `HandoffTab.tsx`，需要动 `StaffPage.tsx` 时先提需求。

占位策略：阶段 0 里除「员工列表 → 档案标签（只读）」外的页面都是占位组件（各自一个文件，带页面标题与「第 1 阶段实现」提示），`web/src/api/` 已把对应接口与类型备齐，第 1 阶段只需接上。
