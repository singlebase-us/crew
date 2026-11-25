// 「出了什么问题 + 下一步」的统一渲染（review-w A1/A3）。
//
// 调用方在 state 里存的是 `Deferred`（出错对象，或界面自己的 key + 参数），文案到渲染时
// 才按当前语言展开：这样切换语言后已经显示在页面上的提示也会跟着变。hint 那段文字的语言
// 由 `explain` 给出的 `hintLang` 决定（服务端 hint 是英文，客户端补的是界面语言）。

import { resolve, type Deferred } from "../api/client";
import { useLang, useT } from "../i18n/I18nProvider";

export function FailureText({ failure }: { failure: Deferred }) {
  const t = useT();
  const lang = useLang();
  const info = resolve(failure, t, lang);
  return (
    <>
      <p className="finding err">{info.message}</p>
      {info.hint === "" ? null : (
        <p className="finding hint">
          {t("common.hint_label")}
          <span lang={info.hintLang}>{info.hint}</span>
        </p>
      )}
    </>
  );
}
