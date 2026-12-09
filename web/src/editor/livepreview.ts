// 实时预览：隐藏 Markdown 标记、按渲染样式显示（PLAN §4.9）。
//
// 规则是「光标/选区碰到的语法元素显示原始标记，其余隐藏标记」：所以装饰依赖选区与焦点，
// 每次选区变化都重建。装饰全部用 DOM API + textContent 造部件，不用 innerHTML。

import { StateEffect, StateField } from "@codemirror/state";
import type { EditorState, Extension, Range } from "@codemirror/state";
import { Decoration, EditorView, WidgetType } from "@codemirror/view";
import { ensureSyntaxTree, syntaxTree } from "@codemirror/language";
import { markdownLanguage } from "@codemirror/lang-markdown";
import { tags as t } from "@lezer/highlight";
import { MarkdownParser, type MarkdownExtension, type InlineContext } from "@lezer/markdown";
import type { SyntaxNode } from "@lezer/common";
import { SOURCE_LANG, isLang, type Msg, type Params } from "../i18n/core";
import { translate } from "../i18n/messages";

/**
 * 部件里的文案（`data-hint` 提示、aria-label）在这里取：部件在 `toDOM()` 时才造 DOM，
 * 而编辑器不因换语言重建，所以按 `<html lang>`（`applyLang` 维护）现取当前语言。
 */
function tr(key: Msg, params?: Params): string {
  const tag = document.documentElement.lang;
  return translate(isLang(tag) ? tag : SOURCE_LANG, key, params);
}

/** 员工名规则（与 serve 的 `#staff/<name>` 路由一致）：不合法的 `[[…]]` 按普通文字显示。 */
export const STAFF_NAME_RE = /^[a-z][a-z0-9_-]{0,15}$/;

/**
 * `[[员工名]]` / `[[员工名|显示文字]]` 的行内语法。
 *
 * 用 @lezer/markdown 的行内扩展而不是正则改文本：这样代码里的 `[[…]]` 不会被当成链接
 * （代码块本来就是另一个语法节点），隐藏/部件也能拿到准确的源码位置。
 */
const WikiLink: MarkdownExtension = {
  defineNodes: [
    { name: "WikiLink", style: t.link },
    { name: "WikiLinkMark", style: t.processingInstruction },
  ],
  parseInline: [
    {
      name: "WikiLink",
      before: "Link",
      parse(cx: InlineContext, next: number, pos: number): number {
        // 第一个 `[` 已经由 `next` 给出；必须是 `[[`。
        if (next !== 91 || cx.char(pos + 1) !== 91) return -1;
        for (let i = pos + 2; i < cx.end; i++) {
          const c = cx.char(i);
          // 行内不能跨行，也不能嵌套 `[`。
          if (c === 10 || c === 13 || c === 91) return -1;
          if (c === 93) {
            if (cx.char(i + 1) !== 93 || i === pos + 2) return -1;
            return cx.addElement(
              cx.elt("WikiLink", pos, i + 2, [cx.elt("WikiLinkMark", pos, pos + 2), cx.elt("WikiLinkMark", i, i + 2)]),
            );
          }
        }
        return -1;
      },
    },
  ],
};

/**
 * 挂了 `[[…]]` 的 Markdown 语言。
 *
 * 不用 lang-markdown 的 `markdown()`：它默认挂 lang-html / lang-css / lang-javascript 做代码块
 * 高亮，多约 190 KB（PLAN §2）。这里只配置解析器，产物里仍然只有一个语言。
 */
export const markdownWithWikiLinks = (markdownLanguage.parser as MarkdownParser).configure([WikiLink]);

const isHttp = (url: string): boolean => /^https?:\/\//i.test(url.replace(/[\u0000-\u0020]/g, ""));

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  attrs: Record<string, string> | null,
  text?: string,
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (attrs !== null) {
    for (const [k, v] of Object.entries(attrs)) node.setAttribute(k, v);
  }
  if (text !== undefined) node.textContent = text;
  return node;
}

/** `[[员工名]]` 渲染成的可点部件：跳 `#staff/<name>`（与页面路由同一个 hash）。 */
class WikiWidget extends WidgetType {
  constructor(
    readonly name: string,
    readonly label: string,
  ) {
    super();
  }
  override eq(other: WikiWidget): boolean {
    return other.name === this.name && other.label === this.label;
  }
  override toDOM(): HTMLElement {
    const a = el(
      "a",
      {
        class: "wikilink cm-wikilink",
        href: `#staff/${this.name}`,
        // 提示走统一组件（`widgets/Tooltip.tsx` 的 `HintHost` 认 `data-hint`），不写原生 `title`。
        "data-hint": tr("Open staff member {name}", { name: this.name }),
      },
      this.label,
    );
    // mousedown 先拦掉，否则编辑器会把光标放进部件里（部件是 replace，没有位置）。
    a.addEventListener("mousedown", (e) => e.preventDefault());
    a.addEventListener("click", (e) => {
      e.preventDefault();
      window.location.hash = `#staff/${this.name}`;
    });
    return a;
  }
}

