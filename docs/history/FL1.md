> PLAN §4.16 在 2026-11-27 瘦身前的原文（基于 `0d7c74e`），原样保留作历史记录：不再维护，里面的路径、测试名、行号可能已经过时。现行契约见 `docs/PLAN.md` §4.16。

### 4.16 FL1：协作图第一期（专用接口 `/api/flow/graph` + 页面）

用户 2026-11-25 提出需求：在网页里看到「谁派给谁、谁在干活」，参考 herdr mod agent-flow（MarcozVD/herdr-agent-flow，MIT，commit `1201a7c`）。分两期并行推进（DESIGN 第 20 条）：

- 第一期新增协作图专用的只读接口 `GET /api/flow/graph`，再做页面，画父子关系和状态。
- 第二期（§4.17）新增同族接口 `GET /api/flow/activity`，画消息连线和活动日志。

用户拍板（2026-11-25）：模型等节点字段由**一个专用接口一次给齐**。不逐个请求 `/api/staff/<name>`，也不改 `crew staff --json`。所以第一期也有 Rust 改动。

#### 分工与合并顺序

| 子任务 | 内容 | 谁 | 依赖 |
|---|---|---|---|
| FL1a | `src/flow/graph.rs` 的 `graph`、`src/agent/mod.rs` 的 `AgentKind::from_hc_agent`、`/api/flow/graph` 路由与测试 | senior-be | — |
| FL1b | 页面骨架、数据 hook、`model.ts`、`ported/shapes.ts`（FL3 已删，见「布局」）、`make web-test` 与前端单元测试 | fe-dev（本次用 claude-opus-5-5 + `--thinking high`） | 按下面的 JSON 先写类型，可以和 FL1a 同时开工；**FL1a 先合并** |
| FL1c | 视觉层：`web/src/flow/view/*`，`app.css` 的 flow 段与 `--flow-*` token | ui-designer | FL1b 的骨架提交 |
| 评审 | FL1b、FL1c 由 senior-fe 评审；FL1a 由 architect 复核接口是否与本节一致 | senior-fe、architect | — |

为什么 graph 和 activity 拆成两个接口，而不是让 `/api/flow` 先只返回节点、第二期再往里加字段：

- 两者成本不同。graph 只调 hc、读 profile，3 秒轮询一次也很便宜；activity 要读会话文件，有字节上限（§4.17），5 秒轮询一次。
- 失败互不牵连。读会话出错时，图照常画。
- 两期在后端改的函数不重叠。前端拿到 `/api/flow/activity` 的 404 时就不画连线和日志，所以 FL2 合并前后页面都能用。

两个接口同族（前缀都是 `/api/flow/`），节点集合由同一个函数 `flow::node_set` 算出，地址可以直接对上。

#### 接口：`GET /api/flow/graph`

无参数。和其他接口一样，先过 `serve::guard`（校验 token、Host、Origin）。没有对应的 CLI 命令，这一点和 `/api/instances` 相同；它是网页专用的视图，结构变化按接口变更处理。

```json
{
  "generated_ms": 1764036000000,
  "nodes": [
    {"address": "t12j", "kind": "root", "parent": null, "present": true, "cycle": false,
     "name": null, "where": "crew-rs / Leader", "agent": "pi", "state": "live", "status": "done",
     "staff": null, "title": null, "model": null},
    {"address": "t14m", "kind": "staff", "parent": "t12j", "present": true, "cycle": false,
     "name": "architect-agent-flow", "where": "crew-rs / 2", "agent": "pi", "state": "live", "status": "working",
     "staff": "architect", "title": "架构师", "model": "claude-opus-5-5"}
  ],
  "others": [
    {"address": "t20a", "parent": "t14m", "kind": "terminal", "name": "dev-server", "agent": null, "state": "live", "where": "crew-rs / 3"},
    {"address": "t21b", "parent": "t14m", "kind": "agent_not_crew", "name": null, "agent": "claude", "state": "live", "where": "crew-rs / 4"}
  ]
}
```

**`nodes`**：由 `instances::list()`（§4.8，即 `/api/instances` 的同一份数据）展平而来，父子关系、组头、`present` 和防环都复用 `instances::tree`，不重写。

