// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Models come and go, free ones especially. This keeps track of the ones in your
// list of AIs that are gone (the provider said so when asked) or will be (OpenRouter
// publishes an end date per model), so the chain skips them instead of running
// into the error every time, and suggests a replacement of the same kind.
// Per device, in localStorage; nothing of it leaves the device.

import { reactive, watch } from "vue";
import { call } from "./bridge";
import { costOf } from "./freeAis";
import { switchReason } from "./fallback";

interface Gone {
  at: number;
  error: string;
}

interface State {
  /** "provider/model" → when and why the provider said it's gone. */
  gone: Record<string, Gone>;
  /** OpenRouter's end dates ("2026-12-08") per model id. */
  endings: Record<string, string>;
  endingsAt: number;
}

const KEY = "mindbench.models";

function load(): State {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? "{}");
    return { gone: v.gone ?? {}, endings: v.endings ?? {}, endingsAt: v.endingsAt ?? 0 };
  } catch {
    return { gone: {}, endings: {}, endingsAt: 0 };
  }
}

export const modelWatch = reactive<State>(typeof localStorage === "undefined" ? { gone: {}, endings: {}, endingsAt: 0 } : load());
if (typeof localStorage !== "undefined") watch(modelWatch, () => localStorage.setItem(KEY, JSON.stringify(modelWatch)), { deep: true });

type Entry = { provider: string; model: string };
const keyOf = (e: Entry) => `${e.provider}/${e.model.trim().replace(/^models\//, "")}`;

/** Remembers the model as gone when this error says so. */
export function noteGone(e: Entry, error: string): void {
  if (e.model.trim() && switchReason(error) === "gone") modelWatch.gone[keyOf(e)] = { at: Date.now(), error: error.slice(0, 300) };
}

/** "Try it anyway": forget that it was gone. */
export function forgetGone(e: Entry): void {
  delete modelWatch.gone[keyOf(e)];
}

/** The day a model stops, as OpenRouter publishes it; for Gemini, Google's model of
 *  the same name on OpenRouter. Null when none is known. */
export function endingOf(e: Entry): string | null {
  const m = e.model.trim().replace(/^models\//, "");
  if (e.provider === "openrouter") return modelWatch.endings[m] ?? modelWatch.endings[m.replace(/:free$/, "")] ?? null;
  if (e.provider === "gemini") return modelWatch.endings[`google/${m}`] ?? null;
  return null;
}

const today = (now = new Date()) => now.toISOString().slice(0, 10);

/** Gone: the provider said so, or its end date has passed. */
export function isGone(e: Entry, now = new Date()): boolean {
  if (modelWatch.gone[keyOf(e)]) return true;
  const end = endingOf(e);
  return !!end && end <= today(now);
}

/** Days until the end date (0 = today), or null. */
export function daysLeft(e: Entry, now = new Date()): number | null {
  const end = endingOf(e);
  if (!end) return null;
  return Math.round((Date.parse(end) - Date.parse(today(now))) / 86_400_000);
}

/** The AIs whose end dates come from OpenRouter's list (Gemini: Google's models of
 *  the same name there). */
const DATED = new Set(["openrouter", "gemini"]);

/** Fetches OpenRouter's end dates, at most once a week (OpenRouter announces them
 *  weeks ahead), and only when one of
 *  `uses` (the AIs in use) is an AI they are for: others never contact OpenRouter. */
export async function refreshEndings(uses: { provider: string }[], force = false): Promise<void> {
  if (!uses.some((e) => DATED.has(e.provider))) return;
  if (!force && Date.now() - modelWatch.endingsAt < 7 * 86_400_000) return;
  try {
    modelWatch.endings = await call<Record<string, string>>("model_endings");
    modelWatch.endingsAt = Date.now();
  } catch {
    // Offline: try again next time.
  }
}

/** The words of a model id: vendor, family, numbers, variants. */
const words = (id: string) =>
  id
    .toLowerCase()
    .replace(/^~/, "")
    .split(/[/\-_.:\s]+/)
    .filter((w) => w && w !== "free");

/** A replacement for a model that is gone or going, from the provider's list: the
 *  same cost (a free one for a free one), the same maker and family where possible
 *  (OpenRouter's "~…-latest" names, which follow the newest, first), not gone or
 *  ending within 30 days itself. Null when nothing looks alike. */
export function replacementFor(e: Entry, models: string[], now = new Date()): string | null {
  const own = e.model.trim().replace(/^models\//, "");
  const mine = words(own);
  const vendor = own.includes("/") ? mine[0] : null;
  const family = mine.find((w, i) => (vendor ? i > 0 : true) && /^[a-z]/.test(w)) ?? null;
  const cost = costOf(e.provider, own);
  let best: { id: string; score: number } | null = null;
  for (const raw of models) {
    const id = raw.trim().replace(/^models\//, "");
    if (!id || id === own) continue;
    const other = { provider: e.provider, model: id };
    if (costOf(e.provider, id) !== cost || isGone(other, now)) continue;
    const left = daysLeft(other, now);
    if (left !== null && left < 30) continue;
    const theirs = words(id);
    let score = 0;
    if (vendor && theirs[0] === vendor) score += 3;
    if (family && theirs.includes(family)) score += 4;
    score += theirs.filter((w) => mine.includes(w)).length * 0.5;
    if (score < 3) continue;
    if (id.startsWith("~") || theirs.includes("latest")) score += 2;
    // Of equals, the newest: the higher version number.
    const version = Number(/(\d+(?:\.\d+)?)/.exec(id.replace(/^[^/]*\//, ""))?.[1] ?? 0);
    score += Math.min(version, 99) / 1000;
    if (!best || score > best.score) best = { id, score };
  }
  return best?.id ?? null;
}
