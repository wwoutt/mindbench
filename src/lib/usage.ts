// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Usage and limits, gathered from what Lumo Code itself offers:
// - `lumo whoami`: which Proton account is signed in, and until when its key lasts;
// - `lumo keys list`: Proton's own count of tokens and calls per Lumo API key, last 30 days;
// - a plan check: opening a session with the Lumo provider fails on a plan without the
//   Lumo API, before any model is called;
// - the session files: tokens of every reply, per provider (also Claude, OpenAI, ...);
// - `remaining_limits`, when a Lumo reply carries it.

import { reactive } from "vue";
import { call } from "./bridge";
import { AgentConnection, errorMessage } from "./agent";
import { aiChain, settings } from "./settings";
import { chainStates, startLimitSharing, updateLimits, type UseRecord } from "./limits";
import { PROVIDER_NAMES } from "./fallback";
import { DIRECT_PROVIDERS, engine } from "./engineMode";

export interface Totals {
  input: number;
  output: number;
  calls: number;
}

export interface KeyUsage {
  name: string;
  created: string;
  expires: string;
  tokens: number;
  calls: number;
  active: boolean;
}

export type PlanState = "unknown" | "checking" | "ok" | "no-api" | "signed-out" | "not-lumo" | "error";

type UsageRecord = Pick<UseRecord, "ts" | "provider" | "input" | "output">;

const empty = (): Totals => ({ input: 0, output: 0, calls: 0 });

export const usage = reactive({
  loading: false,
  updatedAt: null as number | null,
  error: "",
  signedIn: null as boolean | null,
  account: "",
  keyUntil: "",
  provider: "",
  model: "",
  /** The AI Lumo Code uses when Mindbench names none (from `lumo setup`). */
  lumoDefault: "lumo",
  plan: "unknown" as PlanState,
  planMessage: "",
  keys: [] as KeyUsage[],
  today: empty(),
  week: empty(),
  /** Since Monday 00:00, for the weekly bar (it resets then). */
  thisWeek: empty(),
  month: empty(),
  byProvider: {} as Record<string, Totals>,
  /** Today, per provider (all AIs, all devices' records this device knows). */
  todayByProvider: {} as Record<string, Totals>,
  /** Tokens per day for the last 14 days, oldest first. */
  days: [] as { date: string; tokens: number; calls: number }[],
  limits: null as Record<string, unknown> | null,
  limitsTs: null as number | null,
});

// --- parsing `lumo` output (exported for tests) ---------------------------------

export function parseWhoami(text: string): { signedIn: boolean; account: string; keyUntil: string } {
  const account = /[^\s@]+@[^\s@]+\.[^\s@]+/.exec(text)?.[0] ?? "";
  const keyUntil = /until (\d{4}-\d{2}-\d{2})/.exec(text)?.[1] ?? "";
  const signedOut = /not signed in|signed out|no account|lumo login/i.test(text) && !account;
  return { signedIn: !!account && !signedOut, account, keyUntil };
}

function amount(num: string, suffix?: string): number {
  const n = parseFloat(num.replace(/,/g, ""));
  const mult = { k: 1e3, m: 1e6, b: 1e9 }[(suffix ?? "").toLowerCase()] ?? 1;
  return Math.round(n * mult);
}

/** Reads the table `lumo keys list` prints. */
export function parseKeys(text: string): KeyUsage[] {
  const rows = text.split("\n").filter((l) => l.trim());
  const head = rows.findIndex((l) => /^NAME\s/.test(l));
  if (head < 0) return [];
  return rows.slice(head + 1).flatMap((line) => {
    const cols = line.trim().split(/\s{2,}/);
    if (cols.length < 4) return [];
    const last = cols.slice(3).join("  ");
    const tok = /([\d.,]+)\s*([kmb])?\s*tok/i.exec(last);
    const calls = /([\d.,]+)\s*([kmb])?\s*calls?/i.exec(last);
    return [
      {
        name: cols[0],
        created: cols[1],
        expires: cols[2].replace(/\s*\(.*\)$/, ""),
        tokens: tok ? amount(tok[1], tok[2]) : 0,
        calls: calls ? amount(calls[1], calls[2]) : 0,
        active: /←|uses this one/.test(last),
      },
    ];
  });
}

