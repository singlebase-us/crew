import type { UpdateLatest } from "../api/update.ts";

export type Inline = { type: "text" | "code" | "strong"; text: string } | { type: "link"; text: string; href: string };
export type NoteBlock = { type: "heading"; content: Inline[] } | { type: "paragraph"; content: Inline[] } | { type: "list"; items: Inline[][] };

export function httpsUrl(value: string | null): string | null {
  if (!value?.startsWith("https://")) return null;
  try { const url = new URL(value); return url.protocol === "https:" && url.hostname ? value : null; } catch { return null; }
}

function inline(value: string): Inline[] {
  const result: Inline[] = [];
  const pattern = /(!?\[[^\]\n]*\]\((?:[^()\s\n]|\([^()\s\n]*\))*\)|`[^`\n]+`|\*\*[^*\n]+\*\*)/g;
  let offset = 0;
  for (const match of value.matchAll(pattern)) {
    const index = match.index;
    if (index > offset) result.push({ type: "text", text: value.slice(offset, index) });
    const token = match[0];
    if (token.startsWith("`")) result.push({ type: "code", text: token.slice(1, -1) });
    else if (token.startsWith("**")) result.push({ type: "strong", text: token.slice(2, -2) });
    else {
      const link = /^\[([^\]]*)\]\(((?:[^()\s\n]|\([^()\s\n]*\))*)\)$/.exec(token);
      const href = link && httpsUrl(link[2] ?? null);
      if (link && href) result.push({ type: "link", text: link[1] ?? "", href });
      else result.push({ type: "text", text: token });
    }
    offset = index + token.length;
  }
  if (offset < value.length) result.push({ type: "text", text: value.slice(offset) });
  return result;
}

export function parseNotes(value: string): NoteBlock[] {
  const lines = value.replace(/\r\n/g, "\n").split("\n");
  const blocks: NoteBlock[] = [];
  for (let i = 0; i < lines.length;) {
    const line = lines[i]!;
    if (!line.trim()) { i++; continue; }
    if (line.startsWith("### ")) { blocks.push({ type: "heading", content: inline(line.slice(4)) }); i++; continue; }
    if (line.startsWith("- ")) {
      const items: Inline[][] = [];
      while (i < lines.length && lines[i]!.startsWith("- ")) {
        let item = lines[i++]!.slice(2);
        while (i < lines.length && /^\s+\S/.test(lines[i]!)) item += " " + lines[i++]!.trimStart();
        items.push(inline(item));
      }
      blocks.push({ type: "list", items }); continue;
    }
    const paragraph = [line]; i++;
    while (i < lines.length && lines[i]!.trim() && !lines[i]!.startsWith("### ") && !lines[i]!.startsWith("- ")) paragraph.push(lines[i++]!);
    blocks.push({ type: "paragraph", content: inline(paragraph.join(" ")) });
  }
  return blocks;
}

export type ReleaseNotesView = { kind: "none" } | { kind: "link"; href: string } | { kind: "notes"; blocks: NoteBlock[] };

export function releaseNotesView(check: UpdateLatest | null): ReleaseNotesView {
  if (!check?.newer) return { kind: "none" };
  if (check.notes !== null) {
    const blocks = parseNotes(check.notes);
    if (blocks.length > 0) return { kind: "notes", blocks };
  }
  const href = httpsUrl(check.notes_url);
  return href === null ? { kind: "none" } : { kind: "link", href };
}
