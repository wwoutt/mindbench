// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// AIs you can use for free, and their free limits, so Mindbench can spread work
// over them (phase 4). One account per provider: several free accounts at one
// provider is against their terms, and Mindbench won't help with that.
//
// Lumo Code drives any OpenAI-compatible API: its own providers (lumo, openai,
// openrouter, anthropic, ollama, lmstudio) and any added in $LUMO_HOME/providers.json
// as {"providers": {"<id>": {"base_url": "…", "api_key_env": "…"}}} (checked with
// lumo 0.6.6). src-tauri/src/ai.rs adds Groq and Gemini there when they are used.
//
// Free limits change often. Each entry says where they come from and when they were
// checked; `null` means the provider doesn't publish a number (it shows yours in its
// console). Checked 2026-12-14 on the providers' own pages. These are only where the
// limits start: limits.ts learns your account's own and those win.

export interface FreeLimits {
  /** Requests per minute. */
  rpm: number | null;
  /** Requests per day. */
  rpd: number | null;
  /** Tokens per minute. */
  tpm: number | null;
  /** Tokens per day. */
  tpd: number | null;
}

export interface FreeModel {
  id: string;
  limits: FreeLimits;
}

export interface FreeAi {
  /** Lumo Code's provider id (built in, or one ai.rs adds to providers.json). */
  provider: string;
  name: string;
  /** Where to make a key; none for local models and Lumo (Proton sign-in). */
  keyPage?: string;
  /** Free models with their limits. Empty: any model, limited only by this computer. */
  models: FreeModel[];
  /** The limits count per model (Groq, Gemini), or for all free models together (OpenRouter). */
  perModel: boolean;
  /** When the daily limits start over. */
  resets: "utc-midnight" | "pacific-midnight" | "rolling" | "none";
  /** Whether the provider may use what you send to train or improve its products. */
  trainsOnFree: boolean;
  /** Where the numbers come from. */
  source: string;
  /** Anything that matters for using it, in a few words. */
  note?: string;
}

const groqFree: FreeLimits = { rpm: 10, rpd: 100, tpm: 8_000, tpd: 200_000 };
const openrouterFree: FreeLimits = { rpm: 20, rpd: 50, tpm: null, tpd: null };
const unpublished: FreeLimits = { rpm: null, rpd: null, tpm: null, tpd: null };

export const FREE_AIS: FreeAi[] = [
  {
    provider: "lumo",
    name: "Lumo (Proton)",
    models: [],
    perModel: false,
    resets: "rolling",
    trainsOnFree: false,
    source: "Lumo Code reports the limits of your plan itself (src/lib/usage.ts reads them)",
    note: "Free with a Proton account; end-to-end encrypted.",
  },
  {
    provider: "groq",
    name: "Groq",
    keyPage: "https://console.groq.com/keys",
    models: [
      { id: "openai/gpt-oss-120b", limits: groqFree },
      { id: "openai/gpt-oss-20b", limits: groqFree },
      { id: "qwen/qwen3.8-27b", limits: groqFree },
    ],
    perModel: true,
    resets: "rolling",
    trainsOnFree: false,
    source: "https://console.groq.com/docs/rate-limits (Free Plan Limits)",
    note: "Limits per organization. Replies carry x-ratelimit-* headers with what is left.",
  },
  {
    provider: "openrouter",
    name: "OpenRouter (free models)",
    keyPage: "https://openrouter.ai/keys",
    // Any model whose id ends in ":free"; the list changes, so it is fetched.
    models: [{ id: "*:free", limits: openrouterFree }],
    perModel: false,
    resets: "utc-midnight",
    trainsOnFree: false,
    source: "https://openrouter.ai/docs/api/reference/limits",
    note: "1,000 requests a day instead of 50 once you have bought 10 credits. Some free models are run by providers that log or train on prompts: check per model.",
  },
  {
    provider: "gemini",
    name: "Google Gemini",
    keyPage: "https://aistudio.google.com/apikey",
    models: [{ id: "*", limits: unpublished }],
    perModel: true,
    resets: "pacific-midnight",
    trainsOnFree: true,
    source: "https://ai.google.dev/gemini-api/docs/rate-limits (limits per model, shown in AI Studio)",
    note: "Google may use what you send on the free tier to improve its products: not for private code.",
  },
  {
    provider: "magnitude",
    name: "Magnitude (your own server, for example on a NAS)",
    models: [],
    perModel: false,
    resets: "none",
    trainsOnFree: false,
    source: "Runs on your own server: https://docs.magnitude.dev",
  },
  {
    provider: "ollama",
    name: "Ollama (on this computer)",
    models: [],
    perModel: false,
    resets: "none",
    trainsOnFree: false,
    source: "Runs locally",
  },
  {
    provider: "lmstudio",
    name: "LM Studio (on this computer)",
    models: [],
    perModel: false,
    resets: "none",
    trainsOnFree: false,
    source: "Runs locally",
  },
];

