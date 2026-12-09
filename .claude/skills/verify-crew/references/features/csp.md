# CSP 与交互原语

页面的 CSP 来自 `desktop/tauri.conf.json`：`default-src 'self'`、`script-src 'self'`、`style-src 'self'`、`connect-src ipc: http://ipc.localhost`，不放宽、不用 `unsafe-inline`；`web start` 起的替身页面取同一份 CSP，只给 `style-src` 加一个每次随机的 nonce（和 Tauri 注入 `__TAURI_STYLE_NONCE__` 的做法一致）。所以在这张页面上既然能跑，在 crew app 里也能跑。这条检查盯的是**交互原语**会不会偷偷注入 `<style>` 或给元素写 `style` 属性：`@radix-ui/react-select` / `dialog` / `popover` 会拉 `react-remove-scroll` 注入 `<style>`；`dropdown-menu` 也经 `@radix-ui/react-menu` 依赖 `react-remove-scroll`，但只在你把它当**模态**用时才注入（`modal={false}` 走 `MenuRootContentNonModal`，`disableOutsideScroll: false`，不挂 `RemoveScroll`），所以规则是「下拉菜单只许 `modal={false}`」（PLAN §4.14）；`tooltip` / `switch` / `tabs` 不依赖它。这是当初只引这四个包的理由（用户 2026-12-07 批准，报告 `~/.crew/reports/ui-lib-research.md` §五.2；dropdown-menu 那一条是 2026-12-07 评审 I1 更正的事实）。

## Sub-features

- `csp-clean` 页面加载与四类交互（tooltip、标签页、开关、右键菜单）之后，`securitypolicyviolation` 计数为 `0`。
- `csp-tooltip` 悬停带提示的图标按钮（`#settings`、`#aside-toggle`、面板标题栏按钮）弹出 `.tooltip` 不产生违规；页面上没有原生 `title` 提示（`document.querySelectorAll("[title]").length` 为 `0`；提示只经统一组件，PLAN §4.14「悬停提示」）。
- `csp-tabs` 员工页的标签页由 Radix Tabs 提供，切标签不产生违规。
- `csp-switch` 设置页「终端」一节的两个开关由 Radix Switch 提供，切开关不产生违规。
- `csp-menu` 右键菜单是我们自己的 DOM（`widgets/ContextMenu.tsx`），仍要确认它不违规。
- `csp-dropdown` **下拉菜单（Radix DropdownMenu）一旦在页面上落地就必须跑**：打开一个 `modal={false}` 的菜单不产生违规；换成模态的（去掉 `modal={false}`）必须能抓到违规，抓不到说明这条检查失效了。2026-12-07 页面上还没有任何 DropdownMenu（右键菜单是自己的 DOM，其余下拉是原生 `<select>`），这一步暂时没有驱动对象。

## How to get to it (user POV)

- 网页：左栏底部图标行的提示（悬停 `#settings`）；员工页的标签页；设置页「终端」一节的「Blink」「Follow the interface light / dark」开关；左栏行 / 标签的右键菜单。

## Driving it with crew-verify

Preconditions:

- `crew-verify doctor` 全绿；`crew-verify web start` 已跑（替身页面自带 CSP）。
- 先 `crew-verify web open --url '#staff/alice'`，**再**装监听：`web open` 是整页导航，先装的补丁会随导航丢掉。

- **装计数。** `crew-verify web eval --js "(() => { window.__csp = []; document.addEventListener('securitypolicyviolation', (e) => window.__csp.push(e.violatedDirective + ' ' + e.blockedURI)); return 0; })()"` → `0`。
- **tooltip。** `crew-verify web hover --selector '#settings'`、`crew-verify web wait --selector '.tooltip'`、`crew-verify web text --selector '.tooltip'` → 是设置按钮那句说明；`crew-verify web eval --js "document.querySelector('.tooltip').dataset.state"` → `"delayed-open"`；`crew-verify web eval --js "document.querySelectorAll('[title]').length"` → `0`（左栏、终端标签页、协作图、设置页、员工页各看一次；协作图的缩放按钮是自绘的，也没有 `title`）。
- **标签页。** `crew-verify web click --role tab --name '记忆'`、`crew-verify web click --role tab --name '档案'`（面板常驻，切回来内容还在）；`crew-verify web eval --js "document.querySelector('[role=tab][data-state=active]').innerText"` → `"档案"`（属性选择器不带引号也能写，别在 `--js` 里套转义的引号，`\"` 到浏览器会变成 `\tab\`）。
- **开关。** `crew-verify web click --selector '#settings'`、`crew-verify web click --selector '#term-theme-auto'`；`crew-verify web eval --js "document.querySelector('#term-theme-auto').dataset.state"` → `"checked"`，再点一次 → `"unchecked"`。
- **右键菜单。** `crew-verify web rightclick --selector '#staff .row[data-name="alice"]'`、`crew-verify web wait --selector '#ctx-menu'`。
- **下拉菜单。** 目前没有驱动对象（见上）。第一个 `DropdownMenu` 落地时补：点开它、`crew-verify web wait --selector '[role="menu"]'`、上下键走一遍、Esc 关，再看下面的结论。
- **结论。** `crew-verify web eval --js "window.__csp"` → `[]`；`crew-verify web console` → `[]`（只允许 Chromium 自动请求 `/favicon.ico` 的 404，它不是 CSP 消息）。

## Gotchas

- `web open` 整页导航会丢掉之前用 `eval` 装的监听（`window.fetch`、`window.confirm`、这个 CSP 计数都一样）：顺序固定为 open → 装 → 驱动。
- `@radix-ui/react-dropdown-menu` 已经装了依赖，但 2026-12-07 之前页面上还没有「点出来的下拉菜单」（右键菜单是我们自己的 `ContextMenu.tsx`，其余下拉是原生 `<select>`）。**第一个 DropdownMenu 落地时这条检查必须补上「打开下拉菜单」那一步**（`csp-dropdown`），并且根节点必须是 `modal={false}`：模态的那条路会经 `react-menu` → `react-remove-scroll` → `react-style-singleton` 注入 `<style>`，严格 CSP 下 `style-src-elem` 违规。`web/src/arch.test.ts` 的「every DropdownMenu root in web/src is non-modal」盯着这件事。
- 违规的样子：`securitypolicyviolation` 的 `violatedDirective` 多为 `style-src-elem`（注入 `<style>`）或 `style-src-attr`（`setAttribute("style", …)`），同时 `web console` 里会出现含 `Content Security Policy` 的报错；只改 `el.style` 的属性（CSSOM）不算违规。
- `crew serve` 自己的 HTTP 应答带 `default-src 'none'`，那是接口不是页面，别拿它当页面的 CSP。
