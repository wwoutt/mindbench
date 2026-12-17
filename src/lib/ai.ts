// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// The models each AI provider offers, and setting a provider up: a Proton sign-in
// for Lumo, an API key for Claude, OpenAI, OpenRouter, Groq and Gemini (checked, then kept in the
// system keyring by src-tauri/src/ai.rs), an address and network key for a model
// server of your own (Magnitude), nothing for local models.

import { reactive, watch } from "vue";
import { call, openExternal } from "./bridge";
import { KEY_PAGES } from "./fallback";
import { freeAi } from "./freeAis";
import { t } from "./i18n";
import { settings } from "./settings";

export type SetupKind = "proton" | "key" | "server" | "local" | "none";

export interface ProviderInfo {
  id: string;
  kind: SetupKind;
  /** Where to make an API key. */
  keyPage?: string;
}

/** The providers offered when adding an AI, in this order. */
export const PROVIDER_INFO: ProviderInfo[] = [
  { id: "lumo", kind: "proton" },
  // The same Lumo with an API key: without Lumo Code, so also in the own engine and on the phone.
  { id: "lumoapi", kind: "key", keyPage: KEY_PAGES.lumoapi },
  { id: "anthropic", kind: "key", keyPage: KEY_PAGES.anthropic },
  { id: "openai", kind: "key", keyPage: KEY_PAGES.openai },
  { id: "openrouter", kind: "key", keyPage: KEY_PAGES.openrouter },
  { id: "groq", kind: "key", keyPage: freeAi("groq")?.keyPage },
  { id: "gemini", kind: "key", keyPage: freeAi("gemini")?.keyPage },
  { id: "magnitude", kind: "server" },
  { id: "ollama", kind: "local" },
  { id: "lmstudio", kind: "local" },
];

export function providerInfo(id: string): ProviderInfo {
  return PROVIDER_INFO.find((p) => p.id === id) ?? { id, kind: "none" };
}

export interface ModelList {
  loading: boolean;
  models: string[];
  /** Why the list couldn't be fetched, as Lumo Code says it. */
  error: string;
  /** When it was fetched (ms), 0 = never. */
  at: number;
  /** "known-claude": not Anthropic's own list but the current Claude models (see ai.rs). */
  note: string | null;
}

interface ModelsReply {
  models: string[];
  note: string | null;
}

/** Model lists per provider ("" = Lumo Code's own provider). */
export const modelLists = reactive<Record<string, ModelList>>({});

const lumo = () => settings.lumoPath || null;

function list(provider: string): ModelList {
  // Read back through the reactive object: `??=` would hand out the plain one.
  if (!modelLists[provider]) modelLists[provider] = { loading: false, models: [], error: "", at: 0, note: null };
  return modelLists[provider];
}

/** Fetches the models `provider` offers, unless fetched in the last 10 minutes. */
export async function loadModels(provider: string, force = false): Promise<ModelList> {
  const l = list(provider);
  if (l.loading || (!force && l.at && Date.now() - l.at < 600_000 && !l.error)) return l;
  l.loading = true;
  try {
    const r = await call<ModelsReply>("ai_models", { provider, lumo: lumo() });
    l.models = r.models;
    l.note = r.note;
    l.error = "";
  } catch (e) {
    l.models = [];
    l.note = null;
    l.error = errorMessage(e);
  } finally {
    l.loading = false;
    l.at = Date.now();
  }
  return l;
}

/** Checks `key` with the provider and saves it in the keyring. Throws Lumo Code's error. */
export async function saveKey(provider: string, key: string): Promise<void> {
  const l = list(provider);
  l.loading = true;
  try {
    const r = await call<ModelsReply>("ai_set_key", { provider, key, lumo: lumo() });
    l.models = r.models;
    l.note = r.note;
    l.error = "";
    l.at = Date.now();
  } finally {
    l.loading = false;
  }
}

/** A model server of your own (Magnitude): sets its address for Lumo Code, then
 *  checks the network key (or the saved one, when `key` is empty). */
export async function setServer(provider: string, url: string, key: string): Promise<void> {
  await call("ai_set_url", { provider, url });
  if (key.trim()) return saveKey(provider, key);
  const l = await loadModels(provider, true);
  if (l.error) throw l.error;
}

/** Keeps Lumo Code's providers.json at the Magnitude address in the settings, also
 *  when it comes from another device (shared settings). */
export function keepServerAddresses(): void {
  watch(
    () => settings.magnitudeUrl,
    (url) => void (url && call("ai_set_url", { provider: "magnitude", url }).catch(() => {})),
    { immediate: true },
  );
}

export async function forgetKey(provider: string): Promise<void> {
  await call("ai_set_key", { provider, key: "", lumo: lumo() });
  await loadModels(provider, true);
}

export const hasKey = (provider: string) => call<boolean>("ai_has_key", { provider }).catch(() => false);

/** `lumo login`: Lumo Code opens the browser; resolves once signed in. */
export async function signInProton(): Promise<void> {
  await call("lumo_login", { lumo: lumo() });
  await loadModels("lumo", true);
}

export const openKeyPage = (p: ProviderInfo) => p.keyPage && openExternal(p.keyPage);

/** What the error means for setting up: no key / bad key, not signed in, not running. */
/** An error from ai.rs in words, for the codes Mindbench makes itself. */
export function errorMessage(e: unknown): string {
  const s = String(e);
  if (s === "providers-json-invalid") return t("providersJsonInvalid");
  if (s === "magnitude-bad-url") return t("magnitudeBadUrl");
  if (s.startsWith("model-no-tools")) return t("modelNoTools");
  if (s.startsWith("model-no-images")) return t("modelNoImages");
  if (/\b421\b|invalid host header/i.test(s)) return t("magnitudeHost");
  return s;
}

export function setupProblem(error: string): "key" | "signin" | "offline" | "other" | null {
  if (!error) return null;
  if (/_API_KEY|api key|401|403|unauthori[sz]ed|invalid.*key|incorrect.*key/i.test(error)) return "key";
  if (/sign in|signed in|not logged in|lumo login|needs a plan/i.test(error)) return "signin";
  if (/connect|network|localhost|127\.0\.0\.1|refused|error sending request/i.test(error)) return "offline";
  return "other";
}