- `kind = "staff"`：`terminals` 里的每个 crew 实例，也就是带 label `crew=1` 的终端。`parent` 是它在树上的父节点地址。环被断开的节点，或没有父节点的节点，`parent` 为 `null`、`cycle` 照 §4.8 填。
- `kind = "root"`：`tree[].parent` 中地址非空的组头，例如 Commander 这类不是 crew 启动的终端。`parent` 为 `null`；`staff`、`title`、`model` 为 `null`。`present: false` 时，除 `address` 以外的终端字段都是 `null`。
- `name`、`where`、`agent`、`state`、`status` 是 hc 的原样值。`status` 不做归一：前端把 `working`、`blocked`、`done`、`idle` 以外的值和 `null` 都按 `idle` 画（`model.ts`）。
- `staff`：取自 hc label `crew.staff`（`hc::get_terminal`，`src/hc.rs:242`），不再按实例名推断。hc 不会改已有终端的 label，所以按地址缓存在 `crew serve` 进程内存里，终端从 `hc ls` 消失后删除缓存；`hc get` 失败的不缓存，下次请求重试，这次 `staff`、`title`、`model` 为 `null`。
- `title`、`model`：用 `Profile::load_all(home)` 按员工名查找。**不按当前项目的 scope 过滤**，因为实例在岗就说明它在某个项目里启动过。`model` 是 profile 配置的模型；profile 里没写（用 agent 默认模型）或员工已归档时为 `null`。第二期 activity 会给出会话里实际在用的模型，前端优先显示那个（§4.17）。profile 每次请求都重新读：文件只有几十个且都很小，读完就能看到刚改的头衔。

**`others`**：挂在节点下、本身不是节点的终端，只列 `hc ls --json --all` 里 `parent` 是某个节点、并且 `state = live` 的终端。不读这些终端的会话。

- `kind = "agent_not_crew"`：`AgentKind::from_hc_agent(agent)` 能识别为 pi、claude 或 codex，但这个终端没有 `crew=1`。按用户规定（DESIGN 第 3 条），员工一律经 `crew run` 上岗，所以这是**违规提示**，不是正常形态。界面标「非 crew 启动」，并用 blocked 色加字形显示。
- `kind = "terminal"`：其余终端，例如 dev server、构建任务。
- `hc ls --json --all` 失败时，`others` 为 `null`（表示未知），组头的 `present` 也是 `null`（同 §4.8），`nodes` 照常返回。

**错误**：`hc ls --json --label crew=1` 失败时，返回 502 和 `{"error","hint"}`，与 `/api/instances` 相同。

**兼容矩阵**：

- `/api/instances`、`/api/staff`、`/api/staff/<name>`、`crew staff --json` 都**不变**。
- 左栏仍然轮询 `/api/instances`，`web/src/shell/Instances.tsx` 的 `staffOfInstance` 不动。
- `/api/flow/graph` 只有协作图页一个调用方，没有旧数据要兼容，也不需要灰度。
- 回滚：去掉路由，协作图页显示接口错误，其他页面不受影响。

**代码归属**：

| 位置 | 内容 |
|---|---|
| `src/agent/mod.rs` | `AgentKind::from_hc_agent(&str) -> Option<AgentKind>`，agent 名只出现在 `src/agent/` |
| `src/flow/`（`nodes.rs`、`graph.rs`） | `pub fn node_set(instances: &Value) -> Vec<NodeRef>` 和 `pub fn graph(instances: &Value, all: Option<&Value>, labels: &mut LabelCache, profiles: &[Profile]) -> Value`，纯组装，不调 hc |
| `src/serve/mod.rs` | `(Get, "/api/flow/graph")`：调 `instances::list()` 和 `hc::list_all_terminals()`，按需调 `hc::get_terminal` 补齐 `LabelCache`，然后调 `flow::graph`，只做路由 |

#### 页面

**节点**：`nodes` 里的每一项。普通终端和 `agent_not_crew` 列在图下方的 `#flow-others`，不进图。

**布局**（纯计算，同样的输入得到同样的输出，不用随机数）。FL3（2026-11-25）起由 `@dagrejs/dagre` 摆坐标，唯一调用点是 `web/src/flow/model.ts` 的 `layoutFlow()`；原来从 agent-flow 移植的 `ported/shapes.ts` 已删除。

