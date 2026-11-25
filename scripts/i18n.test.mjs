// scripts/i18n.mjs 的单元测试（make web-test 里跑）：literal-diff 只放过字面量、注释与 rustfmt 的重排。
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

import { codeDiff, tokenize } from "./i18n.mjs";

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
