// 图片改动（用户 2026-12-09）：新增只显示新图，删除只显示旧图，修改左右并排「之前 / 之后」，各附像素尺寸与文件大小。
//
// CSP（`desktop/tauri.conf.json`）：`img-src 'self' blob:`，不许 `data:`，页面也只经 IPC 和 serve 说话——所以
// 图片不能用远程 URL 加载。做法分两种：
// - 位图（png / jpg / gif / webp …）：IPC 拿到字节 → `createImageBitmap(Blob)` 解码 → 画进 `<canvas>`。没有任何 URL
//   被加载，`img-src` 管不到，现行 CSP 下就能显示（gif 只画第一帧）。
// - SVG：`createImageBitmap` 不解码 SVG，只能 `<img src="blob:…">`（`<img>` 里的 SVG 不跑脚本、不取外部资源，
//   不会被当成 HTML 内联——防 XSS）。CSP 为此放了 `img-src 'self' blob:`（用户 2026-12-09 批准，PLAN §2「不放宽
//   CSP」下的例外，`web/bundle.test.ts` 盯着只多这一项）。`<img>` 仍报错时（拿旧 CSP 的外壳）改显示一行说明，
//   正文另有文本 diff。
// 服务端认定不是能预览的图片（409 `Refused`，PLAN §4.40.3，例如 LFS 指针）时整块不画，由调用方改取文本 diff。
// 不用 `innerHTML`、不用 `data:`、不写内联样式。

import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { ChangeFile, ImageBlob } from "../api/types";
import { HttpError } from "../api/client";
import { useLang, useT } from "../i18n/I18nProvider";
import { FailureInline } from "../widgets/Failure";
import { imageKind, imageSides, type Load, sizeParts } from "./model";
import { useImageSide } from "./useChanges";

function bytesOf(base64: string): Uint8Array<ArrayBuffer> {
  const raw = atob(base64);
  const out = new Uint8Array(raw.length);
  for (let i = 0; i < raw.length; i += 1) out[i] = raw.charCodeAt(i);
  return out;
}

function sizeText(bytes: number, lang: string): string {
  const parts = sizeParts(bytes);
  return `${new Intl.NumberFormat(lang).format(parts.value)} ${parts.unit}`;
}

/** 图片接口的 409 是 `Refused`（不带 `conflict`）：不是能预览的图片。 */
export function refusedImage(load: Load<ImageBlob>): boolean {
  return load.kind === "error" && load.error instanceof HttpError && load.error.status === 409 && !load.error.conflict;
}

export interface ImageDiffProps {
  address: string;
  file: ChangeFile;
  commit: string | null;
  /** 列表里这一行的版本（状态 + 增删数）：变了就重取。 */
  version: string;
  /** 任一侧回 409 `Refused`：调用方改为只显示文本 diff。 */
  onRefused: () => void;
}

export function ImageDiff({ address, file, commit, version, onRefused }: ImageDiffProps) {
  const t = useT();
  const sides = imageSides(file);
  const base = { path: file.path, orig: file.orig_path, commit, staged: file.staged };
  const before = useImageSide(address, sides.old ? { ...base, side: "old" } : null, version);
  const after = useImageSide(address, sides.new ? { ...base, side: "new" } : null, version);
  const svg = imageKind(file.path) === "svg";
  const refused = refusedImage(before.load) || refusedImage(after.load);
  const refusedRef = useRef(onRefused);
  useLayoutEffect(() => {
    refusedRef.current = onRefused;
  });
  useEffect(() => {
    if (refused) refusedRef.current();
  }, [refused]);
  if (refused) return null;
  return (
    <div className="chg-img" data-sides={sides.old && sides.new ? "2" : "1"}>
      {sides.old ? <ImagePane label={sides.new ? t("Before") : t("Deleted image")} load={before.load} svg={svg} /> : null}
      {sides.new ? <ImagePane label={sides.old ? t("After") : t("New image")} load={after.load} svg={svg} /> : null}
    </div>
  );
}

