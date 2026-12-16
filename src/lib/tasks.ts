// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Routing by task (phase 4, step 5). Each AI of the chain can be marked for light
// work (questions, explanations, small changes), heavy work (building, refactoring,
// debugging) or both. Before a turn Mindbench guesses which kind the message is and
// takes the first AI of the chain with room that is meant for it; a conversation can
// be set to light or heavy by hand. With no AI marked, nothing changes.

import { reactive, watch } from "vue";
import type { AiEntry } from "./fallback";

export type TaskKind = "light" | "heavy";
export type TaskUse = "all" | TaskKind;

const HEAVY =
  /\b(bouw|implementeer|refactor\w*|herschrijf|herstructureer|migreer|debug\w*|ontwerp|architectuur|build|implement|rewrite|restructure|migrate|design|architecture)\b|\b(nieuwe?|new) (feature|functie|module|app|component|pagina|page|endpoint|api)\b|\b(fix|los op|repareer|oplossen)\b.*\b(bug|fout|error|crash|tests?)\b|\b(schrijf|write|add) (de |the )?tests?\b|\b(hele|alle|whole|all|every) (project|codebase|repo|bestanden|files)\b/i;

const LIGHT =
  /^(wat|wie|waar|waarom|hoe|wanneer|welke?|is|zijn|kan|mag|what|who|where|why|how|when|which|is|are|can|does|do)\b|\b(leg uit|uitleg|wat doet|wat betekent|vat samen|samenvatting|vertaal|hernoem|typo|spelfout|commentaar|formatteer|explain|what does|what is|summari[sz]e|summary|translate|rename|typo|comment|format)\b/i;

/** Light or heavy, guessed from the message; null when it isn't clear. Long
 *  messages, several attachments and words like "build", "refactor" or "fix the
 *  bug" are heavy; short questions and small edits are light. */
export function classifyTask(text: string, attachments = 0): TaskKind | null {
  const s = text.trim();
  if (s.length > 600 || attachments >= 3 || HEAVY.test(s)) return "heavy";
  if (s.length <= 240 && LIGHT.test(s)) return "light";
  return null;
}

/** How big a model is, guessed from its name: small ones (a few billion parameters,
 *  "mini", "flash-lite", Haiku) for light work, big ones (70B and up, "pro", Opus)
 *  for heavy work; null when the name doesn't say. */
export function sizeOf(model: string): TaskKind | null {
  const m = model.toLowerCase();
  const b = [...m.matchAll(/(\d+(?:\.\d+)?)b\b/g)].map((x) => Number(x[1]));
  if (b.length) {
    const n = Math.max(...b);
    return n <= 32 ? "light" : n >= 60 ? "heavy" : null;
  }
  if (/\b(mini|nano|small|tiny|lite|haiku)\b|flash-lite|-8b/.test(m)) return "light";
  if (/\b(pro|opus|large|max|ultra)\b/.test(m)) return "heavy";
  return null;
}

/** What an AI is for: set by hand, else (with `bySize`) its size, else all work. */
export function useOf(e: Pick<AiEntry, "use" | "model">, bySize: boolean): TaskUse {
  if (e.use && e.use !== "all") return e.use;
  return (bySize && sizeOf(e.model)) || "all";
}

/** Whether an AI of the chain is meant for this kind of work. */
export function fits(e: Pick<AiEntry, "use">, kind: TaskKind | null): boolean {
  return !kind || !e.use || e.use === "all" || e.use === kind;
}

/** Whether any AI of the chain is marked for light or heavy work only. */
export function routing(chain: Pick<AiEntry, "use">[]): boolean {
  return chain.some((e) => e.use && e.use !== "all");
}

const STORE = "mindbench.taskKinds";

function load(): Record<string, TaskKind> {
  try {
    return JSON.parse(localStorage.getItem(STORE) ?? "{}");
  } catch {
    return {};
  }
}

/** Conversations set to light or heavy by hand: session id → kind. */
export const taskKinds = reactive<Record<string, TaskKind>>(load());
watch(taskKinds, () => localStorage.setItem(STORE, JSON.stringify(taskKinds)), { deep: true });
