// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// How much of each free AI's limits is used, counted over all your devices.
//
// - Use: every model reply in Lumo Code's session files (usage.rs), plus what the
//   other devices share through the sync folder, sealed (vault.rs, "mindbench-usage").
//   A reply has the same id on every device, so one that synced is counted once.
// - Limits: the table in freeAis.ts is only where it starts. What Mindbench learns
//   about your own account wins, and is shared the same way:
//   - a limit error that names its limit (Groq: "requests per day (RPD): Limit 100";
//     Gemini: quotaId "…PerDay…" with quotaValue; OpenRouter: "free-models-per-day"
//     with X-RateLimit-Limit);
//   - OpenRouter's key endpoint: an account that bought credits gets 1,000 free
//     requests a day instead of 50;
//   - more use than a limit allows without hitting it: the limit is higher (a paid
//     plan), so that number is dropped.
// Mindbench sees Lumo Code's error text, not the provider's HTTP headers.

import { reactive } from "vue";
import { call } from "./bridge";
import { freeAi, type FreeAi, type FreeLimits } from "./freeAis";
import { aiChain, settings } from "./settings";

export interface UseRecord {
  id: string;
  ts: number;
  provider: string;
  model: string;
  input: number;
  output: number;
}

export type LimitKind = keyof FreeLimits;
export type LimitSource = "table" | "learned" | "account";

interface Learned {
  value: number;
  ts: number;
  from: "learned" | "account";
}

interface Hit {
  ts: number;
  window: "minute" | "day" | "unknown";
}

interface Shared {
  records: UseRecord[];
  learned: Record<string, Partial<Record<LimitKind, Learned>>>;
  hits: Record<string, Hit>;
}

const STORE = "mindbench.limits";
const DAY_MS = 86_400_000;
/** Use older than this can't count against any limit (Pacific midnight is at most 24 h back). */
const KEEP_MS = 25 * 3_600_000;
const KINDS: LimitKind[] = ["rpm", "rpd", "tpm", "tpd"];
/** After a limit error on a rolling day: try the AI again after this long. */
const HIT_ROLLING_MS = 3_600_000;

function load(): Pick<Shared, "learned" | "hits"> {
  try {
    const v = JSON.parse(localStorage.getItem(STORE) ?? "{}");
    return { learned: v.learned ?? {}, hits: v.hits ?? {} };
  } catch {
    return { learned: {}, hits: {} };
  }
}

export const limits = reactive({
  /** This device's replies with a free-limited AI, last 25 h. */
  mine: [] as UseRecord[],
  /** Other devices' replies, by device. */
  others: {} as Record<string, UseRecord[]>,
  ...load(),
});

function save() {
  localStorage.setItem(STORE, JSON.stringify({ learned: limits.learned, hits: limits.hits }));
}

// --- which limit a reply counts against ---------------------------------------

/** AIs with free limits to count (not local models, not Lumo: it reports its own). */
function limited(provider: string): FreeAi | undefined {
  const ai = freeAi(provider);
  return ai?.models.length ? ai : undefined;
}

function modelMatches(pattern: string, model: string): boolean {
  return pattern === model || (pattern.startsWith("*") && model.endsWith(pattern.slice(1)));
}

/** The group a model's use counts in: "groq/openai/gpt-oss-120b", or "openrouter/*"
 *  when the provider counts all its free models together. Null: no free limit. */
export function group(provider: string, model: string): string | null {
  const ai = limited(provider);
  const m = ai?.models.find((x) => modelMatches(x.id, model));
  if (!ai || !m) return null;
  return ai.perModel ? `${provider}/${model}` : `${provider}/*`;
}

// --- learning from errors ------------------------------------------------------

const ABBR: Record<string, LimitKind> = { RPM: "rpm", RPD: "rpd", TPM: "tpm", TPD: "tpd" };

function kindOf(what: string, per: string): LimitKind {
  const t = /token/i.test(what) ? "t" : "r";
  return `${t}p${/day/i.test(per) ? "d" : "m"}` as LimitKind;
}

