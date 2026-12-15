// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Asking before risky actions (src-tauri/src/guard.rs): publishing, deleting for
// good, installing, system settings, secrets, accounts, other computers and writing
// outside the project need your OK for that exact call, in every permission mode.

import { reactive, watch } from "vue";
import { call } from "./bridge";
import { settings } from "./settings";
import { textOf, type ToolState } from "./transcript";

export interface GuardHit {
  category: string;
  detail: string;
}

export const guardState = reactive({ error: "" });

/** Keeps the hooks in Lumo Code's settings in step with the setting. */
export function keepGuard(): void {
  watch(
    () => settings.guard,
    (on) => {
      call("guard_install", { on }).then(
        () => (guardState.error = ""),
        (e) => (guardState.error = String(e)),
      );
    },
    { immediate: true },
  );
}

/** Why this call needs your OK, if it does (for the permission card). */
export async function guardCheck(args: unknown, cwd: string): Promise<GuardHit | null> {
  if (!settings.guard || args == null || typeof args !== "object") return null;
  try {
    return await call<GuardHit | null>("guard_check", { args, cwd });
  } catch {
    return null;
  }
}

/** You allow exactly this call, once. */
export function guardAllow(args: unknown): Promise<void> {
  return call("guard_allow", { args });
}

const MARK = /Mindbench: this needs the user's OK first \((\w+): ([\s\S]*?)\)\. Don't try/;

/** A call the hook held back, and why. */
export function heldBack(tool: ToolState): GuardHit | null {
  if (tool.status !== "failed") return null;
  const text = [
    ...tool.content.map((c) => (c.type === "content" ? textOf(c.content) : "")),
    typeof tool.rawOutput === "string" ? tool.rawOutput : JSON.stringify(tool.rawOutput ?? ""),
  ].join("\n");
  const m = MARK.exec(text);
  return m ? { category: m[1], detail: m[2] } : null;
}

