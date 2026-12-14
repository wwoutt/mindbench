// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.

import { reactive, watch } from "vue";
import type { AiEntry } from "./fallback";

export interface Settings {
  provider: string;
  model: string;
  privacy: boolean;
  localOnly: boolean;
  webSearch: boolean;
  reasoning: boolean;
  fullReplies: boolean;
  lumoPath: string;
  /** Own token budgets for the usage bars; 0 = none. */
  dailyBudget: number;
  weeklyBudget: number;
  /** Look for a newer version on GitHub at start and every 6 hours. */
  autoUpdate: boolean;
  /** Desktop notification when a long task ends or Lumo asks, while the app is in the background. */
  notify: boolean;
  /** Backup AIs, in order, used when the main AI (provider, model) runs out. */
  backups: AiEntry[];
  /** Switch to the next AI by itself; off: show a button instead. */
  autoSwitch: boolean;
  /** Folder the user syncs between devices (Syncthing, Nextcloud…); "" = off. */
  syncDir: string;
  /** This device's name, shown on the other devices. */
  deviceName: string;
  /** Projects from other devices linked to a folder here by hand: project key → folder. */
  projectLinks: Record<string, string>;
}

export const PROVIDERS = ["", "lumo", "anthropic", "openai", "openrouter", "groq", "gemini", "ollama", "lmstudio", "mock"];

const defaults: Settings = {
  provider: "",
  model: "",
  privacy: false,
  localOnly: false,
  webSearch: false,
  reasoning: false,
  fullReplies: false,
  lumoPath: "",
  dailyBudget: 0,
  weeklyBudget: 0,
  autoUpdate: true,
  notify: true,
  backups: [],
  autoSwitch: true,
  syncDir: "",
  deviceName: "",
  projectLinks: {},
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

/** The main AI and then the backups, in the order they are tried. */
export function aiChain(s: Settings): AiEntry[] {
  return [{ provider: s.provider, model: s.model }, ...s.backups.filter((b) => b.provider)];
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
  return { args, env };
}

export const projects = reactive<{ list: string[] }>(load("mindbench.projects", { list: [] as string[] }));
watch(projects, () => localStorage.setItem("mindbench.projects", JSON.stringify(projects)), { deep: true });
