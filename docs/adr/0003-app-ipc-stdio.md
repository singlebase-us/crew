# ADR 0003：前端打进 crew app，页面只走 Tauri IPC，外壳经 `crew serve --stdio` 转发

- 状态：已接受（2026-12-03，用户拍板「直接弄方案 C」；同日定下只做 app、不要浏览器，通道用 stdio，HTTP 只留给测试和调试，`api` 号严格相等）
- 范围：`src/serve/`（新增 `--stdio`，删网页与 cookie）、`desktop/src/`（转发层）、`web/`（invoke + Channel，打进 app）、DESIGN 第 13、15、25 条，PLAN §2、§4.6、§4.7、§4.9、§4.12、§4.14、§4.23、§4.31
- 关联：ADR 0002（读池 + 唯一写线程，stdio 原样复用）；DESIGN 第 14 条（crew 与数据、hc 同一系统，不变）
- 依据：`crew-rs-work/reports/2026-12-03-senior-be-split-frontend-design.md`（方案 B）、`…-senior-be-compare-app-vs-serve.md`（对照 CC Switch、Clash Verge Rev）、`…-senior-be-split-frontend-c-reeval.md`（B 与 C 对比、WSL 一节与实测）、`…-senior-fe-split-frontend-c-reeval.md`（Channel 实测）

## 背景

网页原来嵌在 crew 二进制里，由 `crew serve` 提供，桌面外壳的 WebView 打开 `http://127.0.0.1:<port>`。运行位置是 WSL 时，界面来自 WSL 里的 crew，只装 Windows 版 app 不会更新界面（2026-12-03 踩坑）。页面直连 127.0.0.1 还依赖 WSL2 的 localhost 转发、要 token 和 cookie、受 WebView 的跨站规则限制（WebKitGTK 为此要另开窗口）。

## 决定

1. **页面打进 app**：员工界面（`web/`）和选择页一起构建进 `desktop/ui/dist/`，由 `frontendDist` 打包；crew 主 crate 不再嵌入前端产物，编译 crew 不需要 Node。
2. **页面只走 Tauri IPC**：`api`、`term_open` / `term_input` / `term_text` / `term_ack` / `term_close`、`get_desktop`、`switch_location`、`set_ui_lang`，终端输出经 `Channel` 送达（PLAN §4.31.1）。token 不进页面 JS，页面不发网络请求。
3. **外壳只搬运**：转发 `/api/*` 请求与终端流，不解析所搬的 JSON，不认识员工、记忆，不调用 hc，不读写 `~/.crew`（DESIGN 第 15 条按此改写）。只放行 `/api/` 路径、四个方法、256 KiB 以内的请求体。
4. **外壳 ↔ serve 走 stdio**：`crew serve --stdio`，帧布局同 hc connect（PLAN §4.31.2）。本机和 WSL 是同一套代码，只是拉起进程的命令不同。不开端口、没有 token；stdin 就是数据通道，外壳死了 serve 读到 EOF 退出。
5. **流控端到端**：页面在 xterm 写完后 `term_ack`，外壳转 `TERM_CREDIT`，serve 原样作为 hc 的 CREDIT；serve 不再在写出后替页面记回执。终端输出由外壳「读空就发」合批（无定时器）。
6. **版本**：hello 帧与 `/api/meta` 带整数 `api`（`API_LEVEL = 2`）和 `build {version, commit}`；外壳编进 `EXPECTED_API`，严格相等才开员工界面，否则选择页说明哪边旧了、怎么更新。
7. **HTTP 只留给测试和调试**：同一套路由；guard 改成带 `Origin` 一律拒绝、token 只认 `X-Crew-Token`；删掉 cookie、`?token=` 重定向、写请求的同源 Origin 与 `X-Crew-Request`、`--open`。`GET /` 回给旧版 app 的说明页，`--no-open` 保留让旧版 app 认出 crew。

## 不选的方案

- **A（保持 serve 提供网页）**：界面跟着 WSL 里的 crew 走，只装 app 不更新，错位没有提示。
- **B（页面直连 serve 的 HTTP / WS）**：要 CORS、预检、WS 子协议带 token，token 进页面 JS；仍然依赖 localhost 转发，也绕不开 WebView 的私有网络访问检查。去掉浏览器之后，它剩下的唯一好处（少一跳）被实测证明无关紧要。
- **C 加 TCP**（外壳经 reqwest / tungstenite 连 127.0.0.1）：比 stdio 少约 3 人日，但仍依赖 localhost 转发和 token，还要加依赖。页面侧契约与 stdio 相同，所以没有选它。
- **AF_UNIX / hvsocket / 命名管道**：AF_UNIX 不跨 WSL2 虚拟机；hvsocket 要提权注册服务；命名管道 WSL2 的 Linux 进程连不上。
- **外壳直连 hc**（照搬 herdr-app）：业务（attach、归属、起 shell）会分成外壳一份、crew 一份，违反第 15 条。

## 验证

- 帧与传输：`tests/serve_stdio.rs`（hello、请求往返含写请求与 If-Match、终端数据与 CREDIT、关闭、stdin EOF、magic 行之后只有帧）；`serve::stdio::frame::tests::frame_bytes_match_the_desktop_wire` 与 `desktop/src/wire.rs` 的同名测试钉住同一组字节。
- 外壳：`desktop/src/backend/tests.rs`（往返、路径与方法白名单、读空合批且先于关闭、帧转发、serve 退出时的 503 与 1012、没有 hello 被拒）；`launch::tests::check_api_wants_equal_levels_and_says_who_to_update`。
- 边界：`arch_tests::main_crate_embeds_no_web_assets`、`arch_tests::desktop_expects_the_served_api_level`、`tests::capabilities_grant_the_windows_the_least_they_need`。
- HTTP 收紧：`serve::guard::tests::any_origin_is_refused`、`tests/serve_api.rs::any_origin_rejected`、`tests/serve_term.rs::stream_refuses_any_origin_and_accepts_the_token_header`。
- 实测（2026-12-03，本机 mirrored 网络）：Windows 读 `wsl.exe` 的 stdout 约 360 MiB/s、1 字节往返 p50 0.09 ms；senior-fe 测 Linux webkit2gtk 上 Channel 合批后约 250 MiB/s。Windows WebView2 的 Channel 性能、睡眠唤醒后的通道表现待真机验证。

## 后果与回滚

- 改接口要考虑 `api` 号：回复里只加字段不升；删改字段、改语义、改帧协议要升，并同步 `desktop/src/backend.rs` 的 `EXPECTED_API`（测试会失败提醒）。**2026-12-03 补充**：请求里新增字段也要升（请求体 `deny_unknown_fields`，新页面带新字段打旧 serve 会 400），招聘加 `template` / `ui_lang` 时因此升到 3（PLAN §4.32）。
- 网页只能在 app 里看；verify-crew 改用测试替身或经 CDP 驱动真 app（senior-fe）。
- 未解决（与通道无关）：WSL 空闲关机（W1 保活仍要）、登录 PATH、冷启动、`wsl -l` 超时、`HC_SESSION`、重启后接回员工。app 自带并管理 WSL 里的 crew 另行立项。
- 回滚：revert 合并提交 `feat/app-ipc`；用户机器上在 main 重新 `make install-linux` 与 `make install-windows`（或拷回安装前备份的 crew 二进制）。