/** The limits a limit error names, e.g. Groq's "on requests per day (RPD): Limit 100". */
export function parseLimitText(text: string): Partial<Record<LimitKind, number>> {
  const out: Partial<Record<LimitKind, number>> = {};
  const num = (s: string) => Number(s.replace(/[,_]/g, ""));
  // Groq
  for (const m of text.matchAll(/\((RPM|RPD|TPM|TPD)\):\s*Limit\s*([\d,]+)/gi)) out[ABBR[m[1].toUpperCase()]] = num(m[2]);
  // Gemini: quota violations, quotaId then quotaValue (JSON, maybe escaped).
  for (const m of text.matchAll(/quotaId\W+[A-Za-z]*?(Requests|Tokens)Per(Minute|Day)[\s\S]{0,400}?quotaValue\W+(\d+)/g))
    out[kindOf(m[1], m[2])] = num(m[3]);
  // OpenRouter: "free-models-per-day" with its X-RateLimit-Limit header in the metadata.
  const or = /free-models-per-(day|min)/i.exec(text);
  const orLimit = /X-RateLimit-Limit\W+(\d+)/i.exec(text);
  if (or && orLimit) out[or[1].toLowerCase() === "day" ? "rpd" : "rpm"] = num(orLimit[1]);
  return out;
}

function windowOf(text: string, found: Partial<Record<LimitKind, number>>): Hit["window"] {
  if (/per.?day|PerDay|\bRPD\b|\bTPD\b|daily/i.test(text) || found.rpd || found.tpd) return "day";
  if (/per.?min|PerMinute|\bRPM\b|\bTPM\b/i.test(text) || found.rpm || found.tpm) return "minute";
  return "unknown";
}

/** Called with the text of a limit error from `provider`/`model`: remembers that
 *  it hit a limit, and the numbers when the text names them. */
export function noteLimitError(provider: string, model: string, text: string, now = Date.now()): void {
  const g = group(provider, model);
  if (!g || !/429|rate.?limit|quota|limit/i.test(text)) return;
  const found = parseLimitText(text);
  const learned = (limits.learned[g] ??= {});
  for (const k of KINDS) if (found[k]) learned[k] = { value: found[k]!, ts: now, from: "learned" };
  limits.hits[g] = { ts: now, window: windowOf(text, found) };
  save();
}

/** OpenRouter: 1,000 free requests a day once the account bought credits, else 50. */
export function noteOpenRouterTier(freeTier: boolean, now = Date.now()): void {
  const learned = (limits.learned["openrouter/*"] ??= {});
  const value = freeTier ? 50 : 1000;
  if (learned.rpd?.value === value && learned.rpd.from === "account") return;
  learned.rpd = { value, ts: now, from: "account" };
  save();
}

// --- counting ------------------------------------------------------------------

/** Where today's window starts for a provider's daily limits. */
export function dayStart(resets: FreeAi["resets"], now = new Date()): number {
  if (resets === "utc-midnight") return Date.UTC(now.getUTCFullYear(), now.getUTCMonth(), now.getUTCDate());
  if (resets === "pacific-midnight") {
    const p = Object.fromEntries(
      new Intl.DateTimeFormat("en-US", { timeZone: "America/Los_Angeles", hourCycle: "h23", hour: "numeric", minute: "numeric", second: "numeric" })
        .formatToParts(now)
        .map((x) => [x.type, Number(x.value)]),
    );
    const since = ((p.hour ?? 0) * 3600 + (p.minute ?? 0) * 60 + (p.second ?? 0)) * 1000 + now.getMilliseconds();
    return now.getTime() - since;
  }
  return now.getTime() - DAY_MS; // rolling
}

/** All replies, this device's and the others', each counted once. */
export function allRecords(): UseRecord[] {
  const byId = new Map<string, UseRecord>();
  for (const r of [...limits.mine, ...Object.values(limits.others).flat()]) byId.set(r.id, r);
  return [...byId.values()];
}

export interface LimitState {
  group: string;
  provider: string;
  model: string;
  used: Record<LimitKind, number>;
  limit: Record<LimitKind, number | null>;
  source: Record<LimitKind, LimitSource | null>;
  /** A limit error came in this window: it's used up until `until` (ms), if known. */
  hit: { until: number | null } | null;
  /** When the daily count starts over (null for a rolling 24 h). */
  dayResets: number | null;
  /** Learned limits the use went past without an error: out of date (see `prune`). */
  outgrown: LimitKind[];
}

