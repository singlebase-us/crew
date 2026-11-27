> PLAN §4.8 在 2026-11-27 瘦身前的原文（基于 `0d7c74e`），原样保留作历史记录：不再维护，里面的路径、测试名、行号可能已经过时。现行契约见 `docs/PLAN.md` §4.8。

### 4.8 在岗实例的父子树

用户要求在岗实例显示父子关系。`hc ls --json` 的每个终端有 `parent`（父终端地址，没有父时缺省）。

**接口**：`/api/instances` 仍返回 `hc ls --json --label crew=1` 的原样字段（`terminals`、`hidden_finished` 不变），**新增** `tree`：

```json
{"terminals": [...], "hidden_finished": 3,
 "tree": [
   {"parent": {"address": "t67", "name": null, "agent": "zsh", "status": null, "state": "live", "where": "eagle_eye / 1", "present": true},
    "children": [{"address": "t10k", "children": [{"address": "t10z", "children": []}]}]},
   {"parent": {"address": "t99", "name": null, "agent": null, "status": null, "state": null, "where": null, "present": false},
    "children": [...]},
   {"parent": null, "children": [...]}
 ]}
```

- 节点只放 `address` 和 `children`，详细信息按地址到 `terminals` 里找，避免两份数据不一致。
- 父也是 crew 实例 → 子节点挂在父节点的 `children` 下，可以多层。
- 父不是 crew 实例（如 Commander 自己的终端）→ 子实例作为一组的根，组头 `parent` 是该终端的地址、名字、agent、状态和 hc 的 `where`（工作区 / 标签页；父终端常常没有名字，靠它认出是哪个终端），`present: true`。
- 父终端已不在 `hc ls --json --all` 里 → 组头只有地址，`present: false`。
- 没有 `parent` 的 crew 实例归入 `parent: null` 的一组。
- 防环：沿 crew 父链往上走，回到自己就说明有环（含 parent 指向自己）；环上地址最小的节点断开与父的边，放进 `parent: null` 组，节点多一个 `"cycle": true`。
- 组按其第一个根节点在 hc 输出中的顺序排列；组内和 `children` 内保持 hc 的顺序。

**hc 调用**：组头的名字要第二次调用 `hc ls --json --all`（不带 label；`--all` 让已结束的父终端也能拿到名字），仍经 `src/hc.rs`（`hc::list_all_terminals`）。第二次调用失败不影响接口：组头只有地址，`present: null`（未知），树照常组装。第一次调用失败仍返回 502。

**分层**：树的组装是纯函数 `crew::instances::tree(crew, all) -> Value`；`crew::instances::list()` 调两次 hc 并组装；`src/serve/` 只调 `list()`。

**前端**：左栏「在岗」按组显示：组头（`▾` / `▸` 折叠，地址 + 名字，非 crew 父终端用淡色，`present: false` 加「已不在」）、组内按层缩进；有子节点的 crew 实例也能折叠。折叠状态存在 `localStorage`，轮询刷新后保持。

**验收**：

- 单元测试 `instances::tests::child_nests_under_crew_parent`、`non_crew_parent_becomes_group_header`、`missing_parent_marked_not_present`、`no_parent_goes_to_null_group`、`cycle_is_broken_at_smallest_address`、`unknown_parents_when_all_list_unavailable`；`hc::tests::all_terminals_lists_with_all_flag`。
- 集成测试（`tests/serve_api.rs`）：`instances_tree_groups_by_parent`（fake-hc 对带 label 和不带 label 的 `ls` 返回不同结果，覆盖三种父：crew 实例、非 crew 终端、不存在），`instances_come_from_fake_hc` 改为断言旧字段原样保留、两次调用的完整 argv。
