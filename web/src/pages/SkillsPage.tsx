// Skill 页（PLAN §4.13）：宿主说明、每个 skill 在每个目录的状态与安装 / 卸载。
// 第 1 阶段由 fe-dev-2（B）实现。
//
// 稳定句柄：`#skills`（顶栏按钮）、`.skill-row .spath`（每行的目录路径）、
// `#skills-dot`（有可升级的 skill 时亮）。

import { Placeholder } from "./Placeholder";

export function SkillsPage() {
  return (
    <Placeholder
      title="Skill"
      owner="fe-dev-2（B）"
      summary="检测到的 agent、每个安装目录的状态（未装 / 可升级 / 被改过 / 被其他来源占用）、一键安装与逐行安装卸载。"
      endpoints={["/api/skills", "/api/skills/install", "/api/skills/uninstall"]}
    />
  );
}