/** Monday 00:00 of the week `now` is in (local time). */
export function weekStart(now = new Date()): Date {
  const d = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  d.setDate(d.getDate() - ((d.getDay() + 6) % 7));
  return d;
}

/** Adds up session-file records into today, 7 days, 30 days, per provider and per day. */
export function summarise(records: UsageRecord[], now = new Date()) {
  const startOfDay = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();
  const today0 = startOfDay(now);
  const dayMs = 86_400_000;
  const out = { today: empty(), week: empty(), thisWeek: empty(), month: empty(), byProvider: {} as Record<string, Totals>, todayByProvider: {} as Record<string, Totals>, days: [] as typeof usage.days };
  const dayKey = (ts: number) => {
    const d = new Date(ts);
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  };
  const perDay = new Map<string, { tokens: number; calls: number }>();
  const add = (t: Totals, r: UsageRecord) => {
    t.input += r.input;
    t.output += r.output;
    t.calls += 1;
  };
  for (const r of records) {
    if (r.ts >= today0) {
      add(out.today, r);
      add((out.todayByProvider[r.provider] ??= empty()), r);
    }
    if (r.ts >= today0 - 6 * dayMs) add(out.week, r);
    if (r.ts >= weekStart(now).getTime()) add(out.thisWeek, r);
    if (r.ts >= today0 - 29 * dayMs) {
      add(out.month, r);
      add((out.byProvider[r.provider] ??= empty()), r);
    }
    const k = dayKey(r.ts);
    const d = perDay.get(k) ?? { tokens: 0, calls: 0 };
    d.tokens += r.input + r.output;
    d.calls += 1;
    perDay.set(k, d);
  }
  for (let i = 13; i >= 0; i--) {
    // Noon avoids daylight-saving edges when stepping back whole days.
    const k = dayKey(today0 - i * dayMs + 12 * 3_600_000);
    out.days.push({ date: k, ...(perDay.get(k) ?? { tokens: 0, calls: 0 }) });
  }
  return out;
}

/** Whether Lumo (Proton) is one of your AIs: only then do Proton's sign-in, plan
 *  and limits matter. An AI without a provider is Lumo Code's own choice. */
export function usesLumo(): boolean {
  // Without Lumo Code, Lumo isn't used at all (direct.ts).
  if (engine.direct) return false;
  return aiChain(settings).some((e) => (e.provider || usage.lumoDefault) === "lumo");
}

/** The name of the AI in use first, for headers. */
export function mainAiName(): string {
  const p = engine.direct
    ? (aiChain(settings).find((e) => DIRECT_PROVIDERS.includes(e.provider))?.provider ?? "")
    : settings.provider || usage.lumoDefault;
  return PROVIDER_NAMES[p] ?? p;
}

export function isPlanError(msg: string): boolean {
  return /needs a plan that includes the Lumo API|is on the free plan/i.test(msg);
}

/** Called when any Lumo session fails because the plan lacks the Lumo API. */
export function notePlanError(msg: string) {
  if (!isPlanError(msg)) return;
  usage.plan = "no-api";
  usage.planMessage = msg;
}

// --- gathering ---------------------------------------------------------------

interface CliOutput {
  code: number | null;
  stdout: string;
  stderr: string;
}

const lumo = (args: string[]) =>
  call<CliOutput>("lumo_cli", { args, cwd: null, lumo: settings.lumoPath || null });

/** Opens and closes a throwaway Lumo session in Mindbench's own folder: on a plan
 * without the Lumo API this fails before any model is called. */
