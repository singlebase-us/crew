// scripts/i18n.mjs 的单元测试（make web-test 里跑）：literal-diff 只放过字面量、注释与 rustfmt 的重排。
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

import { codeDiff, tokenize, webProblems } from "./i18n.mjs";

const SCRIPT = fileURLToPath(new URL("./i18n.mjs", import.meta.url));

test("literals and comments are masked", () => {
  assert.equal(
    codeDiff(
      'fn f() { g("员工 {}", x); /* 注释 */ let c = \'、\'; }\n',
      'fn f() { g("staff {}", x); /* comment */ let c = \',\'; }\n',
    ),
    null,
  );
  assert.equal(codeDiff('let s = r#"原始"#; // 注释\n', 'let s = r#"raw"#;\n'), null);
  assert.equal(codeDiff("let s = b\"中\";\n", 'let s = "en";\n'), null);
});

test("rustfmt rewraps are ignored", () => {
  const before = 'fn f() {\n    e(format!("短 {x}"), "提示");\n}\n';
  const after = 'fn f() {\n    e(\n        format!("a much longer English message {x}"),\n        "hint",\n    );\n}\n';
  assert.equal(codeDiff(before, after), null);
  const arm = 'match k {\n    A => "甲",\n    B => "乙",\n}\n';
  const armBlock = 'match k {\n    A => {\n        "a very long English text"\n    }\n    B => "b",\n}\n';
  assert.equal(codeDiff(arm, armBlock), null);
});

test("code changes are reported with lines", () => {
  const d = codeDiff('fn f() {\n    g("{} 的 {}", a, b);\n}\n', 'fn f() {\n    g("{} of {}", b, a);\n}\n');
  assert.deepEqual(d, { oldLines: [2, 2], newLines: [2, 2], old: "a , b", new: "b , a" });
  assert.notEqual(codeDiff('A => { x(); "甲" }\n', 'A => "a",\n'), null);
  assert.notEqual(codeDiff("fn f<'a>(s: &'a str) {}\n", "fn f<'b>(s: &'b str) {}\n"), null);
});

test("tokenize keeps lifetimes and masks chars", () => {
  assert.deepEqual(
    tokenize("&'a str; '\\n'; 'x'").map((t) => t.text),
    ["&", "'a", "str", ";", "\u0000CHAR", ";", "\u0000CHAR"],
  );
});

