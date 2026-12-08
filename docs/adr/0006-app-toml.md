# ADR 0006：crew app 的设置存进运行 app 那台机器上的 `app.toml`

- 状态：已接受（2026-12-08）。方向由用户定下（「app 存一个叫 app.toml 的东西，而这个 app.toml 在运行 app 的那个机器上，而不是放在运行 crew 的目录上」，同意 Commander 的方案：「ok 可以改了」）；同日用户定下 scrollback 照 VS Code、`config.json` 改名 `.bak`、设置页加「跟随系统」，Commander 定下用 `cache.json`、加 `fixed`，两个外壳依赖获批（见文末「已定」）。
- 范围：桌面外壳（`desktop/`）新增 `app.toml` 的读写与监听、`cache.json`、两条 IPC 命令与一个窗口事件，停用 `config.json`；页面（`web/`）的用户设置改从 `app.toml` 读写，界面状态留在 localStorage；外壳新依赖 `toml_edit`、`notify`。**不动 `crew serve`、不升 `API_LEVEL`。**
- 关联：DESIGN 第 6、12、14、15、21、34 条；PLAN §2（依赖）、§4.12（外壳配置）、§4.23（终端设置）、§4.26（前端依赖方向）、§4.31.1（IPC）、§4.36（本 ADR 的落地：字段表、接口、迁移、验收、拆分）；ADR 0005（文件监听的去抖与指纹，照搬做法）。

## 背景

- 用户会改的设置散在两处：页面的 localStorage（语言 `crew-lang`、主题 `crew-theme`、界面字体 `crew-ui-font`、缩放 `crew-ui-zoom`、终端设置 `crew-term` 一段 URI 编码的 JSON），外壳的 `config.json`（运行位置、每个位置的 crew 路径与工作目录，外加页面语言、主题的副本 `ui_lang` / `ui_theme`，供首帧前与选择页用）。
- 问题：localStorage 手改不了、换机器带不走、清 WebView 数据就没了；`config.json` 不能写注释，又把「用户的选择」和「外壳探测到的缓存」（WSL 里找到的 crew `found`、登录 shell 的 `PATH`、页面上次生效的主题）混在一个文件里。终端回滚行数写死 5000（`web/src/term/session/TermSessions.ts` 的 `SCROLLBACK`），没有地方改。
- 不能动的约束：外壳不依赖主 crate、不读写 `~/.crew`、只搬运不做业务判断（DESIGN 第 14、15 条）；Rust 用户可见文字只写英文（第 21 条）；页面只经 `web/src/api/` 碰 IPC（`web/src/arch.test.ts`）；不轮询（第 34 条同一原则）；crew 的数据和运行 app 的机器可以不是同一个系统（Windows 上的 app + WSL 里的 crew）。

## 决定

1. **位置**：Tauri 的 `app_config_dir()`，即今天放 `config.json` 的目录。Windows `%APPDATA%\dev.herdrcrew.desktop\app.toml`，Linux `$XDG_CONFIG_HOME/dev.herdrcrew.desktop/app.toml`（缺省 `~/.config/…`），macOS `~/Library/Application Support/dev.herdrcrew.desktop/app.toml`。WSL 模式下文件在 Windows 这边，与 crew 的数据无关。开发版可用 `CREW_DEV_APP_DIR` 改到别处（同 `CREW_DEV_HOME`，只在 `tauri::is_dev()` 时认），免得开发与 verify-crew 碰用户自己的文件。
2. **放什么**：`[ui]`（lang、theme、font、zoom）、`[terminal]`（字体、字号、行高、字间距、字重、光标、**scrollback**）、`[terminal.theme]`（auto_detect、dark、light、fixed）、`[location]`（last、`native` 与 `wsl.<发行版>` 的 crew / pinned / workdir）。字段表见 PLAN §4.36.2。界面状态（左栏宽度与折叠、排序、工作区布局、协作图视图、终端热键缩放增量）留在 localStorage。
   - 比 Commander 方案多一个 `[terminal.theme] fixed`：`auto_detect = false` 时用的那个主题（现有 `ThemeChoice.colorTheme`），少了它关掉自动跟随后就没有可选的主题。