/** 任务列表的复选框：点击直接改源码里的 `[ ]` / `[x]`，进撤销栈。 */
class CheckboxWidget extends WidgetType {
  constructor(readonly checked: boolean) {
    super();
  }
  override eq(other: CheckboxWidget): boolean {
    return other.checked === this.checked;
  }
  override toDOM(view: EditorView): HTMLElement {
    const box = el("input", {
      type: "checkbox",
      class: "cm-task",
      "aria-label": tr(this.checked ? "Done" : "Not done"),
    });
    box.checked = this.checked;
    // 只读编辑器（例如查看别人的档案）里复选框不接事件：readOnly 只拦用户输入，
    // 拦不住我们自己 dispatch 的改动；disabled 顺带拦掉键盘空格（评审 E1）。
    box.disabled = view.state.readOnly;
    box.addEventListener("mousedown", (e) => {
      e.preventDefault();
      if (view.state.readOnly) return;
      // 位置每次现取：部件会被复用，不能在构造时记住位置。
      const pos = view.posAtDOM(box);
      if (view.state.sliceDoc(pos, pos + 1) !== "[") return;
      const mark = view.state.sliceDoc(pos + 1, pos + 2);
      view.dispatch({
        changes: { from: pos + 1, to: pos + 2, insert: mark === " " ? "x" : " " },
        userEvent: "input.toggle",
      });
    });
    box.addEventListener("click", (e) => e.preventDefault());
    return box;
  }
  override ignoreEvent(): boolean {
    return true;
  }
}

/** 不接收事件的纯文本部件（列表符号 `•`、分隔线）。 */
class TextWidget extends WidgetType {
  constructor(
    readonly text: string,
    readonly cls: string,
  ) {
    super();
  }
  override eq(other: TextWidget): boolean {
    return other.text === this.text && other.cls === this.cls;
  }
  override toDOM(): HTMLElement {
    return el("span", { class: this.cls }, this.text);
  }
}

/** GFM 表格行拆单元格：去掉首尾 `|`，按未转义的 `|` 切开。 */
export function tableCells(line: string): string[] {
  let s = line.trim();
  if (s.startsWith("|")) s = s.slice(1);
  if (s.endsWith("|") && !s.endsWith("\\|")) s = s.slice(0, -1);
  const cells: string[] = [];
  let cur = "";
  for (let i = 0; i < s.length; i++) {
    if (s[i] === "\\" && s[i + 1] === "|") {
      cur += "|";
      i++;
      continue;
    }
    if (s[i] === "|") {
      cells.push(cur.trim());
      cur = "";
      continue;
    }
    cur += s[i];
  }
  cells.push(cur.trim());
  return cells;
}

/** 表格整块换成真表格；单元格内容按原文显示，不再解析行内 Markdown。 */
class TableWidget extends WidgetType {
  constructor(readonly source: string) {
    super();
  }
  override eq(other: TableWidget): boolean {
    return other.source === this.source;
  }
  override toDOM(view: EditorView): HTMLElement {
    const lines = this.source.split(/\r\n|\r|\n/);
    const align = tableCells(lines[1] ?? "").map((c) => (/^:-+:$/.test(c) ? "center" : /-:$/.test(c) ? "right" : null));
    const cell = (tag: "th" | "td", text: string, i: number) => el(tag, align[i] === null ? null : { class: `al-${align[i]}` }, text);
    const head = tableCells(lines[0] ?? "");
    const table = el("table", { class: "cm-table" });
    const thead = el("thead", null);
    const headRow = el("tr", null);
    head.forEach((c, i) => headRow.appendChild(cell("th", c, i)));
    thead.appendChild(headRow);
    const tbody = el("tbody", null);
    for (const line of lines.slice(2)) {
      if (line.trim() === "") continue;
      const row = el("tr", null);
      tableCells(line).forEach((c, i) => row.appendChild(cell("td", c, i)));
      tbody.appendChild(row);
    }
    table.append(thead, tbody);
    // 点表格把光标放进表格开头，表格切回源码。
    table.addEventListener("mousedown", (e) => {
      e.preventDefault();
      view.dispatch({ selection: { anchor: view.posAtDOM(table) } });
      view.focus();
    });
    const wrap = el("div", { class: "cm-table-wrap" });
    wrap.appendChild(table);
    return wrap;
  }
  override ignoreEvent(): boolean {
    return true;
  }
}

