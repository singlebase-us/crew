// 只靠 `title=` 的图标按钮在 Windows 上要等一秒才出来、样式也跟不了主题，所以换成 Radix 的
// Tooltip（PLAN §4.14「组件非必要不新建」：交互原语用已引入的 Radix，不自己写 hover 计时和定位）。
//
// 用法：外面套一层 `<TooltipProvider>`（`App.tsx` 根部，让所有提示共享同一套延迟），按钮写成
//
//   <Hint label={t("Hide the sidebar")}><button className="icon-btn" aria-label={…}>…</button></Hint>
//
// `label` 是**已经翻译好**的字符串（调用方写 `t(...)`，带参数的也在这里展开），`Hint` 不再过一遍 `t()`。
//
// 加了 `Hint` 的按钮要删掉 `title=`，否则浏览器原生提示和它同时出现；`aria-label` 留着（读屏、
// verify-crew 的 `--name` 都靠它）。
//
// 气泡的样式在 `web/src/app.css` 的 `.tooltip`（`[data-state]` 挂动画），不写内联 style：严格 CSP
// 下 `style` 属性会被拦，Radix 自己只用 React 的 style prop（走 CSSOM，§4.16 FL3 实测 0 违规）。

import * as Tooltip from "@radix-ui/react-tooltip";
import { type ReactNode } from "react";

/** 所有提示共用的延迟：慢一点，免得扫过一排图标时一路冒气泡。 */
export function TooltipProvider({ children }: { children: ReactNode }) {
  return (
    <Tooltip.Provider delayDuration={400} skipDelayDuration={300}>
      {children}
    </Tooltip.Provider>
  );
}

export interface HintProps {
  /** 已经翻译好的提示文字（调用方 `t(...)`）。 */
  label: string;
  children: ReactNode;
}

export function Hint({ label, children }: HintProps) {
  return (
    <Tooltip.Root>
      <Tooltip.Trigger asChild>{children}</Tooltip.Trigger>
      <Tooltip.Portal>
        <Tooltip.Content className="tooltip" sideOffset={6}>
          {label}
        </Tooltip.Content>
      </Tooltip.Portal>
    </Tooltip.Root>
  );
}
