// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// What each AI of the chain costs and how much of its free allowance is left today,
// for the labels in Settings and the chat (freeAis.ts has the free plans, limits.ts
// counts the use).

import type { AiEntry } from "./fallback";
import { costOf, freeAi, type Cost } from "./freeAis";
import { allRecords, limitState, type UseRecord } from "./limits";

export interface AiStatus {
  cost: Cost;
  /** Requests left today and the day's limit, when known. */
  requestsLeft: number | null;
  requests: number | null;
  /** Tokens left today and the day's limit, when known. */
  tokensLeft: number | null;
  tokens: number | null;
  /** Used up: a limit error came in. `until`: when it's tried again (ms), if known. */
  out: { until: number | null } | null;
  /** When the day's allowance starts over (ms); null for a rolling 24 hours. */
  resets: number | null;
  /** The free plan may use what you send to train or improve its products. */
  trains: boolean;
  /** The group its limits count in (AIs sharing one allowance share it). */
  group: string | null;
}

export function aiStatus(e: Pick<AiEntry, "provider" | "model">, records: UseRecord[] = allRecords(), now = new Date()): AiStatus {
  const model = e.model.trim();
  const cost = costOf(e.provider, model);
  const s = cost === "free" ? limitState(e.provider, model, records, now) : null;
  const left = (limit: number | null | undefined, used: number) => (limit == null ? null : Math.max(0, limit - used));
  return {
    cost,
    requestsLeft: s ? left(s.limit.rpd, s.used.rpd) : null,
    requests: s?.limit.rpd ?? null,
    tokensLeft: s ? left(s.limit.tpd, s.used.tpd) : null,
    tokens: s?.limit.tpd ?? null,
    out: s?.hit ?? null,
    resets: s?.dayResets ?? null,
    trains: cost === "free" && !!freeAi(e.provider)?.trainsOnFree,
    group: s?.group ?? null,
  };
}

/** The free allowance left today over the whole chain: each allowance counted once
 *  (OpenRouter's free models share one), how many free AIs have no published
 *  daily limit (`unknown`) and how many the amounts are of (`counted`). */
export function freeToday(chain: Pick<AiEntry, "provider" | "model">[], records: UseRecord[] = allRecords(), now = new Date()) {
  const seen = new Set<string>();
  let ais = 0;
  let requests = 0;
  let tokens = 0;
  let unknown = 0;
  let counted = 0;
  for (const e of chain) {
    const st = aiStatus(e, records, now);
    if (st.cost !== "free") continue;
    const key = st.group ?? `${e.provider}/${e.model.trim()}`;
    if (seen.has(key)) continue;
    seen.add(key);
    ais++;
    if (st.out) continue;
    if (st.requestsLeft === null && st.tokensLeft === null) unknown++;
    else counted++;
    requests += st.requestsLeft ?? 0;
    tokens += st.tokensLeft ?? 0;
  }
  return { ais, requests, tokens, unknown, counted };
}

/** A token count in few characters: 950, 12k, 1.2M. */
export function fmtTokens(n: number): string {
  if (n >= 1e6) return (n / 1e6).toFixed(n >= 1e7 ? 0 : 1) + "M";
  if (n >= 1e3) return (n / 1e3).toFixed(n >= 1e4 ? 0 : 1) + "k";
  return String(n);
}
