> PLAN §4.18 在 2026-11-27 瘦身前的原文（基于 `0d7c74e`），原样保留作历史记录：不再维护，里面的路径、测试名、行号可能已经过时。现行契约见 `docs/PLAN.md` §4.18。

### 4.18 RG：报告首部与验收门禁

员工报 PASS 后真实链路不通、或写着「真机未验证」仍报 PASS，所以报告开头固定两个字段，未验证项非空就不算 PASS。这次只定格式和解析函数，不接 CLI；`crew accept`（§4.21）用它。

格式（跳过开头的空行和一级标题 `# …` 后，前两个非空行；冒号半角、全角都行）：

```text
结论: PASS            # PASS / ISSUES / BLOCKED，大写
未验证项: 无           # 或：冒号后留空，下面紧跟 `- ` 列表，到空行或非列表行为止
```

- 库：`src/report.rs`（L1，只依赖 `error`）。`report::parse(&str) -> Result<Report>`；`Report { declared, unverified }`，`verdict()` 在 `declared = PASS` 且 `unverified` 非空时返回 ISSUES，`is_pass()` 只在 verdict 为 PASS 时为真。字段名常量 `CONCLUSION_KEY`、`UNVERIFIED_KEY`、`NONE_VALUE`。
- 格式错误一律 `ErrorKind::Invalid`，message 带行号：空报告、首行不是结论、结论不是三个大写值之一、结论后不是未验证项、未验证项为空、单值和列表同时写、列表项为空或写「无」。hint 给出两行的标准写法。
- 只认开头，正文里的同名字段不算；`## 结论` 这类标题写法会被拒（行号指向标题）。
- 成员规程（`prompts/protocol.md`）写首部两行的写法；`launch::prompt` 的测试断言规程里的写法由上面的常量拼成、并能被 `parse` 读成 PASS，改字段名时两边一起失败。

验收测试：`report::tests::*`（8 个：PASS 与「无」、全角冒号与 BOM、PASS + 未验证项算 ISSUES、ISSUES / BLOCKED 原样、缺失或错位的结论、未知结论、缺失或空的未验证项、错误带 hint）；`launch::prompt::tests::no_unrendered_placeholders`（规程写法与解析一致、规程 ≤ 1536 字节）。
