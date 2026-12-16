// Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later.
import { describe, expect, it } from "vitest";
import { ACTIVE_MS, FAST_MS, HIDDEN_MS, roundEvery } from "./pace";

const now = 1_000_000_000;
const base = { now, lastActivity: now - 10 * 60_000, idleSec: 30, hidden: false, othersBusy: false };

describe("roundEvery", () => {
  it("looks often while you are at it, then as set when it's quiet", () => {
    expect(roundEvery({ ...base, lastActivity: now - 5_000 })).toBe(FAST_MS);
    expect(roundEvery({ ...base, lastActivity: now - ACTIVE_MS + 1 })).toBe(FAST_MS);
    expect(roundEvery({ ...base, lastActivity: now - ACTIVE_MS })).toBe(30_000);
    expect(roundEvery({ ...base, idleSec: 300 })).toBe(300_000);
  });

  it("stays fast while another device runs a turn", () => {
    expect(roundEvery({ ...base, othersBusy: true })).toBe(FAST_MS);
  });

  it("looks rarely in the background", () => {
    expect(roundEvery({ ...base, hidden: true, lastActivity: now })).toBe(HIDDEN_MS);
    expect(roundEvery({ ...base, hidden: true, othersBusy: true })).toBe(HIDDEN_MS);
    expect(roundEvery({ ...base, hidden: true, idleSec: 300 })).toBe(300_000);
  });

  it("takes a missing or odd setting as the default, and never goes below fast", () => {
    expect(roundEvery({ ...base, idleSec: 0 })).toBe(30_000);
    expect(roundEvery({ ...base, idleSec: undefined as unknown as number })).toBe(30_000);
    expect(roundEvery({ ...base, idleSec: 1, fastMs: 3_000 })).toBe(3_000);
  });
});
