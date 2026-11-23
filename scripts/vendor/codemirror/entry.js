// web/vendor/codemirror.js 的入口：只导出 web/app.js 用到的符号，打包成全局对象 CM。
// 不导出 lang-markdown 的 markdown()：它会拉进 lang-html / lang-css / lang-javascript。
export { EditorState, EditorSelection, Compartment, StateField, StateEffect, RangeSetBuilder, Prec } from "@codemirror/state";
export { EditorView, Decoration, WidgetType, keymap, lineNumbers, drawSelection, highlightSpecialChars, placeholder } from "@codemirror/view";
export { history, defaultKeymap, historyKeymap, indentMore, indentLess, undo, redo } from "@codemirror/commands";
export { syntaxTree, ensureSyntaxTree, syntaxHighlighting, indentUnit, Language, LanguageSupport } from "@codemirror/language";
export { markdownLanguage, insertNewlineContinueMarkup, deleteMarkupBackward } from "@codemirror/lang-markdown";
export { tagHighlighter, tags } from "@lezer/highlight";
