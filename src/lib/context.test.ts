// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.

import { describe, expect, it } from "vitest";
import { budget, contextWindow, fit, IMAGE_TOKENS, messageTokens, squeeze, summaryRequest, tokensOf, totalTokens, turnStart } from "./context";
import type { ApiMessage } from "./direct";

const big = (n: number) => "x".repeat(n);

/** A conversation: a question, three tool rounds with long output, an answer, a new question. */
function talk(): ApiMessage[] {
  const round = (id: string): ApiMessage[] => [
    { role: "assistant", tool_calls: [{ id, name: "read_file", arguments: '{"path":"a.ts"}' }] },
    { role: "tool", tool_call_id: id, content: big(20_000) },
  ];
  return [
    { role: "user", content: "Leg a.ts uit" },
    ...round("c1"),
    ...round("c2"),
    ...round("c3"),
    { role: "assistant", content: "Het doet dit en dat." },
    { role: "user", content: "En b.ts?" },
  ];
}

describe("how much one request may hold", () => {
  it("knows the windows of common models and guesses carefully otherwise", () => {
    expect(contextWindow("groq", "openai/gpt-oss-120b")).toBe(128_000);
    expect(contextWindow("gemini", "gemini-2.5-flash")).toBe(1_000_000);
    expect(contextWindow("openrouter", "some/new-model:free")).toBe(32_000);
    expect(contextWindow("ollama", "llama3.1")).toBe(8_000);
  });

  it("keeps a free plan's tokens per minute, learned ones first", () => {
    // Groq's free plan: 8,000 tokens a minute, so a request stays well under that.
    expect(budget("groq", "openai/gpt-oss-120b")).toBe(8_000 * 0.85 - 2_000);
    expect(budget("groq", "openai/gpt-oss-120b", 30_000)).toBe(30_000 * 0.85 - 2_000);
    expect(budget("gemini", "gemini-2.5-flash")).toBe(750_000 - 2_000);
  });
});

describe("making a conversation fit", () => {
  it("leaves a conversation that fits alone", () => {
    const ms = talk();
    const r = fit(ms, 1_000_000);
    expect(r.fits).toBe(true);
    expect(r.messages).toBe(ms);
  });

  it("cuts old tool output first and keeps the last results whole", () => {
    const ms = talk();
    const r = fit(ms, 12_000);
    expect(r.fits).toBe(true);
    const tools = r.messages.filter((m) => m.role === "tool").map((m) => m.content);
    expect(tools[0].length).toBeLessThan(1_700);
    expect(tools[0]).toContain("older tool output shortened (20000 characters)");
    expect(tools[1]).toBe(big(20_000));
    expect(tools[2]).toBe(big(20_000));
    // The stored conversation isn't touched.
    expect(ms[2].content).toBe(big(20_000));
  });

  it("says so when even cutting isn't enough", () => {
    expect(fit(talk(), 5_000).fits).toBe(false);
    expect(totalTokens(fit(talk(), 5_000).messages)).toBeGreaterThan(5_000);
  });

  it("cuts even the newest output as a last resort", () => {
    const r = squeeze(fit(talk(), 5_000).messages, 5_000);
    expect(totalTokens(r)).toBeLessThanOrEqual(5_000);
    expect(r.filter((m) => m.role === "tool").every((m) => m.content.includes("shortened"))).toBe(true);
  });

  it("sums up only whole turns", () => {
    const ms = talk();
    expect(turnStart(ms)).toBe(ms.length - 1);
    expect(turnStart([{ role: "user", content: "hoi" }])).toBe(0);
  });

  it("asks for a summary that fits, with what came before", () => {
    // Tool output goes in short (600 characters each); a small room cuts the start.
    const req = summaryRequest(talk().slice(0, -1), "Eerder: de gebruiker wil a.ts begrijpen.", 300);
    expect(req[0].role).toBe("system");
    const text = req[1].content ?? "";
    expect(tokensOf(text)).toBeLessThanOrEqual(510);
    expect(text).toContain("ASSISTANT: Het doet dit en dat.");
    expect(text).toContain("[… the start is left out]");
    const all = summaryRequest(talk().slice(0, 3), "Eerder: niets.", 100_000)[1].content ?? "";
    expect(all.startsWith("(Summary of what came before)\nEerder: niets.")).toBe(true);
    expect(all).toContain('TOOL CALL read_file {"path":"a.ts"}');
  });
});

describe("photos and skills count", () => {
  it("counts an image and a skill's text that goes along", () => {
    const plain = messageTokens({ role: "user", content: "Wat is dit?" });
    expect(messageTokens({ role: "user", content: "Wat is dit?", images: ["data:image/jpeg;base64,AAAA", "data:image/jpeg;base64,BBBB"] })).toBe(plain + 2 * IMAGE_TOKENS);
    expect(messageTokens({ role: "user", content: "Wat is dit?", extra: "x".repeat(400) })).toBe(plain + 100);
  });
});