- **树**：从左到右分层（`rankdir: LR`），一层一列，只按父子边排层；父不在图上的节点当根。
- **阶段**：同样从左到右分层，每个团队（根下面的一棵子树）是 dagre 的一个子图，画成一条泳道。同一团队内的消息连线也作为排层约束，收到消息的成员排在发送者右边；会让约束成环的消息（回头的消息）不加，不推进列。经过根或跨团队的消息不算步骤（它们会把整条泳道往右推，各泳道就不再从同一列开始）。没有消息连线时退化为按层级分列。
- 父子线沿 dagre 的拐点走（`Shape.bends`，纯函数 `treeRoute()` 展开成正交折线）：竖直段只落在列间空隙，跨多列的长边经过 dagre 插的占位点，所以父子线不穿过中间列的节点（消息约束把子节点推远时最容易出现这种长边）。列间距 `RANK_GAP` = 80 px，给 `×N` 胶囊留位置。
- 名字 `tree`、`stages` 和 `localStorage` 键 `crew.flow.layout` 不变，老用户的选择继续有效。切换按钮默认选「树」。

**交互**：

- 点 `kind = staff` 的节点，跳到 `#staff/<staff>`。根节点不跳转，悬停时显示 `where` 和地址。
- 高亮：从 `status = working` 的节点所在的根，到它自己的整条父链（节点和边都算），加上 `lit` 类；多个节点在工作时取并集。
- 路由 `#flow`：`web/src/hooks.ts` 的 `Route` 加一项 `{ kind: "flow" }`，`parseHash`、`routeHash` 同步修改；顶栏加入口。
- 只在 `#flow` 页、并且 `document.visibilityState = "visible"` 时，每 3 秒请求一次 `/api/flow/graph`，请求在途时跳过下一次（同 `App.tsx` 的 `instancesInFlight`）。
- 第二期的消息连线、活动日志、`≈` 标记、「⚠ 格式已变化」的位置在第一期就留好，先显示空状态。
- **消息线（FL3，用户 2026-11-25 拍板）**：父子线和消息线混在一起太乱，所以**默认不画消息线**，只画父子实线和蓝色工作路径。
  - 三态开关 `#flow-msg-mode`：「不画」「悬停时」（默认）「全部」，存进 `localStorage`，键名 `crew.flow.messages`。
  - 悬停或键盘聚焦一个节点：它和一跳邻居（父、子、和它互发过消息的节点）保持不透明，其余变淡；「悬停时」「全部」模式下画出与它相关的消息线。离开节点后保留约 300 ms，方便把鼠标移到次数胶囊上读提示。
  - 消息线是实线曲线，父子线是正交折线；消息从节点左右两侧偏上 / 偏下的专用端口进出，不和父子线重合。线宽 `min(1 + log2(次数) × 0.9, 4)`，颜色按新旧（`--flow-msg-hot|warm|cold`），带箭头和 `×N` 胶囊。画哪些线由纯函数 `messageEdges(flow, focus, mode)`（`model.ts`）决定，有单元测试。
  - 胶囊位置由 `placePills()` 统一算：次数多的先占位，每个胶囊沿自己的曲线依次试 `PILL_TRIES`（中点优先），避开已放的胶囊和节点；都放不开时取重叠面积最小的位置。曲线由 `msgCurve()` 自己算（不用 xyflow 的 `getBezierPath`），胶囊才能保证落在线上。
  - 节点的连接点位置同时写进节点数据的 `handles`：受控节点每次换对象，xyflow 会丢掉量过的连接点、等重新测量才画线，悬停一变整图的线会闪一帧；直接给出位置，线不依赖测量。
  - 读屏与键盘：节点可 Tab 聚焦，`aria-label` 带消息摘要（如「收 ← Commander ×3」）；「不画」模式下图下方列出全部消息（`#flow-msg-list`）。
  - `prefers-reduced-motion: reduce` 时去掉变淡与线条的过渡。

#### 前端代码结构

在 §4.14 的约定之上：