test("literal-diff exits 0 for literal-only edits and 1 for code edits", () => {
  const root = mkdtempSync(join(tmpdir(), "i18n-literal-diff-"));
  const env = { ...process.env, GIT_CONFIG_GLOBAL: "/dev/null", GIT_CONFIG_NOSYSTEM: "1" };
  const git = (...args) => execFileSync("git", args, { cwd: root, env, encoding: "utf8" });
  const run = (...args) =>
    spawnSync(process.execPath, [SCRIPT, "literal-diff", ...args, "--root", root], {
      env,
      encoding: "utf8",
    });
  try {
    git("init", "-q", "-b", "main");
    mkdirSync(join(root, "src"));
    mkdirSync(join(root, "tests"));
    writeFileSync(join(root, "src/a.rs"), 'fn f() { g("中文"); }\n');
    writeFileSync(join(root, "tests/t.rs"), "fn t() {}\n");
    git("add", ".");
    git("-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "-m", "base");

    writeFileSync(join(root, "src/a.rs"), 'fn f() {\n    g("English");\n}\n');
    writeFileSync(join(root, "tests/t.rs"), "fn t() { changed(); }\n");
    let out = run("main");
    assert.equal(out.status, 0, out.stdout + out.stderr);
    assert.equal(out.stdout, "");

    out = run("main", "--include-tests");
    assert.equal(out.status, 1);
    assert.match(out.stdout, /^tests\/t\.rs:1-1: /);

    writeFileSync(join(root, "src/a.rs"), 'fn f() { g("English"); h(); }\n');
    writeFileSync(join(root, "src/new.rs"), "fn n() {}\n");
    out = run("main");
    assert.equal(out.status, 1);
    assert.match(out.stdout, /^src\/a\.rs:1-1: /m);
    assert.match(out.stdout, /^src\/new\.rs: 新增文件$/m);

    assert.equal(run("no-such-ref").status, 2);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

// —— 文档译本 check（代码块翻译标记） ——

const DOC_HEADER = "<!-- i18n: source=docs/x.md source-sha256=0123456789ab source-commit=1a2b3c4 -->";
const MARK = "<!-- i18n: translated-code -->";
const FENCE = "```";

/** 文档译本夹具：中文源里两个代码块（mermaid 图、bash 快速开始）。 */
function docFixture() {
  const root = mkdtempSync(join(tmpdir(), "i18n-doc-"));
  mkdirSync(join(root, "docs/i18n"), { recursive: true });
  mkdirSync(join(root, "docs/en"), { recursive: true });
  writeFileSync(join(root, "docs/i18n/targets.txt"), "docs/x.md docs/en/x.md\n");
  writeFileSync(
    join(root, "docs/x.md"),
    [
      "# Title",
      "",
      "See below.",
      "",
      `${FENCE}mermaid`,
      "flowchart LR",
      '    U["你 / Commander"] --> C["crew 命令行"]',
      FENCE,
      "",
      `${FENCE}bash`,
      "crew hire reviewer --title 代码评审",
      FENCE,
      "",
    ].join("\n"),
  );
  return root;
}

/** 译本：mermaid 块上方放 `above`（未标记时传 ""），bash 块与源文件逐字相同。 */
function translationText(above, mermaid = 'flowchart LR\n    U["You / Commander"] --> C["crew CLI"]') {
  return [
    DOC_HEADER,
    "# Title",
    "",
    "See below.",
    "",
    ...(above === "" ? [] : [above]),
    `${FENCE}mermaid`,
    mermaid,
    FENCE,
    "",
    `${FENCE}bash`,
    "crew hire reviewer --title 代码评审",
    FENCE,
    "",
  ].join("\n");
}

test("check: 紧挨着标记的代码块可以译成英文，其余块仍逐字比", () => {
  const root = docFixture();
  const translation = join(root, "docs/en/x.md");
  try {
    // 标记紧挨着起始行：正文不同也放行。
    writeFileSync(translation, translationText(MARK));
    let out = runScript(root, "check");
    assert.equal(out.status, 0, out.stdout + out.stderr);
    assert.match(out.stdout, /i18n check 通过/);

    // 没有标记：正文必须逐字照抄。
    writeFileSync(translation, translationText(""));
    out = runScript(root, "check");
    assert.equal(out.status, 1);
    assert.match(out.stdout, /docs\/en\/x\.md:6: 代码块内容应逐字照抄 docs\/x\.md:5/);

    // 标记与起始行之间空一行：标记不生效，正文不同仍然失败，且报标记没紧挨着。
    writeFileSync(translation, translationText(`${MARK}\n`));
    out = runScript(root, "check");
    assert.equal(out.status, 1);
    assert.match(out.stdout, /docs\/en\/x\.md:6: .*必须紧挨在代码块起始行的上一行/);
    assert.match(out.stdout, /代码块内容应逐字照抄/);

    // 有标记但起始行的 info 不同：仍要逐字照抄。
    writeFileSync(translation, translationText(MARK).replace(`${FENCE}mermaid`, `${FENCE}text`));
    out = runScript(root, "check");
    assert.equal(out.status, 1);
    assert.match(out.stdout, /代码块起始行应逐字照抄 docs\/x\.md:5（```mermaid）/);

    // 源文件里出现标记：只在译本里有效，源文件要删掉。
    const source = join(root, "docs/x.md");
    writeFileSync(source, `${MARK}\n${readFileSync(source, "utf8")}`);
    writeFileSync(translation, translationText(MARK));
    out = runScript(root, "check");
    assert.equal(out.status, 1);
    assert.match(out.stdout, /docs\/x\.md:1: .*只在译本里有效/);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

// —— 词典工具（export / import / stamp / status） ——

/**
 * 临时仓库根：够 `check` 通过的最小布局（空登记表、7 个网页区域、桌面 2 个区域、
 * 每份词典都有 en.lock.json、索引页不写 lang、使用点文件无汉字）。
 */
function dictionaryFixture() {
  const root = mkdtempSync(join(tmpdir(), "i18n-dict-"));
  const json = (path, value) => {
    mkdirSync(join(root, path, ".."), { recursive: true });
    const sorted = Object.fromEntries(Object.entries(value).sort(([a], [b]) => (a < b ? -1 : 1)));
    writeFileSync(join(root, path), `${JSON.stringify(sorted, null, 2)}\n`);
  };
  mkdirSync(join(root, "docs/i18n"), { recursive: true });
  writeFileSync(join(root, "docs/i18n/targets.txt"), "");
  mkdirSync(join(root, "web"), { recursive: true });
  writeFileSync(join(root, "web/index.html"), "<!doctype html><html><body><div id=\"root\"></div></body></html>\n");

  const webAreas = ["common", "dialogs", "docs", "flow", "memory", "shell", "staff"];
  const zh = {
    "common.add_btn": "新增",
    "common.items": { other: "{n} 条" },
    "shell.document_title": "crew 员工管理",
  };
  for (const area of webAreas) {
    json(`web/src/i18n/zh-CN/${area}.json`, {});
    json(`web/src/i18n/en/${area}.json`, {});
  }
  json("web/src/i18n/zh-CN/common.json", Object.fromEntries(Object.entries(zh).filter(([k]) => k.startsWith("common."))));
  json("web/src/i18n/zh-CN/shell.json", Object.fromEntries(Object.entries(zh).filter(([k]) => k.startsWith("shell."))));
  json("web/src/i18n/en.lock.json", {});
  json("desktop/ui/src/i18n/zh-CN/chooser.json", { "chooser.title": "选择运行位置" });
  json("desktop/ui/src/i18n/zh-CN/tray.json", { "tray.quit_label": "退出" });
  json("desktop/ui/src/i18n/en/chooser.json", {});
  json("desktop/ui/src/i18n/en/tray.json", {});
  json("desktop/ui/src/i18n/en.lock.json", {});

  mkdirSync(join(root, "web/src"), { recursive: true });
  writeFileSync(
    join(root, "web/src/usage.ts"),
    'const keys = ["common.add_btn"];\nconst items = t("common.items", { n: count });\nconst title = "shell.document_title";\n',
  );
  // 测试文件里的字面量不该是 export 报给译员的落点（`where` 只在真实源码里找）。
  writeFileSync(join(root, "web/src/usage.test.ts"), 'const keys = ["common.add_btn"];\n');
  mkdirSync(join(root, "desktop/ui/src"), { recursive: true });
  writeFileSync(join(root, "desktop/ui/src/usage.ts"), 'const keys = ["chooser.title"];\nconst quit = "tray.quit_label";\n');
  return root;
}

function runScript(root, ...args) {
  return spawnSync(process.execPath, [SCRIPT, ...args, "--root", root], { encoding: "utf8" });
}

function readJson(path) {
  return JSON.parse(readFileSync(path, "utf8"));
}

test("export: JSONL 字段齐全，--stale 只出没翻或过期的条目", () => {
  const root = dictionaryFixture();
  try {
    const all = runScript(root, "export", "--lang", "en", "--area", "common");
    assert.equal(all.status, 0, all.stderr);
    const rows = all.stdout.trim().split("\n").map((line) => JSON.parse(line));
    assert.deepEqual(
      rows.map((row) => row.key),
      ["common.add_btn", "common.items"],
    );
    const [add, items] = rows;
    assert.equal(add.zh, "新增");
    assert.equal(add.en, null);
    assert.deepEqual(add.placeholders, []);
    assert.equal(add.plural, false);
    assert.equal(add.short, true);
    assert.equal(add.where, "web/src/usage.ts:1");
    assert.deepEqual(items.placeholders, ["n"]);
    assert.equal(items.plural, true);

    const tray = runScript(root, "export", "--area", "tray");
    assert.equal(tray.status, 0, tray.stderr);
    assert.equal(JSON.parse(tray.stdout).where, "desktop/ui/src/usage.ts:2");

    // 有英文且已 stamp 的条目不进 --stale；没翻的仍然要出。
    writeFileSync(join(root, "web/src/i18n/en/common.json"), '{\n  "common.add_btn": "Add"\n}\n');
    assert.equal(runScript(root, "stamp", "--area", "common").status, 0);
    const stale = runScript(root, "export", "--lang", "en", "--area", "common", "--stale");
    assert.equal(stale.status, 0, stale.stderr);
    assert.deepEqual(
      stale.stdout.trim().split("\n").map((line) => JSON.parse(line).key),
      ["common.items"],
    );

    assert.equal(runScript(root, "export", "--lang", "zh-CN").status, 2);
    assert.equal(runScript(root, "export", "--area", "nope").status, 2);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("stamp 与 status：最新、过期、未审三种状态", () => {
  const root = dictionaryFixture();
  const enPath = join(root, "web/src/i18n/en/common.json");
  const lockPath = join(root, "web/src/i18n/en.lock.json");
  try {
    writeFileSync(enPath, '{\n  "common.add_btn": "Add"\n}\n');
    let out = runScript(root, "stamp");
    assert.equal(out.status, 0, out.stderr);
    const lock = readJson(lockPath);
    assert.match(lock["common.add_btn"], /^[0-9a-f]{12}$/);

    out = runScript(root, "status");
    assert.equal(out.status, 0, out.stderr);
    assert.match(out.stdout, /词典 web\/src\/i18n：1 条已译（1 最新，0 过期，0 未审），2 条未翻译/);

    // 改中文源：过期，但默认不失败；--strict 才失败。
    writeFileSync(join(root, "web/src/i18n/zh-CN/common.json"), '{\n  "common.add_btn": "新增项",\n  "common.items": {\n    "other": "{n} 条"\n  }\n}\n');
    out = runScript(root, "status");
    assert.equal(out.status, 0, out.stderr);
    assert.match(out.stdout, /过期：common\.add_btn/);
    assert.equal(runScript(root, "status", "--strict").status, 1);

    // 有英文但没有 lock 记录：未审。
    writeFileSync(lockPath, "{}\n");
    out = runScript(root, "status");
    assert.match(out.stdout, /未审：common\.add_btn/);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("import: 写回词典并通过 check，占位符 / 未知 key 一律拒绝且不落盘", () => {
  const root = dictionaryFixture();
  const enPath = join(root, "web/src/i18n/en/common.json");
  const jsonl = join(root, "rows.jsonl");
  try {
    writeFileSync(
      jsonl,
      `${JSON.stringify({ key: "common.add_btn", zh: "新增", en: "Add" })}\n` +
        `${JSON.stringify({ key: "common.items", en: { one: "{n} item", other: "{n} items" } })}\n` +
        `${JSON.stringify({ key: "chooser.title", en: "Choose a location" })}\n`,
    );
    let out = runScript(root, "import", jsonl);
    assert.equal(out.status, 0, out.stdout + out.stderr);
    assert.deepEqual(readJson(enPath), {
      "common.add_btn": "Add",
      "common.items": { one: "{n} item", other: "{n} items" },
    });
    assert.deepEqual(readJson(join(root, "desktop/ui/src/i18n/en/chooser.json")), {
      "chooser.title": "Choose a location",
    });

    const before = readFileSync(enPath, "utf8");
    writeFileSync(jsonl, `${JSON.stringify({ key: "common.add_btn", en: "Add {count}" })}\n`);
    out = runScript(root, "import", jsonl);
    assert.equal(out.status, 1);
    assert.match(out.stderr, /占位符和中文不一致/);
    assert.equal(readFileSync(enPath, "utf8"), before);

    writeFileSync(jsonl, `${JSON.stringify({ key: "common.nope", en: "Nope" })}\n`);
    out = runScript(root, "import", jsonl);
    assert.equal(out.status, 1);
    assert.match(out.stderr, /不在中文词典里/);

    // 中文源在 export 之后改过：拒绝，要求重新导出。
    writeFileSync(jsonl, `${JSON.stringify({ key: "common.add_btn", zh: "旧的", en: "Add" })}\n`);
    out = runScript(root, "import", jsonl);
    assert.equal(out.status, 1);
    assert.match(out.stderr, /中文源在 export 之后改过/);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("check: 复数对象的 key 使用点必须传 n，中文与译文形状要一致", () => {
  const root = dictionaryFixture();
  const usage = join(root, "web/src/usage.ts");
  try {
    // 夹具里的用法是对的：传了 n。
    assert.deepEqual(webProblems(root).problems, []);

    // 传了别的名字：selectPlural 只认 n，会静默降级成 other。
    writeFileSync(
      usage,
      'const keys = ["common.add_btn"];\nconst items = t("common.items", { count: 3 });\nconst title = "shell.document_title";\n',
    );
    let problems = webProblems(root).problems;
    assert.deepEqual(problems, [
      'web/src/usage.ts:2：key common.items 是复数对象，使用点必须传 n（web/src/i18n/zh-CN 里它是 {one, other}，selectPlural 按 n 选形式）',
    ]);

    // 干脆没传参数也算没传 n。
    writeFileSync(
      usage,
      'const keys = ["common.add_btn"];\nconst items = t("common.items");\nconst title = "shell.document_title";\n',
    );
    assert.match(webProblems(root).problems[0], /^web\/src\/usage\.ts:2：key common\.items 是复数对象/);

    // 表里的字符串不是调用点，看不出传什么，不报。
    writeFileSync(
      usage,
      'const keys = ["common.add_btn", "common.items"];\nconst title = "shell.document_title";\n',
    );
    assert.deepEqual(webProblems(root).problems, []);

    // 中文是字符串、译文是复数对象：形状不一致，译员写错也看不出来。
    writeFileSync(
      join(root, "web/src/i18n/en/common.json"),
      '{\n  "common.add_btn": {\n    "one": "Add",\n    "other": "Adds"\n  }\n}\n',
    );
    problems = webProblems(root).problems;
    assert.equal(problems.length, 1);
    assert.match(
      problems[0],
      /^web\/src\/i18n\/en：key common\.add_btn 的形状和中文不一致（中文是字符串，en 是复数对象）/,
    );
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("check: 分数型复数（n / 上限 单位）不能有 one，单位跟分母走", () => {
  const root = dictionaryFixture();
  const usage = join(root, "web/src/usage.ts");
  const write = (path, value) => {
    const sorted = Object.fromEntries(Object.entries(value).sort(([a], [b]) => (a < b ? -1 : 1)));
    writeFileSync(join(root, path), `${JSON.stringify(sorted, null, 2)}\n`);
  };
  try {
    write("web/src/i18n/zh-CN/common.json", {
      "common.add_btn": "新增",
      "common.items": { other: "{n} 条" },
      "common.usage": { other: "{n} / {max} 条" },
    });
    writeFileSync(
      usage,
      'const keys = ["common.add_btn"];\n' +
        'const items = t("common.items", { n: count });\n' +
        'const usage = t("common.usage", { n: used, max: 40 });\n' +
        'const title = "shell.document_title";\n',
    );

    // n=1 时 `1 / 40 entry`：单位的单复数跟了分子，是错的。
    write("web/src/i18n/en/common.json", {
      "common.items": { one: "{n} item", other: "{n} items" },
      "common.usage": { one: "{n} / {max} entry", other: "{n} / {max} entries" },
    });
    assert.deepEqual(webProblems(root).problems, [
      'web/src/i18n/en：key common.usage 是「{n} / 上限 单位」的分数，单位跟分母走，不能有 one' +
        '（n=1 时会渲染成 "{n} / {max} entry"）；删掉 one，只留 other',
    ]);

    // 只留 other：分数不随分子变，放行；普通计数（common.items）的 one 不受影响。
    write("web/src/i18n/en/common.json", {
      "common.items": { one: "{n} item", other: "{n} items" },
      "common.usage": { other: "{n} / {max} entries" },
    });
    assert.deepEqual(webProblems(root).problems, []);

    // 中文那边写了 one 也一样拦（规则看的是值，不看语言）。
    write("web/src/i18n/zh-CN/common.json", {
      "common.add_btn": "新增",
      "common.items": { other: "{n} 条" },
      "common.usage": { one: "{n} / {max} 条", other: "{n} / {max} 条" },
    });
    assert.equal(webProblems(root).problems.length, 1);
    assert.match(webProblems(root).problems[0], /^web\/src\/i18n\/zh-CN：key common\.usage/);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("check: 托盘译文不能含控制字符（与 tray.rs 的 validate 同口径）", () => {
  const root = dictionaryFixture();
  const tray = join(root, "desktop/ui/src/i18n/zh-CN/tray.json");
  try {
    // 夹具里的正常译文放行。
    assert.deepEqual(webProblems(root).problems, []);

    // 制表符、U+0085（NEL）都是 Cc，Rust char::is_control 会拒绝。
    for (const bad of ["退\t出", "退\u0085出"]) {
      writeFileSync(tray, `${JSON.stringify({ "tray.quit_label": bad }, null, 2)}\n`);
      assert.deepEqual(webProblems(root).problems, [
        "desktop/ui/src/i18n/zh-CN：tray.quit_label 含控制字符，托盘菜单项不能有（外壳会拒绝整张托盘表）",
      ]);
    }

    // 普通空格和全角字符不是控制字符。
    writeFileSync(tray, `${JSON.stringify({ "tray.quit_label": "退出　crew" }, null, 2)}\n`);
    assert.deepEqual(webProblems(root).problems, []);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
