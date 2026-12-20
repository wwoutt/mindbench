import { beforeEach, describe, expect, it, vi } from "vitest";

const call = vi.fn();
vi.mock("./bridge", () => ({ call: (...a: unknown[]) => call(...a), on: vi.fn() }));
vi.mock("./settings", () => ({ settings: { localAi: true } }));
vi.mock("./tasks", () => ({
  classifyTask: (text: string) => (text.startsWith("heavy") ? "heavy" : text.startsWith("light") ? "light" : null),
}));

const { guessTask, SURE } = await import("./localAi");
const { settings } = await import("./settings");

describe("guessTask", () => {
  beforeEach(() => {
    call.mockReset();
    settings.localAi = true;
  });

  it("leaves what the word rules call heavy alone", async () => {
    expect(await guessTask("heavy: refactor it")).toBe("heavy");
    expect(call).not.toHaveBeenCalled();
  });

  it("follows the small AI when it is sure", async () => {
    call.mockResolvedValue(SURE + 0.1);
    expect(await guessTask("something")).toBe("light");
    call.mockResolvedValue(1 - SURE - 0.1);
    expect(await guessTask("light: says the rules")).toBe("heavy");
  });

  it("keeps the word rules when the small AI is unsure, fails or is off", async () => {
    call.mockResolvedValue(0.5);
    expect(await guessTask("light: x")).toBe("light");
    expect(await guessTask("other")).toBeNull();
    call.mockRejectedValue("local-ai-missing");
    expect(await guessTask("light: x")).toBe("light");
    settings.localAi = false;
    call.mockReset();
    expect(await guessTask("other")).toBeNull();
    expect(call).not.toHaveBeenCalled();
  });

  it("doesn't wait for a slow answer", async () => {
    vi.useFakeTimers();
    call.mockReturnValue(new Promise(() => {}));
    const kind = guessTask("light: x");
    await vi.advanceTimersByTimeAsync(900);
    expect(await kind).toBe("light");
    vi.useRealTimers();
  });
});
