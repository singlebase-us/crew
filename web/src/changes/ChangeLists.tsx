// 文件行与 commit 行（ADR 0011 §3.11「文件列表要画两遍」）：右侧侧栏与整页改动页各画各的容器，行本身只有这一份。
// 行是按钮：侧栏里点它在主区开整页，整页里点它选中这个文件 / commit。全部只读，没有暂存 / 丢弃。

import type { ReactNode } from "react";
import type { ChangeFile } from "../api/types";
import { useLang, useT } from "../i18n/I18nProvider";
import { type CommitRow, fileKey, fileStatus, lineCounts, splitPath, statusName } from "./model";
import { Hint } from "../widgets/Tooltip";

/** 「3 小时前」：按界面语言（`Intl.RelativeTimeFormat`）。 */
export function Ago({ row }: { row: Pick<CommitRow, "ago"> }) {
  const lang = useLang();
  return <>{new Intl.RelativeTimeFormat(lang, { numeric: "auto", style: "narrow" }).format(row.ago.value, row.ago.unit)}</>;
}

export function Counts({ file }: { file: Pick<ChangeFile, "additions" | "deletions" | "binary"> }) {
  const t = useT();
  const counts = lineCounts(file);
  if (counts === null) return <span className="chg-num faint">{file.binary ? t("bin") : ""}</span>;
  return (
    <span className="chg-num">
      <span className="chg-add">+{counts.add}</span>
      <span className="chg-del">-{counts.del}</span>
    </span>
  );
}

/**
 * 路径：目录淡显在前，文件名在后。重命名写「旧 → 新」：同一目录里改名只写一次目录（`dir/旧名 → 新名`），
 * 跨目录才把旧路径整段写出来。放不下时先省略目录那段。
 */
export function PathText({ file }: { file: Pick<ChangeFile, "path" | "orig_path"> }) {
  const { dir, base } = splitPath(file.path);
  const orig = file.orig_path === null ? null : splitPath(file.orig_path);
  const sameDir = orig !== null && orig.dir === dir;
  return (
    <span className="chg-path" dir="ltr">
      {orig !== null && !sameDir ? <span className="chg-dir">{`${file.orig_path} → `}</span> : null}
      {dir === "" ? null : <span className="chg-dir">{dir}</span>}
      {orig !== null && sameDir ? <span className="chg-base chg-orig">{`${orig.base} → `}</span> : null}
      <span className="chg-base">{base}</span>
    </span>
  );
}

export function FileRow({ file, selected, onPick }: { file: ChangeFile; selected?: boolean; onPick: (file: ChangeFile) => void }) {
  const t = useT();
  const status = fileStatus(file);
  const what = t(statusName(status));
  return (
    <Hint label={file.orig_path === null ? `${what}: ${file.path}` : `${what}: ${file.orig_path} → ${file.path}`}>
      <button
        type="button"
        className="chg-row chg-file"
        data-key={fileKey(file)}
        aria-current={selected === true ? "true" : undefined}
        onClick={() => onPick(file)}
      >
        <span className={`chg-st st-${status === "??" ? "new" : status}`} role="img" aria-label={what}>
          {status}
        </span>
        <PathText file={file} />
        <Counts file={file} />
      </button>
    </Hint>
  );
}

/** 一组的小标题：「未暂存的改动 4」。 */
export function GroupHead({ id, children, count }: { id?: string; children: ReactNode; count: number | string }) {
  return (
    <h3 className="chg-group" id={id}>
      <span>{children}</span>
      <span className="chg-group-n">{count}</span>
    </h3>
  );
}
