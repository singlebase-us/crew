# ADR 0011：改动视图的后端——`crew serve` 只读提供实例 worktree 的未提交改动与本分支历史

- 状态：**已接受（2026-12-10）**。出处：Commander 2026-12-10 经 hc 转达用户的决定——范围选 A（覆盖左栏里全部实例，每个实例按它自己的 `crew.project` 校验）；`/mnt/c` 不特殊处理，作为已知限制；diff 原样显示。三条都按推荐，见 §8。
- 修订：2026-12-10 按 be-review 的评审（`~/.crew/reports/changes-backend-review.md`，0 个 P0）修改，Commander 定了 P1-1 用方案 A、P1-2 按最小修法四条全做、P2 全部采纳。逐条的处理见 §9。
- 编号：ADR 0011、PLAN §4.40、DESIGN 第 38 条。2026-12-10 在 main c2339d4 上取的下一个空号；本地全部分支（`git for-each-ref refs/heads`）与 `.crew/worktrees/*` 里都没有 0011 / §4.40。
- 需求：用户 2026-12-04 提出「员工改了 worktree，人不知道去哪看改动与提交」（crew-rs#327）。2026-12-09 做了纯前端 demo，用户多轮拍板后定稿。
- 用户已定、本文不重开：
  - 只看本分支：改动 = 工作区相对本分支 HEAD 的未提交改动（含已暂存）；历史 = 本分支的 `git log`（带提交图）；
  - 不和任何分支比较（没有 ahead / behind、没有基线）；
  - 永远只读（不暂存、不提交、不丢弃）；
  - 图片要能预览（新增、删除、前后对比；SVG 当图片显示；CSP 已放行 `img-src 'self' blob:`）；
  - 整页改动页全局最多一个；右栏粘住上一个 agent；左栏徽标只显示改动文件数。
- 输入：demo 报告 `~/.crew/reports/changes-demo.md` 的「前端需要的数据形状」一节；demo 代码在 `.crew/worktrees/changes-demo`（分支 `feat/changes-demo`，未提交，本文只读）。
- 取代：12-04 的 ADR 0005 草稿（ahead / behind、基线规则）。草稿没有入库，现在的 0005 是另一件事（员工数据事件）。demo 代码注释里写的「ADR 0005 §3.x」，在前端接线时改成本文（§6 CH3）。
- 关联：DESIGN 第 1、9、12、13、14、21 条；PLAN §1（层号、`SPAWN_ALLOWED`）、§2（依赖）、§4.6（serve 只读接口）、§4.27（读线程池、5 秒期限）、§4.31（stdio、`API_LEVEL`）；ADR 0002、0003。
- 本文写的测试名都是**还没实现**的短名。实现时改成完整写法（`arch_tests::plan_test_names_exist_in_code` 只检查带 `模块::` 或 `文件::` 前缀的名字）。

## 1. 问题与约束

### 1.1 现状

2026-12-10 在 main c2339d4 上核对，并在临时仓库里实测（git 2.43.0）。

- `crew serve` 没有 `/api/changes*`：不认识的路径回 404（`src/serve/mod.rs::route`）。demo 的页面对 404 的处理是：显示「看不到改动」，之后不再请求（demo 报告「请求次数」）。
- crew 目前只在一处起 git：`src/infra/project.rs::git_paths`（`git rev-parse`，没有期限）。能起子进程的文件登记在 `arch_tests::SPAWN_ALLOWED`。
- serve 的读请求进 4 个线程的池，队列 64，满了回 503；hc 调用有 5 秒期限（PLAN §4.27）。
- **app 里的 serve 不在任何项目里**。实测本机：
  - `app.toml` 的 `[location.wsl.Ubuntu] workdir = "~"`；
  - 正在跑的 `crew serve --stdio` 进程，cwd 是 `/home/p3g4s`。
  - 所以 serve 的 `Project` 是 home 目录。左栏列的是所有项目的 crew 实例（`hc ls --label crew=1`）。「本项目」只能按每个实例自己的 `crew.project` 来认，不能按 serve 的项目来认（§2.4）。
- `hc ls --json` 每个终端只有 `address`、`agent`、`cwd`、`name`、`state`、`status`、`turn`，**不带 label**；label 和 `foreground` 要 `hc get` 才有。实测 hc get 每次不到 10 ms。
- `crew.project` 是派活时由 `project.key()` 写的（`src/launch/run.rs:802`）。前台 `crew run` 认领的终端（Commander）也带这个 label。
- serve 的 `query_param` 不做百分号解码（`src/serve/body.rs:210`）。文件路径里的空格、中文、`&`、`#` 必须解码。
- stdio 单帧上限 16 MiB（`src/serve/stdio/frame.rs::MAX_FRAME`）。外壳等一个回复最多 120 秒（`desktop/src/backend.rs::REPLY_TIMEOUT`）。`/api/*` 由外壳原样转发，外壳不用改。

### 1.2 git 行为实测（附录 B 有原始输出）

| 问题 | 结论 |
|---|---|
| `GIT_OPTIONAL_LOCKS=0` 下 `git status` 会不会写索引 | **不会**。文件 stat 变了以后，开锁跑一次会重写 `.git/index`，关锁跑一次不会 |
| 别人拿着 `index.lock` 时还能不能读 | 能。关锁时 `git status` 照常 exit 0，也不去建 `index.lock`（不会和 agent 的 `git commit` 抢锁） |
| 未提交改动数 | `status --porcelain=v2 -z --untracked-files=all`：一个路径一条；重命名是 `2` 记录（带旧路径），只算一条 |
| 新仓库（还没有提交） | `# branch.oid (initial)`。`git diff --cached --numstat` 照常给出（相对空树）；`git log` 失败（exit 128） |
| detached HEAD | `# branch.head (detached)` |
| 合并提交的改动 | `--diff-merges=first-parent` 让 `log --shortstat`、`show --raw --numstat` 都按第一个父提交算；根提交照常给出全部新增 |
| 一次拿到提交的文件状态和行数 | `git show --format= -M --raw --numstat -z <sha>`：先是 raw 记录，再是 numstat 记录 |
| worktree 目录被删 | `git -C <dir>` 报 `cannot change to … No such file or directory` |
| worktree 的管理目录被 prune、目录还在 | `fatal: not a git repository: <主仓库>/.git/worktrees/<名>`；`.git` 文件里还写着 `gitdir: …` |
| 字面量 pathspec | `GIT_LITERAL_PATHSPECS=1` 下 `'*.txt'` 不再通配 |
| CRLF 文件的 diff | 每行行尾带 `\r` |
| 历史的开销随 `limit` 增长（crew-rs，带 `--shortstat`） | `-n 31` 260–330 ms，`-n 301` 2.08 s，`-n 1001` 2.04 s（只有 1128 个提交）。不带 `--shortstat` 走 1001 条只要 6 ms，耗时几乎全在每个提交的统计上；`rev-parse --verify HEAD` 1 ms |
| 索引里的路径写成 `:<path>` | 名叫 `1:foo` 的文件，`:1:foo` 被当成 stage 1 的 `foo`；`:0:1:foo` 才读对 |
| `diff.suppressBlankEmpty=true`（仓库配置） | 空的上下文行输出成空串，不是 `" "`；命令行 `-c diff.suppressBlankEmpty=false` 盖得过仓库配置 |
| 有个分支名是 40 位十六进制 | `rev-parse --verify <40 位>^{commit}` 仍按 sha 解析，stderr 有一段 ambiguous 警告 |
| ext4 上的开销（crew-rs，683 个文件、1128 个提交） | 8 个 worktree 各跑一次 `hc get` + `rev-parse` + `status`，合计 **82 ms**；`log` 一页 31 条带 `--shortstat`，约 **130 ms**；stat 全变以后关锁 `status` 0.02 s |
| `/mnt/c`（drvfs）上的开销（同样 683 个文件） | 关锁 `status` **1.6–3.1 s**；所有文件 stat 都变了以后（关锁不能把刷新写回索引）**6.1–7.7 s**；开锁跑一次 5.7 s，之后关锁 3.0 s |

### 1.3 受影响的人

- 在 crew app 里看员工干了什么的人：左栏徽标、右栏、整页改动页。
- 员工自己：后台的读取不能占 git 的索引锁，不能让员工的 `git add` / `git commit` 失败。

### 1.4 不能动的约束

- DESIGN 第 1 条：业务判断都在库里，serve 只做传输与序列化。
- DESIGN 第 12 条：网页不做派活与发消息。本功能只读，不在这个范围里，但要写进 DESIGN（附录 A）。
- DESIGN 第 13 条、PLAN §4.31：页面只经 IPC，外壳只搬运。
- PLAN §1：起子进程的文件要登记在 `SPAWN_ALLOWED`；主 crate 不用异步运行时；新依赖先写 PLAN §2。
- PLAN §4.27：读请求不能长时间占住读线程池；外部命令要有期限。
- DESIGN 第 21 条：Rust 里用户看得到的文字只写英文。
- 用户已定的「只读、只看本分支、不比较」。
- 测试不碰真实 home、不联网（AGENTS.md「测试」）。

## 2. 方案对比

### 2.1 怎么读 git（主决定）

