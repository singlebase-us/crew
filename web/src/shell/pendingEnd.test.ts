// 「正在结束」集合的纯函数（用户 2026-11-30）：同一帧隐藏、成功后不复现、失败恢复、
// 刷新（结束前发出的响应）也不把行 / 节点带回来。

import assert from "node:assert/strict";
import { test } from "node:test";
import type { HcTerminal, InstanceGroup, Instances } from "../api/types.ts";
import type { FlowGraph, FlowNode } from "../flow/model.ts";
import {
  NO_ENDS,
  beginEnd,
  confirmEnds,
  endRequest,
  failedEnd,
  flowPresent,
  presentAddresses,
  stillShown,
  visibleFlow,
  visibleTerminals,
  visibleTree,
} from "./pendingEnd.ts";

const terminal = (address: string): HcTerminal => ({ address, name: `name-${address}` });

/** 一棵树：上级 `p` 下的 `a`（带 `b`，`b` 带 `c`）与 `d`。 */
const tree = (): InstanceGroup[] => [
  {
    parent: { address: "p", name: "p", agent: "pi", status: "idle", state: "idle", where: "", present: true },
    children: [{ address: "a", children: [{ address: "b", children: [{ address: "c", children: [] }] }] }, { address: "d", children: [] }],
  },
];

const instances = (terminals: string[], groups: InstanceGroup[]): Instances => ({
  terminals: terminals.map(terminal),
  tree: groups,
});

const node = (address: string, parent: string | null): FlowNode => ({
  address,
  kind: parent === null ? "root" : "staff",
  parent,
  present: true,
  cycle: false,
  name: address,
  alias: null,
  where: "",
  agent: "pi",
  state: "idle",
  status: "idle",
  rawStatus: "idle",
  staff: parent === null ? null : address,
  title: null,
  model: null,
  lit: false,
  reportSource: parent === null ? null : "label",
  doing: null,
  work: null,
  waiting: false,
  stateName: null,
  stateLabel: null,
  shown: "idle",
});

const flow = (): FlowGraph => ({
  generatedMs: 0,
  nodes: [node("p", null), node("a", "p"), node("b", "a"), node("d", "p")],
  links: [
    { from: "p", to: "a", lit: false },
    { from: "a", to: "b", lit: false },
    { from: "p", to: "d", lit: false },
  ],
});

const addresses = (groups: readonly InstanceGroup[]): string[] =>
  groups.flatMap((group) => [
    ...(group.parent === null ? [] : [group.parent.address]),
    ...group.children.flatMap(function walk(child): string[] {
      return [child.address, ...child.children.flatMap(walk)];
    }),
  ]);

test("begin_end_hides_the_address_and_its_subtree", () => {
  // `ended` 由 `endingWith` / `endingWithParents` 算好，含被连带结束的下级。
  const pending = beginEnd(NO_ENDS, ["a", "b", "c"]);
  assert.deepEqual([...pending], ["a", "b", "c"]);

  const shownTree = visibleTree(tree(), pending);
  assert.deepEqual(addresses(shownTree), ["p", "d"]);
  assert.deepEqual(visibleTerminals([terminal("a"), terminal("b"), terminal("c"), terminal("d")], pending).map((t) => t.address), ["d"]);

  const shownFlow = visibleFlow(flow(), pending);
  assert.deepEqual(shownFlow.nodes.map((n) => n.address), ["p", "d"]);
  assert.deepEqual(shownFlow.links.map((l) => `${l.from}>${l.to}`), ["p>d"]);
});

test("begin_end_is_idempotent_so_a_second_click_does_not_rerender", () => {
  const pending = beginEnd(NO_ENDS, ["a"]);
  assert.equal(beginEnd(pending, ["a"]), pending);
});

test("failed_end_restores_the_rows_in_the_same_load", () => {
  const groups = tree();
  const pending = beginEnd(NO_ENDS, ["a", "b", "c"]);
  assert.equal(visibleTree(groups, pending) === groups, false);

  const restored = failedEnd(pending, ["a", "b", "c"]);
  assert.equal(restored.size, 0);
  assert.equal(visibleTree(groups, restored), groups);
  const graph = flow();
  assert.equal(visibleFlow(graph, restored), graph);
});

test("a_refresh_that_still_lists_an_ending_address_does_not_bring_it_back", () => {
  // 结束前发出的轮询响应带着旧列表：集合还在，渲染时必须继续过滤。
  const pending = beginEnd(NO_ENDS, ["a", "b", "c"]);
  const stale = instances(["a", "d"], tree());
  assert.equal(stale.terminals.length, 2);
  assert.deepEqual(visibleTerminals(stale.terminals, pending).map((t) => t.address), ["d"]);
  assert.deepEqual(addresses(visibleTree(stale.tree, pending)), ["p", "d"]);
  assert.deepEqual(visibleFlow(flow(), pending).nodes.map((n) => n.address), ["p", "d"]);
});

