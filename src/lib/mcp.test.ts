// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.

import { describe, expect, it, vi } from "vitest";
import { loadTools, mcpCatalog, mcpPlan, mcpSpecs, parsePairs, type McpTool } from "./mcp";

vi.mock("./i18n", () => ({ t: (k: string) => k }));
vi.mock("./bridge", () => ({ call: vi.fn() }));

describe("header lines", () => {
  it("takes a token on its own as the Authorization header", () => {
    expect(parsePairs("eyJhbGciOi.abc.def\nX-MCP-Readonly: true", ":")).toEqual([
      ["Authorization", "Bearer eyJhbGciOi.abc.def"],
      ["X-MCP-Readonly", "true"],
    ]);
    expect(parsePairs("Bearer abc", ":")).toEqual([["Authorization", "Bearer abc"]]);
    expect(parsePairs("Authorization: Bearer abc", ":")).toEqual([["Authorization", "Bearer abc"]]);
    expect(parsePairs("API_TOKEN=x\nODD", "=")).toEqual([["API_TOKEN", "x"], ["ODD", ""]]);
  });
});

describe("many MCP tools", () => {
  // Like Home Assistant's server: about 85 tools with long descriptions and schemas.
  const ha: McpTool[] = Array.from({ length: 85 }, (_, i) => ({
    fn: `mcp__ha__ha_tool_${i}`,
    server: "ha",
    name: `ha_tool_${i}`,
    title: `Tool ${i}`,
    description: `[ha] ${i === 7 ? "Turn a light on or off. " : ""}${"Explains in detail what this tool does and when to use it. ".repeat(6)}`,
    schema: { type: "object", properties: { entity_id: { type: "string", description: "The entity, e.g. light.kitchen" }, data: { type: "object" } } },
    readOnly: i % 2 === 0,
    app: false,
  }));
  const tokens = (x: unknown) => Math.ceil(JSON.stringify(x).length / 4);

  it("sends only the loaded ones, with their names in the instructions instead", () => {
    const whole = tokens(mcpSpecs(ha));
    const plan = mcpPlan(ha, new Set(), 1_000_000);
    expect(plan).toEqual({ send: [], whole: false });
    const catalog = mcpCatalog(ha, new Set());
    expect(catalog).toContain("- ha: ha_tool_0, ha_tool_1");
    // From about 9,000 tokens per request to about 300.
    expect(whole).toBeGreaterThan(8_000);
    expect(tokens(catalog)).toBeLessThan(whole / 20);
    const loaded = new Set(["mcp__ha__ha_tool_7"]);
    expect(mcpPlan(ha, loaded, 1_000_000).send.map((x) => x.fn)).toEqual(["mcp__ha__ha_tool_7"]);
    expect(mcpCatalog(ha, loaded)).not.toContain("ha_tool_7,");
    // A small server goes whole, as before.
    expect(mcpPlan(ha.slice(0, 3), new Set(), 1_000_000)).toEqual({ send: ha.slice(0, 3), whole: true });
  });

  it("loads by name or finds by words", () => {
    const r = loadTools(ha, { names: ["ha_tool_7", "mcp__ha__ha_tool_8", "nope"] });
    expect(r.load.map((x) => x.fn)).toEqual(["mcp__ha__ha_tool_7", "mcp__ha__ha_tool_8"]);
    expect(r.text).toContain("No such tools: nope");
    const q = loadTools(ha, { query: "light on" });
    expect(q.load).toEqual([]);
    expect(q.text.split("\n")[1]).toMatch(/^- mcp__ha__ha_tool_7: /);
    expect(loadTools(ha, {}).text).toMatch(/^error/);
  });
});
