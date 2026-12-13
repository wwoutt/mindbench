// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// The files Lumo changed in a session. Lumo Code sends every edit as an ACP diff
// with the whole file before (oldText, null for a new file) and after (newText),
// so per file the first oldText is the original and the last newText is how Lumo
// left it. Reverting writes the original back, only while the file is unchanged.

import { reactive } from "vue";
import { diffLines } from "diff";
import type { Item } from "./transcript";

export interface FileChange {
  path: string;
  /** The file before Lumo's first edit; null when Lumo created it. */
  original: string | null;
  /** The file after Lumo's last edit. */
  latest: string;
  edits: number;
  added: number;
  removed: number;
}

export function sessionChanges(items: Item[]): FileChange[] {
  const byPath = new Map<string, FileChange>();
  for (const it of items) {
    if (it.type !== "tool" || it.tool.status !== "completed") continue;
    for (const c of it.tool.content) {
      if (c.type !== "diff") continue;
      const prev = byPath.get(c.path);
      if (prev) {
        prev.latest = c.newText;
        prev.edits++;
      } else {
        byPath.set(c.path, { path: c.path, original: c.oldText ?? null, latest: c.newText, edits: 1, added: 0, removed: 0 });
      }
    }
  }
  const out = [...byPath.values()];
  for (const f of out) {
    for (const part of diffLines(f.original ?? "", f.latest)) {
      if (part.added) f.added += part.count ?? 0;
      if (part.removed) f.removed += part.count ?? 0;
    }
  }
  return out;
}

/** The path shown for a file: relative to the project when it lies inside it. */
export function relativePath(path: string, cwd: string): string {
  const root = cwd.replace(/[\\/]+$/, "");
  return path.startsWith(root + "/") || path.startsWith(root + "\\") ? path.slice(root.length + 1) : path;
}

/** Changes reverted in this run of the app, by path and the text Lumo left. */
const reverted = reactive(new Set<string>());
export const revertKey = (f: FileChange) => f.path + "\u0000" + f.latest;
export const isReverted = (f: FileChange) => reverted.has(revertKey(f));
export const markReverted = (f: FileChange) => reverted.add(revertKey(f));
