// explain 的单元测试（review-w A1 的回归）：本地补的提示按界面语言渲染、服务端给的英文原样，
// 渲染时要靠 `hintLang` 才能把 `<span lang>` 标对。
// 跑法：make web-test（node --experimental-strip-types --test 'web/src/**/*.test.ts'）。

import assert from "node:assert/strict";
import { test } from "node:test";
import { explain, HttpError, NetworkError, parseSimilar, resolve } from "./client.ts";
import { translate } from "../i18n/messages.ts";

const zh = (key: Parameters<typeof translate>[1], params?: Parameters<typeof translate>[2]) =>
  translate("zh-CN", key, params);
const en = (key: Parameters<typeof translate>[1], params?: Parameters<typeof translate>[2]) =>
  translate("en", key, params);

test("连接失败：提示是界面自己拼的，要标当前语言", () => {
  const zhInfo = explain(new NetworkError("refused"), zh, "zh-CN");
  assert.equal(zhInfo.message, translate("zh-CN", "cannot connect to crew serve"));
  assert.equal(zhInfo.hint, translate("zh-CN", "check in the terminal that crew serve is still running, then reload the page"));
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
    new HttpError(401, "unauthorized", "", false, { hint: { key: "the token is wrong or expired: reopen the address crew serve printed (with ?token=) and try again" } }),
    zh,
    "zh-CN",
  );
  assert.equal(info.hint, translate("zh-CN", "the token is wrong or expired: reopen the address crew serve printed (with ?token=) and try again"));
  assert.equal(info.hintLang, "zh-CN");
});

test("2xx 但不是 JSON：message 与 hint 都是客户端补的，标当前语言", () => {
  const info = explain(
    new HttpError(200, "not json", "", false, {
      message: { key: "the server did not return JSON (HTTP {status})", params: { status: 200 } },
      hint: { key: "reload the page and try again; if it keeps happening, check the crew serve terminal output for errors" },
    }),
    en,
    "en",
  );
  assert.equal(info.message, translate("en", "the server did not return JSON (HTTP {status})", { status: 200 }));
  assert.equal(info.hint, translate("en", "reload the page and try again; if it keeps happening, check the crew serve terminal output for errors"));
  assert.equal(info.hintLang, "en");
});

test("没有界面上下文时按源语言（英文）渲染", () => {
  const info = explain(new NetworkError("refused"));
  assert.equal(info.message, "cannot connect to crew serve");
  assert.equal(info.hintLang, "en");
});

test("不是 HttpError 也不是 NetworkError：没有 hint，标 en", () => {
  const info = explain(new TypeError("boom"), zh, "zh-CN");
  assert.equal(info.message, "boom");
  assert.equal(info.hint, "");
  assert.equal(info.hintLang, "en");
});

test("界面自己的校验提示：存英文原句，渲染时才取文案", () => {
  const zhInfo = resolve({ key: "Write the details first, then click \"Add\"." }, zh, "zh-CN");
  assert.equal(zhInfo.message, translate("zh-CN", "Write the details first, then click \"Add\"."));
  assert.equal(zhInfo.hint, "");
  assert.equal(zhInfo.hintLang, "zh-CN");
});

test("延迟的提示跟着界面语言走：同一个 state 换个 t 就换一段文字（review-w A3）", () => {
  const notice = { key: "cannot connect to crew serve" } as const;
  assert.equal(resolve(notice, zh, "zh-CN").message, "连不上 crew serve");
  assert.equal(resolve(notice, en, "en").message, "cannot connect to crew serve");
});

test("parseSimilar: 409 的相似候选按原顺序取出，title 可为 null", () => {
  assert.deepEqual(
    parseSimilar([
      { id: "0003", title: "Run tsc before review", score: 0.42 },
      { id: "0001", title: null, score: 0.17 },
    ]),
    [
      { id: "0003", title: "Run tsc before review", score: 0.42 },
      { id: "0001", title: null, score: 0.17 },
    ],
  );
});

test("parseSimilar: 没有、空数组或形状不对都当没有，按普通错误显示", () => {
  assert.equal(parseSimilar(undefined), null);
  assert.equal(parseSimilar([]), null);
  assert.equal(parseSimilar({ id: "0001" }), null);
  assert.equal(parseSimilar([{ id: 1, title: null, score: 0.2 }]), null);
  assert.equal(parseSimilar([{ id: "0001", title: 3, score: 0.2 }]), null);
  assert.equal(parseSimilar([{ id: "0001", title: null }]), null);
  assert.equal(parseSimilar([null]), null);
});

test("HttpError: 不传 similar 时为 null，版本冲突与相似靠字段区分", () => {
  assert.equal(new HttpError(409, "changed", "reload", true).similar, null);
  const err = new HttpError(409, "similar", "update one", false, {}, [{ id: "0001", title: "t", score: 0.3 }]);
  assert.equal(err.conflict, false);
  assert.deepEqual(err.similar, [{ id: "0001", title: "t", score: 0.3 }]);
});
