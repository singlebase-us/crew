// 界面语言的 React 上下文（DESIGN 第 21 条）。
//
// 只有这里碰 DOM：`<html lang>`、`document.title`；查词和回退在 core.ts 里，
// 那边是纯函数，`node --test` 能直接测。语言的值来自 app.toml 的 `ui.lang`（PLAN §4.36.2），不写就跟随系统；
// 读和写都由 `main.tsx` 传进来（`prefs/store` 那边不认识 React），所以这里不 import `prefs/`。

import { createContext, useCallback, useContext, useEffect, useMemo, useSyncExternalStore } from "react";
import type { ReactNode } from "react";
import { detect } from "./core";
import type { Lang, Msg, Params } from "./core";
import { DOCUMENT_TITLE, translate } from "./messages";

/** 取界面文案：`t("Save")`、`t(["{n} entry", "{n} entries"], { n })`。 */
export type TFn = (msg: Msg, params?: Params) => string;

export interface I18n {
  lang: Lang;
  setLang: (lang: Lang) => void;
  t: TFn;
}

/** 语言的来源：读当前值、订阅变化（`main.tsx` 拿 `prefs/store` 拼出来）。 */
export interface LangSource {
  read(): Lang;
  subscribe(onChange: () => void): () => void;
}

const I18nContext = createContext<I18n | null>(null);

/**
 * 把语言写到 DOM 上。`<html lang>` 给屏幕阅读器和断词用；标题跟着语言变是桌面外壳刷新
 * 托盘语言的信号，所以各语言的标题必须不同（见 messages.ts 的 `DOCUMENT_TITLE`）。
 */
export function applyLang(lang: Lang): void {
  document.documentElement.lang = lang;
  document.title = translate(lang, DOCUMENT_TITLE);
}

/** 文件里没写 `ui.lang` 时跟随系统（`detect` 看 `navigator.languages`，判断不出用 en）。 */
export function systemLang(): Lang {
  return detect({ languages: navigator.languages });
}

/**
 * 语言跟着 `prefs/store` 走（PLAN §4.36.5）：设置页改的是 `ui.lang`，手改 app.toml 也会重画。
 * `onChange`：语言变了（桌面外壳据此改托盘文字，由 main.tsx 接上；i18n 不认识外壳）。
 */
export function I18nProvider({
  source,
  write,
  onChange,
  children,
}: {
  source: LangSource;
  write: (lang: Lang) => void;
  onChange?: (lang: Lang) => void;
  children: ReactNode;
}) {
  const lang = useSyncExternalStore(source.subscribe, source.read);
  const setLang = useCallback((next: Lang) => write(next), [write]);
  const value = useMemo<I18n>(
    () => ({ lang, setLang, t: (msg, params) => translate(lang, msg, params) }),
    [lang, setLang],
  );
  useEffect(() => {
    applyLang(lang);
    onChange?.(lang);
  }, [lang, onChange]);
  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>;
}

export function useI18n(): I18n {
  const value = useContext(I18nContext);
  if (value === null) throw new Error("useI18n must be called inside <I18nProvider>");
  return value;
}

export function useT(): TFn {
  return useI18n().t;
}

export function useLang(): Lang {
  return useI18n().lang;
}