/** 编辑器是否有焦点。没焦点时光标停在哪都不算「碰到」，刚打开时第一行不该露出标记。 */
export const setFocused = StateEffect.define<boolean>();

export const FOCUSED = StateField.define<boolean>({
  create: () => false,
  update(value, tr) {
    for (const effect of tr.effects) if (effect.is(setFocused)) return effect.value;
    return value;
  },
});

function buildDecorations(state: EditorState): DecorationSet {
  // 解析来得及就用完整语法树；大文件退化成已解析部分，避免卡输入。
  const tree = ensureSyntaxTree(state, state.doc.length, 200) ?? syntaxTree(state);
  const ranges = state.field(FOCUSED, false) ? state.selection.ranges : [];
  const touches = (from: number, to: number) => ranges.some((r) => r.from <= to && r.to >= from);
  const lineTouched = (pos: number) => {
    const line = state.doc.lineAt(pos);
    return touches(line.from, line.to);
  };
  const out: Range<Decoration>[] = [];
  const hide = (from: number, to: number) => {
    if (to > from) out.push(Decoration.replace({}).range(from, to));
  };
  const widget = (from: number, to: number, w: WidgetType, block = false) => {
    out.push(Decoration.replace({ widget: w, block }).range(from, to));
  };
  const mark = (from: number, to: number, attrs: Record<string, string>) => {
    if (to > from) out.push(Decoration.mark({ attributes: attrs }).range(from, to));
  };
  const lines = (from: number, to: number, cls: string) => {
    for (let n = state.doc.lineAt(from).number, last = state.doc.lineAt(to).number; n <= last; n++) {
      out.push(Decoration.line({ class: cls }).range(state.doc.line(n).from));
    }
  };
  const charAt = (pos: number) => state.sliceDoc(pos, pos + 1);

  tree.iterate({
    enter(ref) {
      const node: SyntaxNode = ref.node;
      const parent: SyntaxNode | null = node.parent;
      const parentActive = parent === null ? true : touches(parent.from, parent.to);
      const m = /^(?:ATX|Setext)Heading(\d)$/.exec(ref.name);
      if (m !== null) {
        // 标题行整行加样式，字号层级在 app.css 里。
        lines(ref.from, ref.to, `cm-h cm-h${m[1]}`);
        return;
      }
      switch (ref.name) {
        case "HeaderMark": {
          // ATX 标题的 `#` 与后随空格、Setext 下划线的整行：只在光标不在这一行时隐藏。
          if (parent === null || !/^ATXHeading/.test(parent.name) || lineTouched(ref.from)) return;
          if (ref.from === parent.from) hide(ref.from, charAt(ref.to) === " " ? ref.to + 1 : ref.to);
          else hide(charAt(ref.from - 1) === " " ? ref.from - 1 : ref.from, ref.to);
          return;
        }
        case "EmphasisMark":
        case "StrikethroughMark":
          if (!parentActive) hide(ref.from, ref.to);
          return;
        case "CodeMark":
          if (parent !== null && parent.name === "InlineCode" && !parentActive) hide(ref.from, ref.to);
          return;
        case "Strikethrough":
          mark(ref.from, ref.to, { class: "md-strike" });
          return;
        case "Link": {
          const marks = node.getChildren("LinkMark");
          const url = node.getChild("URL");
          const open = marks[0];
          const close = marks[1];
          if (open === undefined || close === undefined || open.from !== ref.from) return;
          const href = url === null ? "" : state.sliceDoc(url.from, url.to);
          mark(
            open.to,
            close.from,
            href === ""
              ? { class: "cm-link" }
              : { class: "cm-link", "data-href": href, "data-hint": tr("{href} (Ctrl/⌘+click to open)", { href }) },
          );
          // 链接只显示文字：`[` `](` `)` 都藏掉；光标进来时露出标记。
          if (!touches(ref.from, ref.to)) {
            hide(ref.from, open.to);
            hide(close.from, ref.to);
          }
          return false;
        }
        case "URL": {
          if (parent === null || parent.name !== "Link") return;
          const href = state.sliceDoc(ref.from, ref.to);
          mark(ref.from, ref.to, { class: "cm-link", "data-href": href });
          return;
        }
        case "Image":
          return false;
        case "WikiLink": {
          const inner = state.sliceDoc(ref.from + 2, ref.to - 2);
          const bar = inner.indexOf("|");
          const target = (bar < 0 ? inner : inner.slice(0, bar)).trim();
          const label = bar < 0 ? target : inner.slice(bar + 1).trim() || target;
          if (!STAFF_NAME_RE.test(target)) return false;
          if (!touches(ref.from, ref.to)) widget(ref.from, ref.to, new WikiWidget(target, label));
          else mark(ref.from + 2, ref.to - 2, { class: "cm-wikilink-src" });
          return false;
        }
        case "TaskMarker":
          if (!touches(ref.from, ref.to)) {
            widget(ref.from, ref.to, new CheckboxWidget(/x/i.test(state.sliceDoc(ref.from + 1, ref.to - 1))));
          }
          return;
        case "ListMark": {
          if (parent === null || parent.name !== "ListItem") return;
          const list = parent.parent;
          if (list === null || list.name !== "BulletList" || touches(ref.from, ref.to)) return;
          const task = parent.getChild("Task");
          const marker = task === null ? null : task.getChild("TaskMarker");
          // 任务列表的 `- ` 整个藏掉（只留复选框），普通列表的符号换成 `•`。
          if (marker !== null && !touches(marker.from, marker.to)) hide(ref.from, marker.from);
          else widget(ref.from, ref.to, new TextWidget("•", "cm-bullet"));
          return;
        }
        case "HorizontalRule":
          lines(ref.from, ref.to, "cm-hr-line");
          if (!lineTouched(ref.from)) widget(ref.from, ref.to, new TextWidget("", "cm-hr"));
          return false;
        case "Blockquote":
          lines(ref.from, ref.to, "cm-quote");
          return;
        case "QuoteMark":
          if (!lineTouched(ref.from)) hide(ref.from, charAt(ref.to) === " " ? ref.to + 1 : ref.to);
          return;
        case "FencedCode": {
          lines(ref.from, ref.to, "cm-codeblock");
          const first = state.doc.lineAt(ref.from);
          const last = state.doc.lineAt(ref.to);
          out.push(Decoration.line({ class: "cm-fence" }).range(first.from));
          // 围栏行（```）变淡；单行围栏只有一个码标。
          if (last.number !== first.number && node.getChildren("CodeMark").length > 1) {
            out.push(Decoration.line({ class: "cm-fence" }).range(last.from));
          }
          return false;
        }
        case "CodeBlock":
          lines(ref.from, ref.to, "cm-codeblock");
          return false;
        case "Table": {
          const from = state.doc.lineAt(ref.from).from;
          const to = state.doc.lineAt(ref.to).to;
          // 光标在表格里就显示源码，否则整块换成表格部件。
          if (!touches(from, to)) widget(from, to, new TableWidget(state.sliceDoc(from, to)), true);
          else lines(from, to, "cm-table-src");
          return false;
        }
        case "HTMLBlock":
        case "HTMLTag":
        case "CommentBlock":
        case "Comment":
          // 原始 HTML 只按源码文本显示，从不渲染（PLAN §4.9）。
          mark(ref.from, ref.to, { class: "md-html" });
          return false;
        default:
          return;
      }
    },
  });
  return Decoration.set(out, true);
}

