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
let asking: Promise<{ tools: McpTool[]; errors: McpProblem[] }> | null = null;

async function ask() {
  const r = await call<{ tools: McpTool[]; errors: McpProblem[] }>("mcp_tools").catch((e) => ({ tools: [], errors: [{ server: "MCP", error: String(e) }] }));
  for (const tool of r.tools) known.set(tool.fn, tool);
  last = { at: Date.now(), ...r };
  return last;
}

/** The tools of the servers that are on. After 30 seconds they're asked again in the
 *  background while the list from before is used, so a question doesn't wait for
 *  the servers; after `forgetMcpTools` (the list changed) it waits for the new list. */
export async function mcpTools(): Promise<{ tools: McpTool[]; errors: McpProblem[] }> {
  if (last && Date.now() - last.at < 30_000) return last;
  asking ??= ask().finally(() => (asking = null));
  return last ?? asking;
}

export const forgetMcpTools = () => void (last = null);

export const mcpSpecs = (tools: McpTool[]): ToolSpec[] =>
  tools.map((x) => ({ type: "function", function: { name: x.fn, description: x.description, parameters: x.schema } }));

/** The tool the AI loads MCP tools with when there are too many to send whole. */
export const LOAD_TOOLS = "load_tools";

/** MCP tools that together take more than this many tokens (or a quarter of what
 *  the AI takes at once) aren't sent with every request: the AI gets their names
 *  and loads the ones it needs. A Home Assistant server alone has about 85 tools,
 *  tens of thousands of tokens, which each step of each question would carry. */
export const WHOLE_MCP_TOKENS = 3_000;

export const LOAD_SPEC: ToolSpec = {
  type: "function",
  function: {
    name: LOAD_TOOLS,
    description:
      "Load MCP tools (listed by name in the instructions) before you call them; you can load several at once. With `query` instead: find tools whose name or description has these words.",
    parameters: {
      type: "object",
      properties: {
        names: { type: "array", items: { type: "string" }, description: "Names of the tools to load, as listed" },
        query: { type: "string", description: "Words to look for, when you don't know the name" },
      },
    },
  },
};

const specTokens = new WeakMap<McpTool[], number>();
/** Tokens of these tools' specs (about four characters each), worked out once per list. */
function tokensOfTools(tools: McpTool[]): number {
  let n = specTokens.get(tools);
  if (n === undefined) specTokens.set(tools, (n = Math.ceil(JSON.stringify(mcpSpecs(tools)).length / 4)));
  return n;
}

/** Which MCP tools a request carries: all of them when they're small enough (`whole`),
 *  else only the ones loaded (`loaded`: their names for the AI). */
export function mcpPlan(tools: McpTool[], loaded: Set<string>, size: number): { send: McpTool[]; whole: boolean } {
  if (!tools.length || tokensOfTools(tools) <= Math.min(WHOLE_MCP_TOKENS, size / 4)) return { send: tools, whole: true };
  return { send: tools.filter((x) => loaded.has(x.fn)), whole: false };
}

/** The instructions' list of MCP tools to load: their names per server, at most
 *  `maxChars` long. */
export function mcpCatalog(tools: McpTool[], loaded: Set<string>, maxChars = 6_000): string {
  const byServer = new Map<string, string[]>();
  for (const x of tools) if (!loaded.has(x.fn)) byServer.set(x.server, [...(byServer.get(x.server) ?? []), x.name]);
  if (!byServer.size) return "";
  let out = `MCP tools you can use: load them with ${LOAD_TOOLS} first (several at once), then call them.`;
  for (const [server, names] of byServer) {
    const line = `\n- ${server}: ${names.join(", ")}`;
    if (out.length + line.length > maxChars) {
      out += `\n- ${server}: ${names.length} tools (find them with ${LOAD_TOOLS} and a query)`;
      continue;
    }
    out += line;
  }
  return out;
}

/** What `load_tools` does: the tools to load by name (the AI's name for them, or
 *  the server's), or with a query a list of matches to pick from. */
export function loadTools(tools: McpTool[], args: Record<string, unknown>): { load: McpTool[]; text: string } {
  const names = Array.isArray(args.names) ? args.names.map(String).map((n) => n.trim()).filter(Boolean) : [];
  if (names.length) {
    const load = tools.filter((x) => names.includes(x.fn) || names.includes(x.name) || names.includes(`${x.server}: ${x.name}`));
    const missing = names.filter((n) => !load.some((x) => x.fn === n || x.name === n || `${x.server}: ${x.name}` === n));
    const text = [
      load.length ? `Loaded, call them now: ${load.map((x) => x.fn).join(", ")}` : "",
      missing.length ? `No such tools: ${missing.join(", ")}. Use ${LOAD_TOOLS} with a query to find them.` : "",
    ]
      .filter(Boolean)
      .join("\n");
    return { load, text };
  }
  const words = String(args.query ?? "").toLowerCase().split(/[^\p{L}\p{N}_]+/u).filter((w) => w.length > 1);
  if (!words.length) return { load: [], text: "error: give `names` or a `query`" };
  const hits = tools
    .map((x) => {
      const hay = `${x.name} ${x.title} ${x.description}`.toLowerCase();
      return { x, n: words.filter((w) => hay.includes(w)).length };
    })
    .filter((h) => h.n > 0)
    .sort((a, b) => b.n - a.n)
    .slice(0, 15);
  if (!hits.length) return { load: [], text: `No tools match "${args.query}".` };
  return {
    load: [],
    text: `Tools that match (load them with ${LOAD_TOOLS} and their names):\n${hits.map(({ x }) => `- ${x.fn}: ${x.description.replace(/\s+/g, " ").slice(0, 160)}`).join("\n")}`,
  };
}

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
    "mcp-bad-header": "mcpBadHeader",
    "mcp-no-target": "mcpNoTarget",
    "mcp-server-off": "mcpServerOff",
    "github-no-app": "githubNoApp",
    "github-denied": "githubDenied",
    "github-expired": "githubExpired",
  };
  if (s === "github-cancelled") return "";
  return codes[s] ? t(codes[s]) : s;
}

/** "Name: value" (headers) or "NAME=value" (environment) lines as pairs. A header
 *  line that is only a token (or "Bearer <token>") is the Authorization header: a
 *  token pasted on its own must not end up as a header's name, in the open. */
export function parsePairs(text: string, sep: ":" | "="): [string, string][] {
  return text
    .split("\n")
    .map((l) => l.trim())
    .filter(Boolean)
    .map((l) => {
      const i = l.indexOf(sep);
      if (i > 0) return [l.slice(0, i).trim(), l.slice(i + 1).trim()] as [string, string];
      if (sep === ":") return ["Authorization", /^bearer\s/i.test(l) ? l : `Bearer ${l}`] as [string, string];
      return [l, ""] as [string, string];
    });
}
