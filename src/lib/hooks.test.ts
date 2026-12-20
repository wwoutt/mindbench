import { describe, expect, it, vi } from "vitest";

vi.mock("./bridge", () => ({ call: vi.fn() }));

import { readHooks } from "./hooks";

const run = (code: number | null, out = "", err = "", plugin = "demo") => ({ plugin, code, out, err });

describe("readHooks", () => {
  it("blocks a prompt with exit code 2 or a block decision", () => {
    expect(readHooks("user_prompt", [run(2, "", "not on main\n")]).blocked).toBe("not on main");
    expect(readHooks("pre_tool", [run(0, '{"decision":"block","reason":"no rm"}')]).blocked).toBe("no rm");
    expect(readHooks("pre_tool", [run(2)]).blocked).toBe("blocked by the plugin demo");
  });

  it("takes context from plain text or additional_context, for prompts only", () => {
    const r = readHooks("user_prompt", [run(0, "The user likes pnpm.\n"), run(0, '{"additional_context":"Flaky: auth.spec.ts"}', "", "mem")]);
    expect(r).toMatchObject({ blocked: null, context: "The user likes pnpm.\n\nFlaky: auth.spec.ts", from: ["demo", "mem"] });
    expect(readHooks("pre_tool", [run(0, "ignored")]).context).toBe("");
  });

  it("sends post_tool's exit-2 output to the AI and reports other failures to you", () => {
    expect(readHooks("post_tool", [run(2, "lint failed")]).context).toBe("lint failed");
    expect(readHooks("session_end", [run(2, "saved 3 memories")]).notes).toEqual(["demo: saved 3 memories"]);
    expect(readHooks("pre_compact", [run(1, "", "boom")]).notes).toEqual(["demo: exit code 1 (boom)"]);
    expect(readHooks("session_start", [run(null)]).notes[0]).toContain("too long");
  });
});
