// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// The hooks of your Lumo Code plugins, for the own engine (direct.ts). plugins.rs
// runs them; this reads what they answered, the way Lumo Code does: exit code 2 or
// {"decision": "block"} stops a prompt or tool call, plain text or
// {"additional_context": …} adds context, any other failure is a warning.

import { call } from "./bridge";

export type HookEvent = "session_start" | "user_prompt" | "pre_tool" | "post_tool" | "pre_compact" | "session_end";

interface HookRun {
  plugin: string;
  /** null: stopped after its time. */
  code: number | null;
  out: string;
  err: string;
}

export interface HookResult {
  /** Why the prompt or tool call may not go ahead. */
  blocked: string | null;
  /** For the AI: context (session_start, user_prompt) or feedback (post_tool). */
  context: string;
  /** For you: a hook that failed, or what one had to say. */
  notes: string[];
  /** The plugins that added context. */
  from: string[];
}

/** Lumo Code keeps this much of each hook's context. */
const MAX_CONTEXT = 32_768;

function asJson(out: string): Record<string, unknown> | null {
  const s = out.trim();
  if (!s.startsWith("{")) return null;
  try {
    const v = JSON.parse(s);
    return v && typeof v === "object" && !Array.isArray(v) ? v : null;
  } catch {
    return null;
  }
}

/** What the runs of one event come to. */
export function readHooks(event: HookEvent, runs: HookRun[]): HookResult {
  const r: HookResult = { blocked: null, context: "", notes: [], from: [] };
  const canBlock = event === "pre_tool" || event === "user_prompt";
  const takesContext = event === "session_start" || event === "user_prompt";
  const parts: string[] = [];
  for (const run of runs) {
    const said = (run.err.trim() || run.out.trim()).slice(0, 2_000);
    if (run.code === 2) {
      if (canBlock) r.blocked ??= said || `blocked by the plugin ${run.plugin}`;
      else if (event === "post_tool") parts.push(said);
      else if (said) r.notes.push(`${run.plugin}: ${said}`);
      continue;
    }
    if (run.code !== 0) {
      r.notes.push(`${run.plugin}: ${run.code === null ? "stopped, it took too long" : `exit code ${run.code}`}${said ? ` (${said.slice(0, 300)})` : ""}`);
      continue;
    }
    const json = asJson(run.out);
    if (json?.decision === "block" && canBlock) {
      r.blocked ??= typeof json.reason === "string" && json.reason ? json.reason : `blocked by the plugin ${run.plugin}`;
      continue;
    }
    if (!takesContext) continue;
    const text = json ? (typeof json.additional_context === "string" ? json.additional_context : "") : run.out;
    if (text.trim()) {
      parts.push(text.trim().slice(0, MAX_CONTEXT));
      if (!r.from.includes(run.plugin)) r.from.push(run.plugin);
    }
  }
  r.context = parts.join("\n\n");
  return r;
}

/** Runs your plugins' hooks for `event`. Input, as Lumo Code gives it: `prompt`,
 *  `tool` and `args`, `output`, `messages` and so on. */
export async function runHooks(event: HookEvent, cwd: string, sessionId: string, input: Record<string, unknown>): Promise<HookResult> {
  const runs = await call<HookRun[]>("plugin_hooks", { event, cwd: cwd || null, input: { session_id: sessionId, ...input } }).catch((e) => [
    { plugin: "plugins", code: 1, out: "", err: String(e) },
  ]);
  return readHooks(event, runs);
}

interface Overview {
  hooks: string[];
  problem: string | null;
}

/** The events your plugins have hooks for; read again at most once a minute. */
let events: { at: number; set: Set<string> } | null = null;
export async function hookEvents(): Promise<Set<string>> {
  if (events && Date.now() - events.at < 60_000) return events.set;
  const list = await call<Overview[]>("plugins_overview").catch(() => []);
  events = { at: Date.now(), set: new Set(list.filter((p) => !p.problem).flatMap((p) => p.hooks)) };
  return events.set;
}
