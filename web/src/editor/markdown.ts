// CodeMirror 6 的 Markdown 实时预览编辑器（PLAN §4.9）。
//
// CSP 是 `default-src 'self'; style-src 'self' 'nonce-…'`：CM 会插一个 <style>，必须带上 serve
// 每次响应生成的 nonce，否则样式被拦。nonce 从 `<meta name="crew-style-nonce">` 读（`nonce.ts`），
// 不放宽 CSP。
//
// 装饰/部件在 `livepreview.ts`（同样是 `web/src/editor/`），这里只负责装配状态、键位与
// 字节保真。档案与交接共用这一个编辑器，页面通过 `DocPane` 使用它。

import { EditorSelection, EditorState, Prec, type Extension } from "@codemirror/state";
import { EditorView, drawSelection, highlightSpecialChars, keymap, placeholder } from "@codemirror/view";
import { defaultKeymap, history, historyKeymap, indentLess, indentMore, indentWithTab } from "@codemirror/commands";
import { HighlightStyle, Language, LanguageSupport, indentUnit, syntaxHighlighting } from "@codemirror/language";
import { deleteMarkupBackward, insertNewlineContinueMarkup, markdownLanguage } from "@codemirror/lang-markdown";
import type { KeyBinding } from "@codemirror/view";
import { tags as t } from "@lezer/highlight";
import { styleNonce } from "./nonce";
import { FOCUSED, livePreview, markdownWithWikiLinks, setFocused } from "./livepreview";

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

/** 挂了 `[[员工名]]` 行内语法的 Markdown。不用 `markdown()`，见 `livepreview.ts`。 */
const markdownForCrew = new LanguageSupport(
  new Language(markdownLanguage.data, markdownWithWikiLinks, [], "markdown"),
);

export interface EditorOptions {
  doc: string;
  /** 只读：不接管 Tab、不显示标记，`#save-btn` 也不出现。 */
  readOnly?: boolean;
  ariaLabel: string;
  /** 文档为空时编辑区里的灰色提示（「保存后创建」这类）。 */
  placeholder?: string;
  onChange?: (text: string) => void;
  /** Ctrl/⌘+S：返回 true 表示已处理（阻止浏览器保存页面）。 */
  onSave?: () => boolean;
  /** 需要给用户看的提示（例如「只能打开 http / https 链接」）。 */
  notify?: (text: string, error?: boolean) => void;
}

/** 用 `**` / `*` 包住选区（Ctrl/⌘+B、Ctrl/⌘+I）。 */
function wrapSelection(mark: string) {
  return (view: EditorView): boolean => {
    view.dispatch(
      view.state.changeByRange((range) => ({
        changes: [
          { from: range.from, insert: mark },
          { from: range.to, insert: mark },
        ],
        range: EditorSelection.range(range.from + mark.length, range.to + mark.length),
      })),
      { userEvent: "input.format", scrollIntoView: true },
    );
    view.focus();
    return true;
  };
}

/**
 * 选区非空时直接输入字符，改由我们自己替换选区。
 *
 * 为什么不用浏览器默认行为：Blink 的原生「替换选区」命令会把选区起点的计算颜色写成
 * 内联 `style`（typing style）。选区起点落在带颜色的标记 span（`.md-mark` / `.md-label`）里时，
 * 那颜色来自 app.css，于是元素上出现 `style="color: …"`；CSP 是 `style-src 'self' 'nonce-…'`，
 * `style-src-attr` 会拦掉它并报一条违规（CSP 不放宽，所以只能绕开那条命令）。
 * 只拦 `insertText`，IME 组合与删除仍走原生路径。
 */
const replaceSelectionTyping = EditorView.domEventHandlers({
  beforeinput(event: Event, view: EditorView): boolean {
    const input = event as InputEvent;
    if (input.inputType !== "insertText" || input.isComposing) return false;
    const text = input.data;
    if (text === null) return false;
    const { state } = view;
    if (state.readOnly) return false;
    if (state.selection.ranges.every((range) => range.empty)) return false;
    input.preventDefault();
    view.dispatch(
      state.changeByRange((range) => ({
        changes: { from: range.from, to: range.to, insert: text },
        range: EditorSelection.cursor(range.from + text.length),
      })),
      { userEvent: "input.type", scrollIntoView: true },
    );
    return true;
  },
});

/** 建一个挂好的编辑器；调用方负责 `view.destroy()`。 */
export function createEditor(parent: HTMLElement, options: EditorOptions): EditorView {
  const readOnly = options.readOnly === true;
  const keys: KeyBinding[] = [
    { key: "Mod-b", run: wrapSelection("**") },
    { key: "Mod-i", run: wrapSelection("*") },
    { key: "Enter", run: insertNewlineContinueMarkup },
    { key: "Backspace", run: deleteMarkupBackward },
    { key: "Tab", run: indentMore, shift: indentLess },
    // Esc 让出焦点，回到 j / k 选员工。
    {
      key: "Escape",
      run: (view) => {
        view.contentDOM.blur();
        return true;
      },
    },
  ];
  if (options.onSave !== undefined) {
    const onSave = options.onSave;
    // 保存由页面的 `saveDoc` 做（弹 409 冲突、刷新详情），编辑器只负责拦下浏览器默认行为。
    keys.unshift({
      key: "Mod-s",
      run: () => {
        onSave();
        return true;
      },
    });
  }
  const extensions: Extension[] = [
    EditorView.cspNonce.of(styleNonce()),
    // CM 默认把 \r\n 统一成 \n；按原文的换行符读写才能逐字节保真。
    EditorState.lineSeparator.of(lineSeparatorOf(options.doc)),
    EditorView.clipboardInputFilter.of((text, state) => text.replace(/\r\n|\r|\n/g, state.lineBreak)),
    history(),
    drawSelection(),
    highlightSpecialChars(),
    EditorView.lineWrapping,
    indentUnit.of("  "),
    markdownForCrew,
    syntaxHighlighting(markdownHighlight),
    FOCUSED,
    EditorView.focusChangeEffect.of((_, focusing) => setFocused.of(focusing)),
    livePreview(options.notify === undefined ? {} : { notify: options.notify }),
    replaceSelectionTyping,
    EditorView.contentAttributes.of({ "aria-label": options.ariaLabel, spellcheck: "false" }),
    EditorState.readOnly.of(readOnly),
    EditorView.editable.of(!readOnly),
    EditorView.updateListener.of((update) => {
      if (update.docChanged) options.onChange?.(update.state.sliceDoc());
    }),
  ];
  if (options.placeholder !== undefined) extensions.push(placeholder(options.placeholder));
  // 只读时不接管键位（否则焦点被编辑器吃掉，键盘导航走不出去）。
  if (!readOnly) {
    extensions.push(Prec.high(keymap.of(keys)), keymap.of([...defaultKeymap, ...historyKeymap, indentWithTab]));
  }
  return new EditorView({
    state: EditorState.create({ doc: options.doc, extensions }),
    parent,
  });
}

/** 全文都是 CRLF 时按 CRLF 读写，否则按 LF（PLAN §4.9）。 */
export function lineSeparatorOf(text: string): "\r\n" | "\n" {
  return text.includes("\r\n") && !/(^|[^\r])\n/.test(text) ? "\r\n" : "\n";
}
