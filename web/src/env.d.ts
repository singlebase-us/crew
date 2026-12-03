// 构建期常量（web/vite.config.ts 的 `define`）：`vite dev` 里为 `true`，正式构建为 `false`。
// 只用来裁掉开发专用的代码（mock 模式，`api/ipc.ts`）；node 的单测里没有定义。
declare const __CREW_DEV__: boolean;