3. **外壳探测到的东西不进 `app.toml`，放同目录的 `cache.json`**：WSL 的 `found`、登录 `PATH`，以及页面上次**生效**的主题与语言（`ui_theme_seen`、`ui_lang_seen`，取代 `config.json` 的 `ui_theme` / `ui_lang`）。理由：W2 会在后台改写登录 `PATH`，写进用户的文件会让开着这个文件的编辑器弹「文件已在磁盘上更改」；`ui_theme` 记的是生效结果（跟随系统时是系统当时的明暗），不是用户的选择，写进 `app.toml` 会把「跟随系统」悄悄变成固定值。`cache.json` 删掉没有损失，只是下次多探测一次、首帧可能按系统颜色画。
4. **TOML 由外壳解析，字段由页面解释**（PLAN §4.36.3）：外壳用 `toml_edit` 把文件转成普通 JSON 交给页面（`get_app_config`），页面按字段表校验、坏值用默认并列出问题；页面写入时只发「把某个键设成某值 / 删掉某个键」的操作（`set_app_config`），外壳在**刚读出的文件内容**上逐键改、原子写回。外壳自己只解释三样：它自己的 `[location]`（页面不许写）、首帧要用的 `ui.theme` 与 `ui.lang`（定窗口背景与选择页语言，今天由 `config.json` 副本承担的同一件事）。外壳不知道 `terminal.*` 是什么，新加设置不用改外壳。
5. **保留注释与不认识的键**：只改被操作的那个键的值；新键追加在所属表末尾；缺的表新建。一个文件从没存在过时，外壳写入的第一版带一行说明注释。
6. **手改实时生效**：外壳用 `notify` 8.2 监听这个目录（不递归），只认名字是 `app.toml` 的事件，丢掉 `Access`；去抖（安静 150 ms、最长 1 s，同 ADR 0005）后比文件的全部字节（≤ 256 KiB），与外壳上次读到或写入的不同才算变化：`revision` 加一、更新外壳自己用的 `[location]` 与首帧提示，向 `crew` 窗口发无载荷的 `app-config-changed`，页面再调 `get_app_config`。外壳自己写的字节已记下，不会自激。
7. **解析失败不覆盖**：`get_app_config` 返回 `doc: null` 与 `error {line, column, message}`；页面用默认值（启动时）或保持上一份好的值（运行中手改到一半保存时，不让界面整体跳回默认），设置页顶部写明第几行第几列；此时 `set_app_config` 一律拒绝（`Problem`：先修文件或删掉它，什么都没写），迁移也不做。外壳启动时 `[location]` 读不出就像今天读坏 `config.json` 一样打开选择页并显示错误；点「启动」照常启动，只是不保存（stderr 记一行）。
8. **并发以文件为准**：外壳进程内一把锁串起「读 → 改 → 原子写（同目录临时文件 → fsync → rename → unix 上 fsync 目录）」，页面写入、外壳写 `[location]`、监听线程都走它。页面不持有可写回的整份副本，只发叶子键的操作，所以手改了别的键不会被页面盖掉；同一个键在毫秒级窗口里两边都改时，后落盘的赢，监听随即把文件的真实内容推给页面。不加跨进程文件锁：编辑器不认它。
9. **迁移一次**：外壳启动时，没有 `app.toml` 而有 `config.json` 就把运行位置搬进 `app.toml`、探测缓存搬进 `cache.json`，成功后把 `config.json` 改名为 `config.json.bak`、留着不删。页面第一次拿到可解析的 `app.toml` 时，把 localStorage 里与默认值不同、而文件里还没有的设置写进去，记 `crew-app-toml-migrated`；旧 localStorage 键不删（降级回旧版时它们照旧可用）。`crew-term` 里的热键缩放增量拆到 localStorage 的 `crew-term-zoom`。
10. **scrollback 照 VS Code，只有一个设置**：`terminal.scrollback`，默认 5000（今天的值），下限 0，不设上限，设置页说明写清越大越占内存；重连时向 serve 要的历史行数取 `min(scrollback, 5000)`，5000 是 serve 的上限（PLAN §4.26 WB2 的 `MAX_HISTORY`），serve 不改。VS Code 的 `terminal.integrated.scrollback` 默认 1000、没有上限，另有 `persistentSessionScrollback`（默认 100，不超过 `scrollback`）管恢复会话时补回多少；crew 不另设第二项，补回行数由 serve 的上限封顶。

