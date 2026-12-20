// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.

import { reactive, watch } from "vue";
import type { AiEntry } from "./fallback";
import { costOf } from "./freeAis";
import { useOf, type TaskUse } from "./tasks";

export interface Settings {
  provider: string;
  model: string;
  privacy: boolean;
  /** Ask before risky actions, in every mode (guard.rs). */
  guard: boolean;
  localOnly: boolean;
  webSearch: boolean;
  /** The own engine's AI may read web pages and search the web (web.rs). */
  webTools: boolean;
  reasoning: boolean;
  fullReplies: boolean;
  lumoPath: string;
  /** Which engine runs chats and Code on this device: Lumo Code when it's found
   *  ("auto"), always Lumo Code, or always Mindbench's own (direct.ts). Not shared. */
  engine: "auto" | "lumo" | "mindbench";
  /** Own token budgets for the usage bars; 0 = none. */
  dailyBudget: number;
  weeklyBudget: number;
  /** Look for a newer version on GitHub at start and every 6 hours. */
  autoUpdate: boolean;
  /** Desktop notification when a long task ends or Lumo asks, while the app is in the background. */
  notify: boolean;
  /** What the main AI is for when routing by task (tasks.ts). */
  mainUse: TaskUse;
  /** Backup AIs, in order, used when the main AI (provider, model) runs out. */
  backups: AiEntry[];
  /** Switch to the next AI by itself; off: show a button instead. */
  autoSwitch: boolean;
  /** Try free AIs (and your own server) before paid ones, whatever their place in
   *  the list (`aiChain`). */
  freeFirst: boolean;
  /** Turns on a paid AI: go ahead, ask first (once per conversation and AI), or
   *  never (moving on by itself skips them too). */
  paidUse: "yes" | "ask" | "no";
  /** AIs left on "all work" go by their size: small models get light work, big ones
   *  heavy work (tasks.ts `sizeOf`). */
  bySize: boolean;
  /** The small AI on this computer (localAi.ts) helps sort questions as light or
   *  heavy work. Per device: the model is downloaded on each. */
  localAi: boolean;
  /** Folder the user syncs between devices (Syncthing, Nextcloud…); "" = off. */
  syncDir: string;
  /** The sync folder on a WebDAV server instead (remote.ts); "" = a folder as above.
   *  With one, `syncDir` is the private local copy of it. */
  syncUrl: string;
  syncUser: string;
  /** The folder synced before switching to a server: its files go along once. */
  syncSeed: string;
  /** Seconds between sync rounds when it's quiet (pace.ts); fast while active. */
  syncIdle: number;
  /** This device's name, shown on the other devices. */
  deviceName: string;
  /** Projects from other devices linked to a folder here by hand: project key → folder. */
  projectLinks: Record<string, string>;
  /** Where your Magnitude model server is ("http://nas:10100" or a tunnel's https
   *  address); "" = not set up. See ai.rs magnitude_base. */
  magnitudeUrl: string;
}

export const PROVIDERS = ["", "lumo", "anthropic", "openai", "openrouter", "groq", "gemini", "lumoapi", "magnitude", "ollama", "lmstudio", "mock"];

const defaults: Settings = {
  provider: "",
  model: "",
  privacy: false,
  guard: true,
  localOnly: false,
  webSearch: false,
  webTools: true,
  reasoning: false,
  fullReplies: false,
  lumoPath: "",
  engine: "auto",
  dailyBudget: 0,
  weeklyBudget: 0,
  autoUpdate: true,
  notify: true,
  mainUse: "all",
  backups: [],
  autoSwitch: true,
  freeFirst: true,
  paidUse: "yes",
  bySize: true,
  localAi: false,
  syncDir: "",
  syncUrl: "",
  syncUser: "",
  syncSeed: "",
  syncIdle: 30,
  deviceName: "",
  projectLinks: {},
  magnitudeUrl: "",
};

function load<T>(key: string, fallback: T): T {
  try {
    const raw = localStorage.getItem(key);
    return raw ? { ...fallback, ...JSON.parse(raw) } : fallback;
  } catch {
    return fallback;
  }
}

export const settings = reactive<Settings>(load("mindbench.settings", defaults));

export function saveSettings() {
  localStorage.setItem("mindbench.settings", JSON.stringify(settings));
}

/** The main AI and then the backups, in the order they are tried: with `freeFirst`
 *  the paid ones after all others, each group in the list's order. With `bySize`,
 *  what each is for (`use`) as `useOf` says. */
export function aiChain(s: Pick<Settings, "provider" | "model" | "mainUse" | "backups" | "freeFirst" | "bySize">): AiEntry[] {
  const all = [{ provider: s.provider, model: s.model, use: s.mainUse }, ...s.backups.filter((b) => b.provider)].map((e) => ({
    ...e,
    use: useOf(e, s.bySize),
  }));
  if (!s.freeFirst) return all;
  const paid = (e: AiEntry) => costOf(e.provider, e.model) === "paid";
  return [...all.filter((e) => !paid(e)), ...all.filter(paid)];
}

/** The `lumo` options that go before `acp`, and the environment, for these
 *  settings and the AI to use (default: the main one). */
export function agentLaunch(s: Settings, ai: AiEntry = { provider: s.provider, model: s.model }): { args: string[]; env: Record<string, string> } {
  // No provider set: Lumo Code uses its own (from `lumo setup`).
  const args = ai.provider ? ["--provider", ai.provider] : [];
  if (ai.model.trim()) args.push("--model", ai.model.trim());
  if (s.privacy) args.push("--privacy");
  if (s.webSearch) args.push("--web-search");
  if (s.reasoning) args.push("--reasoning");
  if (s.fullReplies) args.push("--full-replies");
  const env: Record<string, string> = {};
  if (s.localOnly) env.LUMO_NO_SYNC = "true";
  // The guard's hook only acts in Lumo Code processes started with this.
  env.MINDBENCH_GUARD = s.guard ? "1" : "0";
  return { args, env };
}

export const projects = reactive<{ list: string[] }>(load("mindbench.projects", { list: [] as string[] }));
watch(projects, () => localStorage.setItem("mindbench.projects", JSON.stringify(projects)), { deep: true });
