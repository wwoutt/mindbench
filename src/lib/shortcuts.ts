// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Keyboard shortcuts. "Mod" is Ctrl, or ⌘ on a Mac.

import type { Key } from "./i18n";

export type Action = "palette" | "new" | "search" | "settings" | "chat" | "code" | "export" | "changes";

export const SHORTCUTS: { keys: string; action: Action; label: Key }[] = [
  { keys: "Mod+K", action: "palette", label: "palettePlaceholder" },
  { keys: "Mod+N", action: "new", label: "newSession" },
  { keys: "Mod+Shift+F", action: "search", label: "searchTitle" },
  { keys: "Mod+1", action: "chat", label: "cmdChat" },
  { keys: "Mod+2", action: "code", label: "cmdCode" },
  { keys: "Mod+J", action: "changes", label: "cmdChanges" },
  { keys: "Mod+Shift+E", action: "export", label: "cmdExport" },
  { keys: "Mod+,", action: "settings", label: "settings" },
];

export const isMac = typeof navigator !== "undefined" && /mac/i.test(navigator.platform || navigator.userAgent);

export function keyLabel(keys: string, mac = isMac): string {
  return mac ? keys.replace("Mod+", "⌘").replace("Shift+", "⇧") : keys.replace("Mod", "Ctrl");
}

export function matches(e: { key: string; ctrlKey: boolean; metaKey: boolean; shiftKey: boolean; altKey: boolean }, keys: string, mac = isMac): boolean {
  const parts = keys.split("+");
  const key = parts.pop()!.toLowerCase();
  const mod = mac ? e.metaKey : e.ctrlKey;
  return mod && !e.altKey && e.shiftKey === parts.includes("Shift") && e.key.toLowerCase() === key;
}

export function actionFor(e: KeyboardEvent): Action | null {
  return SHORTCUTS.find((s) => matches(e, s.keys))?.action ?? null;
}

export function keysOf(action: Action): string {
  return keyLabel(SHORTCUTS.find((s) => s.action === action)!.keys);
}