async function checkPlan() {
  usage.plan = "checking";
  const dir = await call<string>("plan_check_dir");
  const a = new AgentConnection(dir);
  try {
    await a.start({ args: ["--provider", "lumo"], env: { LUMO_NO_SYNC: "true" } });
    const s = await a.newSession();
    usage.plan = "ok";
    usage.planMessage = "";
    await a.peer?.request("session/close", { sessionId: s.id }).catch(() => {});
    await call("remove_check_session", { cwd: dir, sessionId: s.id }).catch(() => {});
  } catch (e) {
    const msg = a.errorText || errorMessage(e);
    usage.plan = isPlanError(msg) ? "no-api" : "error";
    usage.planMessage = msg;
  } finally {
    a.stop();
  }
}

let planChecked = false;

/** Gathers everything again. `recheckPlan` also opens the plan-check session again
 * (after signing in or out, or a provider change). */
export async function refreshUsage(recheckPlan = false): Promise<void> {
  if (usage.loading) return;
  usage.loading = true;
  usage.error = "";
  try {
    const [who, config, scan] = await Promise.all([
      lumo(["whoami"]),
      call<{ provider: string | null; model: string | null }>("lumo_config"),
      call<{ records: UseRecord[]; limits: Record<string, unknown> | null; limits_ts: number | null }>(
        "usage_records",
        { sinceMs: Date.now() - 31 * 86_400_000 },
      ),
    ]);
    const w = parseWhoami(who.stdout + "\n" + who.stderr);
    usage.signedIn = w.signedIn;
    usage.account = w.account;
    usage.keyUntil = w.keyUntil;
    usage.lumoDefault = config.provider || "lumo";
    usage.provider = settings.provider || usage.lumoDefault;
    usage.model = settings.model || config.model || "";
    Object.assign(usage, summarise(scan.records));
    usage.limits = scan.limits;
    usage.limitsTs = scan.limits_ts;
    void updateLimits(scan.records);

    if (w.signedIn && usesLumo()) {
      const keys = await lumo(["keys", "list"]);
      usage.keys = parseKeys(keys.stdout);
    } else usage.keys = [];

    // Proton's sign-in and plan only matter when Lumo is one of your AIs.
    if (!usesLumo()) usage.plan = "not-lumo";
    else if (!w.signedIn) usage.plan = "signed-out";
    else if (recheckPlan || !planChecked || usage.plan === "signed-out" || usage.plan === "not-lumo") {
      planChecked = true;
      await checkPlan();
    }
    usage.updatedAt = Date.now();
  } catch (e) {
    usage.error = errorMessage(e);
  } finally {
    usage.loading = false;
  }
}

let timer: ReturnType<typeof setTimeout> | null = null;

/** Refreshes soon (e.g. after a reply), at most once per few seconds. */
export function refreshUsageSoon() {
  if (timer) clearTimeout(timer);
  timer = setTimeout(() => void refreshUsage(), 3000);
}

/** Refreshes now and then every five minutes. */
export function startUsagePolling() {
  void refreshUsage(true);
  startLimitSharing();
  setInterval(() => void refreshUsage(), 5 * 60_000);
}

import { fmtTokens } from "./freeUse";
export { fmtTokens };

// --- limit bars --------------------------------------------------------------

export interface LimitRow {
  id: string;
  label: string;
  /** Share used, 0-100; null when there is no limit to measure against. */
  pct: number | null;
  /** Right-hand text, e.g. "Reset om 00:00". */
  reset: string;
  /** Amounts, e.g. "3.4k / 100k tokens". */
  detail: string;
  /** For the small card: a shorter label. */
  short?: string;
  /** A free AI with no known limit that wasn't used today: the card leaves it out. */
  idle?: boolean;
}

const time = (d: Date) => d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });

/** Short weekday in the app's language (its "locale" text), not the system's. */
function weekdayName(d: Date, tr: Translate): string {
  try {
    return d.toLocaleDateString(tr("locale"), { weekday: "short" });
  } catch {
    return d.toLocaleDateString([], { weekday: "short" });
  }
}

