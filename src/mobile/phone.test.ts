// Mindbench tests. Copyright (C) 2026 wwoutt. GPL-3.0-or-later.
import { describe, expect, it, vi } from "vitest";

const store = new Map<string, string>();
vi.stubGlobal("localStorage", { getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => store.set(k, v) });
vi.mock("../lib/bridge", () => ({ call: vi.fn(), on: vi.fn() }));
vi.mock("../lib/limits", () => ({ limits: { mine: [] }, firstWithRoom: (chain: unknown[], _from: number, _now: Date, skip?: (j: number) => boolean) => {
    const i = chain.findIndex((_, j) => !skip?.(j));
    return i < 0 ? null : i;
  }, noteLimitError: vi.fn(), allRecords: () => [], limitState: () => null }));
vi.mock("../lib/i18n", () => ({ t: (k: string) => k }));

const { chatOf, historyFor, phone, send, turnsOf } = await import("./phone");
const { call } = await import("../lib/bridge");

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

describe("photos", () => {
  it("go with the question to an AI that reads them, skipping one that doesn't", async () => {
    phone.chain = [
      { provider: "groq", model: "text-only" },
      { provider: "gemini", model: "gemini-flash" },
    ];
    const asked: { model: string; messages: { content: string; images?: string[] }[] }[] = [];
    vi.mocked(call).mockImplementation(async (cmd: string, args?: any) => {
      if (cmd !== "chat_send") return undefined as never;
      asked.push(args);
      if (args.model === "text-only" && args.messages.some((m: { images?: string[] }) => m.images)) throw "model-no-images: HTTP 400: content must be a string";
      return { model: args.model, input: 1, output: 1 } as never;
    });
    const chat = { id: "p1", title: "", updated: 0, messages: [] as never[] };
    const answer = await send(chat, "Wat is dit?", undefined, [{ full: "data:image/jpeg;base64,FULL", thumb: "data:image/jpeg;base64,THUMB" }]);
    expect(answer?.provider).toBe("gemini");
    expect(asked.map((a) => a.model)).toEqual(["text-only", "gemini-flash"]);
    expect(asked[1].messages[0].images).toEqual(["data:image/jpeg;base64,FULL"]);
    // Kept small in the chat; a later question without photos may go to the text-only AI.
    expect((chat.messages[0] as { images?: string[] }).images).toEqual(["data:image/jpeg;base64,THUMB"]);
    asked.length = 0;
    const next = await send(chat, "En verder?");
    expect(next?.provider).toBe("groq");
    expect(asked.map((a) => a.messages.some((m) => m.images))).toEqual([true, false]);
  });
});

describe("models that go away", () => {
  it("says once a day that the model stops soon", async () => {
    const { modelWatch } = await import("../lib/modelWatch");
    const soon = new Date(Date.now() + 5 * 86_400_000).toISOString().slice(0, 10);
    modelWatch.endings = { "z-ai/glm-5.2:free": soon };
    phone.chain = [{ provider: "openrouter", model: "z-ai/glm-5.2:free" }];
    vi.mocked(call).mockImplementation(async (cmd: string, args?: any) => (cmd === "chat_send" ? ({ model: args.model, input: 1, output: 1 } as never) : (undefined as never)));
    const chat = { id: "e1", title: "", updated: 0, messages: [] as { role: string; content: string }[] };
    await send(chat as never, "Hoi");
    await send(chat as never, "Nog eens");
    const notices = chat.messages.filter((m) => m.role === "notice");
    expect(notices.length).toBe(1);
    expect(notices[0].content).toContain("aiEnding");
  });
});