## 备选方案与不选的理由

| 方面 | 选项 | 结论 |
|---|---|---|
| 存在哪 | 什么都不改（localStorage + `config.json`） | 不选：手改不了、带不走、scrollback 无处可设——就是要解决的问题 |
| | 放 crew 的数据目录（`~/.crew/app.toml`，经 serve 读写） | 不选：用户明确要「运行 app 的那台机器」；Windows app + WSL crew 时它会跑到 WSL 里，切到本机模式就是另一份；外壳不读写 `~/.crew`（DESIGN 第 15 条），只能再给 serve 加接口和 `API_LEVEL` |
| | **app 配置目录的 `app.toml`（选定）** | 与今天的 `config.json` 同目录，Tauri 三个平台都给好了路径 |
| 格式 | 扩展 `config.json` | 不选：不能写注释，手改不友好 |
| | YAML | 不选：crew 别处都是 TOML（DESIGN 第 6 条），多一套解析器 |
| | **TOML（选定）** | 与 `profile.toml`、`config.toml` 一致 |
| 谁解析 | 外壳按字段建强类型结构（serde） | 不选：外壳就得懂每个字段的含义与范围，页面加一个设置要改外壳、违反「外壳只搬运」；serde 往返也丢注释 |
| | 外壳只搬原文，页面用 JS 库解析并整份写回 | 不选：外壳为了 `[location]` 与首帧本来就要解析，两个解析器可能对同一个文件给出不同结论；JS 侧能保留注释的 TOML 编辑库（如 `toml-patch`）维护少、用户少；整份写回会盖掉页面读完之后的手改 |
| | **外壳通用地转 JSON、按叶子键改写，页面解释字段（选定）** | 外壳代码不随设置增减而变；只有一个解析器；写入粒度到键 |
| 保留注释 | `toml`（serde）读 → 改 → 写 | 不选：丢注释、重排键 |
| | `taplo` | 不选：面向格式化器与 LSP，依赖多，比需要的重 |
| | **`toml_edit`（选定）** | cargo 自己改 `Cargo.toml` 用的就是它；`Cargo.lock` 里已有 0.25.19 |
| 实时生效 | 定时比 mtime | 不选：轮询（第 34 条同一原则） |
| | 窗口获焦时重读 | 不选：编辑器与 app 并排时用户改完只看不点，看不到变化 |
| | `tauri-plugin-fs` 的 watch | 不选：要给页面开文件系统权限（今天 capability 刻意不给），而且它内部也是 `notify` |
| | **外壳里用 `notify` 监听目录（选定）** | 与主 crate 同一版本 8.2（Rust 1.90 的外壳也能用），`Cargo.lock` 里已有；监听目录而不是文件：原子替换与编辑器的「写新文件再改名」都会让对单个文件的监听失效 |
| `config.json` 去留 | 留着、两边同步写 | 不选：两个来源迟早漂移（DESIGN 第 30 条同一理由） |
| | 迁移后立即删除 | 不选：降级回旧版时选择页出现一次、要重新选位置，且没有恢复办法 |
| | **迁移后改名 `config.json.bak`、留着不删（选定，用户 2026-12-08）** | 降级效果与删除相同，但用户把它改回原名就能恢复；新版不读它 |

## 后果

