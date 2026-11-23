# web/vendor

由 `bash scripts/vendor-codemirror.sh` 生成，**不要手改**。`cargo test` 里的
`vendor_bundle_hash_matches_readme` 会校验下面的 sha256 和大小。

- `codemirror.js`：CodeMirror 6 的压缩 IIFE 单文件，全局对象 `CM`（导出清单见
  `scripts/vendor/codemirror/entry.js`），由 `src/serve/` 以 `include_str!` 嵌入，路由 `/vendor/codemirror.js`。
- `LICENSES.txt`：打进产物的每个包的许可证原文。

## 产物

- sha256：`b5a17c349fa6aae27d9977e977f15ed05feaf716e7772266389cf891d6666ae7`
- 大小：`336300` 字节（gzip -9 后 `109816` 字节）
- 打包：esbuild 0.28.2，`--bundle --minify --format=iife --global-name=CM --legal-comments=none --target=es2020`

## 打进产物的包

版本锁在 `scripts/vendor/codemirror/package-lock.json`。

| 包 | 版本 | 许可证 |
|---|---|---|
| `@codemirror/commands` | 6.11.1 | MIT |
| `@codemirror/lang-markdown` | 6.5.2 | MIT |
| `@codemirror/language` | 6.13.1 | MIT |
| `@codemirror/state` | 6.7.6 | MIT |
| `@codemirror/view` | 6.43.15 | MIT |
| `@lezer/common` | 1.5.6 | MIT |
| `@lezer/highlight` | 1.2.5 | MIT |
| `@lezer/markdown` | 1.8.1 | MIT |
| `@marijn/find-cluster-break` | 1.0.4 | MIT |
| `style-mod` | 4.1.5 | MIT |
| `w3c-keyname` | 2.2.8 | MIT |

## 重新生成

```bash
bash scripts/vendor-codemirror.sh          # 写回 web/vendor/
bash scripts/vendor-codemirror.sh "$(mktemp -d)"   # 只生成到临时目录，用来核对 hash
```

升级版本：改 `scripts/vendor/codemirror/package.json` 里的固定版本，在该目录执行
`npm install --package-lock-only --ignore-scripts`，再运行上面的脚本，把三个文件和锁文件一起提交。
