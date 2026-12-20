// Mindbench tests. Copyright (C) 2026 wwoutt. GPL-3.0-or-later.
import { describe, expect, it, vi } from "vitest";

vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {} });
const { costOf, freeModelsOf, freeTwin } = await import("./freeAis");
const { aiStatus, freeToday } = await import("./freeUse");

const GROQ = "openai/gpt-oss-120b";
const rec = (provider: string, model: string, ts: number, tokens = 100) => ({ id: `${provider}${model}${ts}`, ts, provider, model, input: tokens, output: 0 });

describe("what an AI costs", () => {
  it("tells free, own and paid apart", () => {
    expect(costOf("groq", GROQ)).toBe("free");
    expect(costOf("openrouter", "qwen/qwen3-coder:free")).toBe("free");
    expect(costOf("openrouter", "qwen/qwen3-coder")).toBe("paid");
    expect(costOf("anthropic", "claude-opus-5-5")).toBe("paid");
    expect(costOf("magnitude", "x")).toBe("own");
    expect(costOf("", "")).toBe("unknown");
  });

  it("finds the free twin of a paid model", () => {
    expect(freeTwin("openrouter", "qwen/qwen3-coder", ["qwen/qwen3-coder", "qwen/qwen3-coder:free"])).toBe("qwen/qwen3-coder:free");
    expect(freeTwin("openrouter", "a/b", ["a/b"])).toBeNull();
    expect(freeTwin("anthropic", "claude", ["claude:free"])).toBeNull();
  });

  it("lists the free models that each bring their own allowance", () => {
    expect(freeModelsOf("groq", [])).toContain(GROQ);
    expect(freeModelsOf("gemini", ["gemini-2.5-flash", "gemini-2.5-pro", "gemini-2.5-flash-lite", "gemini-2.5-flash-image", "text-embedding-004"])).toEqual(["gemini-2.5-flash", "gemini-2.5-flash-lite"]);
    expect(freeModelsOf("openrouter", ["a:free"])).toEqual([]);
    expect(freeModelsOf("groq", ["openai/gpt-oss-20b", "llama-x"])).toEqual(["openai/gpt-oss-20b"]);
  });

  it("puts paid AIs last when free ones come first", async () => {
    const { aiChain } = await import("./settings");
    const s = {
      provider: "anthropic",
      model: "claude-opus-5-5",
      mainUse: "all" as const,
      backups: [{ provider: "openrouter", model: "a/b" }, { provider: "groq", model: GROQ }, { provider: "magnitude", model: "m" }],
    };
    const order = (free: boolean) => aiChain({ ...s, freeFirst: free, bySize: false }).map((e) => e.provider);
    expect(order(true)).toEqual(["groq", "magnitude", "anthropic", "openrouter"]);
    expect(order(false)).toEqual(["anthropic", "openrouter", "groq", "magnitude"]);
  });
});

describe("free allowance left", () => {
  const now = new Date("2026-12-16T12:00:00Z");
  const t = now.getTime();

  it("counts what's left today per AI", () => {
    const records = Array.from({ length: 13 }, (_, i) => rec("groq", GROQ, t - 1000 * (i + 61)));
    const st = aiStatus({ provider: "groq", model: GROQ }, records, now);
    expect([st.cost, st.requestsLeft, st.requests, st.tokensLeft]).toEqual(["free", 87, 100, 200_000 - 1300]);
    expect(aiStatus({ provider: "anthropic", model: "claude" }, records, now).requestsLeft).toBeNull();
    expect(aiStatus({ provider: "gemini", model: "gemini-2.5-flash" }, [], now).trains).toBe(true);
  });

  it("adds up the chain, each allowance once", () => {
    const chain = [
      { provider: "anthropic", model: "claude" },
      { provider: "groq", model: GROQ },
      { provider: "groq", model: "openai/gpt-oss-20b" },
      { provider: "openrouter", model: "a/b:free" },
      { provider: "openrouter", model: "c/d:free" },
      { provider: "gemini", model: "gemini-2.5-flash" },
    ];
    const total = freeToday(chain, [], now);
    expect(total).toEqual({ ais: 4, requests: 100 + 100 + 50, tokens: 400_000, unknown: 1, counted: 3 });
  });
});
