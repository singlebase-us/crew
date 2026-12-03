// 界面语言的 React 上下文（DESIGN 第 21 条）。
//
// 只有这里碰 DOM：`<html lang>`、`document.title`、写 cookie；查词和回退在 core.ts 里，
// 那边是纯函数，`node --test` 能直接测。

import { createContext, useCallback, useContext, useEffect, useMemo, useState } from "react";
import type { ReactNode } from "react";
import { LANG_COOKIE } from "./core";
import { writePref } from "./prefs";
import type { Lang, Msg, Params } from "./core";
import { DOCUMENT_TITLE, translate } from "./messages";

/** 取界面文案：`t("Save")`、`t(["{n} entry", "{n} entries"], { n })`。 */
export type TFn = (msg: Msg, params?: Params) => string;

export interface I18n {
  lang: Lang;
  setLang: (lang: Lang) => void;
  t: TFn;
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

/** 记住用户的选择（localStorage，见 `i18n/prefs.ts`）。 */
export function rememberLang(lang: Lang): void {
  writePref(LANG_COOKIE, lang);
}

/** `onChange`：用户换了语言（桌面外壳据此改托盘文字，由 main.tsx 接上；i18n 不认识外壳）。 */
export function I18nProvider({
  initialLang,
  onChange,
  children,
}: {
  initialLang: Lang;
  onChange?: (lang: Lang) => void;
  children: ReactNode;
}) {
  const [lang, setLangState] = useState<Lang>(initialLang);
  const setLang = useCallback(
    (next: Lang) => {
      rememberLang(next);
      setLangState(next);
      onChange?.(next);
    },
    [onChange],
  );
  const value = useMemo<I18n>(
    () => ({ lang, setLang, t: (msg, params) => translate(lang, msg, params) }),
    [lang, setLang],
  );
  useEffect(() => {
    applyLang(lang);
  }, [lang]);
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
