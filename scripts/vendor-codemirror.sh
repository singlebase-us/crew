#!/usr/bin/env bash
# 重新生成 web/vendor/codemirror.js、LICENSES.txt 和 README.md（docs/PLAN.md §2、§4.9）。
#
# 用法：bash scripts/vendor-codemirror.sh [输出目录]   # 默认 web/vendor
#
# 版本锁在 scripts/vendor/codemirror/package-lock.json。在临时目录里 npm ci + esbuild，
# 仓库里不留 node_modules；cargo build / cargo test 都不需要 node，也不联网。
# 只有这个脚本访问 npm registry。stdout 只输出产物的 sha256，进度写 stderr。
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
src="$root/scripts/vendor/codemirror"
out=${1:-"$root/web/vendor"}
mkdir -p "$out"
out=$(cd "$out" && pwd)

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cp "$src/package.json" "$src/package-lock.json" "$src/entry.js" "$work/"

echo "vendor-codemirror: npm ci（$work）" >&2
(cd "$work" && npm ci --ignore-scripts --no-audit --no-fund --loglevel=error >&2)

echo "vendor-codemirror: esbuild" >&2
(cd "$work" && ./node_modules/.bin/esbuild entry.js --bundle --minify --format=iife \
  --global-name=CM --legal-comments=none --target=es2020 --charset=utf8 \
  --metafile=meta.json --outfile=codemirror.js --log-level=warning)

# 许可证：打进产物的每个包各一段（包名@版本 + LICENSE 原文），按包名排序保证可复现。
(cd "$work" && node - <<'EOF'
const fs = require("fs");
const path = require("path");
const meta = JSON.parse(fs.readFileSync("meta.json", "utf8"));
const pkgs = new Set();
for (const output of Object.values(meta.outputs)) {
  for (const input of Object.keys(output.inputs)) {
    const m = /node_modules\/((?:@[^/]+\/)?[^/]+)\//.exec(input);
    if (m) pkgs.add(m[1]);
  }
}
const parts = ["web/vendor/codemirror.js 打包了下列 npm 包，各自的许可证原文如下。\n"];
for (const name of [...pkgs].sort()) {
  const dir = path.join("node_modules", name);
  const pkg = JSON.parse(fs.readFileSync(path.join(dir, "package.json"), "utf8"));
  const file = fs.readdirSync(dir).find((f) => /^licen[cs]e(\.md|\.txt)?$/i.test(f));
  if (!file) throw new Error(`${name} 没有 LICENSE 文件`);
  const text = fs.readFileSync(path.join(dir, file), "utf8").trim();
  parts.push(`==== ${name}@${pkg.version}（${pkg.license}）====\n\n${text}\n`);
}
fs.writeFileSync("LICENSES.txt", parts.join("\n"));
fs.writeFileSync("packages.txt", [...pkgs].sort().map((n) => {
  const pkg = JSON.parse(fs.readFileSync(path.join("node_modules", n, "package.json"), "utf8"));
  return `| \`${n}\` | ${pkg.version} | ${pkg.license} |`;
}).join("\n") + "\n");
EOF
)

cp "$work/codemirror.js" "$work/LICENSES.txt" "$out/"
size=$(wc -c < "$out/codemirror.js" | tr -d ' ')
gz=$(gzip -9n < "$out/codemirror.js" | wc -c | tr -d ' ')
sha=$(sha256sum "$out/codemirror.js" | cut -d' ' -f1)
esbuild_version=$("$work/node_modules/.bin/esbuild" --version)

{
  cat <<EOF
# web/vendor

由 \`bash scripts/vendor-codemirror.sh\` 生成，**不要手改**。\`cargo test\` 里的
\`vendor_bundle_hash_matches_readme\` 会校验下面的 sha256 和大小。

- \`codemirror.js\`：CodeMirror 6 的压缩 IIFE 单文件，全局对象 \`CM\`（导出清单见
  \`scripts/vendor/codemirror/entry.js\`），由 \`src/serve/\` 以 \`include_str!\` 嵌入，路由 \`/vendor/codemirror.js\`。
- \`LICENSES.txt\`：打进产物的每个包的许可证原文。

## 产物

- sha256：\`$sha\`
- 大小：\`$size\` 字节（gzip -9 后 \`$gz\` 字节）
- 打包：esbuild $esbuild_version，\`--bundle --minify --format=iife --global-name=CM --legal-comments=none --target=es2020\`

## 打进产物的包

版本锁在 \`scripts/vendor/codemirror/package-lock.json\`。

| 包 | 版本 | 许可证 |
|---|---|---|
EOF
  cat "$work/packages.txt"
  cat <<'EOF'

## 重新生成

```bash
bash scripts/vendor-codemirror.sh          # 写回 web/vendor/
bash scripts/vendor-codemirror.sh "$(mktemp -d)"   # 只生成到临时目录，用来核对 hash
```

升级版本：改 `scripts/vendor/codemirror/package.json` 里的固定版本，在该目录执行
`npm install --package-lock-only --ignore-scripts`，再运行上面的脚本，把三个文件和锁文件一起提交。
EOF
} > "$out/README.md"

echo "vendor-codemirror: $out/codemirror.js $size 字节，gzip $gz 字节" >&2
echo "$sha"
