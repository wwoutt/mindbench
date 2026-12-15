// Mindbench tests. Copyright (C) 2026 wwoutt. GPL-3.0-or-later.
import { describe, expect, it, vi } from "vitest";

const store = new Map<string, string>();
vi.stubGlobal("localStorage", { getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => store.set(k, v) });
vi.mock("../lib/bridge", () => ({ call: vi.fn(), on: vi.fn() }));
vi.mock("../lib/limits", () => ({ limits: { mine: [] }, firstWithRoom: () => 0, noteLimitError: vi.fn() }));

const { continueOnPhone, historyOf } = await import("./phone");

const step = (kind: string, text: string) => ({ kind, text, tools: [], error: false, ts: 0 }) as never;

describe("continuing a computer conversation", () => {
  it("keeps the text, one message per turn, without tools", () => {
    const { messages, dropped } = historyOf([
      step("user", "Fix the bug"),
      step("assistant", "Looking."),
      step("tool", "fs_read a.ts"),
      step("assistant", "Fixed it."),
      step("compaction", "summary"),
      step("user", "Thanks"),
    ]);
    expect(dropped).toBe(0);
    expect(messages).toEqual([
      { role: "user", content: "Fix the bug" },
      { role: "assistant", content: "Looking.\n\nFixed it." },
      { role: "user", content: "Thanks" },
    ]);
  });

  it("takes only the newest part of a long one, starting with a question", () => {
    const long = "x".repeat(5000);
    const steps = [step("user", long), step("assistant", long), step("user", long), step("assistant", long), step("user", "last")];
    const { messages, dropped } = historyOf(steps);
    expect(messages.map((m) => m.role)).toEqual(["user", "assistant", "user"]);
    expect(messages[2].content).toBe("last");
    expect(dropped).toBe(2);
    // One very long last turn still goes along.
    expect(historyOf([step("user", "y".repeat(20000))]).messages).toHaveLength(1);
  });

  it("starts a phone chat with a notice and the history", () => {
    const c = continueOnPhone({ id: "a", sessionId: "s", device: "laptop", project: "chat", name: "", cwd: "", title: "Plan", ts: 0 }, [step("user", "Hi"), step("assistant", "Hello")]);
    expect(c.title).toBe("Plan");
    expect(c.messages.map((m) => m.role)).toEqual(["notice", "user", "assistant"]);
    expect(c.messages[2].ai).toBe("Lumo Code · laptop");
  });
});
