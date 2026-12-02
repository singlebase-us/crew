# crew serve 生命周期

`crew serve` 是 crew app 的后端（PLAN §4.31）：app 用 `crew serve --stdio` 起它，经 stdin / stdout 的帧通信（契约测试在 `tests/serve_stdio.rs`），外壳退出时管道关闭、serve 退出。本文件验证的是给测试和调试用的 HTTP 口：只绑 127.0.0.1，stdout 首行打印带 token 的地址，所有 `/api/*` 要 token；带 `--exit-on-stdin-close` 时 stdin 读到 EOF 就退出（PLAN §4.6、§4.12）。这些都能在 Linux 上直接验证，不需要窗口。

## Sub-features

- `serve-addr` stdout 只有一行 `http://127.0.0.1:<port>/?token=<hex>`；`--port 0` 由系统分配端口。
- `serve-token` 不带 token 的 `/api/*` 返回 401；带 `X-Crew-Token` 正常。
- `serve-stdin-eof` 带 `--exit-on-stdin-close`：stdin 关闭后停止接收新请求，以 0 退出，stderr 一行 `crew: stdin is closed, stopping the server`；请求卡住超过 5 秒直接退出。
- `serve-parent-killed` 持有写端的父进程被 `kill -9` 后，serve 同样退出（这就是外壳被强杀的情形）。
- `serve-default` 不带开关时，stdin 关闭（包括 `</dev/null`）不影响运行。
- `serve-help` `crew serve --help` 列出 `--stdio`、`--no-open` 与 `--exit-on-stdin-close`；外壳靠 `--stdio` 这一行判断 crew 够不够新（PLAN §4.31.2）。

## How to get to it (user POV)

- 网页用户：不直接接触；`crew-verify launch` 起的是 HTTP 口，给网页驱动的测试替身用（SKILL.md「网页」）。
- 桌面外壳：启动时自动带 `serve --stdio`。
- CLI：`crew serve [--port N] [--no-open] [--exit-on-stdin-close]` 或 `crew serve --stdio`（`--no-open` 保留但不起作用）。

## Driving it with crew-verify

Preconditions: 一个已 `launch` 的 run（只为了借它的隔离环境；下面另起的 serve 与 run 自带的那个互不影响），在 run 目录里执行。

- `serve-addr` / `serve-token` → `crew-verify doctor` → 其中「带 token 的 /api/meta」「不带 token 的 /api/staff 返回 401」两项 OK。
- `serve-stdin-eof` → `(sleep 1) | crew-verify cli -- serve --port 0 --no-open --exit-on-stdin-close >out 2>err; echo $?` → 约 1 秒后 exit `0`；`out` 是一行地址；`err` 末行 `crew: stdin is closed, stopping the server`。
- `serve-parent-killed` → `( sleep 300 & echo $! > writer.pid; wait ) | crew-verify cli -- serve --port 0 --no-open --exit-on-stdin-close >out 2>err &`，等 2 秒，`kill -9 $(cat writer.pid)`（`sleep` 扮演持有写端的外壳，只杀记下的这个 PID） → 1 秒内 `err` 末行出现 `crew: stdin is closed, stopping the server`，`ps -eo pid,args | grep '[e]xit-on-stdin-close'` 里不再有 `crew serve` 行（二进制路径是 cargo 的 target 目录下 `debug/crew`）。
- `serve-default` → `timeout 3 crew-verify cli -- serve --port 0 --no-open </dev/null; echo $?` → exit `124`（被 timeout 杀，说明它没因 stdin 关闭而退出）。
- `serve-help` → `crew-verify cli -- serve --help` → 含 `--stdio`、`--no-open` 与 `--exit-on-stdin-close` 三行，没有 `--open`。

证据：每条的完整命令、退出码、`out`/`err` 内容，`serve-parent-killed` 另存杀前杀后的 `ps -eo pid,args | grep exit-on-stdin-close`。

## Gotchas

- **`</dev/null` 也算 stdin 关闭**：带开关时会立刻退出。这是开关默认关闭的原因，别把它当缺陷。
- `crew-verify cli` 会把 stdin 原样交给 crew，所以管道写法有效；不要在 `cli --` 后面再套 `bash -c`，否则 stdin 会落到中间的 shell。
- doctor 的 cmdline 检查只认 `serve --port 0 --no-open`：run 自带的 serve 不带开关，验证开关时另起一个，不要改 launch。
- 用 `pgrep -f` 数进程会把包着命令的 shell 也数进去，判断残留看 `ps` 里的 `crew serve` 行（二进制路径是 cargo 的 target 目录下 `debug/crew`）。
- 杀进程只按自己记下的 PID，不按名字批量杀（SKILL.md 硬规则 5），机器上可能还有用户自己的 crew serve。
- Windows 本机 / WSL 下外壳被强杀的效果要在真机验证，见 `desktop.md`。
