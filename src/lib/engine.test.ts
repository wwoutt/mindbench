// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.

import { describe, expect, it, vi } from "vitest";

// engine.ts names tools in the user's language; the texts don't matter here.
vi.mock("./i18n", () => ({ t: (k: string) => k }));

const { instructions, systemPrompt } = await import("./engine");

const files = [
  { path: "../AGENTS.md", text: "Repository: use tabs." },
  { path: "AGENTS.md", text: "Web app: run npm test." },
];
const project = { files, rules: "RULES: ask before git push." };

describe("the system prompt", () => {
  it("adds the project's instructions, the repository's first", () => {
    const text = instructions(files, 8_000);
    expect(text.indexOf("--- ../AGENTS.md ---")).toBeLessThan(text.indexOf("--- AGENTS.md ---"));
    expect(text).toContain("Web app: run npm test.");
  });

  it("keeps the closest instructions when there's little room", () => {
    const long = [{ path: "../AGENTS.md", text: "r".repeat(5_000) }, { path: "AGENTS.md", text: "w".repeat(600) }];
    const text = instructions(long, 1_000);
    expect(text).toContain("w".repeat(600));
    expect(text).toContain("[… cut to fit]");
    expect(text.length).toBeLessThan(1_300);
    expect(instructions(files, 100)).toBe("");
    expect(instructions([], 8_000)).toBe("");
  });

  it("gives the guard's rules only when the guard is on, and no tools talk in plan mode", () => {
    expect(systemPrompt("/p", "ask", project, true)).toContain("RULES: ask before git push.");
    expect(systemPrompt("/p", "ask", project, false)).not.toContain("RULES");
    expect(systemPrompt("/p", "ask", null, true)).not.toContain("RULES");
    const plan = systemPrompt("/p", "plan", project, true);
    expect(plan).toContain("plan mode");
    expect(plan).not.toContain("edit_file");
    expect(plan).toContain("Web app: run npm test.");
  });
});
