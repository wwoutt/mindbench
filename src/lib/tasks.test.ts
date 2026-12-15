// Mindbench tests. Copyright (C) 2026 wwoutt. GPL-3.0-or-later.
import { describe, expect, it, vi } from "vitest";

vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {}, removeItem: () => {} });
const { classifyTask, fits, routing } = await import("./tasks");

describe("guessing the kind of work", () => {
  it("heavy: building, refactoring, fixing bugs, long messages", () => {
    expect(classifyTask("Bouw een login-pagina met e-mail en wachtwoord")).toBe("heavy");
    expect(classifyTask("Refactor the sync module into smaller files")).toBe("heavy");
    expect(classifyTask("Fix de bug waardoor de tests falen")).toBe("heavy");
    expect(classifyTask("Schrijf tests voor limits.ts")).toBe("heavy");
    expect(classifyTask("x ".repeat(400))).toBe("heavy");
    expect(classifyTask("kijk hiernaar", 3)).toBe("heavy");
  });

  it("light: questions, explanations, small edits", () => {
    expect(classifyTask("Wat doet deze functie?")).toBe("light");
    expect(classifyTask("Leg uit hoe de kluis werkt")).toBe("light");
    expect(classifyTask("How does the vault work?")).toBe("light");
    expect(classifyTask("Hernoem foo naar bar in main.rs")).toBe("light");
    expect(classifyTask("fix the typo in the README")).toBe("light");
  });

  it("not clear: no guess", () => {
    expect(classifyTask("ga verder")).toBeNull();
    expect(classifyTask("zet de knop links")).toBeNull();
  });

  it("a long question is not light", () => {
    expect(classifyTask("Wat " + "denk je hiervan ".repeat(20))).toBeNull();
  });
});

describe("which AIs fit", () => {
  it("unmarked AIs fit everything; marked ones their kind", () => {
    expect(fits({}, "light")).toBe(true);
    expect(fits({ use: "all" }, "heavy")).toBe(true);
    expect(fits({ use: "light" }, "heavy")).toBe(false);
    expect(fits({ use: "heavy" }, "heavy")).toBe(true);
    expect(fits({ use: "light" }, null)).toBe(true);
    expect(routing([{}, { use: "all" }])).toBe(false);
    expect(routing([{}, { use: "light" }])).toBe(true);
  });
});
