# 流程：人在网页上改记忆

PLAN §4.7。网页操作的 actor 固定是 `human`；顺序与 CLI 相同：持锁 → 读 → 校验 → 写日志 → 写文件。

```mermaid
sequenceDiagram
    participant B as 浏览器
    participant S as src/serve
    participant M as memory（库）
    participant F as fsutil
    B->>S: PUT /api/staff/fe-dev/memory/7f3a {text, base}
    S->>S: Host / Origin / token / X-Crew-Request 校验
    S->>M: update_if(base)
    M->>M: 取 StaffLock，比较 base，凭据扫描
    alt base 已变或命中凭据
        M-->>S: Error + hint（凭据只报模式名）
        S-->>B: 409 {error, hint}
    else 通过
        M->>F: 追加 memory.log，原子写 memory.toml
        S-->>B: 200 {op, action, id, entry}
    end
```

验证：`tests/serve_write.rs` 的 `memory_add_update_retire_undo_match_cli`、`memory_update_with_stale_base_returns_409`、`memory_secret_refused_without_echo`。
