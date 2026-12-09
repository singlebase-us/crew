import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { LOGO_BLOCK, LOGO_BLOCKS, LOGO_RADIUS, LOGO_VIEWBOX } from "./crewLogo.ts";

const icons = (name: string) => fileURLToPath(new URL(`../../../desktop/icons/${name}`, import.meta.url));
const svg = readFileSync(icons("crew-logo.svg"), "utf8");

interface Rect {
  x: number;
  y: number;
  width: number;
  height: number;
  rx: number;
  fill: string;
}

function rects(text: string): Rect[] {
  return [...text.matchAll(/<rect\b([^>]*)\/>/gu)].map(([, attrs = ""]) => {
    const get = (name: string) => new RegExp(`\\b${name}="([^"]*)"`, "u").exec(attrs)?.[1] ?? "0";
    return {
      x: Number(get("x")),
      y: Number(get("y")),
      width: Number(get("width")),
      height: Number(get("height")),
      rx: Number(get("rx")),
      fill: get("fill").toLowerCase(),
    };
  });
}

test("the sidebar logo draws the same blocks as desktop/icons/crew-logo.svg", () => {
  const [plate, ...blocks] = rects(svg);
  assert.equal(plate?.width, 16, "the first rect of crew-logo.svg is the 16 x 16 plate");
  const body = blocks[0]?.fill;
  assert.deepEqual(
    blocks.map((r) => ({ x: r.x, y: r.y, w: r.width, h: r.height, rx: r.rx, lead: r.fill !== body })),
    LOGO_BLOCKS.map((b) => ({ x: b.x, y: b.y, w: LOGO_BLOCK, h: LOGO_BLOCK, rx: LOGO_RADIUS, lead: b.lead })),
  );
});

test("the sidebar logo's viewBox frames the formation exactly", () => {
  const [x, y, w, h] = LOGO_VIEWBOX.split(" ").map(Number);
  const xs = LOGO_BLOCKS.map((b) => b.x);
  const ys = LOGO_BLOCKS.map((b) => b.y);
  assert.deepEqual(
    [x, y, w, h],
    [Math.min(...xs), Math.min(...ys), Math.max(...xs) + LOGO_BLOCK - Math.min(...xs), Math.max(...ys) + LOGO_BLOCK - Math.min(...ys)],
  );
});

test("desktop/icons was rendered from the current crew-logo.svg", () => {
  // render.py 写下源 SVG 的 sha256；改了 SVG 没重跑它时，应用图标与安装包图标就是旧的。
  const digest = createHash("sha256").update(readFileSync(icons("crew-logo.svg"))).digest("hex");
  const stamp = readFileSync(icons("crew-logo.svg.sha256"), "utf8").split(" ")[0];
  assert.equal(stamp, digest, "desktop/icons is stale: run python3 -B desktop/icons/render.py");
});
