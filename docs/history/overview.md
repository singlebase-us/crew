> PLAN §4.0 在 2026-11-27 瘦身前的原文（基于 `0d7c74e`），原样保留作历史记录：不再维护，里面的路径、测试名、行号可能已经过时。现行契约见 `docs/PLAN.md` §4.0。

### 4.0 总览

| 阶段 | 内容 | 依赖 | 可并行 |
|---|---|---|---|
| P1 | 数据层、`crew staff`、`crew lint` | — | P1 内的 T1.3–T1.6 可以在 T1.2 之后并行 |
| P2 | `crew hire`、`crew handoff`、`crew agents` | P1 | 三个任务互相独立 |
| P3 | 启动适配与 `crew run` | P1；T3.2 依赖 T2.3 的能力表 | 可以和 P4 并行 |
| P4 | `crew mem`：把关、日志、撤销 | P1（memory、memlog、锁） | 可以和 P2、P3 并行 |
| P5 | `crew mcp` | P4（写操作）、P3（适配层注册 MCP） | T5.1 在 P1 之后就能开始 |
| S1 | `crew serve` 只读（§4.6），已合并 | P1–P5 | — |
| S2 | 写入（§4.7）、在岗实例父子树（§4.8）、实时预览编辑（§4.9），已合并（`776281e`） | S1 | — |
| ~~S3~~ | 派活、看屏幕、发消息：**不做**（用户 2026-11-23 决定） | — | — |
| W0 | 实测 Windows 原生 hc，列出与 Linux 版的差异（§4.10），已完成（2026-11-23） | — | — |
| W1 | crew 库原生 Windows 移植（§4.11）：W1a Windows 编译与测试基础 → W1b 系统提示文件 → W1c 环境变量走 `hc connect` → W1d 命令行预算与 codex；Linux / macOS 行为不变 | W0 | 与 D1 的 Linux / WSL 部分并行 |
| D1 | `desktop/` Tauri 外壳：本机模式 + WSL 模式（§4.12） | S1；Windows 本机模式还依赖 W1 | Linux / WSL 模式现在就能做 |
| ~~SK~~ | 安装 crew 自带的 skill（§4.13，DESIGN 第 18 条）：**已撤销**（用户 2026-11-24 决定，skill 由用户自行安装） | — | — |
| RV | `crew revive`：机器 / WSL 重启后把员工接回原会话（§4.15） | P3 | 与其他阶段独立 |
| FL1 | 网页「协作图」第一期：专用接口 `/api/flow/graph`（FL1a，senior-be）+ 页面画父子、状态与高亮路径（FL1b fe-dev、FL1c ui-designer）（§4.16，DESIGN 第 20 条） | §4.14 | FL1a 先合并；FL1b 可同时开工 |
| FL2 | `/api/flow/activity`：只读 agent 会话文件，给出消息连线与活动日志（§4.17） | RV（复用会话定位）；FL1a 的 `flow::node_set` | 解析部分与 FL1 并行；前端遇 404 退回第一期 |
| MI | 记忆「索引常驻、正文按需取」（§4.19，DESIGN 第 8 条，ADR 0001）：MI1 只读兼容 + 相似库 → MI2 写入路径 → MI3 注入索引 → MI4 网页 → MI5 数据整理 | P4、P5、S2 | **MI2 必须等所有在岗员工换上 MI1 的二进制后才能合并**；MI3、MI4 在 MI2 之后可以并行 |
| AC | `crew accept`：验收时打 label，不下岗（§4.21；存交接与两条交接提示已由 §4.22 取消） | RG（§4.18） | 与其他阶段独立 |
| DH | 取消交接：删 handoff 模块、`crew handoff`、MCP 工具、注入段、网页页、lint 检查，`crew accept` 不再存交接（§4.22，DESIGN 第 23 条） | AC；提交 4 与 §4.20 第三步的第 1 个提交协调顺序 | 提交 1 与 2 可并行 |

顺序和建议一致，只调整一处：**P4 不必等 P3**。记忆的读取和注入在 P1 就写完了，`crew mem` 只依赖 P1 的模型、日志和锁。并行可以缩短关键路径。

**S3 不做**（DESIGN 第 12 条）：网页不派活、不看屏幕、不发消息；派活用 `crew run`，看屏幕和发消息用 hc。`src/serve/` 不增加上岗、读屏、发消息的接口，`src/hc.rs` 也不为网页增加 `hc read` / `hc send` 的封装。验证：`git grep -nE 'run::launch|hc::run\(' -- src/serve/` 无输出；`grep -n '^pub fn' src/hc.rs` 里没有 `read` / `send`。

**S 的未排期项**（草稿里列在 S1，现在没做，也不属于 W / D）：在岗状态用 SSE 推送（现在前端每 3 秒轮询 `/api/instances`）；`crew` 不带参数等同 `crew serve`（现在不带参数是用法错误，exit 2）。做之前先在这里写成任务。

**macOS**：走 unix 代码路径，目前没有机器实测，也没有排任务；有 macOS 机器时补一个只跑根目录三条检查命令和 `crew serve` 冒烟的任务。

每个阶段单独成一个分支、单独合并；每个任务一个或几个提交。

**通用验收（每个任务都必须满足，下文不再重复）**：

```bash
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test   # 全部 exit 0
git grep -n 'home_dir\|"\.crew"' -- tests/   # 无输出：测试不碰真实 home
```

规模估计按新增和修改的 Rust 行数算（含测试）：S < 150，M 150–400，L 400–800。

派活：`senior-be`（claude）负责边界模糊、正确性敏感或要实测外部工具的任务；`junior-be`（codex 沙箱）负责输入输出都写清楚的实现。codex 沙箱里 `.git` 只读，junior-be 的改动由 Commander 代为提交。
