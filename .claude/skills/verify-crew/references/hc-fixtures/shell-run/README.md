# 网页 shell 里前台 `crew run` 的夹具（假 hc）

`crew-verify launch --hc-fixture .claude/skills/verify-crew/references/hc-fixtures/shell-run` 用这一组。
它是 `../flow` 的副本，只改了一个终端：`t30s`（网页新开的 `shell-1`）正被前台
`crew run alice` 认领（PLAN §3.4、§4.8，用户 2026-12-03）。

- `ls.json`：在 flow 的基础上多一行 `t30s`（`crew=1` 的终端，名字仍是 `shell-1`）——
  认领之后它既在 `crew=1` 里、也在 `crew.shell=1` 里，两个标签不互斥；
- `ls-claimed.json`：`hc ls --json --label crew.interactive=1` 的回复，只有 `t30s`；
- `get/t30s.json`：`crew.shell=1`、`crew.interactive=1`、`crew.pid=7300`、`crew.staff=alice`，
  `foreground` 是 `pid 7300` 的 `crew run alice`（认领有效），`argv` 仍是网页 shell 的包装命令，
  所以它同时留在 `shells` 里；
- `shells.json`：同 flow（`t30s` 仍是网页 shell）；
- `ls-all.json`：同 flow 再加 `t30s`，否则组头会画成「已不在」（`present: false`）。

本目录的 JSON 都是**单行**：`hc` 的 stdout 只给一行 JSON，crew 读的是最后一行，多行文件会被当成坏 JSON（`get` 一律失败，终端就不带 `staff`）。

画出来应当是不同的两行并存规则：左栏在岗区多一行按员工显示（alice 的 title，带
「在干什么」或员工名），「Shell」一组里**不再重复**这个地址（`shellRows` 第三个参数）；
前台退出、`crew.interactive` / `crew.pid` / `crew.staff` 摘掉之后（换回 `../flow`）它只剩
「Shell」一行、名字回到 `shell-1`。证据见 `crew-rs-runs/2026-12-03-junior-be-sh-names/`（仓库外）。
