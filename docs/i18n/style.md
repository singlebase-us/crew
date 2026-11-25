# 英文写法

适用于 Rust 用户可见文案（CLI、`crew mcp`、`crew serve` 的错误、桌面外壳的 Problem 与 stderr）、前端英文词典和英文文档译本。用词以 [`glossary.md`](glossary.md) 为准。依据：DESIGN 第 21 条。

## 通用

- 美式英文。
- 界面标签用句首大写（sentence case）；按钮不加句号；说明句加句号。
- 中文全角标点全部换成 ASCII 标点；「」换成双引号，代码类（命令、路径、字段名）用反引号。
- 原样保留：命令、路径、字段名、枚举值、占位符（`{name}`、`{}`、`{:?}`）、反引号里的内容。
- 不加 emoji；`≈`、`×`、`→` 这类符号保留。
- 「字」统一写成 `characters`：限额按 Unicode 字符数计，语义不变。

## CLI 与错误

输出格式由 `src/error.rs` 固定，文案只管 message 和 hint 的内容：

```
crew: <message>
hint: <hint>
```

- **message**：小写开头，句末不加句号；说清「什么对象、出了什么问题」，带上涉及的员工、文件或路径。
  例：`staff fe-dev is not available in /home/u/kanzo (scope = project)`
- **hint**：祈使句，小写开头，句末不加句号；多个步骤用 `; ` 连接。
  例：`run crew staff to list staff available here, or add this path to projects in profile.toml`
- `Error::io(action, …)` 的 `action` 写英文动词原形（`read`、`write`、`create`、`remove`、`resolve`、`flush`），拼出来是 `failed to read <path>: <err>`。
- `Error::context(x)` 拼成 `<x>: <message>`，所以 message 不要再以路径开头。
- 列举用 `, `（中文的「、」）；括号用半角 `()`，前面加空格。
- 凭据命中时只报文件、行号和模式名，不回显原文。
- 面向 agent、本轮保持中文的文案（规程、系统提示的段标题、交接的解析关键字）登记在 `src/arch_tests.rs` 的 `AGENT_FACING`，不翻译。

## 文档译本

- 代码块逐字不动，代码里的注释也不翻译（`scripts/i18n.mjs check` 会比较）。要译一个块，就在译本里它的起始行上一行紧挨着写 `<!-- i18n: translated-code -->`；命令、参数名、真实 CLI 输出、agent 面向的中文（如 `## 成员规程`）照抄，不加标记（见 `README.md`）。
- 标题层级不变；表格列数不变。
- 文内锚点改成英文标题对应的 slug。
- 「最后核对：<日期> / <commit>」这一行保留原值（只翻译「最后核对」几个字）。
- 链到未翻译文档时加注 `(Chinese)`。

## 译员自查

- 只改字符串字面量 / 词典值 / 文档正文；Rust 文件交付前跑 `node scripts/i18n.mjs literal-diff <base>`，输出必须为空。
- 英文语序和中文不同时，在字面量里改用 `{0}` / `{1}` 或具名参数（`{staff}`），不动 `format!` 的参数表——参数表的改动会被 `literal-diff` 报出来。
- 拿不准的术语列进报告，不要自己发明新的定名。
