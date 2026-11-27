> PLAN §4.13 在 2026-11-27 瘦身前的原文（基于 `bbd4ddd`），原样保留作历史记录：不再维护，里面的路径、测试名、行号可能已经过时。现行契约见 `docs/PLAN.md` §4.13。

### 4.13 SK：安装 crew 自带的 skill（已撤销）

**已撤销（2026-11-24，用户决定）。** 原方案是 crew 把 teamup 编进二进制（`src/bundled.rs`），提供 `crew skills` 与网页 Skill 页，装进 agent 的用户级 skill 目录，并用 `.crew-skill.json` 标记自己装的目录。撤销起因：网页提示用户去 skillshare 里停用 teamup，而 skillshare 不在 crew 的控制范围内；用户决定「直接把一键安装 skill 的这个功能删了，skill 由用户自行安装」。

因此下列内容随功能删除，不再维护：`src/bundled.rs`、`src/skillinstall.rs`、`src/host.rs`、`src/cli/skills.rs`、`fsutil::stage_dir` / `swap_dir` / `retire_dir`、`AgentKind::skill_install_dir` / `config_dir` / `locate`、三个 `/api/skills*` 路由、网页 Skill 页、`tests/cli_skill_install.rs` 与 `tests/serve_*.rs` 里的 skills 用例。仓库里的 `skills/teamup/` 保留，由用户用 skillshare 等方式自行安装（DESIGN 第 18 条）；员工的固定 skill（DESIGN 第 11 条）不受影响。原来的「自带哪些 skill」「装到哪」「检测哪些 agent」「怎么装」「状态」「当前是哪个系统」「CLI」「HTTP」「网页」「子任务」「验收」「风险与未验证项」小节随功能删除。
