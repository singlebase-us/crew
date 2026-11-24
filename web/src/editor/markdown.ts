// CodeMirror 6 的 Markdown 编辑器（PLAN §4.9）。
//
// CSP 是 `default-src 'self'; style-src 'self' 'nonce-…'`：CM 会插一个 <style>，必须带上 serve
// 每次响应生成的 nonce，否则样式被拦。nonce 从 `<meta name="crew-style-nonce">` 读（`nonce.ts`），
// 不放宽 CSP。

import { EditorState, type Extension } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { markdownLanguage } from "@codemirror/lang-markdown";
import { HighlightStyle, LanguageSupport, syntaxHighlighting } from "@codemirror/language";
import { keymap } from "@codemirror/view";
import { tags as t } from "@lezer/highlight";
import { styleNonce } from "./nonce";

/** 颜色/字号都在 app.css 里（`.md-*`），这里只把语法节点映射到类名。 */
const markdownHighlight = HighlightStyle.define([
  { tag: t.heading, class: "md-heading" },
  { tag: t.strong, class: "md-strong" },
  { tag: t.emphasis, class: "md-em" },
  { tag: t.strikethrough, class: "md-strike" },
  { tag: t.link, class: "md-link" },
  { tag: t.url, class: "md-url" },
  { tag: t.monospace, class: "md-code" },
  { tag: t.processingInstruction, class: "md-mark" },
  { tag: t.quote, class: "md-quote" },
  { tag: t.labelName, class: "md-label" },
  { tag: t.contentSeparator, class: "md-mark" },
  { tag: t.comment, class: "md-comment" },
]);

export interface EditorOptions {
  doc: string;
  /** 只读：阶段 0 的档案标签就是这样显示的（此时 `#save-btn` 不出现）。 */
  readOnly?: boolean;
  ariaLabel: string;
  onChange?: (text: string) => void;
}

/** 建一个挂好的编辑器；调用方负责 `view.destroy()`。 */
export function createEditor(parent: HTMLElement, options: EditorOptions): EditorView {
  const readOnly = options.readOnly === true;
  const extensions: Extension[] = [
    EditorView.cspNonce.of(styleNonce()),
    // CM 默认把 \r\n 统一成 \n；按原文的换行符读写才能逐字节保真。
    EditorState.lineSeparator.of(lineSeparatorOf(options.doc)),
    EditorView.clipboardInputFilter.of((text, state) => text.replace(/\r\n|\r|\n/g, state.lineBreak)),
    history(),
    EditorView.lineWrapping,
    // 不用 `markdown()`：它默认挂 lang-html / lang-css / lang-javascript 做代码块高亮，
    // 多约 150 KB（PLAN §2）。阶段 0 只需要 Markdown 本身。
    new LanguageSupport(markdownLanguage),
    syntaxHighlighting(markdownHighlight),
    EditorView.contentAttributes.of({ "aria-label": options.ariaLabel, spellcheck: "false" }),
    EditorState.readOnly.of(readOnly),
    EditorView.editable.of(!readOnly),
    EditorView.updateListener.of((update) => {
      if (update.docChanged) options.onChange?.(update.state.sliceDoc());
    }),
  ];
  // 只读时不接管 Tab（否则焦点被编辑器吃掉，键盘导航走不出去）。
  if (!readOnly) extensions.push(keymap.of([...defaultKeymap, ...historyKeymap, indentWithTab]));
  return new EditorView({
    state: EditorState.create({ doc: options.doc, extensions }),
    parent,
  });
}

/** 全文都是 CRLF 时按 CRLF 读写，否则按 LF（PLAN §4.9）。 */
export function lineSeparatorOf(text: string): "\r\n" | "\n" {
  return text.includes("\r\n") && !/(^|[^\r])\n/.test(text) ? "\r\n" : "\n";
}
