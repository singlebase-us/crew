// 「出了什么问题 + 下一步」的统一渲染（review-w A1/A3/A7）。
//
// 调用方在 state 里存的是 `Deferred`（出错对象，或界面自己的 key + 参数），文案到渲染时
// 才按当前语言展开：这样切换语言后已经显示在页面上的提示也会跟着变。hint 那段文字的语言
// 由 `explain` 给出的 `hintLang` 决定（服务端 hint 是英文，客户端补的是界面语言）。
//
// 「提示：」与括号都从词典取，而不是拼在值的中间：译员要能重排成 `X (Hint: Y)`。

import { resolve, type Deferred } from "../api/client";
import { useLang, useT } from "../i18n/I18nProvider";

/**
 * 两行版本：第一行是问题，第二行是「提示：…」。
 * `hint` 非 null 时覆盖错误自带的提示（冲突这类要补自己的下一步）。
 */
export function FailureText({
  failure,
  hint = null,
}: {
  failure: Deferred;
  hint?: Deferred | null;
}) {
  const t = useT();
  const lang = useLang();
  const info = resolve(failure, t, lang);
  const shown = hint === null ? info : resolve(hint, t, lang);
  return (
    <>
      <p className="finding err">{info.message}</p>
      {shown.hint === "" ? null : (
        <p className="finding hint">
          {t("common.hint_label")}
          <span lang={shown.hintLang}>{shown.hint}</span>
        </p>
      )}
    </>
  );
}

/** 内嵌到一句话里的失败提示：中文是 `X（提示：Y）`，没有提示时只有 `X`。 */
export function FailureInline({ failure }: { failure: Deferred }) {
  const t = useT();
  const lang = useLang();
  const info = resolve(failure, t, lang);
  if (info.hint === "") return <>{info.message}</>;
  return (
    <>
      {t("common.error_with_hint_open", { message: info.message })}
      {t("common.hint_label")}
      <span lang={info.hintLang}>{info.hint}</span>
      {t("common.error_with_hint_close")}
    </>
  );
}