| 方案 | 做法 | 代价 | 风险 | 回滚难度 |
|---|---|---|---|---|
| 什么都不改 | demo 留在 mock 里 | 0 | 功能没有 | — |
| **A 调 git 可执行文件（选定）** | `src/changes/git.rs` 起 `git`，解析 `-z` / porcelain 输出 | 解析代码约 500 行；每次请求起 2–6 个进程 | 依赖用户机器上 git 的版本（要 ≥ 2.31，§3.9）；用户的 git 配置会改变输出，要用 argv 钉死（§3.3） | 低：只是新增的路由和模块 |
| B `git2`（libgit2 绑定） | 进程内读 | 新依赖，带 C 库；Windows 交叉编译要链 libgit2 | 和用户的 git 不是同一个实现：worktree、sparse、fsmonitor、`safe.directory`、LFS 过滤器的行为都可能不一样，显示的和员工在终端里看到的会对不上；没有进程，期限不好做（卡住的读取杀不掉） | 中 |
| C `gix`（纯 Rust） | 进程内读 | 依赖树很大；status、diff 的 API 还在变 | 同 B；版本升级的成本高 | 中 |

选 A。理由：

- 显示的要和员工在终端里 `git status` 看到的一致，只有调同一个 git 才能保证；
- 子进程卡住可以杀掉，期限做得了；
- 不加依赖（PLAN §1：「不为一个函数引入一个 crate」，`git2` 已列为不用，PLAN §2）。

放弃的：进程内调用的低开销。按实测，ext4 上一轮摘要 82 ms，用不着这点。

### 2.2 怎么刷新

| 方案 | 做法 | 代价 | 风险 |
|---|---|---|---|
| **A 页面轮询（选定，demo 已这样做）** | 左栏开着时每 10 秒取一次摘要；右栏开着时每 10 秒取一次粘住的那个实例的详情；历史、diff、图片只在打开时取 | 每 10 秒起约 3N+5 个进程（§3.8） | 每次最多晚 10 秒看到 |
| B serve 监听 worktree 的文件事件，推 `EVENT` | 复用 §4.35 的事件通道 | 要监听 N 个 worktree：读文件也会触发 Access 事件，构建时事件密集；`/mnt/c` 上收不到事件（§4.35 的实测） | 漏事件就一直显示旧数字；监听代码复杂 |
| C serve 在后台定时扫描，变了才推 | serve 自己轮询 | 没人看的时候也在扫；要自己管线程和生命周期 | 窗口关着也占 CPU |

选 A：开销已经算清（§3.8），而且只在有人看的时候才花。B 在 `/mnt/c` 上根本不工作。

### 2.3 带期限的子进程放在哪

`hc/invoke.rs::output_within` 已经做对了：两条线程各读一个管道，stdout 有字节上限，到期 kill 并在后台收尸。git 要的就是同一件事。

| 方案 | 做法 | 风险 |
|---|---|---|
| **A 搬进 `infra/proc.rs`（选定）** | 函数改成接收调用方已经建好的 `Command`。`Command::new` 仍然只写在 `hc/invoke.rs` 和 `changes/git.rs` 里，`SPAWN_ALLOWED` 照样管得住「谁能起哪个程序」 | 动了 hc 的调用路径。这是纯搬家：hc 的现有测试（`invoke_gives_up_after_the_deadline_and_kills_the_child` 等）一条不改，全部通过就算对 |
| B `changes/git.rs` 复制一份 | 不碰 hc | 两份都处理管道死锁和收尸，以后修一处漏一处 |
| C changes 直接调 `hc::invoke` 的函数 | 不搬 | git 就从 `hc/invoke.rs` 里起了，「只有 hc/ 调 hc」这条检查变得含糊 |

### 2.4 显示哪些实例（「本项目」怎么认）

| 方案 | 做法 | 结果 |
|---|---|---|
| **A 左栏的所有 crew 实例，每个按它自己的 `crew.project` 核对（选定，用户 2026-12-10 定）** | 实例的 git 仓库，主仓库根算出来的 project key 必须等于它的 `crew.project` label，不等就是 `other_project` | 和左栏一致；跨项目的实例也有徽标 |
| B 只认 serve 自己的项目 | `crew.project` 要等于 `serve.project.key()` | 按 §1.1 的实测，app 的 serve cwd 是 `~`，所有实例都会是 `other_project`，功能等于没有；除非让用户把「工作目录」设成某个项目，那又只能看一个项目 |

### 2.5 未跟踪文件的内容怎么读

| 方案 | 做法 | 风险 |
|---|---|---|
| **A Rust 自己读（选定）** | 路径必须在这一次 `git status` 的结果里；最后一段用 `symlink_metadata` 读，不跟随符号链接（是链接就显示链接目标，和 git 一致）；中间各段解析后必须还在 worktree 里（§3.4）；最多读 1 MiB | 要自己判断二进制（和 git 一样：前 8000 字节里有 NUL 就算二进制） |
| B `git diff --no-index /dev/null <path>` | git 来读 | `--no-index` 能读工作区外的任意路径，安全全靠调用方校验；有差异时退出码是 1，要特判；原生 Windows 上没有 `/dev/null` |

### 2.6 `API_LEVEL` 升不升

| 方案 | 结果 |
|---|---|
| **不升（选定）** | 只加了 GET 路由，回复和请求的已有字段都不变（`src/serve/mod.rs:39` 的规则：只加东西不升）。新页面配旧 serve：页面对 404 显示「看不到改动」，demo 已实测。旧页面配新 serve：不会访问新路由 |
| 升到 9 | 外壳要求严格相等，版本对不上就不开窗口。只为加几条只读路由就让用户必须两边一起换，不值得。7、8 升过，是因为有写操作或事件帧，页面无法靠 404 退化 |

### 2.7 要不要 `crew changes` CLI

| 方案 | 结果 |
|---|---|
| **不做（选定，任务默认；Commander 没有转给用户）** | Commander 和员工在终端里直接 `git -C <worktree> status` / `log` 就行，比 crew 再包一层更直接。serve 的 JSON 由集成测试钉住，不靠 CLI 的 `--json` 来对照（`/api/flow/graph` 也是这样，没有对应的 CLI） |
| 做 `crew changes [<实例>] [--json]` | 多一个命令、帮助文本，teamup 手册也要同步；没有人提过这个需求 |

## 3. 选定方案

### 3.1 总览

图见 `docs/arch/10-changes.md`。

- **库**：新模块 `src/changes/`，层号 L3。
  - 只依赖 L0（`error`、`infra`）和 L2 的 `hc`（列实例、读 label）。
  - 起 git 只在 `src/changes/git.rs`，而且只能起 7 个只读子命令（§3.3 的 `Sub` 枚举）。
  - 解析、校验、状态判断都是纯函数。
  - 每个请求只有一个截止时间，这次请求里的 hc、git 调用全都受它约束（§3.6）。
- **serve**：新路由 `GET /api/changes`、`GET /api/changes/<地址>[/log|/files|/diff|/image]`。
  - 只做路由切分、查询参数的百分号解码、调库、序列化；
  - 都走读线程池；改动视图的请求同一时刻最多 2 个，多出来的回 503（§3.6）；
  - `API_LEVEL` 不升。
- **页面**：用 demo 现成的 `ChangesSource`。
  - 回复形状和 demo 的 `types.ts` 一样，只多一个字段 `FileDiff.unmerged`；
  - CH3 在 `ChangesSource` 外面包一层限流（同时最多 2 个请求，§3.11）；
  - 历史改成 HEAD 变了才重取，不再每 10 秒轮询（§3.8、§3.11）。

### 3.2 哪些终端算「实例」、用哪个目录

一个判定函数，摘要和单个实例的请求共用：`changes::target::eligible(info) -> Option<Target>`。

一个终端要同时满足：

1. 在 `hc ls --json --label crew=1` 里：本机、live；远端地址一律不算（`hc::is_remote_address`）；
2. `hc get` 的 label 里有 `crew=1` 和非空的 `crew.project`；
3. 前台认领没有失效（`hc::Claim::Stale` 不算，和左栏同一个判断，`hc::instances::checked`）。

这两次 hc 调用都受请求的截止时间约束：

- `hc get` 用现成的 `hc::get_terminal_within`（`src/hc/mod.rs:565`）；
- `hc ls --label crew=1` 在 `src/hc/` 里新加一个带期限的版本 `hc::list_crew_instances_within`，写法同 `get_terminal_within`。

**用哪个目录**：

- 带 `crew.interactive=1` 的（前台 `crew run`，通常是 Commander）：用 `hc get` 的 `foreground.cwd`。终端的启动目录是 shell 开在哪里，不是 agent 跑在哪里。实测 shell-1 的启动目录是 `/home/p3g4s`，它的 agent 在 crew-rs 里跑。
- 其余实例（`crew dispatch` 起的）：用 `hc get` 的 `cwd`（启动目录）。启动目录就是派活时的 worktree，不会变；`foreground` 换成工具子进程时，前台目录可能会跳。

拿到目录以后：

- 用 `git rev-parse` 得到 `toplevel`（= `worktree`）和主仓库根。
  - 主仓库根的规则在 `src/infra/project.rs::main_root`，它的参数是私有的 `GitPaths`。
  - 所以把规则抽成 `pub(crate) fn main_root_of(common_dir: &Path, toplevel: Option<&Path>) -> Option<PathBuf>`，原来的 `main_root` 改成调用它。
- 主仓库根按 `infra::project::key_on` 算出 key，必须等于 `crew.project`；不等就是 `other_project`。
- `git-dir` 不等于 `git-common-dir` 时 `kind = "worktree"`，否则 `kind = "checkout"`。

### 3.3 git 怎么调（完整 argv 由单测断言）

**子命令白名单**：

- `changes/git.rs` 里定义 `enum Sub { RevParse, Status, Diff, Show, Log, MergeBase, CatFile }`，对应 git 的 `rev-parse`、`status`、`diff`、`show`、`log`、`merge-base`、`cat-file`。
- 组 argv 的函数只接收 `Sub`，不接收子命令字符串。
- 单测 `only_read_subcommands_exist` 列出这个枚举的全部取值，和这 7 个逐一比对。往枚举里加一个值，这条测试就失败，评审能看到。

