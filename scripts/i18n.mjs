// i18n 的两项检查（DESIGN 第 21 条），只用 Node 标准库：
//
//   node --experimental-strip-types scripts/i18n.mjs check   界面代码不写死汉字、不用无参 toLocale*()、托盘译文合规（make web-test）
//   node scripts/i18n.mjs release-check                      README.md 的英文译本没有过期（make i18n-release-check）
//
// 词典本身不校验：缺哪条就显示英文，这是设计（照 Kanzo 的做法）。
import { createHash } from "node:crypto";
import { readFileSync, readdirSync } from "node:fs";
import { join, relative, resolve } from "node:path";

const ROOT = resolve(import.meta.dirname, "..");
const read = (path) => readFileSync(join(ROOT, path), "utf8").replace(/\r\n/g, "\n");

/** 与 `desktop/src/tray.rs` 的 `MAX_CHARS` 同口径。 */
const TRAY_MAX_CHARS = 40;
const HAN = /[\u3400-\u4dbf\u4e00-\u9fff\uf900-\ufaff]/u;
// 语言的自称（「中文」）这类不翻译的汉字，在同一行写 `i18n-allow` 注释放行。
// 有意宽松：不解析字符串，`//` 前面是 `:` 时（`https://`）不当注释；少报几行可以，不误报。
const stripComments = (src) =>
  src.replace(/\/\*[\s\S]*?\*\//g, (m) => m.replace(/[^\n]/g, " ")).replace(/(^|[^:])\/\/.*$/gm, "$1");

function sourceFiles(dir) {
  return readdirSync(join(ROOT, dir), { recursive: true })
    .map((name) => join(dir, name).replaceAll("\\", "/"))
    .filter((path) => /\.(ts|tsx|js|jsx)$/.test(path) && !/\.test\.\w+$/.test(path) && !path.endsWith("/i18n/zh-CN.ts"));
}

async function check() {
  const problems = [];
  for (const path of ["web/src", "desktop/ui/src"].flatMap(sourceFiles)) {
    const lines = read(path).split("\n");
    stripComments(lines.join("\n")).split("\n").forEach((line, i) => {
      if (HAN.test(line) && !lines[i].includes("i18n-allow")) problems.push(`${path}:${i + 1}: 界面代码里写了汉字；英文原句写在 t() 里，中文放进 i18n/zh-CN.ts`);
      if (/\.toLocale\w*\(\s*\)/.test(line)) problems.push(`${path}:${i + 1}: 无参 toLocale*() 跟系统语言走；改用 core.ts 的 fmtDateTime(lang, …)`);
    });
  }
  const { trayTable } = await import("../desktop/ui/src/i18n/index.ts");
  for (const [lang, entry] of Object.entries(trayTable())) {
    for (const text of Object.values(entry)) {
      const n = [...text].length;
      if (n < 1 || n > TRAY_MAX_CHARS || /\p{Cc}/u.test(text)) problems.push(`托盘 ${lang}: ${JSON.stringify(text)} 要 1–${TRAY_MAX_CHARS} 个字符、不含控制字符`);
    }
  }
  for (const problem of problems) console.error(problem);
  console.error(`i18n check：${problems.length} 个问题`);
  return problems.length === 0 ? 0 : 1;
}

function releaseCheck() {
  const header = /^<!-- i18n: source=(\S+) source-sha256=([0-9a-f]{12}) source-commit=([0-9a-f]+) -->$/.exec(read("README.md").split("\n", 1)[0]);
  if (header === null) {
    console.error("README.md 第一行缺 `<!-- i18n: source=README.zh-CN.md source-sha256=<12 位> source-commit=<commit> -->`");
    return 1;
  }
  const [, source, recorded, commit] = header;
  const current = createHash("sha256").update(read(source)).digest("hex").slice(0, 12);
  if (recorded === current) {
    console.log(`README.md 与 ${source} 同步（${current}）`);
    return 0;
  }
  console.error(`README.md 过期：${source} 在 ${commit} 之后改过`);
  console.error(`hint: git diff ${commit} -- ${source} 看改动，更新 README.md 后把第一行改成 source-sha256=${current} source-commit=<当前 commit>`);
  return 1;
}

const command = process.argv[2];
if (command === "check") process.exitCode = await check();
else if (command === "release-check") process.exitCode = releaseCheck();
else {
  console.error(`用法：node scripts/i18n.mjs check | release-check（${relative(process.cwd(), import.meta.filename)}）`);
  process.exitCode = 2;
}
