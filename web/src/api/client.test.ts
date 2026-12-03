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
  assert.equal(zhInfo.hint, translate("zh-CN", "crew starts crew serve again by itself; if this keeps happening, quit crew from the tray and open it again"));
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

test("服务端没给 hint、客户端补了 hint：标当前语言", () => {
  const info = explain(
    new HttpError(500, "boom", "", false, { hint: { key: "press F5 to reload and try again; if it keeps happening, quit crew from the tray and open it again" } }),
    zh,
    "zh-CN",
  );
  assert.equal(info.hint, translate("zh-CN", "press F5 to reload and try again; if it keeps happening, quit crew from the tray and open it again"));
  assert.equal(info.hintLang, "zh-CN");
});

test("2xx 但不是 JSON：message 与 hint 都是客户端补的，标当前语言", () => {
  const info = explain(
    new HttpError(200, "not json", "", false, {
      message: { key: "the server did not return JSON (HTTP {status})", params: { status: 200 } },
      hint: { key: "press F5 to reload and try again; if it keeps happening, quit crew from the tray and open it again" },
    }),
    en,
    "en",
  );
  assert.equal(info.message, translate("en", "the server did not return JSON (HTTP {status})", { status: 200 }));
  assert.equal(info.hint, translate("en", "press F5 to reload and try again; if it keeps happening, quit crew from the tray and open it again"));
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

// ---- 传输层（PLAN §4.31）：回复 → 结果 / 错误，与请求怎么拼 ----

import { fromWire, request, setSend } from "./client.ts";
import type { WireReply, WireRequest } from "./wire.ts";

const reply = (status: number, body: string, etag: string | null = null): WireReply => ({
  status,
  etag,
  contentType: "application/json",
  body,
});

test("fromWire returns the parsed body and the ETag for a 2xx reply", () => {
  assert.deepEqual(fromWire(reply(200, '{"a":1}', '"v1"')), { data: { a: 1 }, etag: '"v1"' });
  assert.deepEqual(fromWire(reply(204, "")), { data: null, etag: null });
});

test("fromWire turns a non-2xx reply into an HttpError with the server's error and hint", () => {
  assert.throws(
    () => fromWire(reply(409, '{"error":"changed elsewhere","hint":"reload","conflict":true}')),
    (err: unknown) =>
      err instanceof HttpError && err.status === 409 && err.message === "changed elsewhere" && err.hint === "reload" && err.conflict,
  );
  // 外壳合成的 503（serve 正在重启）也是同一个形状。
  assert.throws(
    () => fromWire(reply(503, '{"error":"crew serve is restarting","hint":"wait a moment","backend":"restarting"}')),
    (err: unknown) => err instanceof HttpError && err.status === 503 && err.message === "crew serve is restarting",
  );
  assert.throws(
    () => fromWire(reply(500, "<html>")),
    (err: unknown) => err instanceof HttpError && err.message === "HTTP 500",
  );
});

test("fromWire rejects a 2xx reply that is not JSON", () => {
  assert.throws(
    () => fromWire(reply(200, "<html>")),
    (err: unknown) => err instanceof HttpError && err.messageProblem?.key === "the server did not return JSON (HTTP {status})",
  );
});

test("request sends JSON bodies for writes and If-Match, and wraps transport failures", async () => {
  const sent: WireRequest[] = [];
  setSend(async (wire) => {
    sent.push(wire);
    return reply(200, "{}");
  });
  await request("/api/staff/a", { method: "PUT", body: { x: 1 }, ifMatch: '"e"' });
  await request("/api/staff/a", { method: "DELETE" });
  await request("/api/meta");
  assert.deepEqual(sent, [
    { method: "PUT", path: "/api/staff/a", ifMatch: '"e"', body: '{"x":1}' },
    { method: "DELETE", path: "/api/staff/a", body: "{}" },
    { method: "GET", path: "/api/meta" },
  ]);

  setSend(() => Promise.reject(new Error("no shell")));
  await assert.rejects(request("/api/meta"), (err: unknown) => err instanceof NetworkError);

  const controller = new AbortController();
  setSend(async () => {
    controller.abort();
    return reply(200, "{}");
  });
  await assert.rejects(request("/api/meta", { signal: controller.signal }), (err: unknown) => err instanceof DOMException && err.name === "AbortError");
});