- `desktop/` 多两个依赖（PLAN §2 草稿；预计 `Cargo.lock` 不新增包，实现时以 `cargo tree` 核对）与约 400 行 Rust（纯函数为主）；外壳从「不读用户写的东西」变成「读写一份用户文件」，仍不解释其中的页面设置。
- 页面的偏好读取从同步（localStorage）变成启动时 await 一次 IPC；首帧仍等 `page_ready`，窗口背景由外壳按 `app.toml` / `cache.json` 先画对，不闪。
- `~/.config` / `%APPDATA%` 在网络盘、重定向文件夹上时可能收不到事件：手改要等下次启动生效，外壳 stderr 说明，不轮询（同第 34 条）。
- 用户手改出错只影响自己那几个字段：坏值逐项回默认，语法错时整份用默认 / 上一份好的值，文件原样不动。
- DESIGN 第 12 条里「这些……都是浏览器偏好，存 cookie」已经过时（PLAN §4.31 起是 localStorage），本次一并改写（下节）。

## 验证方式

| 决定 | 验证（PLAN §4.36.9 有完整清单；PLAN 里写短名，实现时改成下面的完整写法） |
|---|---|
| 4 外壳只做通用转换 | `desktop/src/appfile.rs::tests::toml_turns_into_plain_json`、`desktop/src/appfile.rs::tests::ops_refuse_objects_long_paths_and_the_location_table`；源码检查：`git grep -nE '"(terminal\|font_size\|scrollback\|zoom)"' -- desktop/src` 无输出（外壳里不出现页面字段名） |
| 5 保留注释与未知键 | `desktop/src/appfile.rs::tests::set_keeps_comments_and_unknown_keys`（整份文本逐字比对）、`desktop/src/appfile.rs::tests::set_creates_missing_tables_and_quotes_odd_keys` |
| 6 手改实时生效、不自激 | `desktop/src/appwatch.rs::tests::only_app_toml_wakes_the_watcher`、`desktop/src/appwatch.rs::tests::a_burst_fires_once_after_the_quiet_window`、`desktop/src/appwatch.rs::tests::own_write_sends_no_event`、`desktop/src/appwatch.rs::tests::a_hand_edit_reaches_the_callback_once`（真 inotify）；verify-crew 真 app 演示 |
| 7 解析失败不覆盖 | `desktop/src/appfile.rs::tests::a_parse_error_names_line_and_column`、`desktop/src/appfile.rs::tests::a_broken_file_refuses_every_write`；`web/src/prefs/appToml.test.ts::a broken file keeps the last good values while running and uses defaults at start`；演示里文件 sha256 前后一致 |
| 8 以文件为准 | `desktop/src/appfile.rs::tests::ops_apply_to_the_text_on_disk_not_to_a_cached_copy`、`web/src/prefs/store.test.ts::an older revision never replaces a newer one` |
| 9 迁移一次、可降级 | `desktop/src/migrate.rs::tests::config_json_moves_to_app_toml_and_cache_then_becomes_bak`、`desktop/src/migrate.rs::tests::an_existing_app_toml_wins_over_config_json`、`desktop/src/migrate.rs::tests::a_broken_config_json_is_left_alone_and_reported`；`web/src/prefs/appToml.test.ts::migration writes only values that differ from the defaults and are missing from the file`、`web/src/prefs/appToml.test.ts::migration waits for a file that parses` |
| 10 scrollback | `web/src/prefs/appToml.test.ts::a negative or non-integer scrollback falls back to 5000 and large values are kept`、`web/src/term/size.test.ts::history asks for the scrollback but never more than MAX_HISTORY` |
| 1 位置与隔离 | `tests::the_app_file_lives_in_the_config_dir_unless_dev_overrides_it`；`dev::tests::the_installer_builds_without_development_mode`（已有，保证 `CREW_DEV_APP_DIR` 进不了安装包） |
| 权限 | `tests::capabilities_grant_the_windows_the_least_they_need`（已有，加两条命令） |

