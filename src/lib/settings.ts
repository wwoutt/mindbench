// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.

import { reactive, watch } from "vue";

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
}

export const PROVIDERS = ["", "lumo", "anthropic", "openai", "openrouter", "ollama", "lmstudio", "mock"];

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

/** The `lumo` options that go before `acp`, and the environment, for these settings. */
export function agentLaunch(s: Settings): { args: string[]; env: Record<string, string> } {
  // No provider set: Lumo Code uses its own (from `lumo setup`).
  const args = s.provider ? ["--provider", s.provider] : [];
  if (s.model.trim()) args.push("--model", s.model.trim());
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