**共同部分**（`changes::git::argv(dir, sub, args)`，`-C <dir>` 只在这里出现一次）：

```
git --no-pager -c core.fsmonitor=false -c core.quotePath=false -c diff.noprefix=false -c diff.mnemonicPrefix=false -c diff.suppressBlankEmpty=false -C <dir> <sub> <args…>
```

环境变量：

- 先去掉会影响仓库定位的变量，即 `git rev-parse --local-env-vars` 列出的这些（2.43 实测）：`GIT_ALTERNATE_OBJECT_DIRECTORIES`、`GIT_CONFIG`、`GIT_CONFIG_PARAMETERS`、`GIT_CONFIG_COUNT`、`GIT_OBJECT_DIRECTORY`、`GIT_DIR`、`GIT_WORK_TREE`、`GIT_IMPLICIT_WORK_TREE`、`GIT_GRAFT_FILE`、`GIT_INDEX_FILE`、`GIT_NO_REPLACE_OBJECTS`、`GIT_REPLACE_REF_BASE`、`GIT_PREFIX`、`GIT_SHALLOW_FILE`、`GIT_COMMON_DIR`；
- 再去掉 `GIT_EXTERNAL_DIFF`、`GIT_DIFF_OPTS`、`GIT_PAGER`；
- 然后设：`GIT_OPTIONAL_LOCKS=0`、`GIT_LITERAL_PATHSPECS=1`、`GIT_NO_LAZY_FETCH=1`、`GIT_TERMINAL_PROMPT=0`、`LC_ALL=C`；
- stdin 接 null。

为什么这样：

- `GIT_OPTIONAL_LOCKS=0`：不写索引，不占 `index.lock`（§1.2 实测）。
- `GIT_NO_LAZY_FETCH=1`：partial clone 里缺对象时不去远端取。去取的话会写对象库，和「只读」矛盾。这个变量 git 2.44 起才生效；旧版不认识它，也不报错（§3.9）。
- `core.fsmonitor=false`：不让 serve 去拉起 fsmonitor 守护进程或 hook。
- 四个 `diff.*` / `core.quotePath`：它们会改 `-p` 输出的前缀、空上下文行和路径引号，解析器依赖默认格式。
  - 2026-12-10 实测：仓库配置了 `diff.suppressBlankEmpty=true` 时，空的上下文行输出成空串，不是 `" "`；命令行 `-c diff.suppressBlankEmpty=false` 盖得过仓库配置。
- `GIT_LITERAL_PATHSPECS=1`：路径都当字面量，防 pathspec 魔法（`:(top)`、`*`）。
- `LC_ALL=C`：`--shortstat` 和错误信息都是英文，才能解析。
- 用户的全局、系统配置（`safe.directory`、LFS 过滤器）照常生效。

**会改变输出的其余配置，一律用参数钉死**：

- 加 `--no-color`、`--no-ext-diff`、`--no-textconv`、`-U3`、`-M` / `--renames`、`--untracked-files=all`、`--no-show-signature`；
- log 一律用显式的 `--format`。

**各命令**：`<dir>` 列写 `-C` 用哪个目录（`C` = 实例目录，`W` = worktree 根）；argv 列是 `<sub> <args…>`。

| 用途 | `<dir>` | `<sub> <args…>` | stdout 上限 |
|---|---|---|---|
| 定位 | C | `rev-parse --path-format=absolute --git-common-dir --git-dir --show-toplevel` | 64 KiB |
| 未提交的文件 | W | `status --porcelain=v2 -z --branch --untracked-files=all --renames` | 4 MiB（超出就是 `overflow`） |
| 已暂存的行数 | W | `diff --cached --numstat -z -M --no-color --no-ext-diff --no-textconv` | 4 MiB |
| 未暂存的行数 | W | `diff --numstat -z --no-color --no-ext-diff --no-textconv` | 4 MiB |
| 一个文件，未暂存 | W | `diff --no-color --no-ext-diff --no-textconv -U3 --numstat -p -- <path>` | 400 KB |
| 一个文件，已暂存 | W | `diff --cached -M --no-color --no-ext-diff --no-textconv -U3 --numstat -p -- [<orig>] <path>` | 400 KB |
| 一个文件，某个提交 | W | `show --format= --diff-merges=first-parent -M --no-color --no-ext-diff --no-textconv -U3 --numstat -p <sha> -- [<orig>] <path>` | 400 KB |
| 历史 | W | `log --date-order --no-show-signature --diff-merges=first-parent --shortstat -z --format=%x1e%H%x00%P%x00%h%x00%an%x00%aI%x00%s --skip=<skip> -n <limit+1> HEAD` | 64 KiB + 1 KiB × `limit`（`limit` = 1000 时约 1.06 MiB） |
| 一个提交的说明 | W | `log --no-walk --no-show-signature --diff-merges=first-parent --shortstat -z --format=（同上） -n 1 <sha>` | 64 KiB |
| 一个提交的文件 | W | `show --format= --diff-merges=first-parent -M --raw --numstat -z --no-color <sha>` | 4 MiB |
| 核对 sha | W | `rev-parse --verify --quiet --end-of-options <sha>^{commit}`，然后 `merge-base --is-ancestor <sha> HEAD`（exit 0 = 在本分支历史里，1 = 不在）。只看 exit 码，不看 stderr：40 位十六进制的分支名会让 git 在 stderr 打一段 ambiguous 警告，`--quiet` 压不住 | 1 KiB |
| 图片大小 | W | `cat-file -s <对象>` | 1 KiB |
| 图片内容 | W | `cat-file blob <对象>` | 5 MiB |

说明：

- 用 `--date-order`：保证父提交排在所有子提交之后，前端画提交图要靠这个；默认顺序在时钟错乱时不保证。
- 历史的 stdout 上限按 `limit` 放大。实测每条记录约 260 字节（crew-rs，1001 条共 260318 字节），1 KiB 一条留了 4 倍的余量。超出时只留已经完整读到的记录，`has_more: true`。
- 页面上的「新增 / 删除」行数在 diff 截断以后仍然是全文的数：取自同一次输出里 `--numstat` 那一行；二进制文件是 `-\t-`。
- 图片的 `<对象>`。索引一律写成 `:0:<path>`：写成 `:<path>` 的话，名叫 `1:foo` 的文件会被 git 当成「stage 1 的 `foo`」（2026-12-10 实测：`:1:foo` 报 `path 'foo' is in the index, but not at stage 1`，`:0:1:foo` 才读对）。

  | 哪一侧 | 未暂存 | 已暂存 | 某个提交 |
  |---|---|---|---|
  | old | `:0:<path>`（索引） | `HEAD:<orig 或 path>` | `<sha>^1:<orig 或 path>` |
  | new | 工作区文件（Rust 读，规则同 §3.4「读工作区文件」） | `:0:<path>` | `<sha>:<path>` |

### 3.4 参数校验（库里做，serve 只负责切分路由和解码）

**路由切分**（serve，`serve::changes::split`）：

- 去掉前缀 `/api/changes/`。最后一段是 `log`、`files`、`diff`、`image` 之一时，它是子路径，前面的部分是地址；否则整段都是地址。
- 地址为空或含 `/`，回 404 `no such path`：带 `/` 的是远端地址，远端本来就不算实例（§3.2）。
- 测试：`route_split_reads_sub_paths_and_refuses_slashes`。

**地址**：必须是 §3.2 判定为实例的终端。

- 不在 `hc ls --label crew=1` 里：回 404 `terminal <addr> is not a live crew instance`，hint 是 `changes are shown for crew instances listed in the sidebar; pick one there`。
- 在里面但不满足其余条件：回 409（`Refused`），原因照写。

**`path` / `orig`**：

