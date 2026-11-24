// 顶层错误边界：渲染期抛异常时 React 会把整棵树卸掉（白屏），至少留一句能看懂的话。
//
// 用 class 组件是因为 React 的错误边界目前只有这一种写法。提示里给出「刷新」与「去掉地址里的
// # 部分」两条出路，因为最常见的触发点是手写/外链带来的坏 hash。

import { Component, type ErrorInfo, type ReactNode } from "react";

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
    console.error("页面渲染出错", error, info.componentStack);
  }

  override render(): ReactNode {
    if (this.state.message === null) return this.props.children;
    return (
      <div className="body">
        <p className="finding err">页面出错：{this.state.message}</p>
        <p className="muted">
          提示：刷新页面重试；如果每次都出错，去掉地址里 # 之后的部分再打开。
        </p>
      </div>
    );
  }
}
