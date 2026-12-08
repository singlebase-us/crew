// app.toml 的视图与写入队列（PLAN §4.36.9）：旧 revision 不覆盖新的、在途写期间的改动合并成一次、
// 写失败后界面回到文件里的值。

import assert from "node:assert/strict";
import { test } from "node:test";
import type { AppConfigView, Op } from "../api/appConfig.ts";
import { createConfigStore, type AppConfigIo, type ConfigNotice } from "./store.ts";
import type { Validators } from "./appToml.ts";

const VALID: Validators = {
  isLang: (value) => value === "en" || value === "zh-CN",
  isThemeId: (value) => value.startsWith("crew-"),
};

function view(revision: number, doc: Record<string, unknown>): AppConfigView {
  return { path: "/tmp/app.toml", revision, exists: true, doc, error: null };
}

/** 假的外壳：`get` 给最近一次 `current`，`set` 的回复由测试自己决定（模拟在途）。 */
class FakeIo implements AppConfigIo {
  current = view(1, {});
  readonly calls: Op[][] = [];
  private handlers = new Set<() => void>();
  private resolvers: ((next: AppConfigView) => void)[] = [];
  private rejecters: ((err: unknown) => void)[] = [];

  get(): Promise<AppConfigView> {
    return Promise.resolve(this.current);
  }

  set(ops: readonly Op[]): Promise<AppConfigView> {
    this.calls.push([...ops]);
    return new Promise((resolve, reject) => {
      this.resolvers.push(resolve);
      this.rejecters.push(reject);
    });
  }

  onChanged(handler: () => void): () => void {
    this.handlers.add(handler);
    return () => this.handlers.delete(handler);
  }

  /** 外壳说文件变了；页面会重新 `get`。 */
  changed(next: AppConfigView): void {
    this.current = next;
    for (const handler of this.handlers) handler();
  }

  succeed(next: AppConfigView): void {
    this.current = next;
    this.resolvers.shift()?.(next);
  }

  fail(err: unknown): void {
    this.rejecters.shift()?.(err);
  }
}

function flush(): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, 0));
}

test("an older revision never replaces a newer one", async () => {
  const io = new FakeIo();
  io.current = view(5, { terminal: { font_size: 20 } });
  const store = createConfigStore(io, VALID);
  await store.load();
  assert.equal(store.state().values["terminal.font_size"], 20);
  // 一个迟到的、更旧的视图（比如早先发出的 get 的回复）不许改回去。
  io.changed(view(3, { terminal: { font_size: 13 } }));
  await flush();
  assert.equal(store.state().view.revision, 5);
  assert.equal(store.state().values["terminal.font_size"], 20);
});

test("changes made while a write is in flight go out as one more write", async () => {
  const io = new FakeIo();
  const store = createConfigStore(io, VALID);
  await store.load();
  store.change({ "terminal.font_size": 14 });
  assert.equal(io.calls.length, 1);
  assert.deepEqual(io.calls[0], [{ op: "set", path: ["terminal", "font_size"], value: 14 }]);
  // 在途期间的两次改动：同一个键合并成最后的值，换一个键各一条，一次写出去。
  store.change({ "ui.zoom": 1.5 });
  store.change({ "terminal.font_size": 16 });
  assert.equal(io.calls.length, 1, "一次只有一个写在途");
  io.succeed(view(2, { terminal: { font_size: 14 } }));
  await flush();
  assert.equal(io.calls.length, 2);
  assert.deepEqual(io.calls[1], [
    { op: "set", path: ["ui", "zoom"], value: 1.5 },
    { op: "set", path: ["terminal", "font_size"], value: 16 },
  ]);
  io.succeed(view(3, { ui: { zoom: 1.5 }, terminal: { font_size: 16 } }));
  await flush();
  assert.equal(store.state().values["terminal.font_size"], 16);
  assert.equal(store.state().values["ui.zoom"], 1.5);
});

test("a failed write puts the file values back", async () => {
  const io = new FakeIo();
  io.current = view(1, { terminal: { font_size: 13 } });
  const store = createConfigStore(io, VALID);
  const notices: ConfigNotice[] = [];
  store.onNotice((notice) => notices.push(notice));
  await store.load();
  store.change({ "terminal.font_size": 18 });
  assert.equal(store.state().values["terminal.font_size"], 18, "先在界面上生效");
  io.fail({ message: "cannot write app.toml", hint: "检查文件权限" });
  await flush();
  assert.equal(store.state().values["terminal.font_size"], 13, "失败后回到文件里的值");
  assert.deepEqual(notices, [{ kind: "write", message: "cannot write app.toml", hint: "检查文件权限" }]);
  assert.deepEqual(io.calls.at(-1), [{ op: "set", path: ["terminal", "font_size"], value: 18 }]);
});

test("a file that stops parsing keeps the values from before", async () => {
  const io = new FakeIo();
  io.current = view(1, { ui: { theme: "light" }, terminal: { scrollback: 8000 } });
  const store = createConfigStore(io, VALID);
  const notices: ConfigNotice[] = [];
  store.onNotice((notice) => notices.push(notice));
  await store.load();
  io.changed({
    path: "/tmp/app.toml",
    revision: 2,
    exists: true,
    doc: null,
    error: { line: 2, column: 3, message: "expected an equals" },
  });
  await flush();
  assert.equal(store.state().values["terminal.scrollback"], 8000);
  assert.equal(store.state().values["ui.theme"], "light");
  assert.equal(notices.length, 1);
  assert.equal(notices[0]?.kind, "broken");
  // 同一个 revision 只提示一次。
  io.changed({ ...store.state().view });
  await flush();
  assert.equal(notices.length, 1);
});