/** Use and limits for one AI, now. */
export function limitState(provider: string, model: string, records = allRecords(), now = new Date()): LimitState | null {
  const g = group(provider, model);
  const ai = limited(provider);
  if (!g || !ai) return null;
  const pattern = ai.models.find((x) => modelMatches(x.id, model))!;
  const mine = records.filter((r) => r.provider === provider && (ai.perModel ? r.model === model : modelMatches(pattern.id, r.model)));
  const t = now.getTime();
  const day0 = dayStart(ai.resets, now);
  const inDay = mine.filter((r) => r.ts >= day0);
  const inMin = mine.filter((r) => r.ts >= t - 60_000);
  const tokens = (rs: UseRecord[]) => rs.reduce((n, r) => n + r.input + r.output, 0);
  const used = { rpm: inMin.length, rpd: inDay.length, tpm: tokens(inMin), tpd: tokens(inDay) };

  const h = limits.hits[g];
  // How long a limit error counts: a day limit until the day starts over; a rolling
  // day (Groq) frees up bit by bit, so an hour, then the AI is tried again; a minute
  // limit (or one that didn't say) a minute.
  const rolling = ai.resets === "rolling";
  const hitFor = h?.window === "day" ? (rolling ? HIT_ROLLING_MS : null) : 60_000;
  const hitNow = h && (hitFor === null ? h.ts >= day0 : h.ts >= t - hitFor) ? h : null;

  const limit = {} as LimitState["limit"];
  const source = {} as LimitState["source"];
  const outgrown: LimitKind[] = [];
  const learned = limits.learned[g] ?? {};
  for (const k of KINDS) {
    const l = learned[k];
    let value: number | null = l?.value ?? pattern.limits[k];
    let from: LimitSource | null = l ? l.from : value === null ? null : "table";
    // More use than the limit allows and no error this window: the limit is higher
    // (a paid plan, or the table is out of date). A learned number is dropped.
    if (value !== null && used[k] > value && !(hitNow && (hitNow.window === "unknown" || (hitNow.window === "day") === k.endsWith("d")))) {
      if (l?.from === "learned") outgrown.push(k);
      value = null;
      from = null;
    }
    limit[k] = value;
    source[k] = from;
  }
  const dayResets = ai.resets === "rolling" ? null : day0 + DAY_MS;
  const hit = hitNow ? { until: hitFor === null ? dayResets : hitNow.ts + hitFor } : null;
  return { group: g, provider, model, used, limit, source, hit, dayResets, outgrown };
}

/** Whether an AI has room for a new turn: no limit error now, and not so close to a
 *  daily limit that a turn (often several model calls) would run into it. A minute
 *  limit doesn't count: Lumo Code waits that out itself, and a long wait switches
 *  anyway (fallback.ts). Unknown limits count as room. */
export function hasRoom(s: LimitState | null): boolean {
  if (!s) return true;
  if (s.hit) return false;
  const { rpd, tpd } = s.limit;
  if (rpd !== null && rpd - s.used.rpd <= Math.max(3, Math.ceil(rpd * 0.05))) return false;
  if (tpd !== null && tpd - s.used.tpd <= tpd * 0.05) return false;
  return true;
}

/** The first AI of `chain`, from `from` on, with room for a turn; null when none has. */
/** `skip`: AIs not to pick for another reason (left after an error just now). */
export function firstWithRoom(
  chain: { provider: string; model: string }[],
  from = 0,
  now = new Date(),
  skip: (i: number) => boolean = () => false,
): number | null {
  const records = allRecords();
  for (let i = from; i < chain.length; i++)
    if (!skip(i) && hasRoom(limitState(chain[i].provider, chain[i].model.trim(), records, now))) return i;
  return null;
}

/** The AI to move on to from `from`: the first with room that isn't skipped, else
 *  the first that isn't skipped, else `from` itself. */