- serve 先百分号解码。在 `serve/body.rs` 加 `query_value`，手写约 20 行：非法的 `%xx`、解码后不是 UTF-8、含 NUL，都回 400。
- 库再检查：非空；不超过 4096 字节；不以 `/` 开头；没有空段、`.` 段或 `..` 段；原生 Windows 上还不许 `\` 和 `X:`。
- **读工作区文件**（未暂存的 diff、图片的 new 侧、未跟踪的文件），还要过三道：
  1. 路径必须出现在这一次 `git status` 的结果里，否则回 404 `<path> is not among the uncommitted changes of <addr>`，hint 是 `refresh the list; the file may have been committed or reverted`。
  2. 最后一段用 `symlink_metadata` 读：是链接就显示链接目标的文本（和 git 一样），不跟随。
  3. 中间各段：`canonicalize(父目录)` 必须以 `canonicalize(worktree 根)` 开头，否则回 409 `<path> leads outside the worktree through a symbolic link`。这条防的是 `d/f` 里的 `d` 被换成指向 worktree 外的链接。
  - 检查和打开之间仍有竞态。能利用它的只有和 crew 同一个用户的进程，本来就能直接读那些文件（DESIGN 第 9 条），所以不再加 `O_NOFOLLOW` 逐段打开。
  - 测试：`changes::worktree_file::tests::a_linked_middle_directory_is_refused`。
- 只读对象库的请求（已暂存、某个提交）不做这几道检查：`<rev>:<path>` 只能读到仓库里已有的对象，碰不到工作区以外的文件。

**`commit`**：

- 只收完整的 sha：40 位或 64 位小写十六进制。页面手上的都是完整 sha（log 的 `%H`）。只收完整 sha，可以避开短 sha 的歧义，也避开和同名分支（比如叫 `deadbeef` 的分支）的歧义。
- 再做 §3.3 的「核对 sha」：
  - 不是提交：404 `commit <sha> is not in this repository`；
  - 不在本分支历史里：404 `commit <sha> is not in the history of <branch>`。

**其余参数**：

- `skip` / `limit`：十进制整数，`0 ≤ skip ≤ 1000000`、`1 ≤ limit ≤ 1000`，`skip` 默认 0、`limit` 默认 30。超出范围回 400。
- `side`：只认 `old` / `new`。
- `staged`：只认 `1`，不写就是否；它和 `commit` 不能同时给。

**这组接口里的 409 一律是 `ErrorKind::Refused`，不用 `Conflict`**：`Conflict` 会让回复带上 `conflict: true`，前端会当成「文件已被别处修改」（`src/serve/reply.rs:94`、`web/src/api/client.ts`）。

### 3.5 路由与 JSON（形状对齐 demo 的 `web/src/api/types.ts`）

| 路由 | 回复 | 起几个进程 |
|---|---|---|
| `GET /api/changes` | `{ worktrees: ChangesSummary[] }`，按地址排序 | `hc ls` 1 + 每个实例（`hc get`、`rev-parse`、`status`）各 1 |
| `GET /api/changes/<addr>` | `ChangesDetail` | `hc ls`、`hc get`、`rev-parse`、`status`、两次 numstat，共 6 |
| `GET /api/changes/<addr>/log?limit=[&skip=]` | `{ commits: ChangeCommit[], has_more }`（和 demo 相同） | `hc ls`、`hc get`、`rev-parse`、`log`，共 4 |
| `GET /api/changes/<addr>/files?commit=` | `{ sha, commit: ChangeCommit, files: ChangeFile[], files_truncated }` | 7 |
| `GET /api/changes/<addr>/diff?path=[&orig=][&staged=1][&commit=]` | `FileDiff` | 5–6 |
| `GET /api/changes/<addr>/image?path=&side=[&orig=][&staged=1][&commit=]` | `ImageBlob` | 4–7 |

`log` 的契约照 demo：「加载更多」是把 `limit` 加大、从头重取前 `limit` 条（`ChangesRail.tsx` 每次加 30），不在前端拼页。`skip` 保留着，默认 0。没有钉住 HEAD 的参数：每次都从当前 HEAD 往回取，所以 HEAD 动了也不会重复或错位。

各字段的来源：

- **`ChangesSummary`**：
  - `name`：hc 终端名。
  - `branch`：`# branch.head`；detached 时为 `null`；`gone` 时取 `crew.branch` label。
  - `cwd`：§3.2 选定的实例目录。
  - `files`：porcelain v2 的记录条数，含 `1`、`2`、`u`、`?`；`ok` / `unborn` 以外为 `null`。
  - `state`、`reason`：见 §3.7。
- **`ChangesDetail`**：
  - `project`：主仓库根的绝对路径。
  - `worktree`：toplevel。
  - `head`：`# branch.oid`；`(initial)` 时为 `null`。
  - `file_list`：先列已暂存的（X 不是 `.`），再列未暂存的（Y 不是 `.`），最后是未跟踪的；同一路径两边都改了就出两行。最多 200 行，超出时 `files_truncated: true`，`files` 仍是总数。
  - `additions` / `deletions`：已跟踪的文件取自两次 numstat。
  - 未跟踪的文件由 Rust 数行，三个上限：
    - 只数会出现在 `file_list` 里的那些（最多 200 个），列表之外的不打开；
    - 单个文件不超过 1 MiB；
    - 一次请求累计不超过 4 MiB。
    - 超出上限或是二进制时为 `null`。
- **`ChangeCommit`**：
  - `files`、`insertions`、`deletions` 解析 `--shortstat` 那一行；没有那一行（空提交）就是 0。
  - `author_time` 是 `%aI`（严格 ISO 8601）。
  - 名字或标题不是 UTF-8 时做有损转换。
- **`FileDiff`**：解析 unified diff。
  - hunk 头取四个数和 `section`；行首是 ` `、`+`、`-`、`\`；行尾的 `\r` 去掉。
  - `additions` / `deletions` 一律是数字：取自 numstat；二进制和 `too_large` 时为 0。
  - git 报 `Binary files … differ` 或 numstat 是 `-\t-` 时：`binary: true`、`hunks: []`。
  - 未跟踪的文件：Rust 自己生成「全部新增」的一个 hunk（`old_start 0, old_lines 0, new_start 1`）。超过 1 MiB 时 `too_large: true`，`size` 是字节数，不给内容。
  - 截断：stdout 超过 400 KB，或累计超过 5000 行，就丢掉之后的行，`truncated: true`；单行超过 2000 字符时截到 2000，也算截断。
  - **新增字段 `unmerged: bool`**：冲突中的文件（porcelain 的 `u` 记录）为 `true`，此时 `hunks: []`、`truncated: false`。git 对它给的是 combined diff（`@@@` 头），crew 不解析。页面显示一行提示：这个文件有冲突，解决之后再看 diff。
    - 只加字段，按 `src/serve/mod.rs:39` 的规则不升 `API_LEVEL`。
- **`ImageBlob`**：先 `cat-file -s`（工作区文件用 `symlink_metadata`），超过 5 MiB 就 `too_large: true`、`data: null`；否则读出内容，再按内容判断格式。
  - 位图看文件头：PNG、JPEG、GIF、WebP（`RIFF….WEBP`）、BMP（`BM`）、ICO（`00 00 01 00`）、AVIF（`ftypavif` / `ftypavis`）。
  - SVG 要同时满足：路径以 `.svg` 结尾（不分大小写），前 4 KiB 里（跳过 BOM、XML 声明、注释、DOCTYPE 之后）以 `<svg` 开头。
  - 都不是的，回 409（`Refused`）`<path> is not an image crew can preview`，hint 是 `crew previews png, jpeg, gif, webp, bmp, ico, avif and svg; the text diff is still shown`。比如 LFS 指针、改了扩展名的文件。
  - `data` 是标准 base64。`src/serve/ws.rs:107` 已经有一个 12 行的实现，带 RFC 4648 的测试向量。把它搬到 `src/infra/base64.rs`，ws 和 changes 共用（`changes` 在 L3，不能依赖 L4 的 `serve`）。
  - 5 MiB 编码后约 6.7 MiB，小于 16 MiB 的帧上限。

**同一个实例的 `state` 不是 `ok` / `unborn` 时**：

- 详情回 200，`file_list: []`，摘要里的字段照填。页面靠 `state` 画「worktree 已删除」等提示，demo 已经这样做。
- `log`、`files`、`diff`、`image` 回 409（`Refused`），原因同 `reason`。

**JSON 放在哪**：`src/changes/view.rs`，`#[derive(Serialize)]` 的结构体，字段名就是契约。serve 只调 `serde_json::to_value`。字段的完整结构由 `tests/serve_changes.rs` 断言，改了就是接口变更。

### 3.6 期限、并发与上限

**一个请求一个截止时间**：

- `changes::Deadline` 包着一个 `Instant`。这次请求里每一次 hc、git 调用的期限，都取「5 秒」和「剩余时间」里小的那个。剩余时间到 0 时就不再起新进程。

| 项 | 值 | 为什么 |
|---|---|---|
| 单个实例的请求（详情、`log`、`files`、`diff`、`image`）的总期限 | 8 秒，`REQUEST_DEADLINE` | 最多 7 个进程。不封顶的话，`/mnt/c` 上一次详情会到 10–25 秒（评审 P1-2）。8 秒够 ext4 上 1000 条历史（实测 2.0 秒）再留余量 |
| 单个 hc、git 调用 | 5 秒，再取和剩余时间的较小值 | 和 hc 调用一样（PLAN §4.27） |
| 摘要整次的预算 | 4 秒，`SUMMARY_BUDGET`，**包括 `hc ls` 和每个 `hc get`** | 超出后，没轮到的实例记 `budget`；读线程最多被占 4 秒 |
| 摘要里每个实例 | 2 秒（`hc get`、`rev-parse`、`status` 共用），再取和剩余预算的较小值 | 一个慢的 worktree 不拖住其余实例 |
| 摘要的处理顺序 | 上一轮快的先做；上一轮超时或记了 `budget` 的排最后 | 慢的 worktree（如 `/mnt/c`）不会每轮都把后面的实例饿死。耗时表放在 `App`，用的锁模式同 `Cached`：锁内取快照，锁外调 git |
| **改动视图的并发** | 同一时刻最多 2 个 `/api/changes*` 请求，`CHANGES_SLOTS = 2` | 读线程池只有 4 个线程（`src/serve/dispatch.rs`），至少留 2 个给 `/api/instances`、读文件这类请求 |
| `status` 输出 | 4 MiB | 超出就是 `overflow`（比如没被忽略的 `node_modules` 被 `-uall` 逐个列出来） |
| `file_list` / 提交的 `files` | 200 行 | 和 demo 的说明一致 |
| 单个文件的 diff | 400 KB、5000 行、单行 2000 字符 | 和 demo 的说明一致 |
| 未跟踪的文件 | 读 1 MiB；一次详情请求只数列表里的（最多 200 个），累计 4 MiB | 一次请求打开的文件个数、读的字节都有上限 |
| 图片 | 5 MiB | 和 demo 的说明一致 |
| 历史 | `limit` 默认 30，最多 1000；stdout 64 KiB + 1 KiB × `limit` | demo 的「加载更多」每次加 30，100 条上限点三次就不能再翻了（评审 P1-1） |

**并发上限怎么做**（serve，传输层的资源保护）：

