# 英文译本的流程

中文是源（DESIGN 第 21 条，2026-11-25）。对外文档的英文译本与人机界面的英文词典都在这里，界面词典的 `export` / `import` / `stamp` 流程见文末。

对外文档的英文译本建在中文原文旁边，一行一对登记在 `targets.txt`（`<源文件> <译本>`，路径从仓库根算起）：

| 中文源 | 英文译本 |
|---|---|
| `README.zh-CN.md` | `README.md` |
| `docs/faq.md` | `docs/en/faq.md` |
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

   代码块里的中文可以译：在围栏起始行的**上一行紧挨着**（中间不能有空行）写 `<!-- i18n: translated-code -->`，`check` 对这个块只比起始行的 info（`mermaid`、`bash` 等）与块数，不比正文。标记只用于注释、占位符、示例数据、图中的标签；**命令、参数名、真实的 CLI 输出、agent 面向的中文字符串（例如系统提示里的 `## 成员规程`）照抄中文，不加标记**。标记只在译本里有效，源文件里出现会让 `check` 失败。

3. 链到还没翻译的文档（如 `DESIGN.md`）时，路径写成从译本出发的相对路径，并在链接后加注 `(Chinese)`：从 `docs/en/comparison.md` 出发是 `[DESIGN](../../DESIGN.md) (Chinese)`。语言切换行（`[English](…) | 中文`）放在标题下面第一行。
4. 跑 `node scripts/i18n.mjs check`：它查头部、源文件是否存在、相对链接与锚点能否解析、代码块与标题数是否同源文件一致（带 `<!-- i18n: translated-code -->` 标记的块只比 info），有问题 exit 1。

## 源文件改了之后

```bash
make i18n-status                        # 列出过期的译本，过期项带 git diff <source-commit> -- <源文件>
make i18n-release-check                 # 发布前必过：README.md 的译本不得过期
node scripts/i18n.mjs status --strict   # 全部过期项都当失败，给 CI 或一次性清账用
```

`check` 只管结构，不看新旧：中文源改了内容而结构没变，`check` 照样通过，算「过期」由 `status` 报告，不阻塞普通提交。卡发布的只有 `README.md`——它是安装入口。

工具是 `scripts/i18n.mjs`。`--root <目录>` 指向另一个仓库根，用来给临时样例跑 `check`（样例照仓库布局摆：`docs/i18n/targets.txt`、`docs/x.md`、`docs/en/x.md`）。

## 界面的英文译文（词典）

界面文案的中文是源：网页在 `web/src/i18n/zh-CN/<区域>.json`，桌面外壳（chooser、tray）在 `desktop/ui/src/i18n/zh-CN/<区域>.json`。英文译文落在同目录的 `en/<区域>.json`，**只写已翻的 key**——缺的由 `pickMessage` 回退成中文，所以可以一个区域一个区域地翻。`en.lock.json` 记每个 key 中文源的哈希，`status` 据此判过期。

1. 导出待办（JSONL，一行一个 key）：

   ```bash
   node scripts/i18n.mjs export --lang en --area memory > memory.jsonl   # 一个区域
   node scripts/i18n.mjs export --lang en --stale > todo.jsonl           # 所有区域里没翻 + 中文源改过的
   ```

   字段：`key`、`zh`（中文源）、`en`（现有译文，没有是 `null`）、`placeholders`（`{name}` 名字，按出现顺序）、`plural`（中文是 `{one, other}` 时为 true）、`short`（`_btn` / `_tab` / `_badge` / `_label` 这类短文案，控件放不下长句）、`where`（第一个使用点 `path:line`，测试文件不算）。

2. 只填 `en` 字段，别改其它字段；占位符一个都不能少，短文案按控件宽度写。

3. 写回：`node scripts/i18n.mjs import memory.jsonl`。先整体校验再落盘——占位符不一致、空值、只有 `one`/`other` 以外的复数形式、词典里没有的 key、中文源在导出之后又改过，一律 exit 1 且什么都不写；写回成功后自动跑一遍 `check`，不过也 exit 1。

4. `node scripts/i18n.mjs stamp`：把当前中文源的哈希写进 `en.lock.json`（只给已有英文的 key 上锁；`--area` 只重刷那个区域）。**改了中文值就要重新翻，然后 `stamp`**，否则 `status` 会一直报过期。

5. `node scripts/i18n.mjs status`：给每个词典报「最新 / 过期 / 未审 / 未翻译」计数，过期项带下一步命令；`status --strict` 把过期和未审都当失败（发布前用）。

`check`（`make web-test` 里跑）管得住的是结构：区域名单、key 前缀、各语言占位符一致、标题与托盘字数上限、每个 key 有使用点、复数 key 的使用点必须传 `n`（`selectPlural` 只认 `n`，叫别的名字就永远拿 `other`）、各语言形状（字符串 / 复数对象）一致、分数型复数不能有 `one`、`en.lock.json` 与中文源对得上。语义对不对它不管。

计数文案写成复数对象 `{"one": "…", "other": "…"}`（中文只写 `other`）。一个句子里有两个计数时拆成两句，中文里两个 key 各管半句（逗号留在值里）。「`{n} / 上限 单位`」这类分数的单位跟分母走，只写 `other`；写了 `one` 会渲染成 `1 / 40 entry`，由 `check` 的 `checkFractionPlurals` 拦下。

源码里的汉字字面量由棘轮拦（`PENDING` 登记待清项）。**用户看不到的开发者不变量（例如启动时断言 `#root` 存在）不必进词典**：写成英文字面量即可，棘轮只认汉字，不需要在 `PENDING` 里登记。

提交时 `en/<区域>.json` 与 `en.lock.json` 一起进（`make web` 不生成它们）。