| 路径 | 内容 | 谁写 |
|---|---|---|
| `web/src/pages/FlowPage.tsx` | 页面骨架：布局切换，图、活动日志、其他终端三块，加载与错误状态 | fe-dev |
| `web/src/flow/useFlow.ts` | 数据 hook：轮询 `/api/flow/graph`（3 秒）和 `/api/flow/activity`（5 秒，§4.17），合并成 `FlowGraph` | fe-dev |
| `web/src/flow/model.ts` | 纯计算：`FlowGraph` 类型（数据层和视觉层之间唯一的契约）、状态归一与排序（blocked → working → done → idle，同 agent-flow）、高亮路径、连线新旧分档 | fe-dev |
| `web/src/flow/model.test.ts`、`web/src/flow/shapes.test.ts` | `node --test` 单元测试（见「验收」）；`shapes.test.ts` 测 `layoutFlow()` 这个 dagre 适配器 | fe-dev |
| `web/src/flow/view/*.tsx` | 视觉层：React Flow 的自定义节点与边、图例、消息列表、活动日志条目、`≈`、「⚠ 格式已变化」「非 crew 启动」标记、动效 | ui-designer |
| `web/src/app.css` 的 `/* == flow == */` 段，以及 `:root` 里的 `--flow-*` 变量 | 协作图的样式与配色 token | ui-designer |
| `web/src/api/types.ts`、`endpoints.ts`、`hooks.ts`、`shell/*`、`App.tsx` | 共享文件：`FlowGraphReply`、`FlowActivityReply` 类型，`api.flowGraph()`、`api.flowActivity()`，`#flow` 路由，顶栏入口 | fe-dev |
| `Makefile`、`tsconfig.json`、`AGENTS.md` 的「格式与静态检查」 | 新增 `web-test` 目标并放进 `check`；`tsconfig.json` 开 `allowImportingTsExtensions`；AGENTS.md 的检查清单加上 `make web-test` | fe-dev（AGENTS.md 由 Commander 确认） |

- **依赖方向**：
  - `view/*` 只接收 props（`FlowGraph` 和布局结果），不发请求，不 import `useFlow`。
  - `model.ts` 不 import React、`@xyflow/react`，不碰 DOM（可以 import `@dagrejs/dagre`）。
  - 改 `FlowGraph` 的字段要 fe-dev 和 ui-designer 都同意，并由 senior-fe 评审。
  - 检查：`git grep -nE "from \"(react|@xyflow|\.\./view)" -- web/src/flow/model.ts` 无输出；`git grep -n useFlow -- web/src/flow/view/` 无输出。
- **给 `node --test` 的约束**：
  - `model.ts` 和测试之间互相 import 时写 `.ts` 后缀（例如 `import { layoutFlow } from "./model.ts"`）；npm 包（`@dagrejs/dagre`）按包名 import，Node 按 `exports` 解析到 ESM 产物。
  - 从 `web/src/flow/` 以外只能 `import type`，例如 `import type { FlowGraphReply } from "../api/types"`。`verbatimModuleSyntax` 保证这类 import 会被整行擦掉。
  - 只用可擦除的类型语法（不用 `enum`、`namespace`、参数属性）。
  - 违反任何一条，`make web-test` 都会在 Node 加载模块时失败，这就是机械检查。
  - 不在 tsconfig 里全局开 `erasableSyntaxOnly`：`web/src/editor/livepreview.ts` 用了参数属性，开了以后 tsc 报 6 处 TS1294（本机已实测）。
- **共享文件**：
  - ui-designer 只改 `view/` 和 `app.css` 的 flow 段；新加的 token 一律用 `--flow-` 前缀。
  - 需要改共享文件时，ui-designer 告诉 fe-dev，由 fe-dev 改。
  - 两人都要改 `FlowPage.tsx` 时，fe-dev 先提交骨架，ui-designer 在骨架之上只替换视觉组件。
- **CSP 不放宽**：
  - 节点坐标由 React Flow 写进 `style`（CSSOM，CSP 不拦）；我们自己的代码只用 `style` 传 CSS 变量（线宽 `--msg-w`、胶囊位置 `--x` / `--y`、画布高度 `--flow-h`），其余写进 `app.css`。只 import `@xyflow/react/dist/base.css`，颜色在 `app.css` 用 `--xy-*` 覆盖成主题 token。首页（nonce CSP）实测 0 违规。
  - 动效只用 `app.css` 里的 CSS transition 和 animation，`prefers-reduced-motion: reduce` 时关掉（审美基线方向 A：120ms）。
  - 不用 `innerHTML`，不加内联脚本，不拆 chunk。
- **颜色**沿用审美基线：working `#58A6FF`、idle `#8B949E`、blocked `#F0883E`、done `#3FB950`。状态色一定和字形一起出现，不能只靠颜色区分；暗、亮两套主题都要有。具体 token 由 ui-designer 定，写在 `app.css` 里。

#### 移植代码的许可（FL3 撤销）

