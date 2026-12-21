// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.

import { describe, expect, it, vi } from "vitest";

vi.mock("./i18n", () => ({ t: (k: string) => k }));
vi.mock("./bridge", () => ({ call: vi.fn(), on: vi.fn() }));
vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {} });

const { fromLines, knownUrl, newLines, smallerImages, withinBudget } = await import("./direct");
const { pickSkill, skillsPrompt, triggers } = await import("./builtins");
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

describe("what fits a request", () => {
  const spec = (name: string, words = 20) => ({ type: "function" as const, function: { name, description: "word ".repeat(words), parameters: {} } });

  it("leaves out MCP tools that take more than half of a small AI's room", () => {
    const base = [spec("fs_read"), spec("skill")];
    const ha = Array.from({ length: 85 }, (_, i) => spec(`mcp__ha__tool${i}`, 40));
    // Groq's free gpt-oss-120b: about 4,800 tokens a request.
    expect(withinBudget(base, ha, 4_800)).toEqual({ tools: base, dropped: 85 });
    // Gemini: room enough.
    expect(withinBudget(base, ha, 700_000).tools.length).toBe(87);
    expect(withinBudget(base, [], 100)).toEqual({ tools: base, dropped: 0 });
  });

  it("keeps the skills list short, names only past the limit", () => {
    const skills = Array.from({ length: 80 }, (_, i) => ({ name: `skill-${i}`, description: "Does a thing. ".repeat(30), path: "", scope: "global" }));
    const text = skillsPrompt(skills, 1_920);
    expect(text.length).toBeLessThanOrEqual(1_920);
    expect(text).toContain("- skill-0: ");
    expect(text).toContain("More skills (by name):");
    expect(text).toMatch(/\(and \d+ more\)$/);
    expect(skillsPrompt(skills.slice(0, 2))).not.toContain("more");
  });

  it("picks a skill the question clearly asks for, not one an everyday word names", () => {
    const sk = (name: string, description: string, scope = "global") => ({ name, description, path: "", scope });
    const skills = [
      sk("caveman", 'Short answers. Use when user says "caveman mode", "less tokens" or "be brief".'),
      sk("pdf", "Anything with PDF files."),
      sk("deep-research", "Research across many sources."),
      sk("docs", "Editable docs people share."),
      sk("morning", "The morning brief."),
      sk("review", "A review template.", "prompt"),
    ];
    const pick = (q: string) => pickSkill(q, skills)?.name ?? null;
    expect(pick("Kun je dit in caveman mode zeggen?")).toBe("caveman");
    expect(pick("less tokens please")).toBe("caveman");
    expect(pick("lees deze PDF en vat samen")).toBe("pdf");
    expect(pick("doe een deep research naar lokale AI")).toBe("deep-research");
    expect(pick("gebruik de docs skill")).toBe("docs");
    // Everyday words, a prompt template, the / menu, a word inside another: no.
    expect(pick("update de docs van het project")).toBeNull();
    expect(pick("goede morning")).toBeNull();
    expect(pick("review this")).toBeNull();
    expect(pick("/pdf maak er een")).toBeNull();
    expect(pick("pdfjs werkt niet")).toBeNull();
    expect(triggers('Say "caveman mode" or "/caveman" or “be brief”.')).toEqual(["caveman mode", "be brief"]);
  });
});

describe("addresses the AI may open without asking", () => {
  const talk = [
    { role: "user" as const, content: "Lees https://example.org/docs/ eens" },
    { role: "tool" as const, tool_call_id: "1", content: "1. Rust\nhttps://www.rust-lang.org/learn\nA language" },
  ];
  it("knows the ones the user gave or a tool showed, not made-up ones", () => {
    expect(knownUrl(talk, "https://example.org/docs/")).toBe(true);
    expect(knownUrl(talk, "https://example.org/docs")).toBe(true);
    expect(knownUrl(talk, "https://www.rust-lang.org/learn")).toBe(true);
    expect(knownUrl(talk, "https://evil.example/?d=SECRET_KEY=abc")).toBe(false);
    expect(knownUrl(talk, "")).toBe(false);
  });
});

describe("photos after their turn", () => {
  it("are made small once, the new question's stay as they are", async () => {
    const talk = [
      { role: "user" as const, content: "Wat is dit?", images: ["data:image/jpeg;base64,FULL"] },
      { role: "assistant" as const, content: "Een kat." },
    ];
    const make = vi.fn(async (src: string) => src.replace("FULL", "SMALL"));
    await smallerImages(talk, make);
    await smallerImages(talk, make);
    expect(talk[0]).toMatchObject({ images: ["data:image/jpeg;base64,SMALL"], small: true });
    expect(make).toHaveBeenCalledTimes(1);
    // One that can't be made small stays as it was.
    const odd = [{ role: "user" as const, content: "?", images: ["data:image/heic;base64,X"] }];
    await smallerImages(odd, async () => Promise.reject(new Error("no")));
    expect(odd[0].images).toEqual(["data:image/heic;base64,X"]);
  });
});