export function nextAi(chain: { provider: string; model: string }[], from: number, skip: (i: number) => boolean = () => false, now = new Date()): number {
  const free = chain.findIndex((_, i) => i >= from && !skip(i));
  return firstWithRoom(chain, from, now, skip) ?? (free >= 0 ? free : from);
}

/** The AIs of the chain (main and backups) that have free limits, one per group. */
export function chainStates(now = new Date()): LimitState[] {
  const records = allRecords();
  const seen = new Set<string>();
  return aiChain(settings).flatMap((e) => {
    const s = limitState(e.provider, e.model.trim(), records, now);
    if (!s || seen.has(s.group)) return [];
    seen.add(s.group);
    return [s];
  });
}

// --- gathering and sharing ----------------------------------------------------

/** Forgets learned limits that use went past without an error (a higher plan). */
function prune(): void {
  const records = allRecords();
  let changed = false;
  for (const g of Object.keys(limits.learned)) {
    const [provider, ...rest] = g.split("/");
    const model = rest.join("/");
    // "openrouter/*": any model of the group will do, e.g. "x:free" for "*:free".
    const s = limitState(provider, model === "*" ? (limited(provider)?.models[0]?.id.replace(/^\*/, "x") ?? model) : model, records);
    for (const k of s?.outgrown ?? []) {
      delete limits.learned[g][k];
      changed = true;
    }
  }
  if (changed) save();
}

let lastSent = "";
let tierCheckedAt = 0;
/** This device's use is known (a scan ran): before that, sharing only reads. */
let scanned = false;

/** Takes this device's replies from a usage scan, shares them and what was learned
 *  with the other devices, and takes in theirs. */
export async function updateLimits(records: UseRecord[], now = Date.now()): Promise<void> {
  limits.mine = records.filter((r) => r.ts >= now - KEEP_MS && group(r.provider, r.model));
  scanned = true;
  if (aiChain(settings).some((e) => e.provider === "openrouter") && now - tierCheckedAt > 3_600_000) {
    tierCheckedAt = now;
    const tier = await call<boolean | null>("openrouter_free_tier").catch(() => null);
    if (tier !== null) noteOpenRouterTier(tier, now);
  }
  await shareLimits();
  prune();
}

/** Shares with the other devices (when sync is on) and merges what they shared. */
export async function shareLimits(): Promise<void> {
  // Loaded here: sync.ts imports agent.ts, which imports this file.
  const { deviceName, sync } = await import("./sync");
  if (!sync.sharing || !settings.syncDir) return;
  const data: Shared = { records: limits.mine, learned: limits.learned, hits: limits.hits };
  const text = JSON.stringify(data);
  try {
    const theirs = await call<{ dev: string; data: Shared }[]>("vault_usage", {
      dir: settings.syncDir,
      device: await deviceName(),
      mine: !scanned || text === lastSent ? null : data,
    });
    if (scanned) lastSent = text;
    mergeShared(theirs);
  } catch {
    // Sync errors show in the sync card; limits just stay this device's.
  }
}

/** Takes in other devices' use, and their learned limits and hits when newer. */
export function mergeShared(theirs: { dev: string; data: Shared }[], now = Date.now()): void {
  const others: Record<string, UseRecord[]> = {};
  let changed = false;
  for (const { dev, data } of theirs) {
    if (!data) continue;
    others[dev] = (data.records ?? []).filter((r) => r.ts >= now - KEEP_MS);
    for (const [g, kinds] of Object.entries(data.learned ?? {})) {
      const mine = (limits.learned[g] ??= {});
      for (const k of KINDS) {
        const l = kinds?.[k];
        if (l && (!mine[k] || l.ts > mine[k]!.ts)) {
          mine[k] = l;
          changed = true;
        }
      }
    }
    for (const [g, h] of Object.entries(data.hits ?? {})) {
      if (!limits.hits[g] || h.ts > limits.hits[g].ts) {
        limits.hits[g] = h;
        changed = true;
      }
    }
  }
  limits.others = others;
  if (changed) save();
}

let timer: ReturnType<typeof setInterval> | undefined;

/** Every minute: take in the other devices' use (a turn there costs the same limit). */
export function startLimitSharing(): void {
  timer ??= setInterval(() => void shareLimits(), 60_000);
}