test("a_nested_node_is_pruned_even_when_its_parent_keeps_its_children_count", () => {
  // 结束 alice 下面的 t15a：t14m 只有一个孩子变了，孩子数量却没变。
  const groups: InstanceGroup[] = [
    {
      parent: { address: "p", name: "p", agent: "pi", status: "idle", state: "idle", where: "", present: true },
      children: [
        { address: "a", children: [{ address: "b", children: [{ address: "c", children: [] }] }, { address: "e", children: [] }] },
        { address: "d", children: [] },
      ],
    },
  ];
  assert.deepEqual(addresses(visibleTree(groups, beginEnd(NO_ENDS, ["c"]))), ["p", "a", "b", "e", "d"]);
  assert.deepEqual(addresses(visibleTree(groups, beginEnd(NO_ENDS, ["b", "c"]))), ["p", "a", "e", "d"]);
  // 组头本身没变、里面的孩子变了，也要换掉组。
  assert.deepEqual(addresses(visibleTree(groups, beginEnd(NO_ENDS, ["d"]))), ["p", "a", "b", "c", "e"]);
});

test("confirm_keeps_only_the_addresses_the_fresh_data_still_lists", () => {
  const pending = beginEnd(NO_ENDS, ["a", "d"]);
  assert.deepEqual([...confirmEnds(pending, new Set(["d"]))], ["d"]);
  // 刷新后数据里没有这些地址了：放出来，之后不再过滤（数据本身已经不列它们）。
  const gone = confirmEnds(pending, new Set());
  assert.equal(gone.size, 0);
  const fresh = instances(["d"], tree());
  assert.equal(visibleTerminals(fresh.terminals, gone).length, 1);
  const graph = flow();
  assert.equal(visibleFlow(graph, gone), graph);
});

test("both_sides_must_stop_listing_an_address_before_it_counts_as_ended", () => {
  const pending = beginEnd(NO_ENDS, ["a"]);
  // 协作图先刷新（新数据没有 a），左栏还是旧数据：还在集合里，免得协作图页先放出来。
  const afterFlow = confirmEnds(pending, stillShown(presentAddresses(instances(["a"], tree())), flowPresent(flow())));
  assert.deepEqual([...afterFlow], ["a"]);
  // 左栏也刷新了（树里已经没有 a）：两侧都没有 a，结束确认。
  const fresh = instances(["d"], []);
  const afterBoth = confirmEnds(afterFlow, stillShown(presentAddresses(fresh), new Set(["p", "d"])));
  assert.equal(afterBoth.size, 0);
  // 某一侧没挂载（`null`）时只看有数据的那侧。
  assert.deepEqual([...stillShown(new Set(["d"]), null)], ["d"]);
  // 协作图挂载着、但没列这个地址：并集，左栏还列着就继续藏（§4.8）。
  assert.deepEqual([...stillShown(new Set(["a"]), new Set())], ["a"]);
  assert.deepEqual([...stillShown(new Set(), new Set(["a"]))], ["a"]);
});

test("a_mounted_flow_graph_that_does_not_list_the_address_keeps_it_hidden", () => {
  // 协作图挂载着（`flow` 不是 `null`）但不列 a（例如 a 是终端行，不在图里）：
  // 并集语义下左栏还列着 a，集合里就得留着，否则左栏的行会提前放出来。
  const pending = beginEnd(NO_ENDS, ["a"]);
  const left = presentAddresses(instances(["a"], tree()));
  const afterFlow = confirmEnds(pending, stillShown(left, new Set(["p", "d"])));
  assert.deepEqual([...afterFlow], ["a"]);
  // 左栏也不再列 a 了才放出来。
  const afterBoth = confirmEnds(afterFlow, stillShown(presentAddresses(instances(["d"], [])), new Set(["p", "d"])));
  assert.equal(afterBoth.size, 0);
});

test("a page shell counts as listed, so ending it is not confirmed until the shell list drops it", () => {
  const withShell = (has: boolean): Instances => ({
    terminals: [],
    tree: [],
    shells: has ? [terminal("t9")] : [],
  });
  const pending = beginEnd(NO_ENDS, ["t9"]);
  // 刚点下去：`shells` 里还列着，集合不能放它出来（左栏「Shell」一组要继续藏）。
  assert.deepEqual([...confirmEnds(pending, presentAddresses(withShell(true)))], ["t9"]);
  // 真结束了：`shells` 里没有了，集合可以清掉。
  assert.equal(confirmEnds(pending, presentAddresses(withShell(false))).size, 0);
});

test("an address that is already ending is not ended a second time", () => {
  // V2 评审 P3：左栏点了「退出」，紧接着又点面板的关闭按钮——第二次 kill 只会得到 409 和一条常驻错误提示。
  assert.equal(endRequest(new Set(["t1"]), "t1", ["t1"]), null);
  // 没在结束：要藏的就是这次会结束的地址；`ended` 漏了自己时补上。
  assert.deepEqual(endRequest(NO_ENDS, "t1", ["t1", "t2"]), ["t1", "t2"]);
  assert.deepEqual(endRequest(NO_ENDS, "t1", ["t2"]), ["t1", "t2"]);
  // 只看被点的那一个：它的下级正在结束，不妨碍结束它自己。
  assert.deepEqual(endRequest(new Set(["t2"]), "t1", ["t1", "t2"]), ["t1", "t2"]);
});
