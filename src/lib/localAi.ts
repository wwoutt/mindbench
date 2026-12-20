// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// The small AI on this computer (src-tauri/src/localai.rs, docs/local-ai.md): when
// switched on, it helps sort a question as light or heavy work for routing
// (tasks.ts). The word rules still decide what they're sure is heavy; the small AI
// decides when it is sure; else the word rules' guess stands. A question never
// waits for it longer than WAIT_MS (a model still loading isn't waited for).

import { reactive } from "vue";
import { call, on } from "./bridge";
import { settings } from "./settings";
import { classifyTask, type TaskKind } from "./tasks";

/** How long a question waits for the small AI at most. */
const WAIT_MS = 800;
/** Sure enough: a chance of light work this high (or this low for heavy). On the
 *  100 test questions (tools/route-cases.json) this gave 83 right, 2 wrong (both
 *  light work sent to a bigger AI) and 15 left to the word rules, against 56 right,
 *  2 wrong (heavy work sent to a small AI) and 42 undecided by the rules alone. */
export const SURE = 0.62;

export interface LocalSpeed {
  load_ms: number;
  start_ms: number;
  sort_ms: number;
}

export const localAi = reactive({
  /** This build has it (not the phone app). */
  available: false,
  ready: false,
  bytes: 0,
  downloading: false,
  done: 0,
  error: "",
  speed: null as LocalSpeed | null,
});

export async function refreshLocalAi(): Promise<void> {
  const s = await call<{ available: boolean; ready: boolean; bytes: number; downloading: boolean }>("local_ai_status").catch(() => null);
  if (s) Object.assign(localAi, s);
  if (!localAi.ready && settings.localAi) settings.localAi = false;
}

let listening = false;
export async function downloadLocalAi(): Promise<void> {
  if (!listening) {
    listening = true;
    await on<{ done: number; total: number }>("local-ai-progress", (p) => (localAi.done = p.done));
  }
  localAi.error = "";
  localAi.done = 0;
  localAi.downloading = true;
  try {
    await call("local_ai_download");
    await refreshLocalAi();
    if (localAi.ready) {
      settings.localAi = true;
      await measureLocalAi();
    }
  } catch (e) {
    if (String(e) !== "local-ai-cancelled") localAi.error = String(e);
  } finally {
    localAi.downloading = false;
  }
}

export const cancelLocalAi = () => call("local_ai_cancel").catch(() => {});

export async function removeLocalAi(): Promise<void> {
  settings.localAi = false;
  localAi.speed = null;
  await call("local_ai_remove").catch((e) => (localAi.error = String(e)));
  await refreshLocalAi();
}

export async function measureLocalAi(): Promise<void> {
  localAi.error = "";
  localAi.speed = await call<LocalSpeed>("local_ai_measure").catch((e) => {
    localAi.error = String(e);
    return null;
  });
}

/** Loads the model ahead of a question (on typing), at most once a minute; it
 *  leaves memory again after five minutes without questions. */
let warmed = 0;
export function warmLocalAi(): void {
  if (!settings.localAi || Date.now() - warmed < 60_000) return;
  warmed = Date.now();
  void call("local_ai_sort", { question: "" }).catch(() => {});
}

/** Light or heavy work for routing, as described at the top. */
export async function guessTask(text: string, attachments = 0): Promise<TaskKind | null> {
  const rules = classifyTask(text, attachments);
  if (rules === "heavy" || !settings.localAi || !text.trim()) return rules;
  const p = await Promise.race([
    call<number>("local_ai_sort", { question: text }).catch(() => null),
    new Promise<null>((done) => setTimeout(() => done(null), WAIT_MS)),
  ]);
  if (p !== null && p >= SURE) return "light";
  if (p !== null && p <= 1 - SURE) return "heavy";
  return rules;
}
