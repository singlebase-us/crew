// 档案标签（PROFILE.md，PLAN §4.9）。第 1 阶段由 fe-dev（A）接上编辑与保存。
//
// 阶段 0 是只读的 CodeMirror 视图：证明 CM 已进 bundle、style nonce 生效、Markdown 样式通了。
// 接上编辑时要：`#save-btn`（`disabled` 由 dirty 决定）、`#doc-count` 字数、If-Match 保存、
// 409 冲突（重新载入 / 查看差异）、Ctrl+S。

import { useEffect, useRef } from "react";
import type { Doc, Meta } from "../api/types";
import { createEditor } from "../editor/markdown";

export interface ProfileTabProps {
  doc: Doc | null;
  error: string | null;
  meta: Meta | null;
}

export function ProfileTab({ doc, error, meta }: ProfileTabProps) {
  if (error !== null) return <p>{error}</p>;
  if (doc === null) return <p className="muted">加载中…</p>;

  const limit = meta?.limits.profile_md_chars ?? null;
  const chars = Array.from(doc.text).length;

  return (
    <div className="doc-pane">
      <div className="doc-bar">
        <h2>PROFILE.md</h2>
        <span className="count faint" id="doc-count">
          {limit === null ? "" : `${chars} / ${limit} 字`}
        </span>
      </div>
      {doc.exists ? (
        <ReadOnlyDoc doc={doc} />
      ) : (
        <p className="muted">还没有 PROFILE.md。第 1 阶段在这里提供编辑。</p>
      )}
    </div>
  );
}

/** 只读的 Markdown 视图：样式与以后的编辑器一致，只是不能改。 */
function ReadOnlyDoc({ doc }: { doc: Doc }) {
  const host = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const parent = host.current;
    if (parent === null) return;
    const view = createEditor(parent, { doc: doc.text, readOnly: true, ariaLabel: "PROFILE.md（只读）" });
    return () => view.destroy();
  }, [doc.text]);

  return <div className="cm-host" ref={host} />;
}
