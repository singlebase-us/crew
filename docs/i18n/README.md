# i18n 的做法

依据 DESIGN 第 21 条（2026-11-26「给 i18n 减负」，照 Kanzo 的做法）。英文写法与术语见同目录的 `style.md`、`glossary.md`。

## 界面（网页与桌面选择页）

英文是源，直接写在代码里；中文词典以英文原句为 key，**缺哪条就显示英文，不报错**。

```tsx
const t = useT();
t("Save")                                             // 中文界面查 ZH_CN["Save"]
t("Open {name}", { name })                            // 占位符
t(["{n} lint problem", "{n} lint problems"], { n })   // 复数：英文按 n 选，中文按第二项查
```

- 词典：网页 `web/src/i18n/zh-CN.ts`，桌面选择页与托盘 `desktop/ui/src/i18n/zh-CN.ts`（两份分开，桌面打包不带网页文案）。按页面区域分段，一行一句。
- 改了英文原句，就顺手改词典里对应的 key；忘了也只是那一句回到英文。同一句英文在不同处要不同中文时，把英文写得更具体（如 `Memory changed elsewhere`），不加上下文参数。
- 「`{n} / 上限 单位`」这类分数只写一个字符串，不写成复数：单位跟分母走，`1 / 40 entries` 才对。
- 时间用 `core.ts` 的 `fmtDateTime(lang, ms)`，不用无参 `toLocale*()`（跟系统语言走）。
- 开发者不变量（用户看不到的断言、控制台提示）直接写英文，不进词典。

检查只有一条 `node --experimental-strip-types scripts/i18n.mjs check`（在 `make web-test` 里）：`web/src`、`desktop/ui/src` 的代码（不含注释、测试和 `zh-CN.ts`）里不能有汉字、不能有无参 `toLocale*()`，托盘译文 1–40 个字符。语言的自称这类不翻译的汉字，在同一行写 `i18n-allow` 注释放行。词典本身不做逐条校验，也不查过期。

## 对外文档

中文是源，只有 README 有英文译本：`README.zh-CN.md`（源）→ `README.md`（译本）。`docs/` 下只有中文；README 链到它们时在链接后加注 `(Chinese)`。

`README.md` 第一行记着它译自哪一版中文：

```text
<!-- i18n: source=README.zh-CN.md source-sha256=<前 12 位> source-commit=<短 commit> -->
```

改了 `README.zh-CN.md` 后：

1. `make i18n-release-check`：过期时 exit 1，并打印 `git diff <source-commit> -- README.zh-CN.md` 和新的 `source-sha256`。
2. 按 diff 更新 `README.md`，把第一行的 `source-sha256` 和 `source-commit` 换成新值。

过期不阻塞普通提交，只卡发布（README 是安装入口）。
