// Mindbench tests. Copyright (C) 2026 wwoutt. GPL-3.0-or-later.
import { describe, expect, it, vi } from "vitest";

// usage.ts pulls in the Tauri bridge and agent; the parsers don't need them.
vi.mock("./bridge", () => ({ call: vi.fn(), on: vi.fn() }));
vi.mock("./agent", () => ({ AgentConnection: class {}, errorMessage: String }));
vi.mock("./settings", () => ({ settings: {} }));
vi.mock("./limits", () => ({ chainStates: () => [], startLimitSharing: vi.fn(), updateLimits: vi.fn() }));

const { band, cardRows, fmtTokens, isPlanError, limitRows, parseKeys, parseWhoami, summarise, todayPerAi, usage, weekStart } = await import("./usage");

describe("parsing lumo output", () => {
  it("reads whoami", () => {
    const w = parseWhoami("someone@example.com\n  Lumo requests use this machine's API key, until 2027-12-13\n");
    expect(w).toEqual({ signedIn: true, account: "someone@example.com", keyUntil: "2027-12-13" });
    expect(parseWhoami("Not signed in. Run `lumo login`.").signedIn).toBe(false);
  });

  it("reads the keys table", () => {
    const text = [
      "NAME                  CREATED       EXPIRES               LAST 30 DAYS",
      "Lumo Code on bazzite  2026-12-13    2027-12-13 (in 365d)  0 tok, 0 calls  ← lumo uses this one",
      "ci                    2026-11-01    2026-12-01 (expired)  1.5M tok, 1,234 calls",
    ].join("\n");
    expect(parseKeys(text)).toEqual([
      { name: "Lumo Code on bazzite", created: "2026-12-13", expires: "2027-12-13", tokens: 0, calls: 0, active: true },
      { name: "ci", created: "2026-11-01", expires: "2026-12-01", tokens: 1_500_000, calls: 1234, active: false },
    ]);
    expect(parseKeys("No API keys yet.")).toEqual([]);
  });

  it("recognises the plan error", () => {
    expect(isPlanError("Lumo Code with Lumo needs a plan that includes the Lumo API (Lumo Ultra, …)")).toBe(true);
    expect(isPlanError("HTTP 500")).toBe(false);
  });
});

describe("summarise", () => {
  it("adds up today, 7 and 30 days, per provider and per day", () => {
    const now = new Date(2026, 11, 13, 15, 0);
    const at = (daysAgo: number) => new Date(2026, 11, 13 - daysAgo, 10, 0).getTime();
    const s = summarise(
      [
        { ts: at(0), provider: "lumo", input: 100, output: 50 },
        { ts: at(3), provider: "anthropic", input: 10, output: 5 },
        { ts: at(20), provider: "lumo", input: 1, output: 1 },
        { ts: at(40), provider: "lumo", input: 999, output: 999 },
      ],
      now,
    );
    expect(s.today).toEqual({ input: 100, output: 50, calls: 1 });
    expect(s.week).toEqual({ input: 110, output: 55, calls: 2 });
    expect(s.month).toEqual({ input: 111, output: 56, calls: 3 });
    expect(s.byProvider.lumo).toEqual({ input: 101, output: 51, calls: 2 });
    expect(s.days).toHaveLength(14);
    expect(s.days[13]).toEqual({ date: "2026-12-13", tokens: 150, calls: 1 });
    expect(s.days[10]).toEqual({ date: "2026-12-10", tokens: 15, calls: 1 });
  });

  it("formats token counts", () => {
    expect([fmtTokens(950), fmtTokens(12_345), fmtTokens(1_500_000)]).toEqual(["950", "12k", "1.5M"]);
  });
});

describe("limit bars", () => {
  const tr = (k: string, v?: Record<string, string | number>) => k + (v ? JSON.stringify(v) : "");

  it("starts the week on Monday", () => {
    expect(weekStart(new Date(2026, 11, 13, 15)).getDay()).toBe(1); // a Sunday -> Monday 7 Dec
    expect(weekStart(new Date(2026, 11, 13, 15)).getDate()).toBe(7);
    expect(weekStart(new Date(2026, 11, 7, 1)).getDate()).toBe(7);
  });

  it("measures day and week against budgets, and the context", () => {
    usage.today = { input: 600, output: 150, calls: 3 };
    usage.thisWeek = { input: 1500, output: 500, calls: 9 };
    usage.limits = null;
    const rows = limitRows(tr, { dailyBudget: 1000, weeklyBudget: 0 }, { used: 50, size: 200 });
    expect(rows.map((r) => [r.id, r.pct])).toEqual([["day", 75], ["week", null], ["context", 25]]);
    expect(rows[0].detail).toBe("750 / 1.0k tokens");
  });

  it("shows Lumo's remaining limits when they carry a maximum", () => {
    usage.limits = { messages: { remaining: 25, max: 100, reset: 1797170000 }, images: 3 };
    const rows = limitRows(tr, { dailyBudget: 0, weeklyBudget: 0 });
    expect(rows[0]).toMatchObject({ id: "lumo-messages", pct: 75 });
    expect(rows[0].reset).toMatch(/^resetsAt/);
    expect(rows[1]).toMatchObject({ id: "lumo-images", pct: null, detail: "3 left" });
    usage.limits = null;
  });

  it("bands", () => {
    expect([band(null), band(10), band(80), band(95)]).toEqual(["none", "ok", "warn", "full"]);
  });
});

describe("the small usage card", () => {
  const row = (id: string, pct: number | null) => ({ id, label: id, pct, reset: "", detail: "" });

  it("shows a free AI's limit only once it is half used, at most three", () => {
    const rows = [row("lumo-x", null), row("free-groq-day", 7), row("free-a-day", 60), row("free-b-day", 95), row("free-c-day", 80), row("free-d-day", 55), row("free-e-day", null), row("day", null), row("week", null)];
    expect(cardRows(rows).map((r) => r.id)).toEqual(["lumo-x", "free-a-day", "free-b-day", "free-c-day"]);
    // A budget for the day: its bar stays.
    expect(cardRows([row("day", 20), row("week", null)]).map((r) => r.id)).toEqual(["day"]);
  });

  it("adds up today per AI, most first", () => {
    const s = summarise(
      [
        { ts: Date.now(), provider: "groq", input: 900, output: 100 },
        { ts: Date.now(), provider: "gemini", input: 20_000, output: 1_000 },
        { ts: Date.now(), provider: "groq", input: 500, output: 0 },
        { ts: Date.now() - 3 * 86_400_000, provider: "anthropic", input: 5_000, output: 0 },
      ],
      new Date(),
    );
    expect(todayPerAi(s.todayByProvider)).toEqual([
      { name: "Gemini", tokens: 21_000, calls: 1 },
      { name: "Groq", tokens: 1_500, calls: 2 },
    ]);
  });
});
