// 「有键盘输入」的判定（PLAN §4.26「预览标签」）：只有用户动作发出的 `onData` 算键，xterm 替终端程序回
// 的话（DA、光标位置、焦点报告……）不算。用户 2026-12-02 报的问题就是这一条：真实 agent 一接上就查终端，
// 应答让预览标签立刻转常驻。复审（2026-12-02）补的两条：Shift+字母走 keypress、输入法上屏延后一个定时器。

import assert from "node:assert/strict";
import { test } from "node:test";
import { gestureSpan, InputWindow } from "./userInput.ts";

/** 手动关窗：把两种窗口的到期时机都拿在测试手里。 */
function windowWithClose(): {
  input: InputWindow;
  close: () => void;
  closeTimers: () => void;
} {
  let closeTask = () => {};
  let closeTimers = () => {};
  const input = new InputWindow({
    task: (fn) => {
      closeTask = fn;
    },
    timers: (fn) => {
      closeTimers = fn;
    },
  });
  return { input, close: () => closeTask(), closeTimers: () => closeTimers() };
}

test("terminal replies alone never count as keyboard input", () => {
  const { input, close, closeTimers } = windowWithClose();
  // 真实 agent 连上后回的：DA、光标位置（应答 ESC[6n）、焦点报告（DECSET 1004 之后）、OSC 11 颜色。
  assert.equal(input.take(), false);
  assert.equal(input.take(), false);
  close();
  closeTimers();
  assert.equal(input.take(), false);
});

test("one key press claims only the data it produced", () => {
  const { input } = windowWithClose();
  input.open();
  assert.equal(input.take(), true);
  // 同一轮里随后来的应答（比如按键引起的重绘让程序再问一次）不算第二次按键。
  assert.equal(input.take(), false);
});

test("a key that produces no data does not leak into the next reply", () => {
  const { input, close } = windowWithClose();
  input.open(); // 按了 Shift：xterm 不发数据
  close(); // 这一轮任务结束
  assert.equal(input.take(), false);
});

test("each gesture opens its own window even while one is open", () => {
  const { input, close } = windowWithClose();
  input.open();
  input.open();
  assert.equal(input.take(), true);
  assert.equal(input.take(), true);
  close();
  assert.equal(input.take(), false);
});

test("an uppercase letter sent from keypress counts as keyboard input", () => {
  // xterm 6 把 A–Z 留到 keypress 才发（macOS IME HACK）：keydown 开的窗已经关了，数据来自 keypress 那次。
  const { input, close } = windowWithClose();
  assert.equal(gestureSpan({ type: "keydown" }), "task");
  assert.equal(gestureSpan({ type: "keypress" }), "task");
  input.open(gestureSpan({ type: "keydown" }) ?? "task");
  close();
  input.open(gestureSpan({ type: "keypress" }) ?? "task");
  assert.equal(input.take(), true);
});

test("an IME commit counts as keyboard input even though xterm sends it later", () => {
  // compositionend 之后 xterm 在 setTimeout(0) 里发数据：窗口要活到两轮宏任务，且不能被同一次按键的
  // 短窗口提前关掉。
  const { input, close, closeTimers } = windowWithClose();
  assert.equal(gestureSpan({ type: "compositionend" }), "timers");
  assert.equal(gestureSpan({ type: "keydown", keyCode: 229 }), "timers");
  input.open(gestureSpan({ type: "compositionend" }) ?? "task");
  close(); // 同一轮里别的短窗口到期，不该关掉长窗口
  assert.equal(input.take(), true);
  closeTimers();
  assert.equal(input.take(), false);
});

test("keyup and other non-typing events do not open a window", () => {
  assert.equal(gestureSpan({ type: "keyup" }), null);
  assert.equal(gestureSpan({ type: "focus" }), null);
  assert.equal(gestureSpan({ type: "blur" }), null);
});

test("a reply that arrives after the IME window closes is not keyboard input", () => {
  const { input, closeTimers } = windowWithClose();
  input.open("timers");
  closeTimers();
  assert.equal(input.take(), false);
});
