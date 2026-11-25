# 对外文档的英文译本

中文是源（DESIGN 第 21 条，2026-11-25）。对外文档的英文译本建在中文原文旁边，一行一对登记在 `targets.txt`（`<源文件> <译本>`，路径从仓库根算起）：

| 中文源 | 英文译本 |
|---|---|
| `README.zh-CN.md`（T-D1 改名后） | `README.md` |
| `docs/comparison.md` | `docs/en/comparison.md` |
| `docs/coding_agents/README.md`、`pi.md`、`claude.md`、`codex.md` | `docs/en/coding_agents/` 下的同名文件 |

`targets.txt` 里只登记已经开工的译本；还没翻译的文档不登记，`check` 也就不会去找它。

## 怎么翻

1. 沿源文件的结构翻一份放到译本位置，第一行加头部（记录源文件的 sha256 前 12 位和当时的提交，下一步的 `check` 会看格式，`status` 用它判过期）：

   ```text
   <!-- i18n: source=docs/coding_agents/pi.md source-sha256=0123456789ab source-commit=1a2b3c4 -->
   ```

   两个值是 `sha256sum docs/coding_agents/pi.md | cut -c1-12`（macOS 用 `shasum -a 256`）和 `git rev-parse --short HEAD`。

2. 写法与术语按同目录的 `style.md`、`glossary.md`。代码块逐字不动，标题层级与数量不变，文内锚点换成英文源文件的 slug。
3. 链到还没翻译的文档（如 `DESIGN.md`）时，路径写成从译本出发的相对路径，并在链接后加注 `(Chinese)`：从 `docs/en/comparison.md` 出发是 `[DESIGN](../../DESIGN.md) (Chinese)`。语言切换行（`[English](…) | 中文`）放在标题下面第一行。
4. 跑 `node scripts/i18n.mjs check`：它查头部、源文件是否存在、相对链接与锚点能否解析、代码块与标题数是否同源文件一致，有问题 exit 1。

## 源文件改了之后

```bash
make i18n-status                        # 列出过期的译本，过期项带 git diff <source-commit> -- <源文件>
make i18n-release-check                 # 发布前必过：README.md 的译本不得过期
node scripts/i18n.mjs status --strict   # 全部过期项都当失败，给 CI 或一次性清账用
```

`check` 只管结构，不看新旧：中文源改了内容而结构没变，`check` 照样通过，算「过期」由 `status` 报告，不阻塞普通提交。卡发布的只有 `README.md`——它是安装入口。

工具是 `scripts/i18n.mjs`。`--root <目录>` 指向另一个仓库根，用来给临时样例跑 `check`（样例照仓库布局摆：`docs/i18n/targets.txt`、`docs/x.md`、`docs/en/x.md`）。
