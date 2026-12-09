// coding agent 品牌图标（用户 2026-12-08）：lucide 只有通用字形、没有 pi / claude / codex 的标志，
// 所以从 herdr-app 的 `defaults/icons/` 拷形状做手写 SVG（例外登记在 AGENTS.md、PLAN §2 / §4.14）。
// claude / codex 来自 LobeHub icons（MIT），pi 是 pi 自己的标志（MIT），许可证与商标说明见
// `web/NOTICE-agent-icons.txt`（由 `web/vite.config.ts` 拼进 `web/LICENSES.txt`）。
//
// 不用 `<img src>`：vite 会把小图内联成 `data:`，被 CSP 的 `img-src 'self'` 拦掉。形状直接画成
// JSX，内联样式一个都不写（正式 app 是 `style-src 'self'`），主题差异只由 `app.css` 的类改。
//
// 图标名与归一化在 `agentIcon.ts`（纯函数，node --test 测）；不认识的 agent 返回 null，
// 占位由调用方（左栏的行）负责，名字列才不会因为数据晚到而左右跳。hc 还没认出 agent 时
// 调用方会把员工档案里的 agent 一起传进来（`agentIconOf`）。

import { useId } from "react";
import { AGENT_ICON_LABELS, agentIconOf, type AgentIconKey } from "./agentIcon.ts";
import { Hint } from "./Tooltip.tsx";

function PiMark({ size }: { size: number }) {
  return (
    <svg viewBox="0 0 800 800" width={size} height={size} aria-hidden="true" focusable="false">
      <path
        fill="currentColor"
        fillRule="evenodd"
        d="M165.29 165.29H517.36V400H400V517.36H282.65V634.72H165.29ZM282.65 282.65V400H400V282.65Z"
      />
      <path fill="currentColor" d="M517.36 400H634.72V634.72H517.36Z" />
    </svg>
  );
}

function ClaudeMark({ size }: { size: number }) {
  return (
    <svg viewBox="0 0 24 24" width={size} height={size} aria-hidden="true" focusable="false">
      <path
        fill="#D97757"
        fillRule="evenodd"
        clipRule="evenodd"
        d="M20.998 10.949H24v3.102h-3v3.028h-1.487V20H18v-2.921h-1.487V20H15v-2.921H9V20H7.488v-2.921H6V20H4.487v-2.921H3V14.05H0V10.95h3V5h17.998v5.949zM6 10.949h1.488V8.102H6v2.847zm10.51 0H18V8.102h-1.49v2.847z"
      />
    </svg>
  );
}

function CodexMark({ size }: { size: number }) {
  // 每个实例一个渐变 id：同一页可能同时有好几个 codex 行，重复 id 在文档里不合法。
  const gradient = `codex-${useId().replace(/[^a-zA-Z0-9]/gu, "")}`;
  return (
    <svg viewBox="0 0 24 24" width={size} height={size} aria-hidden="true" focusable="false">
      {/* 原图是白底方块。浅色主题的左栏也是白的，白方块会消失，所以方块改由 app.css 用主题的
          panel2 + 描边画，图形本身的蓝色渐变保留。 */}
      <path
        className="agent-icon-codex-frame"
        d="M19.503 0H4.496A4.496 4.496 0 000 4.496v15.007A4.496 4.496 0 004.496 24h15.007A4.496 4.496 0 0024 19.503V4.496A4.496 4.496 0 0019.503 0z"
      />
      <path
        fill={`url(#${gradient})`}
        d="M9.064 3.344a4.578 4.578 0 012.285-.312c1 .115 1.891.54 2.673 1.275.01.01.024.017.037.021a.09.09 0 00.043 0 4.55 4.55 0 013.046.275l.047.022.116.057a4.581 4.581 0 012.188 2.399c.209.51.313 1.041.315 1.595a4.24 4.24 0 01-.134 1.223.123.123 0 00.03.115c.594.607.988 1.33 1.183 2.17.289 1.425-.007 2.71-.887 3.854l-.136.166a4.548 4.548 0 01-2.201 1.388.123.123 0 00-.081.076c-.191.551-.383 1.023-.74 1.494-.9 1.187-2.222 1.846-3.711 1.838-1.187-.006-2.239-.44-3.157-1.302a.107.107 0 00-.105-.024c-.388.125-.78.143-1.204.138a4.441 4.441 0 01-1.945-.466 4.544 4.544 0 01-1.61-1.335c-.152-.202-.303-.392-.414-.617a5.81 5.81 0 01-.37-.961 4.582 4.582 0 01-.014-2.298.124.124 0 00.006-.056.085.085 0 00-.027-.048 4.467 4.467 0 01-1.034-1.651 3.896 3.896 0 01-.251-1.192 5.189 5.189 0 01.141-1.6c.337-1.112.982-1.985 1.933-2.618.212-.141.413-.251.601-.33.215-.089.43-.164.646-.227a.098.098 0 00.065-.066 4.51 4.51 0 01.829-1.615 4.535 4.535 0 011.837-1.388zm3.482 10.565a.637.637 0 000 1.272h3.636a.637.637 0 100-1.272h-3.636zM8.462 9.23a.637.637 0 00-1.106.631l1.272 2.224-1.266 2.136a.636.636 0 101.095.649l1.454-2.455a.636.636 0 00.005-.64L8.462 9.23z"
      />
      <defs>
        <linearGradient gradientUnits="userSpaceOnUse" id={gradient} x1="12" x2="12" y1="3" y2="21">
          <stop stopColor="#B1A7FF" />
          <stop offset=".5" stopColor="#7A9DFF" />
          <stop offset="1" stopColor="#3941FF" />
        </linearGradient>
      </defs>
    </svg>
  );
}

const MARKS: Readonly<Record<AgentIconKey, (props: { size: number }) => ReturnType<typeof PiMark>>> = {
  pi: PiMark,
  claude: ClaudeMark,
  codex: CodexMark,
};

/**
 * `agent` 是 hc 报的名字（`claude-code` 也算 claude），`staffAgent` 是员工档案里的 agent；hc 认不出来时
 * 用档案（`agentIconOf`）。两者都给不出图标时返回 null。
 */
export function AgentIcon({
  agent,
  staffAgent,
  size = 14,
}: {
  agent: string | null | undefined;
  staffAgent?: string | null;
  size?: number;
}) {
  const key = agentIconOf(agent, staffAgent);
  if (key === null) return null;
  const Mark = MARKS[key];
  return (
    <Hint label={AGENT_ICON_LABELS[key]}>
      <span className={`agent-icon ${key}`} role="img" aria-label={AGENT_ICON_LABELS[key]}>
        <Mark size={size} />
      </span>
    </Hint>
  );
}