/**
 * Looked at and left out (2026-12-14), so the next check knows why:
 * - Cerebras: only $5 trial credits after adding a payment method, gone after 30 days.
 * - Mistral: the API needs billing switched on; the free plan covers its own apps.
 * - GitHub Models: reported retired in July 2026.
 * - Anthropic, OpenAI: paid only.
 */
export const NOT_FREE = ["cerebras", "mistral", "github-models", "anthropic", "openai"];

export function freeAi(provider: string): FreeAi | undefined {
  return FREE_AIS.find((a) => a.provider === provider);
}

/** The free limits for a model, or null when it has none known. */
export function freeLimits(provider: string, model: string): FreeLimits | null {
  const ai = freeAi(provider);
  if (!ai) return null;
  const m =
    ai.models.find((x) => x.id === model) ??
    ai.models.find((x) => x.id.startsWith("*") && model.endsWith(x.id.slice(1)));
  return m?.limits ?? null;
}

/** What using an AI costs: "free" within a free plan's limits, "own" on your own
 *  computer or server (no limit but the machine), "paid" per use, "unknown" when it
 *  depends on Lumo Code's own setting. */
export type Cost = "free" | "own" | "paid" | "unknown";

const OWN = ["magnitude", "ollama", "lmstudio", "mock"];

/** What this AI costs. OpenRouter: only models ending in ":free" are free (others,
 *  coder variants included, cost credits). Groq and Gemini: free on their free plan
 *  (a key on a paid plan is billed, which Mindbench can't see). Lumo: Proton's plan,
 *  no cost per use. */
export function costOf(provider: string, model: string): Cost {
  if (!provider) return "unknown";
  if (OWN.includes(provider)) return "own";
  if (provider === "openrouter") return model.trim().endsWith(":free") ? "free" : "paid";
  if (provider === "lumo" || provider === "groq" || provider === "gemini") return "free";
  return "paid";
}

/** The free version of a paid model, when the provider has one in `models`
 *  (OpenRouter: the same id with ":free"). */
export function freeTwin(provider: string, model: string, models: string[]): string | null {
  if (provider !== "openrouter" || costOf(provider, model) !== "paid") return null;
  const twin = `${model.trim()}:free`;
  return models.includes(twin) ? twin : null;
}

/** Free models of a provider whose limits count per model, each one more daily
 *  allowance with the same key (one account: that's within their terms). Groq: the
 *  ones in the table; Gemini: its Flash models from the list Google gives (Pro and
 *  media models mostly have no free tier). Others: none (OpenRouter's free limit is
 *  shared by all its free models). */
export function freeModelsOf(provider: string, listed: string[]): string[] {
  const ai = freeAi(provider);
  if (!ai?.perModel) return [];
  if (provider === "gemini")
    return [...new Set(listed.map((m) => m.trim()).filter((m) => /^(models\/)?gemini-([\d.]+-flash(-lite)?|flash(-lite)?-latest)$/.test(m)))];
  // The table's, as far as the provider still lists them.
  const ids = ai.models.map((m) => m.id).filter((id) => !id.includes("*"));
  return listed.length ? ids.filter((id) => listed.includes(id)) : ids;
}
