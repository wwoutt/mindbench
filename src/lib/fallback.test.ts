// Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later.
import { describe, expect, it } from "vitest";
import { aiLabel, retryNotice, switchOnRetry, switchReason } from "./fallback";

describe("backup AIs", () => {
  it("knows when an AI has run out", () => {
    expect(switchReason("HTTP 402: Insufficient credits. Add more using https://openrouter.ai/credits")).toBe("limit");
    expect(switchReason("Your credit balance is too low to access the Anthropic API.")).toBe("limit");
    expect(switchReason("You exceeded your current quota, please check your plan and billing details.")).toBe("limit");
    expect(switchReason("This account needs a plan that includes the Lumo API")).toBe("limit");
    expect(switchReason("HTTP 401: invalid x-api-key")).toBe("setup");
    expect(switchReason("anthropic needs ANTHROPIC_API_KEY")).toBe("setup");
    expect(switchReason("provider `groq` needs an API key: run `lumo setup`, set GROQ_API_KEY or pass --api-key")).toBe("setup");
    // A model that can't use tools (chat.rs tools_error): on to one that can.
    expect(switchReason("model-no-tools: HTTP 400: `llama-guard` does not support tool use")).toBe("setup");
    expect(switchReason("file not found: src/a.rs")).toBeNull();
    expect(switchReason("context window exceeded")).toBeNull();
  });

  it("reads Lumo Code's retry line", () => {
    const n = retryNotice("\n_rate limited: You exceeded your current quota, please check your plan and billing details.; trying again in 11s (1 of 10)_\n");
    expect(n).toEqual({ reason: "You exceeded your current quota, please check your plan and billing details.", waitSeconds: 11, attempt: 1 });
    expect(switchOnRetry(n!)).toBe(true);
    expect(switchOnRetry({ reason: "Too many requests", waitSeconds: 5 })).toBe(false);
    expect(switchOnRetry({ reason: "Too many requests", waitSeconds: 22 })).toBe(true);
    expect(retryNotice("all fine")).toBeNull();
  });

  it("labels AIs", () => {
    expect(aiLabel({ provider: "anthropic", model: "claude-sonnet-4-5" })).toBe("Claude (claude-sonnet-4-5)");
    expect(aiLabel({ provider: "", model: "" }, "Lumo Code")).toBe("Lumo Code");
  });
});
