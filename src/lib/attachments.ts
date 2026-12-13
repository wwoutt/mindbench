// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Attachments for a message: images and text files (pasted, dropped or picked),
// and `@path` mentions of files in the project. Lumo Code accepts images and
// embedded files in a prompt (ACP promptCapabilities image and embeddedContext).

import type { ContentBlock } from "@agentclientprotocol/sdk";

export interface Attachment {
  name: string;
  kind: "image" | "text";
  mimeType: string;
  /** Base64 for an image, the contents for a text file. */
  data: string;
  size: number;
}

export const MAX_IMAGE = 10 * 1024 * 1024;
export const MAX_TEXT = 256 * 1024;

const TEXT_EXT =
  /\.(txt|md|markdown|rst|csv|tsv|json|jsonc|yaml|yml|toml|ini|cfg|conf|env\.example|xml|html|htm|css|scss|less|js|mjs|cjs|ts|tsx|jsx|vue|svelte|py|rb|rs|go|java|kt|kts|swift|c|h|cc|cpp|hpp|cs|php|pl|lua|sh|bash|zsh|fish|ps1|sql|graphql|proto|dockerfile|makefile|gradle|tf|nix|lock|log|diff|patch|svg)$/i;

export function isImage(mime: string): boolean {
  return /^image\/(png|jpe?g|gif|webp)$/.test(mime);
}

export function looksLikeText(name: string, mime: string): boolean {
  return mime.startsWith("text/") || /json|xml|yaml|toml|javascript|typescript|x-sh/.test(mime) || TEXT_EXT.test(name) || !/\.[^./]+$/.test(name);
}

export function formatBytes(n: number): string {
  return n >= 1024 * 1024 ? `${Math.round(n / 1024 / 1024)} MB` : `${Math.round(n / 1024)} KB`;
}

/** `file://` URI for a path on this computer (forward or back slashes). */
export function fileUri(path: string): string {
  const p = path.replace(/\\/g, "/");
  const abs = /^[A-Za-z]:\//.test(p) ? "/" + p : p;
  return "file://" + encodeURI(abs).replace(/#/g, "%23").replace(/\?/g, "%3F");
}

export function joinPath(dir: string, rel: string): string {
  const sep = dir.includes("\\") && !dir.includes("/") ? "\\" : "/";
  return dir.replace(/[\\/]+$/, "") + sep + (sep === "\\" ? rel.replace(/\//g, "\\") : rel);
}

/** The `@path` words in a message that name files of the project. */
export function mentionsIn(text: string, files: Set<string>): string[] {
  const out: string[] = [];
  for (const m of text.matchAll(/(?:^|\s)@([^\s@]+)/g)) {
    const path = m[1].replace(/[.,;:!?)]+$/, "");
    if (files.has(path) && !out.includes(path)) out.push(path);
  }
  return out;
}

/** The `@partial` being typed just before the cursor, if any. */
export function mentionAt(text: string, caret: number): { start: number; query: string } | null {
  const m = /(?:^|\s)@([^\s@]*)$/.exec(text.slice(0, caret));
  return m ? { start: caret - m[1].length - 1, query: m[1] } : null;
}

/** Up to `limit` project files matching `query`: name matches first, then path matches. */
export function matchFiles(files: string[], query: string, limit = 12): string[] {
  const q = query.toLowerCase();
  const base = (f: string) => f.slice(f.lastIndexOf("/") + 1).toLowerCase();
  const first = files.filter((f) => base(f).startsWith(q));
  const rest = files.filter((f) => !base(f).startsWith(q) && f.toLowerCase().includes(q));
  return [...first, ...rest].slice(0, limit);
}

/** The extra prompt blocks for these attachments and mentions. */
export function promptBlocks(attachments: Attachment[], mentions: string[], cwd: string | null): ContentBlock[] {
  const blocks: ContentBlock[] = attachments.map((a) =>
    a.kind === "image"
      ? { type: "image", mimeType: a.mimeType, data: a.data }
      : {
          type: "resource",
          resource: { uri: `attachment:///${encodeURIComponent(a.name)}`, mimeType: a.mimeType || "text/plain", text: a.data },
        },
  );
  if (cwd) for (const rel of mentions) blocks.push({ type: "resource_link", uri: fileUri(joinPath(cwd, rel)), name: rel });
  return blocks;
}

/** Reads a pasted, dropped or picked file. Throws "too-big" or "unsupported". */
export async function readAttachment(file: File): Promise<Attachment> {
  const mime = file.type || "";
  if (isImage(mime)) {
    if (file.size > MAX_IMAGE) throw "too-big";
    const buf = new Uint8Array(await file.arrayBuffer());
    let bin = "";
    for (let i = 0; i < buf.length; i += 0x8000) bin += String.fromCharCode(...buf.subarray(i, i + 0x8000));
    return { name: file.name || "image.png", kind: "image", mimeType: mime, data: btoa(bin), size: file.size };
  }
  if (!looksLikeText(file.name, mime)) throw "unsupported";
  if (file.size > MAX_TEXT) throw "too-big";
  const text = await file.text();
  if (text.includes("\u0000")) throw "unsupported";
  return { name: file.name, kind: "text", mimeType: mime || "text/plain", data: text, size: file.size };
}
