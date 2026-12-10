// `/api/changes/<地址>/diff|image` 的 query 串（ADR 0011：`staged` 只认 `1`、和 `commit` 不能同时给）。
// 单独成文件是为了让 node --test 不经打包就能测它，对照后端 `serve` 的解析（crew-rs#435）。

export interface FileQueryInput {
  path: string;
  orig: string | null;
  commit: string | null;
  staged: boolean;
  side?: "old" | "new";
}

export function changesFileQuery(file: FileQueryInput): string {
  const query = [`path=${encodeURIComponent(file.path)}`];
  if (file.side !== undefined) query.push(`side=${file.side}`);
  if (file.orig !== null) query.push(`orig=${encodeURIComponent(file.orig)}`);
  // 提交里的文件没有暂存区之分；即使列表行带着 staged，也不能和 commit 一起发（后端回 400）。
  if (file.commit !== null) query.push(`commit=${encodeURIComponent(file.commit)}`);
  else if (file.staged) query.push("staged=1");
  return query.join("&");
}
