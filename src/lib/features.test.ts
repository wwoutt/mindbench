// Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later.
import { describe, expect, it } from "vitest";
import { relativePath, sessionChanges } from "./changes";
import { exportFileName, toMarkdown } from "./exportMd";
import { keyLabel, matches } from "./shortcuts";
import { emptyTranscript, upsertTool, addUserMessage, type Item } from "./transcript";

const edit = (key: number, path: string, oldText: string | null, newText: string, status = "completed"): Item =>
  ({
    type: "tool",
    key,
    tool: { id: "t" + key, title: path, status, content: [{ type: "diff", path, oldText, newText }], locations: [] },
  }) as Item;

describe("session changes", () => {
  it("keeps the first original and the last version per file", () => {
    const items: Item[] = [
      { type: "user", key: 0, text: "go" },
      edit(1, "/p/a.rs", "one\n", "two\n"),
      edit(2, "/p/a.rs", "two\n", "three\nfour\n"),
      edit(3, "/p/new.rs", null, "x\n"),
      edit(4, "/p/denied.rs", "a", "b", "failed"),
    ];
    const ch = sessionChanges(items);
    expect(ch.map((c) => c.path)).toEqual(["/p/a.rs", "/p/new.rs"]);
    expect(ch[0]).toMatchObject({ original: "one\n", latest: "three\nfour\n", edits: 2, added: 2, removed: 1 });
    expect(ch[1]).toMatchObject({ original: null, added: 1, removed: 0 });
  });

  it("shows paths relative to the project", () => {
    expect(relativePath("/p/src/a.rs", "/p")).toBe("src/a.rs");
    expect(relativePath("/elsewhere/a.rs", "/p")).toBe("/elsewhere/a.rs");
    expect(relativePath("C:\\p\\a.rs", "C:\\p")).toBe("a.rs");
  });
});

describe("markdown export", () => {
  const labels = { you: "You", lumo: "Lumo", thought: "Thought", tool: "Tool", folder: "Folder", exported: "Exported" };
  it("writes messages, tools and diffs", () => {
    const md = toMarkdown(
      "Fix it",
      "/p",
      [{ type: "user", key: 0, text: "Fix `x`", attachments: [{ name: "log.txt" }] }, { type: "agent", key: 1, text: "Done." }, edit(2, "/p/a.rs", "a\n", "b\n")],
      labels,
      new Date("2026-12-13T10:20:00Z"),
    );
    expect(md).toContain("# Fix it");
    expect(md).toContain("Folder: `/p`");
    expect(md).toContain("Exported: 2026-12-13 10:20");
    expect(md).toContain("## You\n\nFix `x`\n\n- 📎 log.txt");
    expect(md).toContain("## Lumo\n\nDone.");
    expect(md).toContain("```diff\n-a\n+b\n```");
  });

  it("makes a safe file name", () => {
    expect(exportFileName("Make the greeting friendlier!")).toBe("make-the-greeting-friendlier.md");
    expect(exportFileName("???")).toBe("conversation.md");
  });
});

describe("shortcuts", () => {
  const ev = (key: string, o: Partial<{ ctrlKey: boolean; metaKey: boolean; shiftKey: boolean; altKey: boolean }> = {}) => ({
    key,
    ctrlKey: false,
    metaKey: false,
    shiftKey: false,
    altKey: false,
    ...o,
  });
  it("matches Ctrl, or ⌘ on a Mac", () => {
    expect(matches(ev("k", { ctrlKey: true }), "Mod+K", false)).toBe(true);
    expect(matches(ev("k", { metaKey: true }), "Mod+K", true)).toBe(true);
    expect(matches(ev("k", { ctrlKey: true }), "Mod+K", true)).toBe(false);
    expect(matches(ev("F", { ctrlKey: true, shiftKey: true }), "Mod+Shift+F", false)).toBe(true);
    expect(matches(ev("f", { ctrlKey: true }), "Mod+Shift+F", false)).toBe(false);
  });
  it("labels keys per system", () => {
    expect(keyLabel("Mod+Shift+F", false)).toBe("Ctrl+Shift+F");
    expect(keyLabel("Mod+Shift+F", true)).toBe("⌘⇧F");
  });
});

describe("tool calls", () => {
  it("keeps cards apart when a later turn reuses an id", () => {
    const s = emptyTranscript();
    addUserMessage(s, "one");
    upsertTool(s, { id: "mock_0", title: "first" });
    upsertTool(s, { id: "mock_0", status: "completed" });
    addUserMessage(s, "two");
    upsertTool(s, { id: "mock_0", title: "second" });
    const tools = s.items.filter((i) => i.type === "tool");
    expect(tools.map((i) => (i.type === "tool" ? [i.tool.title, i.tool.status] : []))).toEqual([
      ["first", "completed"],
      ["second", undefined],
    ]);
  });
});
