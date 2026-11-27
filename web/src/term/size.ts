// 终端尺寸帧的解析（PLAN §4.23 M1）。单独一个纯函数模块：`web-test` 用 node 跑，不碰 DOM。

export interface Size {
  cols: number;
  rows: number;
}

/** 服务端第一帧：`{"cols":80,"rows":24}`。 */
export function parseSize(text: string): Size | null {
  try {
    const value: unknown = JSON.parse(text);
    if (typeof value === "object" && value !== null) {
      const { cols, rows } = value as Partial<Size>;
      if (typeof cols === "number" && typeof rows === "number" && cols > 0 && rows > 0) {
        return { cols, rows };
      }
    }
  } catch {
    // 不是 JSON 的文本帧没有用途（文本帧只用来报尺寸），丢掉。
  }
  return null;
}

