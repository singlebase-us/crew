# ADR 0005：员工数据变化由 `crew serve` 监听文件事件、经 stdio 主动推给 app

- 状态：已接受（2026-12-07）。方案 A（事件驱动、不轮询、不靠获焦）由用户拍板；同日用户按架构师报告（`~/.crew/reports/336-staff-events.md`「需要拍板」）的建议定下其余五项：收不到事件时只在 serve stderr 说明、不兜底，`/api/meta` 不加字段；`API_LEVEL` 升号；加 `GET /api/events/ws`；本次不刷新已打开的员工页、不监听用户级 skill 目录；批准 `notify` 8.2。
- 范围：`crew serve` 新增文件监听与 stdio 帧 `0x30 EVENT`、外壳新增窗口事件 `serve-event`、页面的静默重取；新依赖 `notify`。
- 关联：DESIGN 第 34 条（本条的决定）、第 13、14、15 条；PLAN §2（依赖）、§4.31（IPC 与帧协议、版本）、§4.35（落地、失败模式、验收、拆分）；看板 crew-rs#336。

## 背景

左栏员工列表与 lint 只在页面挂载时取一次（`web/src/App.tsx` 的 `useAsync`），只有 app 自己的写入会 `reload()`。CLI、MCP、app 终端里的 Commander 改了员工，左栏不变。用户 2026-12-07 定下：只做事件驱动，不要定时轮询，也不要窗口获焦刷新兜底。

## 决定

1. **serve 监听，写入方不用管**：`<CREW_HOME>` 不递归、`<CREW_HOME>/staff/` 递归，用 `notify` 8.2（Linux inotify、Windows ReadDirectoryChangesW、macOS FSEvents）。不选「写入方通知 serve」：stdio 模式的 serve 没有能被找到的地址，旧版本 crew 和手改文件也不会通知。
2. **事件只是唤醒，推不推由指纹定**：`Access` 类事件不算数（serve 自己读文件、持锁会产生它们，2026-12-07 实测）；其余事件去抖（安静 150 ms，最长 1 s）后算 `staff/` 与 `config.toml` 的「路径、长度、修改时间」指纹，与上次推送时相同就不推。这样同时挡住自激、原子写的多条事件和 Windows 粗粒度的事件种类。
3. **帧只说「该重取了」**：`0x30 EVENT`，channel 0，payload `{"topic":"staff"}`。不带员工名与改动内容，页面一律重取；丢、重、合并都不会让页面错。外壳把 payload 原文发成窗口事件 `serve-event`，不解析。
4. **页面静默重取并补跑**：数据相同不换引用、失败留旧数据；重取在途时又来事件，回来后补跑一次。
5. **HTTP 调试口加 `GET /api/events/ws`**：只给 verify-crew 的替身，校验同终端 WS；第一条连接到来时才起监听。
6. **`API_LEVEL` 升一号**：照 PLAN §4.31.3「新增路由也升」。旧外壳虽然会丢掉不认识的帧、照样能用，但左栏不跟着变就是这个 bug 本身；升号让版本不配时在 hello 就报出升级命令。
7. **收不到事件时不兜底**：监听起不来、或数据在 9P / drvfs / 网络盘上（2026-12-07 实测 WSL2 `/mnt/c` 无事件）时只写 stderr，左栏回到今天的行为；`/api/meta` 不加字段，页面不提示。

## 后果

- 主 crate 多一个依赖（各平台新增 5–6 个 crate，无 tokio，见 PLAN §2）。
- `crew lint` 依赖的 agent 用户级 skill 目录不在监听范围：它们变了要等下一次员工事件或重开 app。
- 原生 Windows 上指纹的 `read_dir` 与 `crew delete` / `crew rename` 的目录改名撞上时，改名可能报「被占用」（与今天页面读目录的风险相同），PLAN §4.35.9 安排实测。
- 以后在岗实例改为推送时复用帧、窗口事件、`Hub` 与页面订阅，事件源另做（PLAN §4.35.11）。

## 回滚

revert EV 各提交，`API_LEVEL` 与 `EXPECTED_API` 一起回到原号；没有数据格式变化，不需要迁移。页面的 EV4 单独 revert 后退回「只在 app 自己写入时更新」。
