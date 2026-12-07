// paneChrome 的单元测试：关闭按钮的样子、拖动条的比例计算。跑法：make web-test。
// 这些是纯函数，不经打包：`workspace/view` 的组件本身靠 verify-crew 的截图看。

import assert from "node:assert/strict";
import { test } from "node:test";
import { closeAffordance, dividerRatio, dragRatio, percent } from "./paneChrome.ts";

/** 比例是浮点数算出来的（0.5 + 0.05），比较时留一点余量。 */
function near(actual: number | null, expected: number): void {
  assert.ok(actual !== null, `expected ${expected}, got null`);
  assert.ok(Math.abs(actual - expected) < 1e-9, `expected ${expected}, got ${actual}`);
}

test("close_affordance_separates_detaching_from_ending", () => {
  assert.deepEqual(closeAffordance("detach"), {
    icon: "x",
    label: "Close (the terminal keeps running)",
  });
  assert.deepEqual(closeAffordance("end"), { icon: "power", label: "Close and end this shell" });
});

test("divider_arrows_follow_the_split_direction", () => {
  near(dividerRatio("r", "ArrowRight", false, 0.5), 0.55);
  near(dividerRatio("r", "ArrowLeft", false, 0.5), 0.45);
  near(dividerRatio("c", "ArrowDown", false, 0.5), 0.55);
  near(dividerRatio("c", "ArrowUp", false, 0.5), 0.45);
  // 左右分屏不认上下键：那个键该去滚内容，不是改比例。
  assert.equal(dividerRatio("r", "ArrowDown", false, 0.5), null);
  assert.equal(dividerRatio("c", "ArrowRight", false, 0.5), null);
});

test("divider_shift_moves_further", () => {
  near(dividerRatio("r", "ArrowRight", true, 0.5), 0.7);
  near(dividerRatio("c", "ArrowUp", true, 0.5), 0.3);
});

test("divider_home_end_and_enter_go_to_the_known_places", () => {
  near(dividerRatio("r", "Home", false, 0.5), 0.1);
  near(dividerRatio("c", "End", false, 0.5), 0.9);
  near(dividerRatio("r", "Enter", true, 0.8), 0.5);
});

test("divider_ignores_other_keys", () => {
  for (const key of ["a", "Tab", "Escape", "PageUp", " "]) {
    assert.equal(dividerRatio("r", key, false, 0.5), null);
  }
});

test("divider_hands_the_model_an_unclamped_ratio", () => {
  // 到 0.1 还按左：给模型 0.05，由它按最小格宽夹住（视图不替它夹）。
  near(dividerRatio("r", "ArrowLeft", false, 0.1), 0.05);
  near(dividerRatio("c", "ArrowUp", true, 0.15), -0.05);
});

test("drag_ratio_scales_pixels_by_the_container_extent", () => {
  near(dragRatio(0.4, 100, 1000), 0.5);
  near(dragRatio(0.4, -300, 1000), 0.1);
  near(dragRatio(0.5, 50, 200), 0.75);
  // 拖过头也原样交给模型（夹取在 setRatio）。
  near(dragRatio(0.4, 800, 1000), 1.2);
});

test("drag_ratio_keeps_the_ratio_when_the_extent_is_unknown", () => {
  near(dragRatio(0.42, 120, 0), 0.42);
  near(dragRatio(0.42, -120, -10), 0.42);
});

test("percent_rounds_the_ratio_for_aria", () => {
  assert.equal(percent(0.5), 50);
  assert.equal(percent(0.1), 10);
  assert.equal(percent(0.914), 91);
  assert.equal(percent(0.123), 12);
});
