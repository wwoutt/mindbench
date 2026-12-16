// Mindbench tests. Copyright (C) 2026 wwoutt. GPL-3.0-or-later.
import { beforeEach, describe, expect, it, vi } from "vitest";

const store = new Map<string, string>();
vi.stubGlobal("localStorage", {
  getItem: (k: string) => store.get(k) ?? null,
  setItem: (k: string, v: string) => void store.set(k, v),
  removeItem: (k: string) => void store.delete(k),
});
vi.mock("./bridge", () => ({ call: vi.fn() }));
vi.mock("./sync", () => ({ sync: { sharing: false }, deviceName: async () => "test" }));
vi.mock("./settings", () => ({
  settings: { provider: "groq", model: "openai/gpt-oss-120b", backups: [{ provider: "openrouter", model: "a/b:free" }] },
  aiChain: (s: { provider: string; model: string; backups: { provider: string; model: string }[] }) => [{ provider: s.provider, model: s.model }, ...s.backups],
}));

const L = await import("./limits");

const GROQ = "openai/gpt-oss-120b";
let n = 0;
const rec = (provider: string, model: string, ts: number, tokens = 100) => ({ id: `s:${n++}`, ts, provider, model, input: tokens, output: 0 });

beforeEach(() => {
  L.limits.mine = [];
  L.limits.others = {};
  L.limits.learned = {};
  L.limits.hits = {};
});

