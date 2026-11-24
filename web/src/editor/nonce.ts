// serve 每次响应首页时生成的 style nonce（PLAN §4.9）。
//
// 服务端把它写进 CSP 的 `style-src 'nonce-…'` 和 `<meta name="crew-style-nonce">`；页面里的
// CodeMirror 把它交给 `EditorView.cspNonce`，CM 插 <style> 时才不会被 CSP 拦下。
// 注意：这里只能读，不能在页面里生成新的 nonce —— CSP 只认服务端那一个。

export function styleNonce(): string {
  const meta = document.querySelector<HTMLMetaElement>('meta[name="crew-style-nonce"]');
  return meta?.content ?? "";
}
