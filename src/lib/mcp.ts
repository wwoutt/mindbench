// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// MCP servers for the own engine (src-tauri/src/mcp.rs): their tools as the AI gets
// them, and what the chat shows of a call. The loop that runs them is in direct.ts.

import { call } from "./bridge";
import type { ToolSpec } from "./direct";
import { t } from "./i18n";

export interface McpServer {
  name: string;
  kind: "command" | "url" | "other";
  target: string;
  disabled: boolean;
  /** Secrets it needs that aren't stored in Mindbench yet. */
  missing: string[];
  /** All its secrets, to put in a new one. */
  secrets: string[];
}

export interface McpTool {
  /** Its name for the AI: mcp__server__tool. */
  fn: string;
  server: string;
  name: string;
  title: string;
  description: string;
  schema: Record<string, unknown>;
  /** The server says it changes nothing: runs without asking. */
  readOnly: boolean;
  app: boolean;
}

export interface McpProblem {
  server: string;
  error: string;
}

/** A tool's page (MCP Apps), served by mcp.rs under this id. */
export interface McpApp {
  id: string;
  server: string;
  tool: string;
  input: unknown;
  result: unknown;
  border?: boolean | null;
}

export interface McpCallOut {
  text: string;
  isError: boolean;
  app?: McpApp | null;
}

export const isMcp = (name: string) => name.startsWith("mcp__");

const known = new Map<string, McpTool>();
export const mcpTool = (fn: string) => known.get(fn);

let last: { at: number; tools: McpTool[]; errors: McpProblem[] } | null = null;

/** The tools of the servers that are on. Asked again after 30 seconds, or at once
 *  after `forgetMcpTools` (the list changed). */
export async function mcpTools(): Promise<{ tools: McpTool[]; errors: McpProblem[] }> {
  if (last && Date.now() - last.at < 30_000) return last;
  const r = await call<{ tools: McpTool[]; errors: McpProblem[] }>("mcp_tools").catch((e) => ({ tools: [], errors: [{ server: "MCP", error: String(e) }] }));
  for (const tool of r.tools) known.set(tool.fn, tool);
  last = { at: Date.now(), ...r };
  return last;
}

export const forgetMcpTools = () => void (last = null);

export const mcpSpecs = (tools: McpTool[]): ToolSpec[] =>
  tools.map((x) => ({ type: "function", function: { name: x.fn, description: x.description, parameters: x.schema } }));

/** A call's card in the chat: "server: tool". */
export function describeMcp(name: string): { title: string; kind: string } {
  const x = known.get(name);
  if (x) return { title: `${x.server}: ${x.title}`, kind: x.readOnly ? "read" : "other" };
  return { title: name.replace(/^mcp__/, "").replace("__", ": "), kind: "other" };
}

/** mcp.rs's error codes in words. */
export function mcpError(e: unknown): string {
  const s = String((e as Error)?.message ?? e);
  const secret = /^needs-secret:(.+)$/.exec(s);
  if (secret) return t("mcpNeedsSecret", { key: secret[1] });
  if (s.startsWith("mcp-refused")) return `${t("mcpRefused")} (${s.replace(/^mcp-refused: /, "")})`;
  const codes: Record<string, Parameters<typeof t>[0]> = {
    "mcp-bad-name": "mcpBadName",
    "mcp-name-taken": "mcpNameTaken",
    "mcp-bad-url": "mcpBadUrl",
    "mcp-no-target": "mcpNoTarget",
    "mcp-server-off": "mcpServerOff",
    "github-no-app": "githubNoApp",
    "github-denied": "githubDenied",
    "github-expired": "githubExpired",
  };
  if (s === "github-cancelled") return "";
  return codes[s] ? t(codes[s]) : s;
}

/** "Name: value" (headers) or "NAME=value" (environment) lines as pairs. */
export function parsePairs(text: string, sep: ":" | "="): [string, string][] {
  return text
    .split("\n")
    .map((l) => l.trim())
    .filter(Boolean)
    .map((l) => {
      const i = l.indexOf(sep);
      return (i > 0 ? [l.slice(0, i).trim(), l.slice(i + 1).trim()] : [l, ""]) as [string, string];
    });
}
