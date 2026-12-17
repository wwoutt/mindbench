// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Memory across conversations: short facts about the user, which the own engine's AI
// gets with every conversation (direct.ts, and the phone's chats) and may add to
// with its `remember` tool (builtins.ts). Shared between devices encrypted, through
// the sync folder (memory.rs); the phone only reads it.

import { reactive, watch } from "vue";
import { call } from "./bridge";
import { randomId } from "./id";

export interface Fact {
  id: string;
  text: string;
  ts: number;
  deleted?: boolean;
}

const STORE = "mindbench.memory";
export const MAX_FACTS = 100;
export const MAX_FACT = 300;

interface Saved {
  on: boolean;
  facts: Fact[];
  /** When the shared file was last taken over (memory.rs `known`). */
  known: number;
  /** Changed here since then. */
  dirty: boolean;
}

function load(): Saved {
  try {
    return { on: true, facts: [], known: 0, dirty: false, ...JSON.parse(localStorage.getItem(STORE) ?? "{}") };
  } catch {
    return { on: true, facts: [], known: 0, dirty: false };
  }
}

export const memory = reactive({ ...load(), error: "" });

watch(
  () => [memory.on, memory.facts, memory.known, memory.dirty],
  () => {
    const { on, facts, known, dirty } = memory;
    localStorage.setItem(STORE, JSON.stringify({ on, facts, known, dirty }));
  },
  { deep: true },
);

const same = (a: string, b: string) => a.trim().toLowerCase() === b.trim().toLowerCase();

/** The facts in use (not forgotten). */
export const facts = (): Fact[] => memory.facts.filter((f) => !f.deleted && f.text);

/** Adds a fact; returns it, or an error code. */
export function remember(text: string): Fact | "empty" | "full" | "known" {
  const clean = text.replace(/\s+/g, " ").trim().slice(0, MAX_FACT);
  if (!clean) return "empty";
  const known = facts().find((f) => same(f.text, clean));
  if (known) return "known";
  if (facts().length >= MAX_FACTS) return "full";
  const f = { id: randomId(4), text: clean, ts: Date.now() };
  memory.facts.push(f);
  memory.dirty = true;
  return f;
}

export function forget(id: string): boolean {
  const f = memory.facts.find((x) => x.id === id && !x.deleted);
  if (!f) return false;
  Object.assign(f, { text: "", deleted: true, ts: Date.now() });
  memory.dirty = true;
  return true;
}

/** For the AI's instructions; "" when memory is off or empty. At most `maxChars`
 *  long: the newest facts first, then how many older ones were left out. */
export function memoryPrompt(tools: boolean, maxChars = 6_000): string {
  if (!memory.on) return "";
  const list = facts();
  if (!list.length && !tools) return "";
  const kept: string[] = [];
  let used = 400;
  for (let i = list.length - 1; i >= 0; i--) {
    const line = `- [${list[i].id}] ${list[i].text}`;
    if (used + line.length + 1 > maxChars) break;
    kept.unshift(line);
    used += line.length + 1;
  }
  const left = list.length - kept.length;
  const lines = kept.join("\n") + (left ? `\n(${left} older facts left out for lack of room)` : "");
  const how = tools
    ? "\nWhen the user tells you something lasting about themselves that will help in later conversations (or asks you to remember something), save it with the remember tool; remove a fact that is wrong or that they want gone with forget. Never save passwords, keys or other secrets."
    : "";
  return `What you know about the user from earlier conversations (use it when it helps; don't bring it up otherwise):\n${lines || "(nothing yet)"}${how}`;
}

let running: Promise<void> | null = null;

/** Shares the memory through the sync folder (memory.rs). `readOnly`: the phone,
 *  which takes the facts over but doesn't write them. */
export function syncMemory(dir: string, device: string, readOnly = false): Promise<void> {
  if (!dir) return Promise.resolve();
  running ??= (async () => {
    try {
      const sent = !readOnly && memory.dirty ? JSON.parse(JSON.stringify(memory.facts)) : null;
      const r = await call<{ facts: Fact[] | null; ts: number }>("memory_sync", { dir, device, facts: sent, known: memory.known });
      if (r.facts) {
        // Changed here while syncing: keep those, they go along next time.
        const later = memory.facts.filter((f) => f.ts > Math.max(0, ...(sent ?? []).map((x: Fact) => x.ts)) && !r.facts!.some((x) => x.id === f.id && x.ts >= f.ts));
        memory.facts = [...r.facts, ...later];
        memory.dirty = later.length > 0 || (readOnly && memory.dirty);
      } else if (sent) memory.dirty = false;
      memory.known = r.ts;
      memory.error = "";
    } catch (e) {
      memory.error = String((e as Error)?.message ?? e);
    } finally {
      running = null;
    }
  })();
  return running;
}
