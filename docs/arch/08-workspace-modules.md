# 工作区：前端模块与依赖方向

DESIGN 第 28 条，PLAN §4.26「前端模块边界」。箭头 = 可以 import。工作区只认注册表里的接口，不认具体页面；终端的 xterm 与 WS 归会话服务，面板只持有句柄；全局按键只在 `keys/` 分发。

```mermaid
flowchart TD
    APP["App.tsx<br/>组装"] --> VIEW["workspace/view<br/>标签栏 · 分屏 · 标题栏"]
    APP --> PANES["panes/<br/>把页面注册成 PaneKind"]
    APP --> KEYS["keys/<br/>唯一的按键捕获 → 命令"]
    VIEW --> REG["workspace/registry.ts<br/>PaneKind 接口"]
    VIEW --> MODEL["workspace/model<br/>纯数据 + 纯函数"]
    REG --> MODEL
    PANES --> REG
    PANES --> PAGES["pages/ · flow/<br/>员工页 · 设置 · 协作图"]
    PANES --> SESS["term/session<br/>xterm · WS · 停放 · history"]
    SESS --> API["api/<br/>/ws · /screen · /terminals"]
```

约束：`workspace/model` 不 import 任何东西；`workspace/view` 不 import `panes/`、`pages/`、`term/`、`api/`；`term/` 不 import `workspace/`、`panes/`、`pages/`；`keys/` 以外不挂 `keydown` / `wheel`，`term/session/` 以外不 `new WebSocket` / `new Terminal`。

验证：`web/src/arch.test.ts`（`make web-test`），规则表与例外表见 PLAN §4.26。
