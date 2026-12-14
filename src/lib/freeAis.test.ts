// Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later.
import { describe, expect, it } from "vitest";
import { FREE_AIS, NOT_FREE, freeAi, freeLimits } from "./freeAis";

describe("free AIs", () => {
  it("has one entry per provider, each with a source", () => {
    const ids = FREE_AIS.map((a) => a.provider);
    expect(new Set(ids).size).toBe(ids.length);
    for (const a of FREE_AIS) expect(a.source).not.toBe("");
    for (const id of NOT_FREE) expect(ids).not.toContain(id);
  });

  it("has key pages for the free providers that need a key", () => {
    expect(freeAi("groq")?.keyPage).toMatch(/^https:\/\//);
    expect(freeAi("gemini")?.keyPage).toMatch(/^https:\/\//);
    expect(freeAi("gemini")?.trainsOnFree).toBe(true);
  });

  it("finds limits by model, with wildcards", () => {
    expect(freeLimits("groq", "openai/gpt-oss-120b")?.rpd).toBe(100);
    expect(freeLimits("openrouter", "deepseek/deepseek-r2:free")?.rpm).toBe(20);
    expect(freeLimits("openrouter", "deepseek/deepseek-r2")).toBeNull();
    expect(freeLimits("gemini", "gemini-4-flash")?.rpd).toBeNull();
    expect(freeLimits("groq", "unknown")).toBeNull();
    expect(freeLimits("nobody", "x")).toBeNull();
  });
});
