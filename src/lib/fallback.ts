// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Backup AIs. Settings hold a main AI and an ordered list of backups. When the AI
// in use runs out (no tokens, credits or quota left, a plan without the API, no
// key set up), Mindbench stops the attempt, starts Lumo Code with the next AI,
// opens the same conversation there and asks it to carry on.
//
// Lumo Code doesn't give up on HTTP 429 by itself: it waits and retries up to 10
// times, saying so in the reply ("_rate limited: …; trying again in 11s (1 of 10)_").
// Mindbench reads that line and switches instead of waiting.

import type { TaskUse } from "./tasks";

export interface AiEntry {
  /** A Lumo Code provider; "" means the one set with `lumo setup`. */
  provider: string;
  model: string;
  /** What it is for when routing by task (tasks.ts); missing means "all". */
  use?: TaskUse;
}

export const PROVIDER_NAMES: Record<string, string> = {
  lumo: "Lumo",
  anthropic: "Claude",
  openai: "OpenAI",
  openrouter: "OpenRouter",
  groq: "Groq",
  gemini: "Gemini",
  magnitude: "Magnitude",
  ollama: "Ollama",
  lmstudio: "LM Studio",
  mock: "Mock",
};

/** "Claude (claude-sonnet-4-5)", "Lumo", or `fallback` for Lumo Code's own setting. */
export function aiLabel(e: AiEntry, fallback = "Lumo Code"): string {
  const name = e.provider ? (PROVIDER_NAMES[e.provider] ?? e.provider) : fallback;
  return e.model.trim() ? `${name} (${e.model.trim()})` : name;
}

/** Providers that have no default model: Lumo Code needs `--model` for them. */
export const NEEDS_MODEL = new Set(["anthropic", "openai", "openrouter", "groq", "gemini", "magnitude", "ollama", "lmstudio"]);

const OUT_OF_TOKENS =
  /HTTP (402|429)\b|insufficient[_ ](credits|quota|funds|balance)|exceeded your (current )?quota|credit balance is too low|out of (tokens|credits)|(usage|token|daily|weekly|monthly|plan) limit|limit (reached|exceeded)|quota|billing|needs a plan that includes the Lumo API|is on the free plan|rate.?limit/i;

const NOT_SET_UP =
  /HTTP (401|403)\b|invalid (x-)?api[_ -]?key|incorrect api key|api key (is )?(missing|not set|invalid)|needs [A-Z_]+_API_KEY|needs an? api[_ -]?key|no api key|unauthori[sz]ed|authentication|not signed in|sign in to|model-no-tools/i;

export type SwitchReason = "limit" | "setup";

/** AIs Lumo Code can't work with: Gemini's OpenAI layer sometimes sends a tool
 *  call's arguments as `{}` and then whole, and Lumo Code (0.6.6) glues them into
 *  `{}{...}`, which fails, after which Gemini refuses the conversation. Moving on
 *  by itself skips them for Lumo Code; Mindbench's own engine handles them. */
export const lumoTrips = (e: { provider: string }) => e.provider === "gemini";

/** Why this error means "try the next AI", or null when it doesn't. */
export function switchReason(message: string): SwitchReason | null {
  if (OUT_OF_TOKENS.test(message)) return "limit";
  if (NOT_SET_UP.test(message)) return "setup";
  return null;
}

/** Lumo Code's retry line in a reply, e.g. "_rate limited: quota; trying again in 11s (1 of 10)_". */
export function retryNotice(text: string): { reason: string; waitSeconds: number; attempt: number } | null {
  const m = /rate limited: (.*?);\s*trying again in (\d+)\s*s\s*\((\d+) of \d+\)/i.exec(text);
  return m ? { reason: m[1].trim(), waitSeconds: Number(m[2]), attempt: Number(m[3]) } : null;
}

/** Switch on a retry line? At once when the reason says tokens or credits are
 *  used up; for a plain rate limit only once Lumo Code would wait 20 s or more. */
export function switchOnRetry(n: { reason: string; waitSeconds: number }): boolean {
  return /quota|credit|insufficient|billing|limit (reached|exceeded)|out of/i.test(n.reason) || n.waitSeconds >= 20;
}