function ImagePane({ label, load, svg }: { label: string; load: Load<ImageBlob>; svg: boolean }) {
  const t = useT();
  const lang = useLang();
  const [dims, setDims] = useState<{ w: number; h: number } | null>(null);
  const blob = load.kind === "ready" ? load.data : null;
  const caption = [label, dims === null ? null : `${dims.w} × ${dims.h}`, blob === null ? null : sizeText(blob.size, lang)].filter(Boolean).join(" · ");
  return (
    <figure className="chg-img-pane">
      <figcaption className="chg-img-cap">{caption}</figcaption>
      <div className="chg-img-box">
        {load.kind === "loading" ? <span role="status" aria-label={t("Loading…")} /> : null}
        {load.kind === "error" ? <FailureInline failure={{ err: load.error }} /> : null}
        {blob !== null && (blob.too_large || blob.data === null) ? (
          <span className="muted">{t("This image is {size}, over the 5 MiB preview limit.", { size: sizeText(blob.size, lang) })}</span>
        ) : null}
        {blob !== null && blob.data !== null && !blob.too_large ? (
          svg ? (
            <SvgPreview data={blob.data} label={label} onSize={(w, h) => setDims({ w, h })} />
          ) : (
            <RasterPreview data={blob.data} mime={blob.mime} label={label} onSize={(w, h) => setDims({ w, h })} />
          )
        ) : null}
      </div>
    </figure>
  );
}

/** 位图：解码成 ImageBitmap 画进 canvas（不经 URL，现行 CSP 下可用）。卸载 / 换图时释放位图。 */
function RasterPreview({ data, mime, label, onSize }: { data: string; mime: string; label: string; onSize: (w: number, h: number) => void }) {
  const t = useT();
  const canvas = useRef<HTMLCanvasElement | null>(null);
  const [failed, setFailed] = useState(false);
  const sized = useRef(onSize);
  useLayoutEffect(() => {
    sized.current = onSize;
  });
  useEffect(() => {
    let live = true;
    let bitmap: ImageBitmap | null = null;
    setFailed(false);
    createImageBitmap(new Blob([bytesOf(data)], { type: mime })).then(
      (decoded) => {
        if (!live) {
          decoded.close();
          return;
        }
        bitmap = decoded;
        const el = canvas.current;
        if (el === null) return;
        el.width = decoded.width;
        el.height = decoded.height;
        el.getContext("2d")?.drawImage(decoded, 0, 0);
        sized.current(decoded.width, decoded.height);
      },
      () => {
        if (live) setFailed(true);
      },
    );
    return () => {
      live = false;
      bitmap?.close();
    };
  }, [data, mime]);
  if (failed) return <span className="muted">{t("This image could not be decoded.")}</span>;
  return <canvas ref={canvas} className="chg-img-canvas" role="img" aria-label={label} />;
}

/**
 * SVG：`<img src="blob:…">`（不内联）。现行 CSP 不许 `blob:`，加载失败时给一行说明（正文下面还有它的文本 diff）。
 */
function SvgPreview({ data, label, onSize }: { data: string; label: string; onSize: (w: number, h: number) => void }) {
  const t = useT();
  const [url, setUrl] = useState<string | null>(null);
  const [blocked, setBlocked] = useState(false);
  useEffect(() => {
    const made = URL.createObjectURL(new Blob([bytesOf(data)], { type: "image/svg+xml" }));
    setUrl(made);
    setBlocked(false);
    return () => URL.revokeObjectURL(made);
  }, [data]);
  if (blocked) {
    return (
      <span className="muted chg-img-blocked">
        {t("The SVG preview is blocked by the app's content security policy (it needs img-src blob:). Its source diff is below.")}
      </span>
    );
  }
  return url === null ? null : (
    <img
      className="chg-img-el"
      src={url}
      alt={label}
      onLoad={(event) => onSize(event.currentTarget.naturalWidth, event.currentTarget.naturalHeight)}
      onError={() => setBlocked(true)}
    />
  );
}
