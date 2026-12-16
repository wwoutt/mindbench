// Mindbench tests. Copyright (C) 2026 wwoutt. GPL-3.0-or-later.
import { describe, expect, it, vi } from "vitest";

const store = new Map<string, string>();
vi.stubGlobal("localStorage", { getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => store.set(k, v) });
vi.mock("../lib/bridge", () => ({ call: vi.fn(), on: vi.fn() }));
vi.mock("../lib/limits", () => ({ limits: { mine: [] }, firstWithRoom: () => 0, noteLimitError: vi.fn(), allRecords: () => [], limitState: () => null }));
vi.mock("../lib/i18n", () => ({ t: (k: string) => k }));

const { chatOf, historyFor, phone, turnsOf } = await import("./phone");

const step = (kind: string, text: string, tools: string[] = []) => ({ kind, text, tools, error: false, ts: 0 }) as never;
const conv = { id: "c1", sessionId: "s", device: "laptop", project: "chat", name: "Chat", cwd: "", title: "Plan", ts: 0 };

describe("going on in a computer conversation", () => {
  it("shows it as a chat, with the tools as notices", () => {
    const c = chatOf(conv, [step("user", "Fix the bug"), step("assistant", "Looking.", ["fs_read"]), step("tool", "fs_read a.ts", ["fs_read"]), step("assistant", "Fixed."), step("compaction", "")]);
    expect(c.id).toBe("c1");
    expect(c.title).toBe("Plan");
    expect(c.messages.map((m) => [m.role, m.content])).toEqual([
      ["user", "Fix the bug"],
      ["assistant", "Looking."],
      ["notice", "🔧 fs_read"],
      ["assistant", "Fixed."],
      ["notice", "devicesCompacted"],
    ]);
  });

  it("sends the text, one message per turn, without tools", () => {
    expect(turnsOf([step("user", "Fix the bug"), step("assistant", "Looking."), step("tool", "fs_read a.ts"), step("assistant", "Fixed it."), step("compaction", ""), step("user", "Thanks")])).toEqual([
      { role: "user", content: "Fix the bug" },
      { role: "assistant", content: "Looking.\n\nFixed it." },
      { role: "user", content: "Thanks" },
    ]);
  });

  it("sends all of a short conversation, saying it's on the phone", async () => {
    const ask = vi.fn();
    const turns = [{ role: "user" as const, content: "Hi" }, { role: "assistant" as const, content: "Hello" }, { role: "user" as const, content: "And?" }];
    const sent = await historyFor("short", turns, { provider: "groq", model: "openai/gpt-oss-120b" }, ask);
    expect(sent[0].role).toBe("system");
    expect(sent.slice(1)).toEqual(turns);
    expect(ask).not.toHaveBeenCalled();
  });

  it("sums up the earlier part of a long one once, and keeps the summary", async () => {
    const long = "x".repeat(60_000);
    const turns = [
      { role: "user" as const, content: long },
      { role: "assistant" as const, content: long },
      { role: "user" as const, content: "What now?" },
    ];
    const ask = vi.fn(async () => "They talked about x.");
    // A small model (32k window, see context.ts): this doesn't fit.
    const ai = { provider: "openrouter", model: "some/small:free" };
    const sent = await historyFor("long", turns, ai, ask);
    expect(ask).toHaveBeenCalledTimes(1);
    expect(phone.summaries.long).toEqual({ upto: 2, text: "They talked about x." });
    expect(sent.map((m) => m.role)).toEqual(["system", "system", "user"]);
    expect(sent[1].content).toContain("They talked about x.");
    expect(sent[2].content).toBe("What now?");
    // Next turn: the summary is used again, not made again.
    await historyFor("long", [...turns, { role: "assistant", content: "Do y." }, { role: "user", content: "Ok" }], ai, ask);
    expect(ask).toHaveBeenCalledTimes(1);
  });

  it("cuts what still doesn't fit when no summary comes", async () => {
    const turns = [
      { role: "user" as const, content: "old ".repeat(30_000) },
      { role: "assistant" as const, content: "ok" },
      { role: "user" as const, content: "y".repeat(400_000) + "END" },
    ];
    const sent = await historyFor("huge", turns, { provider: "openrouter", model: "some/small:free" }, vi.fn(async () => ""));
    // The old turns are left out; the huge question keeps its end.
    expect(sent.map((m) => m.role)).toEqual(["system", "user"]);
    expect(sent[1].content!.length).toBeLessThan(100_000);
    expect(sent[1].content!.endsWith("END")).toBe(true);
  });
});
