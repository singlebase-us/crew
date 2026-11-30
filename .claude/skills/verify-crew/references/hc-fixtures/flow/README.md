# 协作图夹具（假 hc）

`crew-verify launch --hc-fixture .claude/skills/verify-crew/references/hc-fixtures/flow` 用这一组：

- `ls.json`：`hc ls --json --label crew=1` 的回复（6 个 crew 实例）；
- `ls-all.json`：`hc ls --json --all` 的回复（再加根 `t12j`、普通终端 `t20a`、非 crew 启动的 claude `t21b`、已结束的 `t22c`）；
- `get/<地址>.json`：`hc get` 的回复，只放 label `crew.staff`。

画出来应当是：

```
t12j commander（done）─┬─ t14m alice（working）─┬─ t15a bob（idle）
                       │                        └─ t16b carol（blocked，无 profile）
                       ├─ t17c dave（done，无 profile）── t18d erin（hc status = starting，画成 idle）
                       └─ t23e（没有终端名，label 是 bob）
```

- 高亮路径：`t12j → t14m`（alice 在 working）；
- 其他终端：`t21b`（`agent_not_crew`，排第一）、`t20a`（`terminal`）；`t22c` 已结束，不出现；
- alice、bob 是 launch 种的基线员工，标题来自 profile；carol、dave、erin 没有 profile，标题为空。
- `t23e` 模拟前台 `crew run`（PLAN §4.8）：hc 里没有终端名，只有 `get/t23e.json` 里的 `crew.staff: bob`，左栏和协作图应当显示 `lint 样例员工`（bob 的 title）而不是「（未命名）」。

改夹具时同步改这里的说明和 `references/features/flow.md` 的期望值。
