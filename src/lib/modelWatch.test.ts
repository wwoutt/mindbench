// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.

import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("./bridge", () => ({ call: vi.fn() }));
import { switchReason } from "./fallback";
import { daysLeft, forgetGone, isGone, modelWatch, noteGone, replacementFor } from "./modelWatch";

const now = new Date("2026-12-17T12:00:00Z");

beforeEach(() => {
  modelWatch.gone = {};
  modelWatch.endings = {};
});

describe("a model that is gone", () => {
  it("is told apart from limits and keys, in each provider's words", () => {
    for (const msg of [
      "HTTP 404: No endpoints found for nvidia/nemotron-3-super:free.",
      "HTTP 404: The model `llama-3.1-70b-versatile` has been decommissioned and is no longer supported.",
      "HTTP 404: The model `qwen-x` does not exist or you do not have access to it. (model_not_found)",
      "HTTP 404: models/gemini-1.5-flash is not found for API version v1main, or is not supported for generateContent.",
      "HTTP 400: z-ai/glm-4 is not a valid model ID",
      'model "llama3" not found, try pulling it first',
    ])
      expect(switchReason(msg), msg).toBe("gone");
    expect(switchReason("HTTP 404: Not Found")).toBeNull();
    expect(switchReason("model-no-tools: HTTP 404: No endpoints found that support tool use.")).toBe("setup");
    expect(switchReason("HTTP 404: No endpoints found that support image input")).toBeNull();
    expect(switchReason("model-no-images: HTTP 404: No endpoints found that support image input")).toBeNull();
    expect(switchReason("HTTP 429: Rate limit reached for model `x`")).toBe("limit");
    expect(switchReason("file not found: src/a.rs")).toBeNull();
  });

  it("is remembered and skipped until tried again", () => {
    const e = { provider: "openrouter", model: "a/b:free" };
    noteGone(e, "HTTP 429: rate limit");
    expect(isGone(e, now)).toBe(false);
    noteGone(e, "HTTP 404: No endpoints found for a/b:free.");
    expect(isGone(e, now)).toBe(true);
    forgetGone(e);
    expect(isGone(e, now)).toBe(false);
  });

  it("counts as gone once OpenRouter's end date has come", () => {
    modelWatch.endings = { "a/b:free": "2026-12-08", "a/c:free": "2026-12-22", "google/gemini-3.6-flash": "2027-01-28" };
    expect(isGone({ provider: "openrouter", model: "a/b:free" }, now)).toBe(true);
    expect(daysLeft({ provider: "openrouter", model: "a/c:free" }, now)).toBe(5);
    expect(isGone({ provider: "openrouter", model: "a/c:free" }, now)).toBe(false);
    // Google's own models: the date OpenRouter gives for the same name.
    expect(daysLeft({ provider: "gemini", model: "models/gemini-3.6-flash" }, now)).toBe(42);
    expect(daysLeft({ provider: "groq", model: "a/c:free" }, now)).toBeNull();
  });
});

describe("a replacement", () => {
  const list = [
    "openai/gpt-4o",
    "z-ai/glm-5.2:free",
    "z-ai/glm-5.3:free",
    "~z-ai/glm-latest:free",
    "z-ai/glm-5.3",
    "nvidia/nemotron-3.5-super-vl:free",
    "nvidia/nemotron-3.5-lightning:free",
    "google/gemma-4-31b-it:free",
  ];

  it("is of the same family and cost, the name that follows the newest first", () => {
    expect(replacementFor({ provider: "openrouter", model: "z-ai/glm-5.2:free" }, list, now)).toBe("~z-ai/glm-latest:free");
    expect(replacementFor({ provider: "openrouter", model: "nvidia/nemotron-3-super:free" }, list, now)).toBe("nvidia/nemotron-3.5-super-vl:free");
    expect(replacementFor({ provider: "openrouter", model: "google/gemma-3-27b-it:free" }, list, now)).toBe("google/gemma-4-31b-it:free");
    // A paid one for a paid one.
    expect(replacementFor({ provider: "openrouter", model: "z-ai/glm-5.1" }, list, now)).toBe("z-ai/glm-5.3");
  });

  it("isn't one that is gone or going soon itself, nor anything unlike it", () => {
    modelWatch.endings = { "~z-ai/glm-latest:free": "2026-12-20" };
    noteGone({ provider: "openrouter", model: "z-ai/glm-5.3:free" }, "HTTP 404: No endpoints found for z-ai/glm-5.3:free.");
    expect(replacementFor({ provider: "openrouter", model: "z-ai/glm-5.2:free" }, list, now)).toBeNull();
    expect(replacementFor({ provider: "openrouter", model: "mistral/small:free" }, list, now)).toBeNull();
  });

  it("works for Gemini's and Groq's names", () => {
    expect(replacementFor({ provider: "gemini", model: "gemini-3.5-flash" }, ["gemini-4-hydrogen", "gemini-3.7-flash", "gemini-3.7-pro"], now)).toBe("gemini-3.7-flash");
    expect(replacementFor({ provider: "groq", model: "qwen/qwen3.6-27b" }, ["openai/gpt-oss-120b", "qwen/qwen3.8-27b"], now)).toBe("qwen/qwen3.8-27b");
  });
});

describe("fetching end dates", () => {
  it("only when an OpenRouter or Gemini AI is in use", async () => {
    const { call } = await import("./bridge");
    const { refreshEndings } = await import("./modelWatch");
    vi.mocked(call).mockClear();
    vi.mocked(call).mockResolvedValue({ "a/b:free": "2027-01-01" } as never);
    await refreshEndings([{ provider: "lumo" }, { provider: "ollama" }], true);
    expect(call).not.toHaveBeenCalled();
    await refreshEndings([{ provider: "lumo" }, { provider: "gemini" }], true);
    expect(call).toHaveBeenCalledWith("model_endings");
  });
});

describe("how often end dates are fetched", () => {
  it("at most once a week", async () => {
    const { call } = await import("./bridge");
    const { refreshEndings } = await import("./modelWatch");
    vi.mocked(call).mockClear();
    vi.mocked(call).mockResolvedValue({} as never);
    const uses = [{ provider: "openrouter" }];
    modelWatch.endingsAt = Date.now() - 6 * 86_400_000;
    await refreshEndings(uses);
    expect(call).not.toHaveBeenCalled();
    modelWatch.endingsAt = Date.now() - 8 * 86_400_000;
    await refreshEndings(uses);
    expect(call).toHaveBeenCalledWith("model_endings");
  });
});