- `App` 里放一个计数器：进路由前先试着占一个名额，占不到就直接回 503；占到的话，请求结束时（`Drop`）放回去。
- 503 的回复：message 是 `crew serve is already answering 2 changes requests`，hint 是 `changes are still loading; the page retries on the next refresh`。
- serve 收不到页面的取消：页面 abort 掉的请求，在 serve 里会一直跑到完成或到期，期间照样占着名额。所以这个计数在 serve 里做，页面自己的限流（§3.11）挡不住这种情况。

**到期的报错**：502。

- message：`the changes request did not finish within <n> s (stopped at git <sub>) in <worktree>`；停在 hc 上时，括号里写 `hc get` 或 `hc ls`。
- hint：`the worktree may be on a slow disk such as /mnt/c; retry, or keep worktrees on the Linux file system`。
- 摘要里的超时不报错，只把那个实例记成 `budget`。

### 3.7 `state` 的定义

按顺序判断，第一条成立就用它：

| state | 怎么判断 | `reason`（英文，给页面显示） |
|---|---|---|
| `no_git` | 起 git 失败（`NotFound`） | `git is not installed or not on PATH for crew serve` |
| `gone` | 实例目录不存在；或者 `<目录>/.git` 是文件，它指向的 `gitdir` 已经不在（worktree 被 prune 了） | `the worktree <cwd> no longer exists`，有 `crew.branch` label 时加 `(branch <b>)` |
| `not_git` | `rev-parse` 报 `not a git repository`，或者没有 toplevel（裸仓库） | `<cwd> is not inside a git working tree` |
| `other_project` | 主仓库根算出来的 key 不等于 `crew.project` | `this worktree belongs to project <key>, not <label>` |
| `budget` | 这一轮的预算用完了还没轮到它，或者它的 hc / git 超过了期限 | `git took too long here this time; crew retries on the next refresh` |
| `overflow` | `status` 输出超过 4 MiB | `too many changed paths to count (git status printed over 4 MiB)` |
| `unborn` | `# branch.oid (initial)` | `null` |
| `error` | 其余的 git 失败，比如 `safe.directory`、版本太旧 | git 的 stderr 第一行，截到 200 字符（只是 git 的说法，里面只有路径） |
| `ok` | — | `null` |

### 3.8 刷新与开销

**谁在轮询**：按 demo 代码核对（`changes-demo/web/src/changes/useChanges.ts`）。所有轮询都是 10 秒一次；页面藏起来（`document.hidden`）时停，回到前台立刻补一次；上一次还没回来就跳过这一轮。这些 demo 都已经做好了。

| 轮询者 | 在哪 | 什么时候在跑 | 一次起几个进程 | 一次的耗时（实测，ext4） |
|---|---|---|---|---|
| 摘要 `useChangesList` | `App.tsx:321` | 页面可见时一直在跑（不管左栏开没开） | 1 + 3N | N = 8 时 82 ms |
| 右栏详情 `useChangesDetail` | `ChangesRail.tsx:35` | 右栏开着，且粘住的实例状态是 `ok` / `unborn` | 6 | 61–85 ms（demo 的 worktree，37 个改动文件） |
| 整页详情 `useChangesDetail` | `ChangesPage.tsx:39` | 整页改动页开着 | 6 | 同上；地址和右栏相同时，CH3 的限流层把同时在飞的同一个请求合并成一个（§3.11） |
| 历史 `useCommitLog` | `ChangesRail.tsx:163` | 右栏切在「历史」那一面 | 4 | `limit` 31：260–330 ms；301：2.08 s；1001：2.04 s（crew-rs 只有 1128 个提交）。耗时几乎都在 `--shortstat`，约 7 ms 一个提交 |
| diff / 图片 | `DiffView.tsx:34`、`ImageDiff` | 整页里每个展开的文件各一次，不轮询；文件的行数变了才重取 | 5–7 | 每个约几十毫秒（估算） |

**评审之前的估算漏掉了三处**：

- 历史一直在轮询：`limit` 到 1000 后，每 10 秒要跑一次约 2 秒的 `log`，相当于持续占着一个读线程的 20%、一个核的约 20%。
- 两个详情是分开轮询的。
- 打开整页改动页时，每个展开的文件同时发一个 diff 请求，最多 200 个，比读线程多得多（队列 64，超出就 503）。

**对策**：

- **历史改成 HEAD 变了才重取**（CH3）：`useCommitLog` 不再定时轮询，缓存键里放这个实例详情的 `head`。详情本来就每 10 秒取一次，员工提交后最多 10 秒，历史就会跟着重取一次。没有新提交时，历史不起进程。`limit` 变大（「加载更多」）时照样重取。
  - 不选「serve 按 `(仓库, HEAD, limit)` 缓存 log」：要在 serve 里管一张缓存表；而页面已经有 `head`，不需要缓存。
- **页面限流**（CH3）：所有改动视图的请求同时最多 2 个；页面自己的取消不影响 serve 端的名额（§3.6）。
- **serve 并发上限**（CH2）：最多 2 个，多的回 503（§3.6）。

**改完以后的开销**（N = 在岗实例数，页面可见，左栏、右栏、整页都开着）：

| 场景 | 每 10 秒起的进程 | 每 10 秒占读线程的时间 |
|---|---|---|
| N = 8，没有新提交 | 摘要 25 + 详情 6（右栏和整页同一个地址，合并成一次）= 31，约 3.1 个 / 秒 | 约 0.15 s（实测相加：82 + 61–85 ms），约占一个核的 1.5%（估算） |
| N = 8，员工刚提交，历史 `limit` 1000 | 再加 `log` 一次 4 个进程 | 再加约 2.0 s，只在那一轮 |
| N = 20 | 摘要 61 + 详情 6 = 67 | 约 0.27 s（按 N = 8 的实测线性估算） |
| 有一个实例在 `/mnt/c` | 同上 | 这个实例在摘要里每轮用满 2 秒，然后记 `budget`；右栏粘在它上面时，详情每轮最多 8 秒，然后 502。任何时候改动视图最多占 2 个读线程 |
| 打开整页，有 40 个展开的文件 | 40 个 diff，每次最多 2 个在飞 | 依次取完，约 40 × 50 ms ÷ 2 ≈ 1 s（估算） |

`/api/instances` 每 3 秒一次，始终至少有 2 个读线程可用（测试 `changes_requests_leave_read_workers_for_others`）。

### 3.9 边界情形

| 情形 | 行为 |
|---|---|
| worktree 被删、终端还在 | `gone`。页面照旧粘住它，显示「worktree 已删除」（demo 第 13(e) 条） |
| worktree 被 prune、目录还在 | `gone`（判断见 §3.7） |
| 实例目录不在 git 里（比如 Commander 开在 `~`） | `not_git`；页面按「不是实例」显示 |
| 空仓库 | `unborn`：文件照数（相对空树）；历史回 `{commits: [], has_more: false}`，不调 `git log` |
| detached HEAD | `branch: null`、`detached: true`；历史从 HEAD 往回走 |
| 冲突中（merge、rebase） | porcelain 的 `u` 记录算一个文件，`x` / `y` 照抄（如 `UU`）。diff 回 `unmerged: true`、`hunks: []`（§3.5）。图片的 old 侧读 `:0:<path>`，冲突时没有 stage 0，回 404 |
| 子模块 | 当成一个路径；diff 是 `Subproject commit …` 那两行。不递归进子模块 |
| 嵌套的独立仓库（没被忽略） | git 列成 `? dir/`，算一个文件。读 diff 回 409（`Refused`）`<dir> is a nested repository` |
| 符号链接 | 最后一段是链接：显示链接目标的文本，和 git 一样，不跟随；中间某段是链接、通到 worktree 外：回 409（§3.4） |
| 文件名不是 UTF-8 | 摘要和详情做有损显示；这类文件的 diff / 图片请求解码对不上，回 404（页面显示错误行） |
| CRLF | 行尾的 `\r` 去掉；git 是否把它算作改动，看用户的 `core.autocrlf`，crew 不改 |
| LFS | `status` 会跑 clean 过滤器（git 的行为，正确性要靠它）；图片拿到的是指针文本，回 409「不是图片」 |
| partial clone（`blob:none`） | 设了 `GIT_NO_LAZY_FETCH=1`（§3.3）：git ≥ 2.44 时，缺的对象直接报错，记 `error` 或回 502，不去远端取，也不写对象库。**已知限制，git < 2.44**：不认识这个变量，仍会去取，会写对象库。到期时 `infra::proc` 只结束直接的子进程（`src/hc/invoke.rs:402`），git 拉起的 `fetch` 会变成孤儿，继续往 stderr 管道里写；读管道的线程要等它结束才退出，线程活多久取决于 fetch 跑多久。不为此做「结束整个进程组」（要另起 `/bin/sh` 发信号，`hc/install.rs::kill_group` 的做法）：这种仓库在 crew 的使用场景里少见 |
| shallow clone | 边界上的提交 `parents` 为空，提交图在那里结束 |
| 大仓库（10 万个提交以上，没有 commit-graph） | `--date-order` 要把可达的提交都走一遍，加上每条的 `--shortstat`（实测约 7 ms 一个提交）。`limit` 大时会超过 8 秒，回 502；页面「加载更多」到那里就停住，显示错误行。退路：给 `log` 加 `--first-parent`（要用户同意，提交图就只剩一条线了） |
| git 低于 2.31 | `--path-format`、`--diff-merges` 不认识，git 失败，记 `error`，`reason` 是 git 的原话。crew 不另做版本探测 |
| **WSL 的 serve，worktree 在 `/mnt/c`** | 能用但慢（§1.2）：摘要里常记 `budget`；右栏粘在它上面时，详情可能 8 秒后 502。不另做特判：已知限制（用户 2026-12-10 定） |
| **Windows 上的 git 建的 worktree，在 WSL 里读** | `.git` 文件写的是 `gitdir: C:/…`，WSL 的 git 读不了。预计落到 `not_git` 或 `error`。**推断，未实测**（本机没有 Windows 版 git）。DESIGN 第 14 条本来就要求 crew 和数据、hc 在同一个系统里 |
| **原生 Windows 的 serve** | 起 `git.exe`（Git for Windows，在 PATH 上）。路径由 hc 给出（`C:\…`）。`<rev>:<path>` 一律用 `/`；工作区文件用 `Path::join`。`safe.directory` 报错时记 `error`，原话里有 git 给的修法。**没在 Windows 上实测**，列在 §6 CH4 |
| 同一个 worktree 被两个实例共用 | 各算各的，数字相同 |
| 摘要进行中 worktree 被删 | 这个实例记 `gone` 或 `error`，不影响其余实例 |

