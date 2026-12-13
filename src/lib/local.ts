// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Local models through Ollama or LM Studio: find them, download one, use one.
// Lumo Code already has `ollama` and `lmstudio` providers; using a model only sets
// the provider and model in Settings.

import { reactive } from "vue";
import { call, on } from "./bridge";
import { restartAll } from "./agent";
import { saveSettings, settings } from "./settings";
import { refreshUsage } from "./usage";

export interface LocalModel {
  name: string;
  size: number | null;
  detail: string | null;
}

export interface LocalServer {
  provider: "ollama" | "lmstudio";
  running: boolean;
  models: LocalModel[];
}

/** Models offered for download: small ones that handle Lumo Code's tool calls. */
export const SUGGESTED = [
  { name: "qwen3:4b", note: "localSuggestSmall" },
  { name: "qwen3:8b", note: "localSuggestGood" },
  { name: "qwen2.5-coder:7b", note: "localSuggestCode" },
] as const;

export const local = reactive({
  servers: [] as LocalServer[],
  searching: false,
  searched: false,
  pulling: null as string | null,
  pullStatus: "",
  /** 0..1 while the size is known. */
  pullProgress: null as number | null,
  pullError: "",
  pulled: "",
});

let listening = false;

export async function findLocal(): Promise<void> {
  local.searching = true;
  try {
    local.servers = await call<LocalServer[]>("local_models");
  } catch {
    local.servers = [];
  } finally {
    local.searching = false;
    local.searched = true;
  }
}

export async function pullModel(model: string): Promise<void> {
  if (!listening) {
    listening = true;
    await on<{ model: string; status: string; completed: number | null; total: number | null }>("local://pull", (p) => {
      if (p.model !== local.pulling) return;
      local.pullStatus = p.status;
      local.pullProgress = p.total ? (p.completed ?? 0) / p.total : local.pullProgress;
    });
  }
  local.pulling = model;
  local.pullStatus = "";
  local.pullProgress = null;
  local.pullError = "";
  local.pulled = "";
  try {
    await call("ollama_pull", { model });
    local.pulled = model;
    await findLocal();
  } catch (e) {
    local.pullError = String(e);
  } finally {
    local.pulling = null;
  }
}

export function isInUse(provider: string, model: string): boolean {
  return settings.provider === provider && settings.model === model;
}

/** Makes Mindbench use this model: new sessions start with it. */
export function useModel(provider: string, model: string): void {
  settings.provider = provider;
  settings.model = model;
  saveSettings();
  restartAll();
  void refreshUsage(true);
}

export function formatSize(bytes: number | null): string {
  if (!bytes) return "";
  return `${(bytes / 1e9).toLocaleString(undefined, { maximumFractionDigits: 1 })} GB`;
}

export function isBackup(provider: string, model: string): boolean {
  return settings.backups.some((b) => b.provider === provider && b.model === model);
}

/** Adds this model at the end of the backup AIs: a free last resort. */
export function addBackup(provider: string, model: string): void {
  if (isBackup(provider, model)) return;
  settings.backups.push({ provider, model });
  saveSettings();
}