FL1 曾把 agent-flow（MIT）的 `shapes.js` 移植到 `web/src/flow/ported/`，并由 `web/vite.config.ts` 的 `ported()` 把它的 `LICENSE` 写进 `web/LICENSES.txt`。FL3 换成 dagre 后，`ported/` 和 `ported()` 一起删除，产物里不再有移植代码。`tests/web_bundle.rs` 的 `licenses_cover_ported_agent_flow` 改为 `licenses_cover_flow_libraries`，断言 `LICENSES.txt` 含 `==== @xyflow/react@` 和 `==== @dagrejs/dagre@`。

#### 依赖

FL3 起新增 `@xyflow/react`、`@dagrejs/dagre`（理由与不选的替代见 §2）；不新增 crate。原来「SVG 由 React 直接画、不用图形库」的决定由用户 2026-11-25 推翻：自绘 SVG 749 行、布局与走线没有测试，默认画全部消息线又太乱；调研实测 React Flow 不拆 chunk、CSP 下 0 违规。
- 单元测试用 Node 内置的 `node:test`、`node:assert`，类型来自已有的 dev 依赖 `@types/node`（`tsconfig.json` 已有 `"types": [..., "node"]`）。不选 vitest：它是新依赖，而这里要测的只是纯函数。

#### 验收

- **FL1a（Rust）**：
  - 单元测试：
    - `flow::tests::graph_staff_from_label_not_instance_name`
    - `flow::tests::graph_model_from_profile_regardless_of_project_scope`
    - `flow::tests::graph_missing_profile_keeps_staff_null_title`
    - `flow::tests::graph_flattens_instances_tree_with_cycle_flag`
    - `flow::tests::others_flags_agent_without_crew_label`
    - `flow::tests::labels_cached_per_address`
    - `agent::tests::from_hc_agent_recognizes_three_agents`
  - 集成测试 `tests/serve_flow.rs`，假 hc 用 `FAKE_HC_LS_REPLY`、`FAKE_HC_LS_ALL_REPLY`、`FAKE_HC_GET_DIR`（§5.3）：
    - `flow_graph_full_json`：断言完整 JSON，含一个根、两层员工、一个 `terminal`、一个 `agent_not_crew`；
    - `flow_graph_all_list_failure_keeps_nodes`；
    - `flow_graph_hc_failure_returns_502_with_hint`；
    - `flow_graph_requires_token`。
- **FL1b（前端单元测试）**：`make web-test`，即 `node --experimental-strip-types --test 'web/src/flow/*.test.ts'` exit 0。这个标志让 `package.json` `engines` 的下限 Node 22.12 也能跑；本机 Node 24.14 实测带不带都通过。测试名：
  - `web/src/flow/shapes.test.ts`（FL3 起测 dagre 适配器）：
    - `tree_parent_left_of_children`
    - `tree_same_input_same_output`
    - `tree_unknown_parent_is_root`
    - `tree_no_overlap_with_45_nodes`
    - `stages_one_lane_per_team`
    - `stages_lane_contains_its_members`
    - `stages_message_puts_receiver_right_of_sender`
    - `stages_back_message_is_not_a_step`
    - `stages_no_overlap_with_45_nodes`
    - `tree_lines_do_not_cross_nodes_with_45_nodes`
    - `stages_lines_do_not_cross_nodes_with_45_nodes`
  - `web/src/flow/model.test.ts`：
    - `unknown_status_drawn_as_idle`
    - `status_rank_blocked_working_done_idle`
    - `lit_path_from_root_to_working`
    - `lit_path_union_of_working_nodes`
    - `edge_age_buckets_90s_and_10min`
    - `activity_missing_means_no_edges`
    - `message_edges_off_draws_nothing`
    - `message_edges_hover_only_touching_focus`
    - `message_edges_all_draws_every_message`
    - `message_edge_width_log_scaled_capped_at_4`
    - `message_mode_defaults_to_hover`
    - `neighbours_are_parent_children_and_peers`
    - `pills_avoid_each_other_on_crossing_curves`
    - `pills_take_least_overlap_when_nowhere_is_free`
    - `pills_stay_on_their_curve_and_skip_nodes`
- **通用**：
  - `make web`、`pnpm exec tsc --noEmit`、`make web-test` 都 exit 0；
  - `tests/web_bundle.rs` 现有的 CSP 测试（`index_html_has_no_inline_script`、`index_html_has_no_inline_attributes` 等）和 `licenses_cover_flow_libraries` 通过；
  - `make check` exit 0（`check` 依赖已包含 `web-test`）；
  - 上面两条依赖方向的 `git grep` 无输出。
