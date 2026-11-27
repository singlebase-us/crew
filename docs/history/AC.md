> PLAN §4.21 在 2026-11-27 瘦身前的原文（基于 `bbd4ddd`），原样保留作历史记录：不再维护，里面的路径、测试名、行号可能已经过时。现行契约见 `docs/PLAN.md` §4.21。

### 4.21 AC：`crew accept`（验收打 label，不下岗）

> 2026-11-27：存交接（下面第 1 步的 `## 交接`、第 2 步的项目比对、第 3 步）和 `crew lint` 的两条交接提示由 §4.22 取消，以 §4.22 的「`crew accept`」为准；下文保留为实施记录。

用户 2026-11-26 决定：任务完成后不假定员工以后不会再被派活，除非用户明确说。以前验收要手动 `crew handoff --from` 再 `hc label`，容易漏；还有过「PASS 就 kill」的做法。`crew accept` 把验收收成一条命令，实例原地待命。

```text
crew accept <hc 地址> --report <报告文件> [--json]
```

顺序（前面任何一步失败都什么也不写）：

1. 读报告，`report::parse` 解析首部（§4.18），格式错 exit 1 + hint；再要求有代码围栏之外的 `## 交接` 节（`handoff::has_section`），没有就拒绝（`crew handoff` 在没有二级标题时取全文，这里不行）。
2. 远端地址（`hc::is_remote_address`）拒绝；`hc get <addr> --json` 取 label `crew.staff`（缺失、为空或名字非法 → exit 1）和 cwd，按 cwd 算项目；终端有 `crew.project` 且与 cwd 算出的 key 不同 → `Conflict`（cwd 被换过，交接会存错地方）。
3. 取验收时间，`handoff::save` 存交接（旧版轮转 `.prev.md`，凭据检查、8000 字上限照旧；`- 无` 等同清除）。
4. `hc label <addr> crew.report=<报告绝对路径> crew.verdict=<结论> crew.accepted_at=<时间>`。失败时 exit 3，错误说明交接已存；重跑会再存一次同一份交接。

label（常量在 `src/launch/accept.rs`）：`crew.report` 与派活时 Commander 打的同名；`crew.verdict` 是门禁算出的结论（PASS + 非空未验证项 → `ISSUES`）；`crew.accepted_at` 是 RFC 3339、精确到秒、带本地时区，取在存交接之前，所以交接文件 mtime 不早于它。

**不 kill**。结论不是 PASS 时照样存交接、打 label，但 exit 1，stdout 的结论后带 `(NOT PASS, do not merge as PASS)`，stderr 说明原因（「the report says PASS but lists N unverified item(s), so the verdict is ISSUES」或「the report verdict is …」）+ hint。`--json` 输出 `{address, staff, project, cwd, report, declared, verdict, pass, unverified, accepted_at, labels, handoff}`，`handoff` 与 `crew handoff --json` 相同；非 PASS 时 JSON 照常打印、退出码仍为 1。员工会话里（`role = staff`）和其他写命令一样被拒。

**`crew lint` 两条提示**（note 级别，只写 stderr，不改退出码和 `--json` 的 stdout）：

- 交接里提到的分支已不存在：`handoff::mentioned_branches` 只认「`分支`/`branch` + 反引号名字」或「关键字 + 冒号 + 名字」（中文关键字后空格也行），宁可漏报不误报；按交接头部行的项目根跑 `git for-each-ref refs/heads refs/remotes`（`infra::project::branches`，远端分支去掉远端名）比对。
- 在岗实例验收后没存交接：`hc ls --json --label crew=1` 列本机实例，逐个 `hc get` 取 label，只看属于当前 `CREW_HOME` 的（判据同 §4.20 的 `belongs_to`）；有 `crew.accepted_at`，但 `handoffs/<crew.project>.md` 不存在或 mtime 早于它 → 提示用 `crew accept` 重存。验收报告的交接本来是 `- 无`（文件被清除）不算。hc 不可用时整条跳过。

验收测试：`tests/cli_accept.rs`（`accept_pass_saves_handoff_and_labels_without_kill`、`accept_json_structure`、`accept_pass_with_unverified_downgraded_to_issues`、`accept_bad_header_refused_before_anything`、`accept_without_handoff_section_refused`、`accept_missing_staff_label_refused`、`accept_project_label_mismatch_refused`、`accept_label_failure_reports_saved_handoff`）；`launch::accept::tests::*`；`tests/cli_lint_handoff.rs`（`hints_handoff_branch_that_no_longer_exists`、`hints_accepted_instance_without_handoff`、`accepted_with_cleared_handoff_is_not_hinted`、`hc_failure_does_not_break_lint`、`instances_of_another_crew_home_are_not_hinted`）；`handoff::tests::mentioned_branches_takes_quoted_or_after_colon`、`handoff::tests::header_root_reads_absolute_path`；`infra::project::tests::branches_lists_local_and_remote_names`。
