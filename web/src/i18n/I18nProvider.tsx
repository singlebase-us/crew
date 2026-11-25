// 界面语言的 React 上下文（proposal §3.3）。
//
// 只有这里碰 DOM：`<html lang>`、`document.title`、写 cookie；查词和回退在 core.ts 里，
// 那边是纯函数，`node --test` 能直接测。

import { createContext, useCallback, useContext, useEffect, useMemo, useState } from "react";
import type { ReactNode } from "react";
import { LANG_COOKIE } from "./core";
import type { Lang, Params } from "./core";
import { translate } from "./messages";
import type { Key } from "./messages";

export type TFn = (key: Key, params?: Params) => string;

export interface I18n {
  lang: Lang;
  setLang: (lang: Lang) => void;
  t: TFn;
}

const I18nContext = createContext<I18n | null>(null);

/**
 * 把语言写到 DOM 上。`<html lang>` 给屏幕阅读器和断词用；标题跟着语言变是桌面外壳刷新
 * 托盘语言的信号（proposal §3.3.1），所以各语言的 `shell.document_title` 必须不同。
 */
export function applyLang(lang: Lang): void {
  document.documentElement.lang = lang;
  document.title = translate(lang, "shell.document_title");
}

/** 记住用户的选择。用 cookie 不用 localStorage：外壳每次 `--port 0` 换端口，localStorage 读不到。 */
export function rememberLang(lang: Lang): void {
  document.cookie = `${LANG_COOKIE}=${lang}; Path=/; SameSite=Strict; Max-Age=31536000`;
}

export function I18nProvider({ initialLang, children }: { initialLang: Lang; children: ReactNode }) {
  const [lang, setLangState] = useState<Lang>(initialLang);
  const setLang = useCallback((next: Lang) => {
    rememberLang(next);
    setLangState(next);
  }, []);
  const value = useMemo<I18n>(
    () => ({ lang, setLang, t: (key, params) => translate(lang, key, params) }),
    [lang, setLang],
  );
  useEffect(() => {
    applyLang(lang);
  }, [lang]);
  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>;
}

export function useI18n(): I18n {
  const value = useContext(I18nContext);
  if (value === null) throw new Error("useI18n 必须用在 <I18nProvider> 里面");
  return value;
}

export function useT(): TFn {
  return useI18n().t;
}

export function useLang(): Lang {
  return useI18n().lang;
}