/** Reads Lumo's `remaining_limits`: plain numbers, or objects with a remaining
 * amount and a maximum (and maybe a reset time). Its exact shape isn't known yet. */
function lumoRows(limits: Record<string, unknown> | null, tr: Translate): LimitRow[] {
  if (!limits || typeof limits !== "object") return [];
  return Object.entries(limits).flatMap(([key, v]): LimitRow[] => {
    if (typeof v === "number") return [{ id: "lumo-" + key, label: `Lumo · ${key}`, pct: null, reset: "", detail: `${v} ${tr("left")}` }];
    if (v && typeof v === "object") {
      const o = v as Record<string, unknown>;
      const rem = Number(o.remaining ?? o.left);
      const max = Number(o.max ?? o.limit ?? o.total);
      const at = o.reset ?? o.resets_at ?? o.reset_at;
      const resetDate = typeof at === "number" ? new Date(at > 1e12 ? at : at * 1000) : typeof at === "string" ? new Date(at) : null;
      const pct = Number.isFinite(rem) && Number.isFinite(max) && max > 0 ? Math.min(100, Math.max(0, (1 - rem / max) * 100)) : null;
      return [
        {
          id: "lumo-" + key,
          label: `Lumo · ${key}`,
          pct,
          reset: resetDate && !isNaN(+resetDate) ? tr("resetsAt", { t: time(resetDate) }) : "",
          detail: Number.isFinite(rem) ? `${rem}${Number.isFinite(max) ? " / " + max : ""} ${tr("left")}` : JSON.stringify(v),
        },
      ];
    }
    return [];
  });
}

type Translate = (key: any, vars?: Record<string, string | number>) => string;

/** The free limits of the AIs in the chain (limits.ts): requests (and tokens, when
 *  limited) today, and this minute once it is in use. Counted over all devices. */
function freeRows(tr: Translate, now: Date): LimitRow[] {
  return chainStates(now).flatMap((s): LimitRow[] => {
    const name = PROVIDER_NAMES[s.provider] ?? s.provider;
    const label = s.group.endsWith("/*") ? name : `${name} · ${s.model.split("/").pop()}`;
    const share = (used: number, limit: number | null) => (limit ? Math.min(100, (used / limit) * 100) : null);
    const from = (k: "rpd" | "rpm") => (s.source[k] === "learned" ? ` (${tr("limitLearned")})` : s.source[k] === "account" ? ` (${tr("limitAccount")})` : "");
    const amount = (k: "rpd" | "rpm", tk: "tpd" | "tpm") => {
      const req = `${s.used[k]}${s.limit[k] ? " / " + s.limit[k] : ""} ${tr("requests")}${from(k)}`;
      const tok = s.limit[tk] ? ` · ${fmtTokens(s.used[tk])} / ${fmtTokens(s.limit[tk]!)} ${tr("tokens")}` : "";
      return s.limit[k] || s.limit[tk] ? req + tok : `${req} · ${tr("limitUnknown")}`;
    };
    const most = (a: number | null, b: number | null) => (a === null ? b : b === null ? a : Math.max(a, b));
    const hitUntil = s.hit ? (s.hit.until ? tr("limitUsedUp", { t: time(new Date(s.hit.until)) }) : tr("limitUsedUpNow")) : "";
    const known = !!(s.limit.rpd || s.limit.tpd);
    const out: LimitRow[] = [
      {
        id: `free-${s.group}-day`,
        label: `${label} · ${tr("today")}`,
        pct: s.hit && s.hit.until === s.dayResets ? 100 : most(share(s.used.rpd, s.limit.rpd), share(s.used.tpd, s.limit.tpd)),
        reset: s.dayResets ? tr("resetsAt", { t: time(new Date(s.dayResets)) }) : tr("rolling24h"),
        detail: (hitUntil ? hitUntil + " · " : "") + amount("rpd", "tpd"),
        // "Gemini · gemini-3.8-flash" says Gemini twice.
        short: s.group.endsWith("/*") || !s.model.toLowerCase().includes(name.toLowerCase()) ? label : s.model.split("/").pop(),
        idle: !known && !s.hit && s.used.rpd === 0,
      },
    ];
    if (s.used.rpm > 0 && (s.limit.rpm || s.limit.tpm))
      out.push({
        id: `free-${s.group}-min`,
        label: `${label} · ${tr("thisMinute")}`,
        short: `${label} · ${tr("thisMinute")}`,
        pct: most(share(s.used.rpm, s.limit.rpm), share(s.used.tpm, s.limit.tpm)),
        reset: "",
        detail: amount("rpm", "tpm"),
      });
    return out;
  });
}

