// Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later.
import { describe, expect, it, vi } from "vitest";

// i18n.ts and the sync modules read the browser's storage when loaded.
vi.hoisted(() => {
  const m = new Map<string, string>();
  (globalThis as Record<string, unknown>).localStorage ??= {
    getItem: (k: string) => m.get(k) ?? null,
    setItem: (k: string, v: string) => void m.set(k, v),
    removeItem: (k: string) => void m.delete(k),
  };
});
vi.mock("./sync", () => ({ sync: {} }));
vi.mock("./remote", () => ({ explainRemote: () => null }));

import { lang } from "./i18n";
import { ago, statusLine } from "./syncStatus";

describe("sync status line", () => {
  lang.value = "nl";
  const at = new Date(2026, 11, 17, 10, 50, 0).getTime();

  it("says how long ago the last good round was", () => {
    expect(ago(at - 12_000, at)).toBe("12 s geleden");
    expect(ago(at, at)).toBe("1 s geleden");
    expect(ago(at - 4 * 60_000, at)).toBe("4 min geleden");
    expect(ago(at - 2 * 3600_000, at)).toMatch(/^om 08:50/);
    expect(statusLine(at - 12_000, "", 0, false, at)).toEqual({ ok: true, text: "Gesynct, 12 s geleden" });
  });

  it("says since when the server is gone, once it lasts", () => {
    expect(statusLine(at - 600_000, "x", at - 10_000, true, at)).toEqual({ ok: false, text: "Server niet bereikbaar" });
    expect(statusLine(at - 600_000, "x", at - 8 * 60_000, true, at)?.text).toMatch(/^Server niet bereikbaar sinds 10:42/);
    expect(statusLine(null, "Wachtwoord klopt niet.", at - 8 * 60_000, false, at)?.text).toMatch(/^Wachtwoord klopt niet\. \(sinds 10:42/);
  });

  it("shows nothing before the first round", () => {
    expect(statusLine(null, "", 0, false, at)).toBeNull();
  });
});
