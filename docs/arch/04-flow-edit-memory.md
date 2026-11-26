# 流程：人在网页上改记忆

PLAN §4.7。网页操作的 actor 固定是 `human`；顺序与 CLI 相同：持锁 → 读 → 校验 → 写日志 → 写文件。
新增（`POST`）额外查重：与已有条目的 TF-IDF 余弦 ≥ `CANDIDATE_THRESHOLD` 就返回 409 和候选列表，`not_same_as` 里列出的 id 不算。

```mermaid
sequenceDiagram
    participant B as 浏览器
    participant S as src/serve
    participant M as memory（库）
    participant F as fsutil
    B->>S: POST …/memory {title, text, not_same_as?}<br/>或 PUT …/memory/7f3a {title?, text?, project?, until?, base}
    S->>S: Host / Origin / token / X-Crew-Request 校验
    S->>M: add(not_same_as) 或 update_if(base)
    M->>M: 取 StaffLock，查重或比较 base，凭据扫描（含标题）
    alt 与已有条目太像（add）
        M-->>S: 候选 id / 标题 / 分数
        S-->>B: 409 {error, hint, similar}
    else base 已变或命中凭据
        M-->>S: Error + hint（凭据只报模式名）
        S-->>B: 409 {error, hint}，版本冲突还带 conflict: true
    else 通过
        M->>F: 追加 memory.log，原子写 memory.toml
        S-->>B: 201（add）或 200（update）{op, action, id, entry}
    end
```

验证：`tests/serve_write.rs` 的 `memory_add_update_retire_undo_match_cli`、`memory_add_similar_returns_409_with_candidates`、`memory_update_with_stale_base_returns_409`、`memory_secret_refused_without_echo`。
