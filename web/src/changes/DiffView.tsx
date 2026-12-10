// 整页多文件 diff 里的一个文件（ADR 0011 §3.9；用户 2026-12-09：照 Zed 的多文件 diff，一个接一个往下排，每个可折叠）。
// 头是一行按钮（状态、路径、增删数），点它展开 / 收起；展开时才取这个文件的 diff（收起的大文件一个请求都不发）。
// 正文是服务端给的 hunk 画成的等宽行——旧行号、新行号、符号、正文，增删由 CSS 着色；不用 diff 库、CodeMirror、
// `innerHTML`，不写内联样式。二进制、太大没读、超上限截断、没有文本改动各给一行说明。

import { ChevronDown, ChevronRight } from "lucide-react";
import { useState } from "react";
import type { ChangeFile, FileDiff } from "../api/types";
import { useLang, useT } from "../i18n/I18nProvider";
import { FailureInline } from "../widgets/Failure";
import { Counts, PathText } from "./ChangeLists";
import { ImageDiff } from "./ImageDiff";
import { diffLines, diffNotice, fileKey, fileStatus, imageKind, largeDiff, sizeParts, statusName } from "./model";
import { useFileDiff } from "./useChanges";

function sizeText(bytes: number, lang: string): string {
  const parts = sizeParts(bytes);
  return `${new Intl.NumberFormat(lang).format(parts.value)} ${parts.unit}`;
}

export interface FileDiffSectionProps {
  address: string;
  file: ChangeFile;
  /** 看的是哪个 commit 里的这个文件；`null` = 未提交的改动。 */
  commit: string | null;
  expanded: boolean;
  onToggle: () => void;
}

export function FileDiffSection({ address, file, commit, expanded, onToggle }: FileDiffSectionProps) {
  const t = useT();
  const version = `${file.x}${file.y}:${file.additions ?? "-"}:${file.deletions ?? "-"}`;
  // 图片接口回 409 `Refused`（不是能预览的图片）的那个版本：这一版按普通文件只显示文本 diff。
  const [refusedAt, setRefusedAt] = useState<string | null>(null);
  const image = refusedAt === version ? null : imageKind(file.path);
  // 位图只画图，不取文本 diff（是二进制）；SVG 两样都要：先图，下面是它的源码 diff。
  const diff = useFileDiff(address, expanded && image !== "raster" ? { path: file.path, orig: file.orig_path, commit, staged: file.staged } : null, version);
  const status = fileStatus(file);
  const git = commit === null ? `git diff${file.staged ? " --cached" : ""} -- ${file.path}` : `git show ${commit.slice(0, 12)} -- ${file.path}`;
  const bodyId = `chg-sec-${fileKey(file).replace(/[^A-Za-z0-9_-]/gu, "_")}`;
  return (
    <section className="chg-sec" data-section={fileKey(file)} aria-label={t("Diff of {path}", { path: file.path })}>
      <h3 className="chg-sec-head">
        <button type="button" className="chg-sec-toggle" aria-expanded={expanded} aria-controls={bodyId} onClick={onToggle}>
          {expanded ? <ChevronDown size={13} aria-hidden="true" /> : <ChevronRight size={13} aria-hidden="true" />}
          <span className={`chg-st st-${status === "??" ? "new" : status}`} role="img" aria-label={t(statusName(status))}>
            {status}
          </span>
          <PathText file={file} />
          {file.staged ? <span className="chg-tag">{t("Staged")}</span> : null}
          {!expanded && largeDiff(file) ? <span className="chg-tag">{t("Large diff, collapsed")}</span> : null}
          <Counts file={file} />
        </button>
      </h3>
      {expanded ? (
        <div className="chg-sec-body" id={bodyId}>
          {image === null ? null : <ImageDiff address={address} file={file} commit={commit} version={version} onRefused={() => setRefusedAt(version)} />}
          {/* 首次取的时候不写「载入中」（crew-rs#435）：先占一块空白，回来就地换成 diff；再展开先画页面缓存里的那份，重取回来再换（`diffCache.ts`）。 */}
          {image === "raster" ? null : diff.load.kind === "loading" ? <div className="chg-diff-pending" role="status" aria-label={t("Loading…")} /> : null}
          {image !== "raster" && diff.load.kind === "error" ? (
            <div className="chg-diff-note err">
              <FailureInline failure={{ err: diff.load.error }} />
            </div>
          ) : null}
          {image !== "raster" && diff.load.kind === "ready" ? <DiffBody diff={diff.load.data} git={git} /> : null}
        </div>
      ) : null}
    </section>
  );
}

function DiffBody({ diff, git }: { diff: FileDiff; git: string }) {
  const t = useT();
  const lang = useLang();
  const notice = diffNotice(diff);
  if (diff.unmerged) {
    return <div className="chg-diff-note muted" data-notice="unmerged">{t("This file has unresolved conflicts.")}</div>;
  }
  if (notice === "binary") {
    return (
      <div className="chg-diff-note muted" data-notice="binary">
        {diff.size === null
          ? t("Binary file; there is no text diff.")
          : t("Binary file ({size}); there is no text diff.", { size: sizeText(diff.size, lang) })}
      </div>
    );
  }
  if (notice === "too_large") {
    return (
      <div className="chg-diff-note muted" data-notice="too_large">
        {t("This file is {size}, over the 1 MiB read limit, so its content is not shown.", { size: sizeText(diff.size ?? 0, lang) })}
      </div>
    );
  }
  if (notice === "empty") {
    return <div className="chg-diff-note muted" data-notice="empty">{t("No text changes (only the mode or an empty file changed).")}</div>;
  }
  const lines = diffLines(diff);
  return (
    <>
      {/* 只横向滚：竖向跟着整页一起滚（多个文件是一条长卷）。 */}
      <div className="chg-diff-scroll" tabIndex={0} aria-label={t("Diff lines")}>
        <div className="chg-lines mono">
          {lines.map((line) =>
            line.type === "hunk" ? (
              <div key={line.key} className="df-row df-hunk">
                <span className="df-ln" />
                <span className="df-ln" />
                <span className="df-text">{line.text}</span>
              </div>
            ) : (
              <div key={line.key} className={`df-row df-${line.kind}`}>
                <span className="df-ln">{line.old ?? ""}</span>
                <span className="df-ln">{line.new ?? ""}</span>
                <span className="df-text">
                  <span className="df-sign">{line.sign}</span>
                  {line.text}
                </span>
              </div>
            ),
          )}
        </div>
      </div>
      {notice === "truncated" ? (
        <div className="chg-diff-note chg-trunc" data-notice="truncated">
          {t("The diff stops here: it is over the display limit (400 KB or 5000 lines, lines over 2000 characters are cut). Run {command} in the terminal to see all of it.", { command: git })}
        </div>
      ) : null}
    </>
  );
}