/** The bars: Lumo's own limits when known, the day and week against your own
 * budgets, and (in a chat) the session's context window. */
export function limitRows(
  tr: Translate,
  budgets: { dailyBudget: number; weeklyBudget: number },
  context?: { used: number; size: number } | null,
  now = new Date(),
): LimitRow[] {
  const rows = [...lumoRows(usage.limits, tr), ...freeRows(tr, now)];
  const pct = (used: number, limit: number) => (limit > 0 ? Math.min(100, (used / limit) * 100) : null);
  const amounts = (used: number, limit: number) => `${fmtTokens(used)}${limit > 0 ? " / " + fmtTokens(limit) : ""} ${tr("tokens")}`;

  const day = usage.today.input + usage.today.output;
  rows.push({ id: "day", label: tr("today"), pct: pct(day, budgets.dailyBudget), reset: tr("resetsAt", { t: "00:00" }), detail: amounts(day, budgets.dailyBudget) });

  const week = usage.thisWeek.input + usage.thisWeek.output;
  const next = weekStart(now);
  next.setDate(next.getDate() + 7);
  const weekday = weekdayName(next, tr);
  rows.push({ id: "week", label: tr("thisWeek"), pct: pct(week, budgets.weeklyBudget), reset: tr("resetsOn", { d: weekday, t: time(next) }), detail: amounts(week, budgets.weeklyBudget) });

  if (context && context.size > 0)
    rows.push({ id: "context", label: tr("sessionContext"), pct: Math.min(100, (context.used / context.size) * 100), reset: "", detail: `${fmtTokens(context.used)} / ${fmtTokens(context.size)}` });
  return rows;
}

/** The bars the small card in the sidebar shows of `rows` (limitRows): Lumo's own
 *  limits, a free AI only once it is at least `from`% used (at most `max`, the
 *  fullest; in the list's order), and today and this week only with a budget (the
 *  card shows the totals of all AIs itself). */
export function cardRows(rows: LimitRow[], max = 3, from = 50): LimitRow[] {
  const free = rows.filter((r) => r.id.startsWith("free-") && r.pct !== null && r.pct >= from);
  const fullest = new Set([...free].sort((a, b) => b.pct! - a.pct!).slice(0, max));
  return rows.filter((r) => (r.id.startsWith("free-") ? fullest.has(r) : r.id === "day" || r.id === "week" ? r.pct !== null : true));
}

/** Today's tokens per AI (provider), most first: "Groq 30k". */
export function todayPerAi(byProvider: Record<string, Totals>): { name: string; tokens: number; calls: number }[] {
  return Object.entries(byProvider)
    .map(([p, t]) => ({ name: PROVIDER_NAMES[p] ?? (p || "Lumo"), tokens: t.input + t.output, calls: t.calls }))
    .filter((x) => x.tokens > 0 || x.calls > 0)
    .sort((a, b) => b.tokens - a.tokens);
}

/** Colour band for a share used: calm, getting close, (almost) full. */
export function band(pct: number | null): "none" | "ok" | "warn" | "full" {
  if (pct === null) return "none";
  return pct >= 90 ? "full" : pct >= 75 ? "warn" : "ok";
}
