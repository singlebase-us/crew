// Skill 页（PLAN §4.13）：宿主说明、每个 skill 在每个安装目录的状态、一键安装与逐行安装 / 卸载。
//
// 状态全部来自 `/api/skills`（= `crew skills status --json`），页面只翻译标签、发请求、显示
// hint，不自己判断目录能不能装 —— 判断在 Rust 侧，网页与 CLI 才不会给出两套结论。
//
// 稳定句柄（verify-crew 的 skills 旅程）：`#skills`、`.skill-row .spath`、
// `main button.primary`（一键安装，置灰原因在 `title` 里）、`#skills-dot`。

import { useState } from "react";
import { explain } from "../api/client";
import { api } from "../api/endpoints";
import type {
  AgentStatus,
  SkillActionResult,
  SkillStatus,
  SkillStatusName,
  SkillTarget,
  SkillsReport,
} from "../api/types";
import { useConfirm } from "../shell/Dialog";
import { useToast } from "../shell/Toast";

/** 状态标签与颜色，与旧网页一致（颜色类在 app.css 的 `.st.*`）。 */
const STATUS: Record<SkillStatusName, [label: string, cls: string]> = {
  missing: ["未装", "i"],
  duplicate: ["别处已有同名", "i"],
  current: ["已装最新", "d"],
  outdated: ["可升级", "b"],
  newer: ["已安装更新的版本", "i"],
  modified: ["被改过", "b"],
  foreign: ["被其他来源占用", "b"],
};

const VIA: Record<string, string> = { path: "PATH", dir: "目录" };

const ACTION: Record<string, string> = {
  installed: "已安装",
  upgraded: "已升级",
  unchanged: "已是最新",
  skipped: "跳过",
  refused: "被拒绝",
  removed: "已卸载",
  absent: "没有安装",
};

/** missing / outdated 才能装；current / outdated / newer 说明目录带 crew 标记且没被改过，可以卸。 */
const INSTALLABLE = new Set<SkillStatusName>(["missing", "outdated"]);
const UNINSTALLABLE = new Set<SkillStatusName>(["current", "outdated", "newer"]);

export interface SkillsPageProps {
  report: SkillsReport | null;
  error: string | null;
  loading: boolean;
  /** 重新取一次状态。 */
  onReload: () => void;
  /** 安装 / 卸载后就地更新（不重新请求状态），同时让顶栏圆点跟着变。 */
  onApplied: (next: SkillsReport) => void;
}

export function SkillsPage({ report, error, loading, onReload, onApplied }: SkillsPageProps) {
  const notify = useToast();
  const [confirmEl, confirm] = useConfirm();
  const [pending, setPending] = useState(false);

  if (error !== null) {
    return (
      <div className="body">
        <div className="finding err">
          <div>{error}</div>
        </div>
        <p>
          <button type="button" className="btn" onClick={onReload}>
            重新载入
          </button>
        </p>
      </div>
    );
  }
  if (report === null) {
    return <div className="empty muted">{loading ? "加载中…" : "读取不到 skill 状态。"}</div>;
  }

  const rows = report.skills.flatMap((skill) => skill.targets.map((target) => ({ skill, target })));
  const reason = disabledReason(rows, report);
  const canInstall = reason === "";

  /** 按返回的 results 就地改状态与 hint，再用同一份报告重画（PLAN §4.13）。 */
  const apply = (results: SkillActionResult[]) => {
    const next: SkillsReport = {
      ...report,
      skills: report.skills.map((skill) => ({
        ...skill,
        targets: skill.targets.map((target) => {
          const hit = results.find((result) => result.skill === skill.name && result.path === target.path);
          return hit === undefined ? target : { ...target, status: hit.status, hint: hit.hint ?? null };
        }),
      })),
    };
    onApplied(next);
    notifyResults(results, notify);
  };

  const post = async (path: "install" | "uninstall", agents?: string[]) => {
    setPending(true);
    try {
      const { data } = await (path === "install" ? api.skills.install(agents) : api.skills.uninstall(agents));
      apply(data.results);
    } catch (err) {
      const { message, hint } = explain(err);
      notify({ text: `${message}${hint ? `。提示：${hint}` : ""}`, error: true });
    } finally {
      setPending(false);
    }
  };

  const uninstall = async (skill: SkillStatus, target: SkillTarget) => {
    const ok = await confirm({
      title: `卸载 ${skill.name}`,
      message: `会删掉这个目录（连同里面的文件）：${target.path}`,
      okLabel: "卸载",
      danger: true,
    });
    if (!ok) return;
    await post("uninstall", target.agents);
  };

  return (
    <>
      <div className="head">
        <div className="title-row">
          <h1>Skill</h1>
          <div className="actions">
            <button
              type="button"
              className="btn primary"
              disabled={!canInstall || pending}
              title={canInstall ? "" : reason}
              onClick={() => post("install")}
            >
              一键安装到检测到的 agent
            </button>
          </div>
        </div>
        <div className="meta">
          <span className="muted">检测到的 agent</span>
          {report.agents.map((agent) => (
            <span key={agent.name} className={`st ${agent.detected ? "d" : "i"}`}>
              {`${agent.name} ${agent.detected ? "✓" : "—"}${agent.via === null ? "" : `（${VIA[agent.via] ?? agent.via}）`}`}
            </span>
          ))}
        </div>
      </div>
      <div className="body">
        <p className="skill-note">{hostNote(report)}</p>
        {report.skills.map((skill) => (
          <div key={skill.name} className="skill-card">
            <div className="card-head">
              <h2>{skill.name}</h2>
              <span className="count faint">{`自带版本 ${skill.version}`}</span>
            </div>
            {skill.targets.map((target) => {
              const [label, cls] = STATUS[target.status] ?? [target.status, "i"];
              return (
                <div key={target.path} className="skill-row">
                  <span className="spath">{target.path}</span>
                  <span className="sagents">{target.agents.join("、")}</span>
                  <span className={`st ${cls}`}>{label}</span>
                  <span className="acts">
                    {INSTALLABLE.has(target.status) ? (
                      <button
                        type="button"
                        className="btn primary"
                        disabled={pending}
                        onClick={() => post("install", target.agents)}
                      >
                        {target.status === "outdated" ? "升级" : "安装"}
                      </button>
                    ) : null}
                    {UNINSTALLABLE.has(target.status) ? (
                      <button
                        type="button"
                        className="btn danger"
                        disabled={pending}
                        onClick={() => uninstall(skill, target)}
                      >
                        卸载
                      </button>
                    ) : null}
                  </span>
                  {target.hint === null ? null : <span className="hint">{target.hint}</span>}
                </div>
              );
            })}
          </div>
        ))}
        {canInstall ? null : <p className="muted">{reason}</p>}
      </div>
      {confirmEl}
    </>
  );
}