## 回滚

- 页面（AT3）单独 revert：页面回到读 localStorage（旧键没删，值停在迁移那一刻）；`app.toml` 留在磁盘上无人读。
- 外壳（AT1、AT2）revert：外壳回到读 `config.json`；它已被改名为 `.bak`，所以选择页出现一次，或者手动改回原名。`app.toml`、`cache.json` 留着不影响旧代码。
- 没有不可逆的数据操作：迁移不删 localStorage、不删 `config.json` 的内容。

## 已定（2026-12-08）

- **Q1 scrollback**（用户）：照 VS Code 只保留 `terminal.scrollback` 一个设置，默认 5000，下限 0，不设上限，说明里写清越大越占内存；重连补回 `min(scrollback, 5000)` 行，serve 不改。
- **Q2 `config.json`**（用户）：迁移后改名 `config.json.bak`，留着不删。
- **Q3 探测缓存**（Commander）：放 `cache.json`。
- **Q4 设置页「跟随系统」**（用户）：加，作为主题的第三个选项（PLAN §4.36.10 AT3）。
- **Q5 `fixed`**（Commander）：加。
- **依赖**：`toml_edit` 0.25、`notify` 8.2 批准，只用于 `desktop/`。
- **DESIGN**：下一节的文字由 Commander 写进 DESIGN.md。

## 拟加入 DESIGN 的文字

新增第 35 条：

> 35. **crew app 的设置存在运行 app 的那台机器上的 `app.toml`，手改即时生效。**（2026-12-08 用户提出并同意方案，ADR 0006，PLAN §4.36）文件在外壳的应用配置目录（Windows `%APPDATA%\dev.herdrcrew.desktop\app.toml`，Linux `~/.config/dev.herdrcrew.desktop/`，macOS `~/Library/Application Support/dev.herdrcrew.desktop/`），与 crew 的数据目录无关：Windows 上的 app 连 WSL 里的 crew 时它仍在 Windows 这边。里面只放用户会主动改的设置：界面（语言、主题、字体、缩放）、终端（字体、字号、行高、字间距、字重、光标、回滚行数（照 VS Code 不设上限，重连补回的行数受 serve 的 5000 行上限封顶）、配色）、运行位置；界面状态（左栏宽度与折叠、排序、工作区布局、协作图视图、终端热键缩放）留在页面的 localStorage，外壳探测到的东西（WSL 里的 crew、登录 PATH、页面上次生效的主题与语言）放同目录的 `cache.json`。外壳用 `toml_edit` 读写、保留注释和不认识的键，用文件事件监听手改（不轮询），把内容转成 JSON 交给页面；字段的含义、范围与默认值只由页面判断，外壳只解释它自己的运行位置和首帧要用的主题、语言。文件写坏时不覆盖：报第几行，页面用默认值或上一份好的值，拒绝写入。旧版的 localStorage 设置与 `config.json` 在第一次启动时迁移一次。验证：PLAN §4.36.9。

改写第 12 条末句（原文「这些和工作区布局（第 28 条）都是浏览器偏好，存 cookie（桌面外壳每次换端口，localStorage 会丢），不写 crew 的数据。」）为：

> 语言、主题、界面字体与缩放、终端设置存在 app 所在机器的 `app.toml`（第 35 条）；左栏宽度、排序、工作区布局（第 28 条）这类界面状态存页面的 localStorage。两者都不写 crew 的数据。

第 15 条在「外壳不含业务逻辑……也不读写 `~/.crew`」之后补一句：

> 外壳读写并监听它自己配置目录里的 `app.toml`（第 35 条），只做格式转换与按键改写，不解释页面设置的含义。

「第 1、3、8、12–30 条的验证方式」表加一行：`| 35 app 设置存在本机 app.toml | PLAN §4.36.9：desktop/src/appfile.rs、appwatch.rs、migrate.rs 的单测，web/src/prefs/*.test.ts，verify-crew 真 app 手改演示 |`。
