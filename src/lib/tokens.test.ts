// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.

import { describe, expect, it, vi } from "vitest";
import type { ApiMessage } from "./direct";
import {
  fit,
  fold,
  SOFT_KEEP,
  SOFT_ROOM,
  tokensOf,
  totalTokens,
} from "./context";
import { systemPrompt, toolsFor } from "./engine";
import directTs from "./direct.ts?raw";
import contextTs from "./context.ts?raw";
import engineRs from "../../src-tauri/src/engine.rs?raw";

const FILES: Record<string, string> = { "src/lib/direct.ts": directTs, "src/lib/context.ts": contextTs, "src-tauri/src/engine.rs": engineRs };

vi.mock("./i18n", () => ({ t: (k: string) => k }));
vi.mock("./bridge", () => ({ call: vi.fn(), inTauri: false }));

/** A file as read_file gives it (line numbers, then the line); `padded` as it was
 *  before 0.9.3 (`     1\t`). */
let padded = false;
const read = (path: string, from: number, count: number) =>
  FILES[path]
    .split("\n")
    .slice(from - 1, from - 1 + count)
    .map((l, i) => `${padded ? String(from + i).padStart(6) : from + i}\t${l}`)
    .join("\n");

/** A coding conversation as the own engine has it: `rounds` times three questions,
 *  with searches, reads (one file twice), edits, a file written and test runs. */
function conversation(rounds = 1): { messages: ApiMessage[]; asks: number[] } {
  const messages: ApiMessage[] = [];
  const asks: number[] = [];
  let n = 0;
  const step = (calls: [string, Record<string, unknown>, string][]) => {
    asks.push(messages.length);
    const ids = calls.map(() => `call_${n++}`);
    messages.push({
      role: "assistant",
      tool_calls: calls.map(([name, args], i) => ({
        id: ids[i],
        name,
        arguments: JSON.stringify(args),
      })),
    });
    calls.forEach(([, , out], i) =>
      messages.push({ role: "tool", tool_call_id: ids[i], content: out }),
    );
  };
  const answer = (text: string) => {
    asks.push(messages.length);
    messages.push({ role: "assistant", content: text });
  };
  const search = Array.from(
    { length: 40 },
    (_, i) =>
      `src/lib/direct.ts:${100 + i * 7}:     const fitted = await this.fitted(c); // line ${i}`,
  ).join("\n");
  const tests = `> vitest run\n${" ✓ src/lib/context.test.ts (12 tests) 9ms\n".repeat(40)} Test Files  20 passed (20)\n      Tests  120 passed (120)`;
  for (let r = 0; r < rounds; r++) {
    messages.push({
      role: "user",
      content: "Why does a long conversation get slow? Fix it.",
    });
    step([["search", { query: "fitted" }, search]]);
    step([
      [
        "read_file",
        { path: "src/lib/direct.ts", offset: 600, limit: 300 },
        read("src/lib/direct.ts", 600, 300),
      ],
      [
        "read_file",
        { path: "src/lib/context.ts" },
        read("src/lib/context.ts", 1, 400),
      ],
    ]);
    step([
      [
        "edit_file",
        { path: "src/lib/context.ts", old_text: "x", new_text: "y" },
        "Changed src/lib/context.ts",
      ],
    ]);
    step([["run_command", { command: "npx vitest run" }, tests]]);
    step([
      [
        "read_file",
        { path: "src/lib/context.ts" },
        read("src/lib/context.ts", 1, 400),
      ],
    ]);
    answer("Old tool output is now cut. Changed `context.ts`; the tests pass.");
    messages.push({ role: "user", content: "Do the same in the Rust engine." });
    step([
      [
        "read_file",
        { path: "src-tauri/src/engine.rs", offset: 1, limit: 500 },
        read("src-tauri/src/engine.rs", 1, 500),
      ],
    ]);
    step([["search", { query: "MAX_OUT" }, search.slice(0, 1200)]]);
    step([
      [
        "edit_file",
        { path: "src-tauri/src/engine.rs", old_text: "x", new_text: "y" },
        "Changed src-tauri/src/engine.rs",
      ],
    ]);
    step([["run_command", { command: "cargo test" }, tests]]);
    answer("Done: `engine.rs` cuts long output too.");
    messages.push({ role: "user", content: "And document it." });
    step([
      [
        "read_file",
        { path: "src/lib/direct.ts", offset: 1, limit: 300 },
        read("src/lib/direct.ts", 1, 300),
      ],
    ]);
    step([
      [
        "edit_file",
        { path: "README.md", old_text: "x", new_text: "y" },
        "Changed README.md",
      ],
    ]);
    step([
      [
        "write_file",
        { path: "docs/context.md", content: read("src/lib/context.ts", 1, 60) },
        "Wrote docs/context.md",
      ],
    ]);
    answer("Documented in the README and docs/context.md.");
  }
  return { messages, asks };
}

describe("tokens a conversation costs", () => {
  it("cuts what the AI no longer needs, also on an AI with a large window", () => {
    // The instructions and tools of before 0.9.3, measured then.
    const fixedBefore = 1_309;
    const fixed =
      tokensOf(systemPrompt("/home/me/project", "ask")) +
      tokensOf(JSON.stringify(toolsFor("ask")));
    expect(fixed).toBeLessThan(fixedBefore * 0.85);
    const room = 750_000 - fixed; // Gemini
    for (const rounds of [1, 2]) {
      padded = true;
      const old = conversation(rounds);
      padded = false;
      const now = conversation(rounds);
      let before = 0;
      let after = 0;
      for (const at of old.asks)
        before +=
          fixedBefore +
          totalTokens(fit(old.messages.slice(0, at), room).messages);
      for (const at of now.asks)
        after +=
          fixed +
          totalTokens(
            fit(
              fold(now.messages.slice(0, at)),
              Math.min(room, SOFT_ROOM),
              SOFT_KEEP,
            ).messages,
          );
      console.log(
        `${rounds * 3} questions, ${now.asks.length} requests: ${before} tokens before, ${after} now (${Math.round((1 - after / before) * 100)}% less)`,
      );
      expect(after).toBeLessThan(before * (rounds === 1 ? 0.8 : 0.6));
    }
  });

  it("keeps only the newest result of a reading call made twice, and cuts questions before the last", () => {
    const { messages } = conversation();
    const out = fold(messages);
    const tool = (id: string) =>
      out.find((m) => m.role === "tool" && m.tool_call_id === id)!.content!;
    // context.ts read twice in the first question: the first copy goes.
    expect(tool("call_2")).toMatch(/^\[the same call was made again later/);
    expect(tool("call_5")).toContain("1\t// Mindbench");
    // The first question is two before the last: its search is cut; the last question's read stays whole.
    expect(tool("call_0").length).toBeLessThan(1_000);
    expect(tool("call_6").length).toBeGreaterThan(10_000);
    // A chat without tools is left as it is.
    const chat: ApiMessage[] = [
      { role: "user", content: "hi" },
      { role: "assistant", content: "hello" },
    ];
    expect(fold(chat)).toEqual(chat);
  });
});