/** 这里的安装只作用于宿主 home 里 claude、codex、pi 的 skill 目录；跨系统时点一句怎么补装。 */
function hostNote(report: SkillsReport) {
  const hint =
    report.host.os === "windows"
      ? "WSL 里的 agent 要用 WSL 里装的 crew 安装：在桌面外壳的托盘菜单里切换到「WSL」后再装一次。"
      : report.host.label.startsWith("WSL")
        ? "Windows 上的 agent 要用原生 Windows 版 crew 安装：在桌面外壳的托盘菜单里切换到「本机」后再装一次。"
        : null;
  return (
    <>
      {"这里的安装只作用于 "}
      <b>{report.host.label}</b>
      {"（"}
      <span className="mono">{report.host.home}</span>
      {"）里的 claude、codex、pi。"}
      {hint === null ? null : ` ${hint}`}
    </>
  );
}

/** 一键安装置灰的原因：只看服务端给的 status / detected（PLAN §4.13）。 */
function disabledReason(rows: { skill: SkillStatus; target: SkillTarget }[], report: SkillsReport): string {
  if (rows.length === 0) return "crew 没有自带 skill。";
  const pending = rows.filter(({ target }) => INSTALLABLE.has(target.status));
  // 一键安装只装「读这个目录的 agent 至少有一个被检测到」的目标。
  if (pending.some(({ target }) => target.detected)) return "";
  if (!report.agents.some((agent: AgentStatus) => agent.detected)) {
    return "没有检测到 pi、claude、codex，所以没有可安装的目标。";
  }
  if (pending.length > 0) {
    const agents = [...new Set(pending.flatMap(({ target }) => target.agents))];
    return `有未装或可升级的目录（读它的是 ${agents.join("、")}），但这些 agent 都没检测到，所以「一键安装」没有目标；可以用那一行的「安装」按钮单独装。`;
  }
  const seen = [...new Set(rows.map(({ target }) => target.status))];
  return `没有可安装的目标：${seen.map((status) => (STATUS[status] ?? [status])[0]).join("、")}。`;
}

/** 一次操作可能落多个目录；只有多个时前面才加路径，否则和 error 里的路径重复。 */
function notifyResults(results: SkillActionResult[], notify: (message: { text: string; error?: boolean }) => void) {
  const label = (result: SkillActionResult) => (results.length > 1 ? `${result.path}：` : "");
  const refused = results.filter((result) => result.error !== null);
  if (refused.length > 0) {
    notify({
      text: refused
        .map((result) => `${label(result)}${result.error}${result.hint ? `（提示：${result.hint}）` : ""}`)
        .join("；"),
      error: true,
    });
    return;
  }
  notify({ text: results.map((result) => `${label(result)}${ACTION[result.action] ?? result.action}`).join("；") });
}
