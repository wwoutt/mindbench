// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.

import { describe, expect, it, vi } from "vitest";

vi.mock("./i18n", () => ({ t: (k: string) => k }));
vi.mock("./bridge", () => ({ call: vi.fn(), on: vi.fn() }));
vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {} });

const { fromLines, newLines } = await import("./direct");
const { useDirect } = await import("./engineMode");

const ai = { provider: "groq", model: "openai/gpt-oss-120b" };
const empty = { id: "ab12", cwd: "/p", saved: 0, meta: "", summarySaved: 0 };

describe("the own engine's session files", () => {
  it("write a conversation as Lumo Code does and read it back the same", () => {
    const c = {
      ...empty,
      mode: "auto-edit" as const,
      messages: [
        { role: "user" as const, content: "Fix it" },
        { role: "assistant" as const, content: "Looking.", tool_calls: [{ id: "call_1", name: "read_file", arguments: '{"path":"a.rs"}' }] },
        { role: "tool" as const, tool_call_id: "call_1", content: "fn a() {}\n" },
        { role: "assistant" as const, content: "Done." },
      ],
      summary: { text: "Earlier: nothing.", upto: 1 },
    };
    const { lines, meta } = newLines(c, ai);
    expect(lines.map((l) => l.kind)).toEqual(["session", "user", "assistant", "tool_result", "assistant", "mindbench", "compaction"]);
    expect(lines[0].body).toMatchObject({ session_id: "ab12", engine: "mindbench", cwd: "/p" });
    expect(lines[3].body).toMatchObject({ id: "call_1", name: "read_file", title: "engineRead", summary: "fn a() {}", is_error: false });
    const back = fromLines("ab12", "/p", lines.map((l, i) => ({ ...l, ts: 1000 + i })));
    expect(back.messages).toEqual(c.messages);
    expect(back).toMatchObject({ own: true, mode: "auto-edit", allowEdits: false, summary: c.summary, saved: 4, summarySaved: 1, meta, title: "Fix it" });
    // Nothing new: nothing to write.
    expect(newLines(back, ai).lines).toEqual([]);
  });

  it("only writes what's new", () => {
    const c = { ...empty, saved: 1, meta: JSON.stringify({ mode: "ask", allowEdits: false }), mode: "ask" as const, messages: [{ role: "user" as const, content: "a" }, { role: "assistant" as const, content: "b" }] };
    expect(newLines(c, ai).lines.map((l) => l.kind)).toEqual(["assistant"]);
    expect(newLines({ ...c, allowEdits: true }, ai).lines.map((l) => l.kind)).toEqual(["assistant", "mindbench"]);
  });

  it("reads Lumo Code's sessions, to show them", () => {
    const back = fromLines("u1", "/p", [
      { kind: "session", body: { cwd: "/elsewhere", session_id: "u1" } },
      { kind: "user", body: { text: "hoi" } },
      { kind: "assistant", body: { text: "", tool_calls: [{ id: "x", name: "fs_search", arguments: { q: "a" } }] } },
      { kind: "tool_result", body: { name: "fs_search", content: "1 match" } },
      { kind: "meter", body: { text: "Context" } },
      { kind: "compaction", body: {} },
      { kind: "assistant", body: { text: "Klaar." } },
    ]);
    expect(back.own).toBe(false);
    expect(back.messages).toEqual([
      { role: "user", content: "hoi" },
      { role: "assistant", tool_calls: [{ id: "x", name: "fs_search", arguments: '{"q":"a"}' }] },
      { role: "tool", tool_call_id: "x", content: "1 match" },
      { role: "assistant", content: "Klaar." },
    ]);
  });
});

describe("choosing the engine", () => {
  it("uses Lumo Code when it's there, unless the own engine is chosen", () => {
    expect([useDirect("auto", true), useDirect("auto", false)]).toEqual([false, true]);
    expect([useDirect("mindbench", true), useDirect("mindbench", false)]).toEqual([true, true]);
    // Lumo Code chosen but missing: the app says it's missing instead of switching.
    expect([useDirect("lumo", true), useDirect("lumo", false)]).toEqual([false, false]);
  });
  it("takes a name given, and an empty one goes back to the first question", () => {
    const base = [
      { kind: "session", body: { cwd: "/p", session_id: "n1", engine: "mindbench" } },
      { kind: "user", body: { text: "Fix the tests" } },
    ];
    expect(fromLines("n1", "/p", [...base, { kind: "name", body: { name: "Tests" } }]).title).toBe("Tests");
    expect(fromLines("n1", "/p", [...base, { kind: "name", body: { name: "Tests" } }, { kind: "name", body: { name: "-" } }]).title).toBe("Fix the tests");
  });
});
