// Mindbench tests. Copyright (C) 2026 wwoutt. GPL-3.0-or-later.
import { describe, expect, it, vi } from "vitest";

const store = new Map<string, string>();
vi.stubGlobal("localStorage", { getItem: (k: string) => store.get(k) ?? null, setItem: (k: string, v: string) => store.set(k, v) });
vi.mock("./bridge", () => ({ call: vi.fn() }));

const { facts, forget, memory, memoryPrompt, remember, syncMemory } = await import("./memory");
const { call } = await import("./bridge");

describe("memory", () => {
  it("remembers, skips doubles, forgets", () => {
    const a = remember("  Prefers   answers in Dutch ");
    expect(typeof a).not.toBe("string");
    expect(remember("prefers answers in dutch")).toBe("known");
    expect(remember("   ")).toBe("empty");
    const id = (a as { id: string }).id;
    expect(memoryPrompt(false)).toContain(`- [${id}] Prefers answers in Dutch`);
    expect(memoryPrompt(true)).toContain("remember tool");
    expect(forget(id)).toBe(true);
    expect(facts()).toEqual([]);
    expect(memory.facts[0]).toMatchObject({ id, text: "", deleted: true });
    expect(memoryPrompt(false)).toBe("");
    memory.on = false;
    remember("Lives in Utrecht");
    expect(memoryPrompt(true)).toBe("");
    memory.on = true;
  });

  it("keeps the memory short, newest first", () => {
    for (let i = 0; i < 40; i++) remember(`Fact number ${i} ${"x".repeat(80)}`);
    const text = memoryPrompt(false, 1_920);
    expect(text.length).toBeLessThanOrEqual(1_920 + 120);
    expect(text).toContain("Fact number 39");
    expect(text).not.toContain("Fact number 0 ");
    expect(text).toMatch(/older facts left out/);
    memory.facts = memory.facts.slice(0, 2);
  });

  it("syncs what changed and takes over the rest", async () => {
    memory.dirty = true;
    const merged = [{ id: "x1", text: "From the other device", ts: 1 }];
    vi.mocked(call).mockResolvedValueOnce({ facts: merged, ts: 42 } as never);
    await syncMemory("/sync", "laptop");
    const sent = vi.mocked(call).mock.calls[0][1] as { facts: unknown[]; known: number };
    expect(sent.facts.length).toBe(2);
    expect(memory).toMatchObject({ known: 42, dirty: false });
    expect(facts().map((f) => f.text)).toEqual(["From the other device"]);
    // The phone: reads only.
    remember("Typed on the phone");
    vi.mocked(call).mockResolvedValueOnce({ facts: null, ts: 42 } as never);
    await syncMemory("/sync", "phone", true);
    expect((vi.mocked(call).mock.calls[1][1] as { facts: unknown }).facts).toBeNull();
  });
});