type DecorationSet = ReturnType<typeof Decoration.set>;

const LIVE_DECORATIONS = StateField.define<DecorationSet>({
  create: (state) => buildDecorations(state),
  update(deco, tr) {
    if (
      tr.docChanged ||
      tr.selection !== undefined ||
      tr.effects.some((e) => e.is(setFocused)) ||
      syntaxTree(tr.state) !== syntaxTree(tr.startState)
    ) {
      return buildDecorations(tr.state);
    }
    return deco;
  },
  provide: (f) => EditorView.decorations.from(f),
});

export interface LivePreviewOptions {
  /** 链接不是 http/https 时给用户的提示（页面用 toast 显示）。 */
  notify?: (text: string, error?: boolean) => void;
}

/**
 * 实时预览的整套扩展：库（`[[…]]` 语言 + 装饰 + 链接点击）。
 * 语言本身由 `markdown.ts` 挂，这里不重复挂，避免两个 parser 抢同一篇文档。
 */
export function livePreview(options: LivePreviewOptions = {}): Extension {
  const notify = options.notify;
  // Ctrl/⌘+点击：只开 http / https，新标签页 + noopener。
  const linkClicks = EditorView.domEventHandlers({
    mousedown(e) {
      if (!(e.ctrlKey || e.metaKey)) return false;
      const target = e.target instanceof Element ? e.target.closest("[data-href]") : null;
      if (!(target instanceof HTMLElement)) return false;
      e.preventDefault();
      const href = target.getAttribute("data-href") ?? "";
      if (isHttp(href)) window.open(href, "_blank", "noopener,noreferrer");
      else notify?.(tr("Only http / https links can be opened"), true);
      return true;
    },
  });
  return [LIVE_DECORATIONS, linkClicks];
}