### 3.10 `crew changes` CLI

不做（§2.7）。以后真要做，直接调同一组库函数，`--json` 用 `changes::view` 的结构，serve 的路由不变。

### 3.11 前端接线（CH3，在 demo 分支上改）

- **接口形状**：`api/types.ts` 的 `CommitLog` 不变（没有 `head`）；`FileDiff` 加 `unmerged: boolean`，`unmerged` 为真时 `DiffView` 显示一行冲突提示（要加 i18n 词条）。
- **历史**：`useCommitLog` 改成 `poll: false`，缓存键加上这个实例详情的 `head`（§3.8）。
  - 键里放的是**最近一次成功拿到的 `head`**，只在详情成功回来时更新（be-review 第二轮 P2-3）。
  - 详情回 502（比如 `/mnt/c` 上 8 秒超时）、还在载入，或者因为摘要记了 `budget` 而没取（`ChangesRail.tsx:35` 只给 `summaryBadgeable` 的实例取详情）时，沿用上一次的 `head`。
  - 否则 `head` 会在 sha 和空值之间来回跳，每跳一次就把历史重取一遍；`limit` 1000 时，一次约 2 秒。
- **限流**：`changes/source.ts` 加 `limitedSource(source, 2)`，包在 `apiChangesSource` 外面：
  - 同时最多 2 个请求在飞；
  - 排队时，摘要、详情、`log`、`files` 排在 diff、图片前面；
  - 同一个 URL 已经在飞时，第二个调用方共用它的结果（右栏和整页取同一个详情时就是这种情况）；
  - 回 503 时：轮询类请求保留上一次的数据，不显示错误行，等下一轮；diff、图片隔 1 秒重试，最多 3 次，然后显示错误行；
  - **名额等底层回复到达才释放，调用方 abort 时不释放**（be-review 第二轮 P2-1）：
    - 限流层调用底层时不传调用方的 `signal`；调用方 abort 时，只丢掉给它的结果。
    - 理由：serve 收不到取消，它的名额要等请求完成或到期（最多 8 秒）才放。页面要是提前放了名额，快速切换时会发出新请求、拿到 503，diff 重试 3 次共约 3 秒，仍然不到 8 秒，最后显示错误行。
    - 同 URL 合并的请求，一方 abort，不影响另一方拿到结果。
  - **排队中的请求，调用方 abort 时直接出队、不再发出**（be-review 第二轮 P2-2）：比如整页一次排了 200 个 diff，关掉整页后，还没发出去的都不再发。
  - 测试：`changes/source.test.ts`：
    - 同时最多 2 个、轮询优先、同 URL 合并、503 的两种处理；
    - abort 不提前释放名额；
    - 合并后一方 abort，另一方照样拿到结果；
    - 排队中的请求 abort 后不再发出；
    - 历史的键在详情失败时不变：这条测纯函数，放在 `useChanges` 旁边的测试文件里。
- **图片**：`image()` 回 409「不是图片」时，只显示文本 diff。
- **注释与文案**：
  - demo 的 `web/src`、`web/dev` 里有 32 处写着「ADR 0005」或「ADR §x」，都改成「ADR 0011」，节号对照本文；
  - `ChangesRail.tsx:59` 的文案「of this project」改成「in a git worktree」，因为跨项目的实例也会显示（§8 第 1 条）。
- 「页面隐藏时停止轮询」demo 已经做了（`useChanges.ts:1-2,79`），不用改。
- demo 用 `?mockChanges=1` 的 mock 照旧保留：mock 跟着加 `unmerged`，并模拟一次 503。

## 4. 模块边界与依赖方向

```
serve (L4) ──> changes (L3) ──> hc (L2)        列实例、读 label、判断认领（都带期限）
                    │        └─> infra (L0)    project::main_root_of / key_on、proc::run_bounded、base64
                    └─ git.rs：唯一起 git 的地方（这个功能里），只收 Sub 枚举
hc/invoke.rs ──> infra/proc.rs                 带期限的子进程（从 hc 搬过去，§2.3）
serve/ws.rs  ──> infra/base64.rs               从 ws.rs 搬过去，ws 和 changes 共用
```

- `changes` 对外只有这几个函数：`summary(costs, deadline) -> Vec<Summary>`、`detail(addr, deadline)`、`log(addr, page, deadline)`、`commit_files(addr, sha, deadline)`、`file_diff(addr, req, deadline)`、`image(addr, req, deadline)`，加上 `view` 里的结构体。serve 只调这几个；并发上限和路由切分在 serve 里。
- `changes` 内部：
  - `git.rs`：起进程、`Sub`、argv；
  - `parse.rs`：status、numstat、raw、log、unified diff，都是纯函数；
  - `target.rs`：实例判定、状态判断；
  - `worktree_file.rs`：读工作区文件，带三道路径检查；
  - `image.rs`：判断图片格式；
  - `mod.rs`：把它们拼起来、管 `Deadline`。
- 每个抽象挡住的变化：
  - `git.rs`：git 的 argv、环境和允许的子命令只改一处；
  - `parse.rs`：git 输出格式的变化不影响路由；
  - `target.rs`：「哪些终端算实例」和左栏的判断一起演进；
  - `worktree_file.rs`：工作区读取的安全规则只写一处；
  - `infra/proc.rs`：hc 和 git 共用同一套管道和期限逻辑；
  - `infra/base64.rs`：只有一份编码实现。
- **不新增的边**：`changes` 不依赖 `flow`、`launch`、`view`；`serve` 不直接碰 git。`arch_tests` 要改的只有：`LAYERS` 里登记 `changes` 为 L3；`SPAWN_ALLOWED` 加 `changes/git.rs`。
- 会一起改的两处：
  - `changes::target` 和 `hc::instances::checked`，都依赖「认领失效」的判断。所以 `target` 直接调 `hc::Claim`，不自己再写一遍。
  - `hc` 新加的 `list_crew_instances_within` 和原来的 `list_crew_instances`：后者改成调前者，传 5 秒。

## 5. 失败模式

| 情况 | 系统的行为 |
|---|---|
| hc 卡住或没装 | 摘要和单个实例的请求都回 502（hc 的报错与 hint 原样，PLAN §4.27）。hc 调用也受请求的截止时间约束，不会超过 4 秒（摘要）或 8 秒（其余）。页面保留上一次的数据，另显示一行错误 |
| 一个 git 命令卡住 | 到期 kill，在后台收尸（`infra::proc`）。摘要里只影响这个实例（`budget`）；单个请求回 502 |
| git 没装 | 摘要里所有实例都是 `no_git`；单个请求回 502，hint 是 `install git and make sure crew serve sees it on PATH` |
| 两次轮询之间，员工提交了 / 改了文件 | 每次都现读，不缓存，下一次轮询就对上。diff 请求的路径已经不在 `status` 里了，回 404，页面重新拉列表。HEAD 变了，详情里的 `head` 跟着变，页面据此重取历史 |
| 员工 rebase / reset 了分支 | 历史从当前 HEAD 往回取，页面拿到的是改写后的历史；正在看的那个提交如果已经不在历史里，`files` / `diff` 回 404 |
| 员工在提交，拿着 `index.lock` | 不受影响（§1.2）：crew 不写索引，也不建锁 |
| 改动视图的请求超过 2 个 | 多出来的回 503 加 hint；页面的轮询等下一轮，diff 和图片隔 1 秒重试（§3.11） |
| 页面切走、abort 了请求 | serve 那边照样跑到完成或到期（最多 8 秒），期间占着名额；新请求如果拿不到名额，就回 503，页面重试 |
| 读线程池满了 | 503 加 hint（PLAN §4.27），页面下一次轮询重试 |
| serve 在请求中途退出 | 外壳回 503 `backend: restarting`（PLAN §4.12 W5），页面照常处理 |
| 输出超过上限 | 读管道的线程照读照丢，不卡住 git；`overflow` 或 `truncated` 如实标出来，不报成「干净」 |
| 摘要的数字不可信（`budget`、`overflow`、`error`、`no_git`） | 页面不显示徽标，不画成 0（demo 的 `summaryBadgeable`） |

## 6. 迁移与回滚

都是新增的路由和模块，没有数据迁移，也不碰 `~/.crew`。分四步，每一步都能单独合并（页面对 404 会退化，先合哪一步都行）：

