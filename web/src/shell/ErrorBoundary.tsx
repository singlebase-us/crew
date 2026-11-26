// 顶层错误边界：渲染期抛异常时 React 会把整棵树卸掉（白屏），至少留一句能看懂的话。
//
// 用 class 组件是因为 React 的错误边界目前只有这一种写法。提示里给出「刷新」与「去掉地址里的
// # 部分」两条出路，因为最常见的触发点是手写/外链带来的坏 hash。

import { Component, type ErrorInfo, type ReactNode } from "react";
import { SOURCE_LANG, isLang, type Lang } from "../i18n/core";
import { translate } from "../i18n/messages";

interface ErrorBoundaryProps {
  children: ReactNode;
}

interface ErrorBoundaryState {
  message: string | null;
}

export class ErrorBoundary extends Component<ErrorBoundaryProps, ErrorBoundaryState> {
  override state: ErrorBoundaryState = { message: null };

  static getDerivedStateFromError(error: unknown): ErrorBoundaryState {
    return { message: error instanceof Error ? error.message : String(error) };
  }

  override componentDidCatch(error: unknown, info: ErrorInfo): void {
    // 控制台是 verify-crew 的断言面，这里必须把原始异常留在那里，不要吞掉。
    console.error("render error", error, info.componentStack);
  }

  override render(): ReactNode {
    if (this.state.message === null) return this.props.children;
    // class 组件拿不到 hook，语言取自 `applyLang` 写在 `<html lang>` 上的那个值。
    const lang: Lang = isLang(document.documentElement.lang) ? document.documentElement.lang : SOURCE_LANG;
    return (
      <div className="body">
        <p className="finding err">{translate(lang, "Page error: {message}", { message: this.state.message })}</p>
        <p className="muted">
          {translate(lang, "Hint: ")}
          {translate(lang, "reload the page and try again; if it fails every time, open the address again without the part after #")}
        </p>
      </div>
    );
  }
}