describe("reading limit errors", () => {
  it("reads Groq's limit text", () => {
    const text =
      "HTTP 429: Rate limit reached for model `openai/gpt-oss-120b` in organization `org_x` service tier `on_demand` on requests per day (RPD): Limit 1000, Used 1000, Requested 1.";
    expect(L.parseLimitText(text)).toEqual({ rpd: 1000 });
    expect(L.parseLimitText("on tokens per minute (TPM): Limit 8,000, Used 7900")).toEqual({ tpm: 8000 });
  });

  it("reads Gemini's quota details", () => {
    const text = `HTTP 429: {"error":{"details":[{"violations":[{"quotaMetric":"generativelanguage.googleapis.com/generate_content_free_tier_requests","quotaId":"GenerateRequestsPerDayPerProjectPerModel-FreeTier","quotaDimensions":{"model":"gemini-2.5-flash"},"quotaValue":"250"}]}]}}`;
    expect(L.parseLimitText(text)).toEqual({ rpd: 250 });
    expect(L.parseLimitText(text.replace(/"/g, '\\"'))).toEqual({ rpd: 250 });
  });

  it("reads OpenRouter's free-model limit, not the 1000 it advertises", () => {
    const text = `Rate limit exceeded: free-models-per-day. Add 10 credits to unlock 1000 free model requests per day {"X-RateLimit-Limit":"50","X-RateLimit-Remaining":"0"}`;
    expect(L.parseLimitText(text)).toEqual({ rpd: 50 });
    expect(L.parseLimitText("Rate limit exceeded: free-models-per-day. Add 10 credits to unlock 1000 free model requests per day")).toEqual({});
  });
});

describe("counting", () => {
  it("counts per model for Groq and together for OpenRouter", () => {
    expect(L.group("groq", GROQ)).toBe(`groq/${GROQ}`);
    expect(L.group("openrouter", "x/y:free")).toBe("openrouter/*");
    expect(L.group("openrouter", "x/y")).toBeNull();
    expect(L.group("lumo", "lumo-1")).toBeNull();
  });

  it("adds this device's and other devices' use, each reply once", () => {
    const now = new Date("2026-12-14T12:00:00Z");
    const t = now.getTime();
    const a = rec("groq", GROQ, t - 30_000);
    L.limits.mine = [a, rec("groq", GROQ, t - 3_600_000), rec("groq", "openai/gpt-oss-20b", t - 1000)];
    L.limits.others = { desktop: [a, rec("groq", GROQ, t - 2 * 3_600_000)] };
    const s = L.limitState("groq", GROQ, L.allRecords(), now)!;
    expect(s.used.rpd).toBe(3);
    expect(s.used.rpm).toBe(1);
    expect(s.limit.rpd).toBe(100);
    expect(s.source.rpd).toBe("table");
    expect(s.dayResets).toBeNull(); // Groq counts a rolling day
  });

  it("starts the day at Pacific and UTC midnight", () => {
    const now = new Date("2026-12-14T12:00:00Z"); // 04:00 in Los Angeles (PST, UTC-8)
    expect(L.dayStart("pacific-midnight", now)).toBe(Date.parse("2026-12-14T08:00:00Z"));
    expect(L.dayStart("utc-midnight", now)).toBe(Date.parse("2026-12-14T00:00:00Z"));
  });
});

describe("learning limits", () => {
  it("a learned limit wins over the table, and an error marks it used up", () => {
    const now = new Date("2026-12-14T12:00:00Z");
    L.noteLimitError("groq", GROQ, "HTTP 429 on requests per day (RPD): Limit 1000, Used 1000", now.getTime());
    const s = L.limitState("groq", GROQ, [], now)!;
    expect(s.limit.rpd).toBe(1000);
    expect(s.source.rpd).toBe("learned");
    expect(s.hit).not.toBeNull();
    expect(JSON.parse(store.get("mindbench.limits")!).learned[`groq/${GROQ}`].rpd.value).toBe(1000);
  });

  it("drops a limit the use went past without an error (a higher plan)", () => {
    const now = new Date("2026-12-14T12:00:00Z");
    const t = now.getTime();
    L.limits.learned[`groq/${GROQ}`] = { rpd: { value: 2, ts: t - 2 * 86_400_000, from: "learned" } };
    const records = [1, 2, 3].map((i) => rec("groq", GROQ, t - i * 1000));
    const s = L.limitState("groq", GROQ, records, now)!;
    expect(s.limit.rpd).toBeNull();
    expect(s.outgrown).toEqual(["rpd"]);
    // The table's 100 isn't passed: it stays.
    expect(L.limitState("groq", GROQ, records.slice(0, 1), now)!.limit.rpd).toBe(2);
  });

  it("OpenRouter's account tier sets its daily free limit", () => {
    L.noteOpenRouterTier(false);
    const s = L.limitState("openrouter", "a/b:free", [])!;
    expect(s.limit.rpd).toBe(1000);
    expect(s.source.rpd).toBe("account");
  });

  it("takes other devices' newer learned limits and hits", () => {
    const t = Date.parse("2026-12-14T12:00:00Z");
    L.limits.learned["openrouter/*"] = { rpd: { value: 50, ts: t - 1000, from: "account" } };
    L.mergeShared(
      [{ dev: "desktop", data: { records: [rec("openrouter", "a/b:free", t - 10)], learned: { "openrouter/*": { rpd: { value: 1000, ts: t, from: "account" } } }, hits: { "openrouter/*": { ts: t, window: "day" } } } }],
      t,
    );
    expect(L.limits.learned["openrouter/*"].rpd!.value).toBe(1000);
    expect(L.limits.hits["openrouter/*"].window).toBe("day");
    expect(L.limits.others.desktop).toHaveLength(1);
    expect(L.chainStates(new Date(t)).map((s) => s.group)).toEqual([`groq/${GROQ}`, "openrouter/*"]);
  });
});

describe("room for a turn", () => {
  const chain = [
    { provider: "groq", model: GROQ },
    { provider: "openrouter", model: "a/b:free" },
    { provider: "lumo", model: "" },
  ];

  it("moves on before the daily limit, keeping a few requests in reserve", () => {
    const now = new Date("2026-12-14T12:00:00Z");
    const t = now.getTime();
    L.limits.mine = Array.from({ length: 94 }, (_, i) => rec("groq", GROQ, t - 1000 * (i + 61)));
    expect(L.firstWithRoom(chain, 0, now)).toBe(0); // 6 of 100 left
    L.limits.mine.push(rec("groq", GROQ, t - 61_000));
    expect(L.firstWithRoom(chain, 0, now)).toBe(1); // 5 left: too close
  });

  it("picks the next AI to move on to, skipping ones that can't", () => {
    L.limits.mine = [];
    const now = new Date("2026-12-14T12:00:00Z");
    const gemini = [{ provider: "groq", model: GROQ }, { provider: "gemini", model: "gemini-2.5-flash" }, { provider: "lumo", model: "" }];
    expect(L.nextAi(gemini, 1, (i) => gemini[i].provider === "gemini", now)).toBe(2);
    expect(L.nextAi(gemini, 1, () => false, now)).toBe(1);
    // All skipped: stays where it was asked to start.
    expect(L.nextAi(gemini, 1, () => true, now)).toBe(1);
  });

  it("skips an AI that hit its limit, and comes back when it starts over", () => {
    const t = Date.parse("2026-12-14T12:00:00Z");
    L.noteLimitError("openrouter", "a/b:free", "Rate limit exceeded: free-models-per-day", t);
    L.noteLimitError("groq", GROQ, "HTTP 429 on requests per day (RPD): Limit 100, Used 100", t);
    expect(L.firstWithRoom(chain, 0, new Date(t + 1000))).toBe(2); // Lumo: no free limit to count
    // Groq's day is rolling: tried again after an hour. OpenRouter's starts at UTC midnight.
    expect(L.firstWithRoom(chain, 0, new Date(t + 3_601_000))).toBe(0);
    expect(L.firstWithRoom(chain, 1, new Date(t + 3_601_000))).toBe(2);
    expect(L.firstWithRoom(chain, 1, new Date(Date.parse("2026-12-15T00:00:01Z")))).toBe(1);
  });

  it("a minute limit doesn't move the turn", () => {
    const now = new Date("2026-12-14T12:00:00Z");
    L.limits.mine = Array.from({ length: 12 }, (_, i) => rec("groq", GROQ, now.getTime() - 1000 * (i + 1)));
    expect(L.limitState("groq", GROQ, L.allRecords(), now)!.used.rpm).toBe(12);
    expect(L.firstWithRoom(chain, 0, now)).toBe(0);
  });
});
