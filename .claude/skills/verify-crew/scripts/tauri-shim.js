// 测试替身：在 Playwright 的页面里假扮 crew app 的外壳（PLAN §4.31.1 的 `window.__TAURI__`）。
//
// 这不是浏览器支持：产品页面只在 crew app 里跑，没有任何为它留的开关。verify-crew 用它把同一份
// app.js 放进 Chromium 里驱动，命令经 `exposeFunction` 交给 web.mjs（Node），由 Node 去请求本 run 的
// `crew serve` HTTP 调试口。真 app 的界面验证以 Windows 真机 + CDP 为准。
//
// 由 web.mjs 用 `addInitScript` 注入，在页面任何脚本之前运行；只用 web.mjs 暴露的两个函数：
//   window.__crewVerifyCall(command, argsJson) → Promise<结果 JSON 文本>
//   window.__crewVerifyDeliver = (channelId, kind, payload) 由 Node 回调，往 Channel 里送消息
//   window.__crewVerifyEmit = (event, payload) 由 Node 回调，发窗口事件（`serve-event`，PLAN §4.35.6）
(() => {
  const channels = new Map();
  let nextChannel = 1;

  class Channel {
    constructor() {
      this.id = nextChannel++;
      this.onmessage = () => {};
      channels.set(this.id, this);
    }
    toJSON() {
      return { __channel: this.id };
    }
  }

  function bytesFromBase64(text) {
    const raw = atob(text);
    const out = new Uint8Array(raw.length);
    for (let i = 0; i < raw.length; i++) out[i] = raw.charCodeAt(i);
    return out.buffer;
  }

  // Node 往页面送消息：data 是 base64 的终端字节（交给页面时是 ArrayBuffer，同真 app），event 是对象。
  window.__crewVerifyDeliver = (id, kind, payload) => {
    const ch = channels.get(id);
    if (ch === undefined) return;
    ch.onmessage(kind === "data" ? bytesFromBase64(payload) : payload);
  };

  async function invoke(command, args) {
    const text = await window.__crewVerifyCall(command, JSON.stringify(args ?? {}));
    const reply = JSON.parse(text);
    if (reply.error !== undefined) throw reply.error;
    return reply.ok;
  }

  const listeners = new Map();
  // Node 往页面发窗口事件：`serve-event` 的 payload 是 serve 推来的原文（同真外壳，不解析），其余为 null。
  window.__crewVerifyEmit = (event, payload = null) => {
    for (const handler of listeners.get(event) ?? []) handler({ event, payload });
  };

  Object.defineProperty(window, "__TAURI__", {
    value: Object.freeze({
      core: Object.freeze({ invoke, Channel }),
      event: Object.freeze({
        listen: async (event, handler) => {
          if (!listeners.has(event)) listeners.set(event, new Set());
          listeners.get(event).add(handler);
          return () => listeners.get(event)?.delete(handler);
        },
      }),
    }),
  });
})();