| 步 | 内容 | 合并后能观察到什么 | 怎么退回 |
|---|---|---|---|
| CH1 库 | 搬家：`infra/proc.rs`（从 hc 搬）、`infra/base64.rs`（从 serve/ws 搬）；`infra::project::main_root_of`；`hc::list_crew_instances_within`；新模块 `src/changes/`；在 `LAYERS` 和 `SPAWN_ALLOWED` 登记 | `make test-lib M=changes`、`make test-lib M=hc`、`make test-lib M=serve::ws` 全过；serve 行为不变 | revert 这个提交 |
| CH2 serve | 6 条路由、路由切分、`query_value`、并发名额、`tests/serve_changes.rs` | 用 `curl` 访问 HTTP 调试端口（带 `X-Crew-Token`）能拿到 JSON；真实 app 不变（页面还在 main 上，没有改动视图） | revert；页面对 404 退化 |
| CH3 前端 | 把 demo 合进来，按 §3.11 接线 | 真 app 里出现徽标、右栏、整页改动页 | revert 前端提交；或者 serve 留着，页面不合 |
| CH4 真机 | WSL 的 app、`/mnt/c` 上的 worktree、原生 Windows（要有 Windows 版 git 的机器）；verify-crew 加一节 `changes.md` | 证据写在仓库外 | 只是文档 |

**CH1、CH2 合入前要做的**：把 PLAN §4.40.7 里的短名，改成 `tests/serve_changes.rs::…`、`changes::git::tests::…` 这样的完整写法，并跑通 `make test-lib M=arch_tests`（`plan_test_names_exist_in_code`）。

## 7. 验证方式

| 决定 | 验证（短名；文件在括号里） |
|---|---|
| 不占索引锁 | `status_does_not_rewrite_the_index`（`tests/serve_changes.rs`：先 touch 所有文件让 stat 变，调摘要，`.git/index` 的 mtime 和大小都不变）；`reads_while_index_lock_is_held`（先建 `index.lock`，摘要、详情回 200，锁文件还在） |
| 仓库配置改不了行为 | `repo_config_programs_are_not_run`：仓库配置了 `core.fsmonitor`、`diff.external`、`diff.x.textconv`，都指向一个写标记文件的脚本，调详情、diff 后标记文件不存在。`repo_config_does_not_change_the_diff_format`：仓库配置了 `diff.noprefix`、`diff.mnemonicPrefix`、`diff.suppressBlankEmpty`、`core.quotePath`，diff 的 JSON 和没配置时逐字相同 |
| 只读子命令 | `changes::git::tests` 的 `only_read_subcommands_exist`（`Sub` 的全部取值恰好是那 7 个） |
| argv 钉死 | `changes::git::tests` 的 `*_argv_is_exact`（§3.3 表格每一行各一条，断言完整 argv 和环境变量，含 `GIT_NO_LAZY_FETCH=1`） |
| git 只在登记的文件里起 | `arch_tests::only_allowlisted_files_spawn_processes`（现有检查，`SPAWN_ALLOWED` 多了一行）；`infra/proc.rs` 里没有 `Command::new` |
| 期限 | `git_gives_up_after_the_deadline`（`changes::git::tests`：用 `sleep` 脚本冒充 git，短期限）；`detail_has_one_deadline_for_all_git_calls`（每个 git 都睡一会儿，总和超过期限：整个请求在期限附近回 502，不是每个命令各等一遍）；`summary_budget_counts_hc_calls`（假 hc 的 `get` 慢，摘要仍在预算内回来，后面的实例记 `budget`）；`summary_marks_slow_instances_budget_and_keeps_others`；`slow_instances_go_last_next_time` |
| 读线程池留给别人 | `changes_requests_leave_read_workers_for_others`（用慢 git 占住改动视图，同时请求 `/api/instances`，要求在期限内 200）；`third_changes_request_is_503_with_hint` |
| 路由切分 | `route_split_reads_sub_paths_and_refuses_slashes`（`/api/changes/t1`、`/api/changes/t1/log`、名叫 `log` 的地址、带 `/` 的地址） |
| 路径校验 | `paths_with_dotdot_or_absolute_are_400`；`worktree_reads_need_the_path_in_status`（未跟踪的 `../secret`、不在 status 里的文件，都是 404）；`changes::worktree_file::tests::a_linked_middle_directory_is_refused`；`pathspec_magic_is_literal`（文件名叫 `*.txt`、`:(top)x`）；`index_side_reads_stage_zero`（文件名叫 `1:foo`）；`percent_encoded_paths_decode`（空格、中文、`&`、`#`） |
| sha 校验 | `commit_outside_branch_is_404`（别的分支上的提交）；`short_sha_is_400`；`branch_named_like_a_sha_is_not_used`（仓库里有个分支叫 40 位十六进制，传它的名字，按 sha 解析） |
| 409 不带 `conflict` | `refusals_are_409_without_conflict_flag`（`gone` 实例的 `log`、不是图片的 `image`：409，回复里没有 `conflict` 字段） |
| 状态 | `state_*` 各一条：`gone`（删目录）、`gone_when_pruned`、`not_git`、`other_project`（label 与仓库对不上）、`unborn`、`overflow`（把上限调小测）、`no_git`（PATH 里没有 git）、`error`（`safe.directory`；临时目录的 owner 造不出来的话，改测「版本太旧」那条路的映射函数） |
| JSON 形状 | `list_json_shape`、`detail_json_shape`、`log_json_shape`、`files_json_shape`、`diff_json_shape`（含 `unmerged`；二进制、`too_large` 时 `additions` / `deletions` 是 0）、`image_json_shape`（逐字段断言，同 `*_matches_cli_json` 的写法） |
| 截断与上限 | `diff_truncates_at_5000_rows`、`long_line_is_cut_at_2000_chars`、`untracked_over_1_mib_is_too_large`、`untracked_lines_are_counted_only_for_listed_files`、`image_over_5_mib_has_no_data`、`file_list_stops_at_200` |
| 图片 | `changes::image::tests`：各位图格式的文件头、SVG 判定（带 BOM、XML 声明、注释）、LFS 指针不是图片；`infra::base64` 的 RFC 4648 测试向量（从 ws.rs 搬过去）；`image_sides_follow_the_diff_sides`（未暂存、已暂存、提交、重命名的 old 侧按 `orig` 取） |
| 合并与提交图 | `log_lists_parents_of_merges_first_parent_first`；`log_is_in_date_order_children_before_parents`（时钟倒拨造出来的提交）；`merge_commit_files_are_against_the_first_parent`；`unmerged_file_diff_is_flagged` |
| 历史 | `log_pages_with_has_more`；`log_limit_over_100_is_accepted`（`limit=120` 回 200、120 条）；`log_limit_over_1000_is_400` |
| 实例范围 | `changes::target::tests`：远端、没有 `crew.project`、认领失效的都排除；带 `crew.interactive` 的用 `foreground.cwd`，其余用 `cwd` |
| 不升 `API_LEVEL` | `arch_tests::desktop_expects_the_served_api_level` 的期望值仍是 8；页面对 404 的退化 demo 已经测过（`model.test.ts`，接线时保留） |
| 页面限流（CH3） | `web/src/changes/source.test.ts`：同时最多 2 个、轮询优先、同 URL 合并、503 时轮询保留旧数据、diff 重试 3 次、abort 不提前释放名额、合并后一方 abort 另一方照样拿到结果、排队中的请求 abort 后不再发出；历史的键在详情失败时不变 |
| 测试隔离 | 全部经 `Sandbox`：临时 git 仓库，`GIT_CONFIG_GLOBAL=/dev/null`；假 hc 用 `FAKE_HC_LS_REPLY`、`FAKE_HC_GET_DIR` 给出指向临时 worktree 的 `cwd` 和 label |
| 假 git 只在 unix 上用 | 用 `Sandbox::path` 放 shell 脚本冒充 git 的测试，标 `#[cfg(unix)]`：`git_gives_up_after_the_deadline`、`detail_has_one_deadline_for_all_git_calls`、`summary_marks_slow_instances_budget_and_keeps_others`、`changes_requests_leave_read_workers_for_others`、`third_changes_request_is_503_with_hint`、`state_no_git`。原生 Windows 的 `Command::new("git")` 不会执行 `.sh`；Windows 上靠真 git 跑的其余用例覆盖，加上 CH4 的真机 |
| 真机 | CH4：WSL 的 app 里 8 个 worktree 都有徽标；`/mnt/c` 上的 worktree 显示 `budget` 时其余照常，左栏不卡；Windows 版 git 读 SVG、PNG 各一次 |

## 8. 已定（2026-12-10）

用户定的（Commander 2026-12-10 经 hc 转达，三条都是原推荐）：

1. **徽标和右栏覆盖哪些实例**：左栏里的全部实例，每个实例按它自己的 `crew.project` 核对（§2.4 A）。不按 serve 自己的项目过滤，因为 app 里的 serve 工作目录是 `~`（实测），按它过滤就什么都看不到。
2. **`/mnt/c` 上的 worktree 慢**（实测每次 `status` 1.6–7.7 秒）：不特殊处理，作为已知限制。每个实例 2 秒期限，慢的排在后面，这一轮不显示它的徽标，其余实例照常（§3.6、§3.9）。没有采用「这类实例每 60 秒数一次」的做法。
3. **未跟踪文件和 diff 里的凭据**：原样显示，不打码。数据是本机、用户自己的文件，只显示在用户自己的 app 里；被 `.gitignore` 忽略的文件（通常的 `.env`）根本不会出现。没有采用「命中 `infra::secrets` 的行打码」：每个 diff 都要扫一遍，和员工在终端里看到的不一致，而且漏报、误报都有。

任务默认（Commander 没有转给用户）：

- **`crew changes` CLI**：不做（§2.7）。以后要加，走 §3.10。

架构上已定，Commander 有异议再提：

