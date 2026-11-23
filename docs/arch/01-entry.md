# 入口：三个薄壳，一套库

DESIGN 第 1、12 条。三个入口都只做“解析输入 → 调库 → 格式化输出”，业务判断全部在库 crate `crew` 里。

```mermaid
flowchart LR
    H["人<br/>浏览器 / 桌面外壳"] -->|"HTTP 127.0.0.1<br/>token + Host / Origin 校验"| S["crew serve<br/>src/serve/"]
    C["Commander / pi 员工"] -->|命令行| L["crew #lt;子命令#gt;<br/>src/cli/"]
    A["claude / codex 员工"] -->|"stdio，--staff 或 CREW_STAFF 识别身份"| M["crew mcp<br/>src/mcp/"]
    S --> K["库 crate crew<br/>全部业务判断"]
    L --> K
    M --> K
```

验证：网页接口的 JSON 与对应 CLI 的 `--json` 一致（`tests/serve_api.rs` 的 `*_matches_cli_json`）。
