// explain 的单元测试（review-w A1 的回归）：本地补的提示按界面语言渲染、服务端给的英文原样，
// 渲染时要靠 `hintLang` 才能把 `<span lang>` 标对。
// 跑法：make web-test（node --experimental-strip-types --test 'web/src/**/*.test.ts'）。

import assert from "node:assert/strict";
import { test } from "node:test";
import { describe, explain, HttpError, NetworkError, resolve } from "./client.ts";
import { translate } from "../i18n/messages.ts";

const zh = (key: Parameters<typeof translate>[1], params?: Parameters<typeof translate>[2]) =>
  translate("zh-CN", key, params);
const en = (key: Parameters<typeof translate>[1], params?: Parameters<typeof translate>[2]) =>
  translate("en", key, params);

test("连接失败：提示是界面自己拼的，要标当前语言", () => {
  const zhInfo = explain(new NetworkError("refused"), zh, "zh-CN");
  assert.equal(zhInfo.message, translate("zh-CN", "common.connect_failed"));
  assert.equal(zhInfo.hint, translate("zh-CN", "common.connect_failed_hint"));
  assert.equal(zhInfo.hintLang, "zh-CN");

  const enInfo = explain(new NetworkError("refused"), en, "en");
  assert.equal(enInfo.hintLang, "en");
});

test("服务端给了 hint：原样显示英文，标 en", () => {
  const info = explain(new HttpError(500, "boom", "try again later"), zh, "zh-CN");
  assert.equal(info.message, "boom");
  assert.equal(info.hint, "try again later");
  assert.equal(info.hintLang, "en");
});

test("服务端没给 hint、客户端补了 auth_hint：标当前语言", () => {
  const info = explain(
    new HttpError(401, "unauthorized", "", false, { hint: { key: "common.auth_hint" } }),
    zh,
    "zh-CN",
  );
  assert.equal(info.hint, translate("zh-CN", "common.auth_hint"));
  assert.equal(info.hintLang, "zh-CN");
});

test("2xx 但不是 JSON：message 与 hint 都是客户端补的，标当前语言", () => {
  const info = explain(
    new HttpError(200, "not json", "", false, {
      message: { key: "common.non_json_error", params: { status: 200 } },
      hint: { key: "common.non_json_hint" },
    }),
    en,
    "en",
  );
  assert.equal(info.message, translate("en", "common.non_json_error", { status: 200 }));
  assert.equal(info.hint, translate("en", "common.non_json_hint"));
  assert.equal(info.hintLang, "en");
});

test("没有界面上下文时按源语言渲染（旧调用点行为不变）", () => {
  const info = explain(new NetworkError("refused"));
  assert.equal(info.message, translate("zh-CN", "common.connect_failed"));
  assert.equal(info.hintLang, "zh-CN");
});

test("不是 HttpError 也不是 NetworkError：没有 hint，标 en", () => {
  const info = explain(new TypeError("boom"), zh, "zh-CN");
  assert.equal(info.message, "boom");
  assert.equal(info.hint, "");
  assert.equal(info.hintLang, "en");
});

test("界面自己的校验提示：存 key，渲染时才取文案", () => {
  const zhInfo = resolve({ key: "memory.add_empty" }, zh, "zh-CN");
  assert.equal(zhInfo.message, translate("zh-CN", "memory.add_empty"));
  assert.equal(zhInfo.hint, "");
  assert.equal(zhInfo.hintLang, "zh-CN");
});

test("延迟的提示跟着界面语言走：同一个 state 换个 t 就换一段文字（review-w A3）", () => {
  // 拿一个有英文译文的 key 证明「存 key、渲染时取文案」（错误类 key 目前还没有译文，
  // 英文界面会回退成中文，看不出差别）。
  const notice = { key: "shell.lang_switch_btn" } as const;
  assert.equal(resolve(notice, zh, "zh-CN").message, translate("zh-CN", "shell.lang_switch_btn"));
  assert.equal(resolve(notice, en, "en").message, translate("en", "shell.lang_switch_btn"));
  assert.notEqual(
    resolve(notice, zh, "zh-CN").message,
    resolve(notice, en, "en").message,
  );
});

test("describe 把 hint 拼成一行，和非延迟版本一致", () => {
  const info = explain(new NetworkError("refused"), zh, "zh-CN");
  assert.equal(
    describe({ err: new NetworkError("refused") }, zh, "zh-CN"),
    translate("zh-CN", "common.error_with_hint", { message: info.message, hint: info.hint }),
  );
  assert.equal(describe({ key: "memory.add_empty" }, zh, "zh-CN"), translate("zh-CN", "memory.add_empty"));
});