- **verify-crew**：实跑并截图，证据写在仓库外。新增的稳定句柄写进 `.claude/skills/verify-crew/SKILL.md` 的句柄表，由 fe-dev 负责：
  - `#flow`
  - `#flow .node[data-address="t14m"]`（员工节点另带 `data-staff`；FL3 起是 React Flow 节点里的 `div`，不再在 `svg` 里）
  - `.node.lit`
  - `.edge[data-from][data-to]`
  - `#flow-layout button[data-layout="tree"|"stages"]`
  - `#flow-msg-mode button[data-mode="off"|"hover"|"all"]`、`#flow-msg-list`（FL3）
  - `#flow-log .entry`
  - `#flow-others .row[data-kind]`
  - `.flow-dock .dock-tab[data-tab]`、`.flow-dock .dock-toggle`、`#flow-fullscreen`（2026-11-26：活动日志与其他终端收进图下方默认收起的停靠栏，`#flow-log`、`#flow-others` 不在当前页时 `hidden`；全屏只在页面内用 fixed 铺满视口，不用 Fullscreen API——用户 2026-11-26 要求）

  截图至少要有：树、阶段、一个 working 员工的高亮路径、暗色和亮色主题各一张、点节点跳到员工详情、一条 `agent_not_crew`。第二期另加：消息连线、日志里的 `×N`、一个「⚠ 格式已变化」节点。
- **审美**：ui-designer 对照 `/home/p3g4s/crew-rs-runs/gui-aesthetic/report.md` 自评，senior-fe 评审，Commander 看截图验收。

#### 规则落地：员工一律经 `crew run` 上岗

依据 DESIGN 第 3 条。下面两个文件不在 FL1 的范围内，由 Commander 另派人改：

- **`prompts/protocol.md`**：第 11 行「不启动子 agent」已经覆盖员工这一侧，但读起来可能只指 agent 自带的子 agent 工具。建议改成「不启动子 agent：不用 agent 自带的子 agent 工具，也不用 `hc run` 起 pi / claude / codex；需要人手时回报 Commander」。
  - `hc run --bg` 跑构建、测试、dev server 仍然允许（teamup 第 170 行要求成员这样跑慢命令），新措辞不要误伤。
  - `prompts/profile.md`（档案模板）里也有「不启动子 agent」，措辞一起改。
  - 测试按 `BUILTIN_PROTOCOL`（`src/prompt.rs:16`，`include_str!`）比对，没有写死这句：`grep -rln '不启动子 agent' tests/ src/` 无输出，所以一般不用改测试。但用户的 `<CREW_HOME>/protocol.md` 覆盖文件不会自动更新，要提醒用户手工同步。
- **`skills/teamup/SKILL.md`**：
  - 第 30 行「上岗」后面补一句：「员工一律 `crew run` 上岗（重启后用 `crew revive`）；不要用 `hc run` 直接起 pi / claude / codex 当员工或帮手。这样起的终端没有 crew label，协作图会把它列为『非 crew 启动』」。
  - 第 170 行的 `hc run --bg` 只用于非 agent 的后台命令，写明这一点。
  - 改完把 `version` 从 `2.4.2` 升到 `2.4.3`（AGENTS.md：改了内容就升 version）。
- 检查：改完后，`grep -n 'hc run' skills/teamup/SKILL.md` 的每一处都是 `--bg` 后台命令，或者是禁止用法的说明。

#### 风险与未验证项

- `others` 只看节点的直接子终端。孙辈终端，例如违规 agent 又起的终端，不在图上。
- 用户在自己的终端里前台运行 `crew run <staff>`（不带 `--task`，teamup 第 263 行允许）时不经过 hc，没有 crew label。如果这个终端恰好是某个节点的子终端，会被标成「非 crew 启动」。这是罕见的误报，界面悬停提示里写明「或前台 `crew run`」。
- hc 的 `agent` 字段是 hc 在终端里检测到的前台程序，不是 argv。本机实测（hc ls --json --all 加 hc get）：live 终端里 argv 为 `/usr/bin/zsh` 的 Commander 和 argv 为 `/usr/bin/env …` 的 crew 实例都报 `pi`，已结束的 crew 实例报 `env`。所以 `others` 只看 live 终端，按 `agent` 判断是否为 agent，不看 argv。claude、codex 的取值未实测（本机没有在线的），`from_hc_agent` 的测试用例按 FL1a 实测的值来写。