- `API_LEVEL` 不升（§2.6）。
- 带期限的子进程搬到 `infra/proc.rs`（§2.3）。
- `core.fsmonitor=false`：超大仓库会慢一点，换来 serve 不会拉起守护进程。
- 历史是 `git log HEAD` 的全部祖先，按 `--date-order`；合并提交的改动按第一个父提交算。
- 历史的分页照 demo：加大 `limit` 从头重取，`limit` 最多 1000，没有钉住 HEAD 的参数（评审 P1-1，Commander 选 A）。页面改成 HEAD 变了才重取历史，不再每 10 秒轮询（§3.8）。
- 一个请求一个截止时间（摘要 4 秒、其余 8 秒）；改动视图同时最多 2 个请求，多的回 503（评审 P1-2）。
- 这组接口的 409 一律是 `Refused`。

## 9. 评审意见的处理（be-review 2026-12-10）

| 编号 | 意见 | 处理 | 改在哪 |
|---|---|---|---|
| P1-1 | 历史分页和 demo 不一致；409 一个码三种意思 | 采纳方案 A：`log?limit=[&skip=]`，`limit` 最多 1000，stdout 上限随 `limit`；去掉 `head` 钉页和 `CommitLog.head`；409 一律 `Refused`。补了历史面的开销（实测）。**另加一条**：页面的历史改成 HEAD 变了才重取。理由：实测 `limit` 1000 时一次 `log` 2 秒，按 demo 每 10 秒轮询，会持续占着约 20% 的一个读线程和一个核；详情本来就带 `head`，按它重取不需要 serve 端的缓存。测试 `log_limit_over_100_is_accepted`、`log_limit_over_1000_is_400`、`refusals_are_409_without_conflict_flag` | §3.4、§3.5、§3.6、§3.8、§3.11、§5、§7 |
| P1-2 | 读线程池可能被占满；单个请求没有总期限 | 四条全做：每个请求一个截止时间（8 秒；摘要 4 秒，含 hc）；`CHANGES_SLOTS = 2`，多的 503 加 hint；按 demo 实际的轮询者重估（§3.8 的表，另外发现整页会同时发出所有展开文件的 diff 请求）；测试 `changes_requests_leave_read_workers_for_others`、`detail_has_one_deadline_for_all_git_calls`。**另加一条**：页面限流（同时最多 2 个，同 URL 合并，503 时重试）。理由：只有 serve 回 503 的话，整页打开时多数 diff 会拿到 503 | §3.6、§3.8、§3.11、§5、§7 |
| P2-1 | 只防住了最后一段符号链接 | 采纳：中间各段要求 `canonicalize(父目录)` 在 worktree 里；单测 `a_linked_middle_directory_is_refused`。不做逐段 `O_NOFOLLOW`，理由写在 §3.4（同一用户、DESIGN 第 9 条） | §2.5、§3.4、§3.9 |
| P2-2 | `:<path>` 有歧义 | 采纳：改成 `:0:<path>`（实测确认了歧义）；测试 `index_side_reads_stage_zero` | §1.2、§3.3 |
| P2-3 | 用户配置会改 `-p` 的输出 | 采纳：共同前缀加 `-c core.quotePath=false -c diff.noprefix=false -c diff.mnemonicPrefix=false -c diff.suppressBlankEmpty=false`（实测 `-c` 盖得过仓库配置）；测试 `repo_config_does_not_change_the_diff_format`，`parse.rs` 补空上下文行的用例 | §3.3、§7 |
| P2-4 | partial clone 的按需取对象 | 采纳：设 `GIT_NO_LAZY_FETCH=1`；git < 2.44 写成已知限制（含孤儿 fetch 占着管道、线程泄漏） | §3.3、§3.9 |
| P2-5 | 「只读」靠黑名单 grep | 采纳：`Sub` 枚举白名单加 `only_read_subcommands_exist`，取代 grep（PLAN §4.40.7 与附录 A 的验证行都改了） | §3.3、§7、附录 A |
| P2-6 | base64 别再手写一份 | 采纳：把 `serve/ws.rs` 的实现搬到 `infra/base64.rs`，共用 | §3.5、§4、§6 |
| P2-7 | 摘要预算没算 hc | 采纳：`hc::get_terminal_within` 加新的 `hc::list_crew_instances_within`，都传剩余预算 | §3.2、§3.6 |
| P2-8 | 未跟踪文件的行数没有个数上限 | 采纳：只数 `file_list` 里的（最多 200 个） | §3.5、§3.6 |
| P2-9 | 契约没写清 | 采纳：二进制、`too_large` 时 `additions` / `deletions` 为 0；冲突改用新字段 `unmerged`，不再借 `truncated`；写明路由切分规则，补测试 | §3.4、§3.5、§3.9 |
| P2-10 | 要求完整 sha | 采纳：只收 40 / 64 位（实测 40 位十六进制的分支名不会干扰解析）；测试 `short_sha_is_400`、`branch_named_like_a_sha_is_not_used` | §3.4 |
| P2-11 | `-C` 写了两处；`main_root` 的参数是私有的；隐藏时停止轮询 demo 已经有了 | 采纳：表里不再写 `-C`，另起一列写目录；改成 `main_root_of(common_dir, toplevel)`；删掉「要改」的说法 | §3.2、§3.3、§3.11 |
| P2-12 | 假 git 在 Windows 上不能用；短名没被检查 | 采纳：这几条测试标 `#[cfg(unix)]`；§6 与 PLAN §4.40.8 写明 CH1、CH2 合入前改成完整写法并跑 `arch_tests` | §6、§7 |

没有不采纳的意见。

第二轮复核（be-review，2026-12-10，PASS）给 CH3 留了 3 条 P2，都已写进 §3.11 和 PLAN §4.40.5 / §4.40.7：

| 编号 | 意见 | 处理 |
|---|---|---|
| P2-1 | 页面限流的名额要等底层回复到达才释放 | 采纳：限流层不把调用方的 `signal` 往下传，abort 时只丢结果；加两条测试 |
| P2-2 | 排队中的请求在 abort 时要出队 | 采纳；加一条测试 |
| P2-3 | 历史的缓存键用最近一次成功拿到的 `head` | 采纳：详情失败、载入中、没取时都沿用上一次的；加一条纯函数测试 |

复核时另外提醒：`rev-parse --verify` 在 stderr 有 ambiguous 警告时 exit 码仍是 0，判断只看 exit 码。已写进 §3.3 的「核对 sha」那一行。

## 附录 A：DESIGN 修改稿（由 Commander 写入；定稿后的 DESIGN 只能由用户或 Commander 修改）

新增第 38 条：

> 38. **网页可以看在岗实例 worktree 的改动与本分支历史，永远只读。**（2026-12-04 用户提出，2026-12-09 demo 定稿，2026-12-10 用户定范围；ADR 0011，PLAN §4.40）看的是每个 crew 实例自己的 git 工作树：未提交的改动（工作区相对本分支 HEAD，含已暂存、未跟踪）和本分支的 `git log`（带提交图）；不和任何分支比较，没有 ahead / behind 和基线。crew 不暂存、不提交、不丢弃、不写索引（git 一律带 `GIT_OPTIONAL_LOCKS=0`），不和员工抢 git 的锁。实例按它自己的 `crew.project` 核对，不是那个项目的仓库不显示。图片改动显示成图片（SVG 也当图片，不内联）。没有对应的 CLI，人和 agent 在终端里直接用 git。验证：PLAN §4.40.7。

第 12 条末尾加一句：「网页还可以只读地看实例 worktree 的改动与历史（第 38 条）。」

第 7 行的架构图索引末尾加：` · [改动视图数据流](arch/10-changes.md)`。

验证表加一行：

> | 38 看改动只读 | PLAN §4.40.7：`tests/serve_changes.rs`（不重写索引、拿着 `index.lock` 也能读、仓库配置的程序不跑、路径与 sha 校验、各 state、JSON 形状、改动视图最多占 2 个读线程），`changes::git` 的完整 argv 单测；`only_read_subcommands_exist`（git 子命令的白名单枚举恰好是 7 个只读子命令） |

## 附录 B：实测记录（2026-12-10，git 2.43.0，临时仓库 `/tmp/chg-probe`，`GIT_CONFIG_GLOBAL=/dev/null`）

- porcelain v2（暂存后又改、重命名、未跟踪）：

  ```
  # branch.oid af3bcbb…
  # branch.head main
  1 MM N... 100644 100644 100644 93bfa43… e6f7319… f3.txt
  2 R. N... 100644 100644 100644 c81f0a3… c81f0a3… R100 g2.txt␀f2.txt
  ? img.png
  ? untracked.txt
  ```

- 空仓库：`# branch.oid (initial)`；`git diff --cached --numstat -z` 给出 `1␉0␉d/e/x`，exit 0；`git log` exit 128。
- `show --format= --diff-merges=first-parent -M --raw --numstat -z HEAD`（一次重命名）：`:100644 100644 a3050f3 a3050f3 R100␀f1.txt␀h1.txt␀0␉0␉␀f1.txt␀h1.txt␀`。
- 关锁时不写索引：touch 全部文件后，关锁跑 `status`，`.git/index` 的 mtime 与大小不变；随后开锁跑一次，`.git/index` 被重写。
- 有 `index.lock` 时，关锁的 `status` exit 0。
- `/mnt/c/Users/<user>/AppData/Local/Temp/crew-chg-probe`：从 crew-rs `git archive HEAD` 解出 683 个文件，约 15 MB。关锁 `status` 三次分别是 2.65 / 3.08 / 1.64 s；touch 全部文件后关锁两次 7.71 / 6.12 s；开锁一次 5.70 s；之后关锁 3.03 s。测完已删除，`ls` 确认目录不存在。ext4 上同样的仓库：0.00 s；touch 后 0.02 s。
- crew-rs 的 8 个 worktree，每个各跑一次 `hc get`、`rev-parse`、`status`：合计 82 ms。`log` 带 `--shortstat` 31 条，第一页和 `--skip=1000` 各一次：合计 267 ms。
