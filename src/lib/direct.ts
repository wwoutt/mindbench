// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Chat without Lumo Code. On a computer without Lumo Code, chats talk to the AI
// directly through the phone app's engine (src-tauri/src/chat.rs). This stands in
// for `lumo acp`: it answers the same requests (initialize, session/new, /load,
// /list, /prompt, /cancel) and sends the same session/update notifications, so the
// chat screen, switching AIs and the free limits work as with Lumo Code. Chats only
// talk; in a project (Code) it is Mindbench's own engine: the AI gets tools
// (engine.ts, run by src-tauri/src/engine.rs) and this loop runs them until the AI
// answers. Conversations are kept as Lumo Code keeps its sessions (sessions.rs),
// so the vault takes them to other devices and search finds them.

import { reactive, watch } from "vue";
import { call, inTauri, on } from "./bridge";
import { hookEvents, runHooks, type HookResult } from "./hooks";
import type { AiEntry } from "./fallback";
import type { UseRecord } from "./limits";
import { RpcError } from "./rpc";
import { settings } from "./settings";
import { blobOf, blobOfUrl, PHOTO_MAX, shrink, THUMB_MAX } from "./photos";
import { autoSkill, builtinSpecs, FORGET, isBuiltin, REMEMBER, runBuiltin, SKILL_TOOL, skillsPrompt, WEB_FETCH, WEB_SEARCH, withSkill, type SkillInfo } from "./builtins";
import { memory, memoryPrompt } from "./memory";
import { isMcp, LOAD_SPEC, LOAD_TOOLS, loadTools, mcpCatalog, mcpError, mcpPlan, mcpSpecs, mcpTool, mcpTools, type McpApp, type McpCallOut, type McpTool } from "./mcp";
import { CHANGES, CHAT_PROMPT, COMMAND_TOOL, type ProjectContext, describeTool, isMode, MAX_STEPS, MODES, modeOption, parseArgs, REFUSED_PLAN, REFUSED_USER, systemPrompt, toolsFor, type Mode } from "./engine";
import { t } from "./i18n";
import { randomId } from "./id";
import { guardCheck } from "./guard";
import { budget, fit, fold, SOFT_KEEP, SOFT_ROOM, squeeze, summaryRequest, tokensOf, totalTokens, turnStart } from "./context";
import { limitState } from "./limits";
import { aiChain } from "./settings";
import { aiLabel } from "./fallback";

import { DIRECT_PROVIDERS } from "./engineMode";
export { DIRECT_PROVIDERS, engine } from "./engineMode";

/** A tool the AI asks for (chat.rs ToolCall); `arguments` is JSON text as the AI
 *  wrote it, so it may be broken. */
export interface ToolCall {
  id: string;
  name: string;
  arguments: string;
}

/** A message for chat_send (chat.rs ChatMessage), tool calls and results included. */
export type ApiMessage =
  | { role: "system" | "user"; content: string; images?: string[]; extra?: string; small?: boolean }
  | { role: "assistant"; content?: string; tool_calls?: ToolCall[] }
  | { role: "tool"; tool_call_id: string; content: string; diff?: Diff };

/** A change to a file, as engine.rs reports it and ACP shows it: the whole file
 *  before (null: new) and after. Kept with the tool's result, not sent to the AI. */
export interface Diff {
  path: string;
  oldText: string | null;
  newText: string;
}

/** Diffs bigger than this aren't kept with the conversation (it goes to every
 *  device); the change still happened and shows in the chat until reloaded. */
const KEEP_DIFF = 200_000;

/** What chat_send returns (chat.rs ChatDone). */
export interface ChatDone {
  model: string;
  input: number;
  output: number;
  cancelled: boolean;
  /** Empty: the answer is done. */
  tool_calls: ToolCall[];
  /** "stop", "tool_calls", "length", … as the provider says it. */
  finish: string;
}

/** A tool offered to the AI, in the OpenAI form (JSON Schema parameters). */
export interface ToolSpec {
  type: "function";
  function: { name: string; description: string; parameters: Record<string, unknown> };
}

interface DirectChat {
  id: string;
  cwd: string;
  title: string | null;
  updated: string;
  /** Without the system prompt; tool calls and results included (Code). */
  messages: ApiMessage[];
  /** Code: the mode (engine.ts MODES); "ask" when not set. */
  mode?: Mode;
  /** Code in ask mode: the user chose "always in this conversation". */
  allowEdits?: boolean;
  /** MCP tools the AI loaded with load_tools (when there are too many to send
   *  whole); ones it called before count too (`loadedOf`). */
  loaded?: Set<string>;
  /** This turn brought in text from the web or an MCP server, which may hold
   *  instructions for the AI: then remembering and reading new addresses ask first. */
  tainted?: boolean;
  /** The turns before message `upto`, summed up (context.ts): requests send the
   *  summary instead of them. The chat still shows everything. */
  summary?: { text: string; upto: number };
  /** Written by the own engine; else Lumo Code's, only shown. */
  own: boolean;
  /** How many messages are in the file, the last mode line written, and the
   *  file's size after our last write (another size: the vault changed it). */
  saved: number;
  meta: string;
  summarySaved: number;
  size: number;
  /** Writes to the file, one after the other. */
  writing: Promise<unknown>;
}

const STORE = "mindbench.directChats";
const KEEP_MS = 25 * 3_600_000;

interface DirectState {
  records: UseRecord[];
  /** Commands the user allowed for good, per project folder (exactly these lines). */
  allowed: Record<string, string[]>;
}

function load(): DirectState {
  try {
    const v = JSON.parse(localStorage.getItem(STORE) ?? "{}");
    return { records: v.records ?? [], allowed: v.allowed ?? {} };
  } catch {
    return { records: [], allowed: {} };
  }
}

export const direct = reactive(load());

watch(
  () => [direct.records, direct.allowed],
  () => {
    const cutoff = Date.now() - KEEP_MS;
    if (direct.records.some((r) => r.ts < cutoff)) direct.records = direct.records.filter((r) => r.ts >= cutoff);
    localStorage.setItem(STORE, JSON.stringify({ records: direct.records, allowed: direct.allowed }));
  },
  { deep: true },
);

/** Conversations open in this window, by id. */
const open = new Map<string, DirectChat>();

/** A line of a session file (sessions.rs). */
type Line = { kind: string; ts?: number; body?: Record<string, any> };

/** The lines for what isn't in the file yet: messages, the mode, the summary. */
export function newLines(c: Pick<DirectChat, "id" | "cwd" | "messages" | "mode" | "allowEdits" | "summary" | "saved" | "meta" | "summarySaved">, ai: { provider: string; model: string }): { lines: Line[]; meta: string } {
  const lines: Line[] = [];
  if (c.saved === 0 && c.meta === "") lines.push({ kind: "session", body: { cwd: c.cwd, session_id: c.id, engine: "mindbench", provider: ai.provider, model: ai.model } });
  const names = new Map<string, string>();
  for (const m of c.messages) if (m.role === "assistant") for (const tc of m.tool_calls ?? []) names.set(tc.id, tc.name);
  for (const m of c.messages.slice(c.saved)) {
    if (m.role === "user") lines.push({ kind: "user", body: { text: m.content } });
    else if (m.role === "assistant")
      lines.push({ kind: "assistant", body: { text: m.content ?? "", ...(m.tool_calls?.length ? { tool_calls: m.tool_calls } : {}), served_by: ai.model, provider: ai.provider } });
    else if (m.role === "tool") {
      const name = names.get(m.tool_call_id) ?? "";
      const call = c.messages.find((x) => x.role === "assistant" && x.tool_calls?.some((tc) => tc.id === m.tool_call_id));
      const tc = call?.role === "assistant" ? call.tool_calls?.find((x) => x.id === m.tool_call_id) : undefined;
      const parsed = tc ? parseArgs(tc.arguments) : null;
      const title = describeTool(name, parsed && "args" in parsed ? parsed.args : {}).title;
      const summary = (m.content.split("\n").find((l) => l.trim()) ?? "").slice(0, 80);
      lines.push({ kind: "tool_result", body: { id: m.tool_call_id, name, title, summary, content: m.content, is_error: failed(m.content), ...(m.diff ? { diff: m.diff } : {}) } });
    }
  }
  const meta = JSON.stringify({ mode: c.mode ?? null, allowEdits: !!c.allowEdits });
  if (meta !== c.meta && (c.mode || c.meta)) lines.push({ kind: "mindbench", body: JSON.parse(meta) });
  if (c.summary && c.summary.upto !== c.summarySaved) lines.push({ kind: "compaction", body: { summary: c.summary.text, upto: c.summary.upto } });
  return { lines, meta };
}

/** A conversation from its file's lines; Lumo Code's too (tools shown, not run). */
export function fromLines(id: string, cwd: string, lines: Line[]): Omit<DirectChat, "size" | "writing"> {
  const c: Omit<DirectChat, "size" | "writing"> = { id, cwd, title: null, updated: new Date(0).toISOString(), messages: [], own: false, saved: 0, meta: "", summarySaved: 0 };
  let pending: string[] = [];
  // A name given (Lumo Code's `/rename`, or renaming in the list): "" or "-" goes
  // back to the first question.
  let named: string | null | undefined;
  for (const l of lines) {
    const b = l.body ?? {};
    if (l.kind === "name") {
      const n = typeof b.name === "string" ? b.name.trim() : "";
      named = n && n !== "-" ? n : null;
      continue;
    }
    if (l.ts) c.updated = new Date(l.ts).toISOString();
    if (l.kind === "session") c.own = b.engine === "mindbench";
    else if (l.kind === "user" && typeof b.text === "string") {
      c.messages.push({ role: "user", content: b.text });
      c.title ??= b.text.slice(0, 80) || null;
    } else if (l.kind === "assistant") {
      const calls: ToolCall[] = (Array.isArray(b.tool_calls) ? b.tool_calls : []).map((tc: any, i: number) => ({
        id: String(tc.id ?? `call_${c.messages.length}_${i}`),
        name: String(tc.name ?? ""),
        arguments: typeof tc.arguments === "string" ? tc.arguments : JSON.stringify(tc.arguments ?? tc.input ?? {}),
      }));
      pending = calls.map((tc) => tc.id);
      if (!b.text && !calls.length) continue;
      c.messages.push({ role: "assistant", ...(b.text ? { content: String(b.text) } : {}), ...(calls.length ? { tool_calls: calls } : {}) });
    } else if (l.kind === "tool_result") {
      const tid = typeof b.id === "string" && pending.includes(b.id) ? b.id : pending[0];
      if (!tid) continue;
      pending = pending.filter((x) => x !== tid);
      const content = typeof b.content === "string" ? b.content : JSON.stringify(b.content ?? "");
      c.messages.push({ role: "tool", tool_call_id: tid, content, ...(b.diff ? { diff: b.diff } : {}) });
    } else if (l.kind === "mindbench") {
      if (isMode(b.mode)) c.mode = b.mode;
      c.allowEdits = !!b.allowEdits;
      c.meta = JSON.stringify({ mode: b.mode ?? null, allowEdits: !!b.allowEdits });
      if (typeof b.title === "string") c.title = b.title;
    } else if (l.kind === "compaction" && typeof b.summary === "string" && typeof b.upto === "number") {
      c.summary = { text: b.summary, upto: b.upto };
      c.summarySaved = b.upto;
    }
  }
  c.saved = c.messages.length;
  if (named !== undefined) c.title = named ?? (c.messages.find((m) => m.role === "user")?.content?.slice(0, 80) || null);
  // A file always has its session line: not "nothing written yet".
  if (!c.meta) c.meta = JSON.stringify({ mode: null, allowEdits: false });
  return c;
}


// Pieces of replies coming in, by request id (chat.rs "chat-delta"), and of a
// running command's output (engine.rs "engine-output").
const pieces = new Map<string, (text: string) => void>();
let listening: Promise<unknown> | null = null;

/** The conversations of this run, for your plugins' session_end hooks when the
 *  window closes (Lumo Code waits up to 30 seconds for them too). */
const begun = new Map<string, () => Promise<unknown>>();
let endOnClose: Promise<unknown> | null = null;
function runEndHooksOnClose() {
  if (endOnClose || !inTauri) return;
  endOnClose = import("@tauri-apps/api/window").then(({ getCurrentWindow }) =>
    getCurrentWindow().onCloseRequested(async () => {
      const all = Promise.all([...begun.values()].map((end) => end().catch(() => null)));
      await Promise.race([all, new Promise((r) => setTimeout(r, 30_000))]);
    }),
  );
}
/** The engine's tools that only read. */
const ENGINE_READS = new Set(["read_file", "list_dir", "find_files", "search"]);
/** Tools that only read and never ask (DirectPeer.quiet). */
const QUIET = new Set([...ENGINE_READS, SKILL_TOOL, LOAD_TOOLS, WEB_SEARCH]);

/** The MCP tools loaded in this conversation: with load_tools, or called before
 *  (also in an earlier session of the app). */
function loadedOf(c: DirectChat): Set<string> {
  const out = new Set(c.loaded);
  for (const m of c.messages) if (m.role === "assistant") for (const tc of m.tool_calls ?? []) if (isMcp(tc.name)) out.add(tc.name);
  return out;
}

/** A conversation as hooks get it: roles and text, no system prompt or images. */
const plain = (ms: ApiMessage[]) => ms.map((m) => ({ role: m.role, content: m.content ?? "" }));
let listeningOut: Promise<unknown> | null = null;

/** The last lines of a command's output while it runs. */
const tail = (text: string, lines = 40) => text.split("\n").slice(-lines).join("\n");

/** The images of a prompt, made smaller, for AIs that read them (photos.ts). Kept
 *  with the conversation while it is open, not in its file. */
async function promptImages(blocks: { type: string; data?: string; mimeType?: string }[]): Promise<string[]> {
  const out: string[] = [];
  for (const b of blocks)
    if (b.type === "image" && b.data && b.mimeType) out.push(await shrink(blobOf(b.data, b.mimeType), PHOTO_MAX).catch(() => `data:${b.mimeType};base64,${b.data}`));
  return out;
}

/** Photos of earlier questions, made small (photos.ts THUMB_MAX): a photo goes with
 *  every request of the turn it was asked in at full size, and after that small, so
 *  ten more steps don't send it ten more times at 1600 pixels. */
export async function smallerImages(messages: ApiMessage[], make = (src: string) => shrink(blobOfUrl(src), THUMB_MAX, 0.7)): Promise<void> {
  for (const m of messages) {
    if (m.role !== "user" || !m.images?.length || m.small) continue;
    m.images = await Promise.all(m.images.map((src) => make(src).catch(() => src)));
    m.small = true;
  }
}

/** The text of a prompt: its text blocks and the text of attached files. */
function promptText(blocks: { type: string; text?: string; resource?: { text?: string; uri?: string } }[]): string {
  return blocks
    .map((b) => {
      if (b.type === "text") return b.text ?? "";
      if (b.type === "resource" && b.resource?.text) return `\n\n--- ${b.resource.uri ?? ""}\n${b.resource.text}`;
      return "";
    })
    .join("")
    .trim();
}

type Handlers = {
  onNotification: (method: string, params: unknown) => void;
  onRequest: (method: string, params: unknown) => Promise<unknown>;
};

/** A tool's result in the chat, as ACP's tool_call_update has it. */
/** Whether `url` appears in the conversation already: in what the user wrote or in
 *  a tool's result (a search hit, a link on a page read). One the AI put together
 *  itself, e.g. with data in it, doesn't. */
export function knownUrl(messages: ApiMessage[], url: string): boolean {
  const u = url.trim();
  if (!u) return false;
  const forms = [u, u.replace(/\/$/, "")];
  return messages.some((m) => (m.role === "user" || m.role === "tool") && forms.some((f) => f.length > 8 && (m.content ?? "").includes(f)));
}

/** The tools for a request: `base` always, the MCP tools only when all of them
 *  together take at most half of what the AI takes in one request (a Home
 *  Assistant server alone can have 85 tools, more than Groq's free 8,000 tokens a
 *  minute). `dropped`: how many MCP tools were left out. */
export function withinBudget(base: ToolSpec[], mcp: ToolSpec[], size: number): { tools: ToolSpec[]; dropped: number } {
  if (!mcp.length || tokensOf(JSON.stringify([...base, ...mcp])) <= size / 2) return { tools: [...base, ...mcp], dropped: 0 };
  return { tools: base, dropped: mcp.length };
}

const toolResult = (text: string, diff?: Diff) => [
  ...(diff ? [{ type: "diff", ...diff }] : []),
  { type: "content", content: { type: "text", text } },
];
/** A message as the API takes it: without the diff kept for the chat. */
const forApi = (m: ApiMessage): ApiMessage => {
  if (m.role === "tool" && m.diff) return { role: "tool", tool_call_id: m.tool_call_id, content: m.content };
  if (m.role === "user" && (m.extra || m.small)) {
    const { extra, small: _small, ...rest } = m;
    // A skill picked from the / menu (builtins.ts withSkill): sent, not kept in the file.
    return extra ? { ...rest, content: `${m.content}\n\n${extra}` } : rest;
  }
  return m;
};
const modeOf = (c: DirectChat): Mode => c.mode ?? "ask";
const failed = (text: string) => text.startsWith("error: ");

/** The stand-in for `lumo acp` for one AI of the chain. `tools`: Code, with the
 *  own engine's tools; without, it only chats. */
export class DirectPeer {
  private running = new Map<string, string>();
  /** The project's instructions per conversation, read at the start of each turn. */
  private project = new Map<string, ProjectContext | null>();
  /** The command running per conversation, to stop it. */
  private runningTool = new Map<string, string>();
  private stopped = new Set<string>();
  /** The MCP servers' tools per conversation, read at the start of each turn. */
  private mcp = new Map<string, McpTool[]>();
  /** Chats whose AI can't use tools: they go on without MCP. */
  private noTools = new Set<string>();
  /** The skills each conversation's AI may use (builtins.ts). */
  private skills = new Map<string, SkillInfo[]>();
  /** MCP problems already shown, per conversation. */
  private warned = new Set<string>();
  /** Conversations whose session_start hooks ran. */
  private began = new Set<string>();

  constructor(
    /** Can change between turns (agent.ts, conversations of the own engine next to Lumo Code). */
    public ai: AiEntry,
    private handlers: Handlers,
    private tools = false,
  ) {}

  private update(sessionId: string, update: unknown) {
    this.handlers.onNotification("session/update", { sessionId, update });
  }

  async request<T>(method: string, params?: unknown): Promise<T> {
    return (await this.handle(method, (params ?? {}) as Record<string, any>)) as T;
  }

  async notify(method: string, params?: unknown): Promise<void> {
    if (method !== "session/cancel") return;
    const sessionId = (params as { sessionId: string }).sessionId;
    this.stopped.add(sessionId);
    const id = this.running.get(sessionId);
    if (id) await call("chat_cancel", { id });
    const tool = this.runningTool.get(sessionId);
    if (tool) await call("engine_cancel", { id: tool });
  }

  receive(): void {}
  close(): void {}

  private chat(id: string): DirectChat {
    const c = open.get(id);
    if (!c) throw new RpcError(-32002, `session not found: ${id}`);
    return c;
  }

  /** Reads a conversation from its file (again). */
  private async load(cwd: string, id: string): Promise<DirectChat> {
    const r = await call<{ lines: Line[]; size: number }>("engine_session_read", { cwd, id }).catch((e) => {
      throw new RpcError(-32002, String((e as Error)?.message ?? e));
    });
    const c: DirectChat = { ...fromLines(id, cwd, r.lines), size: r.size, writing: Promise.resolve() };
    open.set(id, c);
    return c;
  }

  /** Writes what's new in a conversation to its file. */
  private save(c: DirectChat): Promise<unknown> {
    c.writing = c.writing.then(async () => {
      const { lines, meta } = newLines(c, { provider: this.ai.provider, model: this.ai.model.trim() });
      if (!lines.length) return;
      const saved = c.messages.length;
      try {
        c.size = await call<number>("engine_session_append", { cwd: c.cwd, id: c.id, lines });
        c.saved = saved;
        c.meta = meta;
        c.summarySaved = c.summary?.upto ?? 0;
      } catch (e) {
        this.update(c.id, { sessionUpdate: "notice", severity: "warning", title: t("engineSaveFailed"), description: String((e as Error)?.message ?? e) });
      }
    });
    return c.writing;
  }

  private async handle(method: string, p: Record<string, any>): Promise<unknown> {
    switch (method) {
      case "initialize":
        if (!DIRECT_PROVIDERS.includes(this.ai?.provider ?? "")) throw new RpcError(-32000, "direct-unsupported");
        // Start the MCP servers and read the plugins now, so the first question doesn't wait for them.
        void mcpTools();
        void hookEvents();
        return { protocolVersion: 1, agentCapabilities: { loadSession: true, promptCapabilities: { image: true, embeddedContext: true }, sessionCapabilities: { list: {} } } };
      case "session/new": {
        const c: DirectChat = { id: randomId(), cwd: p.cwd, title: null, updated: new Date().toISOString(), messages: [], own: true, saved: 0, meta: "", summarySaved: 0, size: 0, writing: Promise.resolve() };
        if (this.tools) c.mode = "ask";
        open.set(c.id, c);
        return { sessionId: c.id, ...this.options(c) };
      }
      case "session/list": {
        const files = await call<{ sessionId: string; title: string | null; updatedAt: number }[]>("engine_sessions", { cwd: p.cwd }).catch(() => []);
        const listed = new Set(files.map((f) => f.sessionId));
        // New ones without a question yet have no file.
        const fresh = [...open.values()].filter((c) => c.cwd === p.cwd && !listed.has(c.id) && c.saved === 0 && c.meta === "");
        return {
          sessions: [
            ...fresh.map((c) => ({ sessionId: c.id, cwd: c.cwd, title: c.title, updatedAt: c.updated })),
            ...files.map((f) => ({ sessionId: f.sessionId, cwd: p.cwd, title: f.title, updatedAt: new Date(f.updatedAt).toISOString() })),
          ],
        };
      }
      case "session/load": {
        // From the file every time: the vault may have added to it from another device.
        const busy = this.running.has(p.sessionId) || this.runningTool.has(p.sessionId);
        const c = busy ? this.chat(p.sessionId) : await this.load(p.cwd, p.sessionId);
        this.replay(c);
        return this.options(c);
      }
      case "session/set_config_option":
      case "session/set_mode": {
        // Code: the mode. Chats have no options.
        const value = method === "session/set_mode" ? p.modeId : p.configId === "mode" ? p.value : null;
        const c = open.get(p.sessionId);
        if (c && this.tools && isMode(value)) {
          c.mode = value;
          if (value !== "ask") c.allowEdits = false;
          if (c.saved || c.meta) void this.save(c);
        }
        return c ? this.options(c) : {};
      }
      case "session/prompt":
        return this.prompt(this.chat(p.sessionId), promptText(p.prompt ?? []), await promptImages(p.prompt ?? []));
      default:
        throw new RpcError(-32601, `method not supported: ${method}`);
    }
  }

  /** The mode choice of a Code conversation, as ACP has it. */
  private options(c: DirectChat) {
    if (!this.tools) return { configOptions: [], modes: null };
    const mode = modeOf(c);
    return {
      configOptions: [modeOption(mode)],
      modes: { currentModeId: mode, availableModes: MODES.map((m) => ({ id: m, name: m })) },
    };
  }

  /** Shows a saved conversation again, tool calls included. */
  private replay(c: DirectChat) {
    for (const m of c.messages) {
      if (m.role === "user") this.update(c.id, { sessionUpdate: "user_message_chunk", content: { type: "text", text: m.content } });
      else if (m.role === "assistant") {
        if (m.content) this.update(c.id, { sessionUpdate: "agent_message_chunk", content: { type: "text", text: m.content } });
        for (const tc of m.tool_calls ?? []) this.showCall(c.id, tc, "completed");
      } else if (m.role === "tool")
        this.update(c.id, { sessionUpdate: "tool_call_update", toolCallId: m.tool_call_id, status: failed(m.content) ? "failed" : "completed", content: toolResult(m.content, m.diff) });
    }
  }

  private showCall(sessionId: string, tc: ToolCall, status: string) {
    const parsed = parseArgs(tc.arguments);
    const args = "args" in parsed ? parsed.args : {};
    const { title, kind } = describeTool(tc.name, args);
    this.update(sessionId, { sessionUpdate: "tool_call", toolCallId: tc.id, title, kind, status, rawInput: args });
  }

  /** Runs one tool call of the AI; its result goes back into the conversation. A
   *  change goes ahead depending on the mode: in ask mode the user sees the diff
   *  first and may say no. */
  private async runTool(c: DirectChat, tc: ToolCall): Promise<ApiMessage> {
    this.showCall(c.id, tc, "in_progress");
    const parsed = parseArgs(tc.arguments);
    let out: string;
    let diff: Diff | undefined;
    let app: McpApp | undefined;
    const tool = (preview: boolean) => call<{ text: string; diff?: Diff }>("engine_tool", { cwd: c.cwd, name: tc.name, args: "args" in parsed ? parsed.args : {}, preview });
    const mode = modeOf(c);
    const events = await hookEvents();
    let blocked: string | null = null;
    if (!("error" in parsed) && events.has("pre_tool")) blocked = this.hookNotes(c, await runHooks("pre_tool", c.cwd, c.id, { tool: tc.name, args: parsed.args })).blocked;
    try {
      if ("error" in parsed) out = `error: ${parsed.error}`;
      else if (blocked) out = `error: a hook of your plugins stopped this call: ${blocked}`;
      else if (tc.name === LOAD_TOOLS) {
        const r = loadTools(this.mcpNow(c).all, parsed.args);
        for (const x of r.load) (c.loaded ??= new Set()).add(x.fn);
        out = r.text;
      }
      else if (isMcp(tc.name)) ({ text: out, app } = await this.mcpCall(c, tc, parsed.args, mode));
      else if (isBuiltin(tc.name)) out = (await this.mayUseBuiltin(c, tc, parsed.args, mode)) ? await runBuiltin(c.cwd, tc.name, parsed.args) : REFUSED_USER;
      else if ((CHANGES.has(tc.name) || tc.name === COMMAND_TOOL.function.name) && mode === "plan") out = REFUSED_PLAN;
      else if (tc.name === COMMAND_TOOL.function.name) out = await this.command(c, tc, parsed.args, mode);
      else if (CHANGES.has(tc.name) && mode === "ask" && !c.allowEdits && !(await this.mayChange(c, tc, parsed.args, (await tool(true)).diff)))
        out = REFUSED_USER;
      else ({ text: out, diff } = await tool(false));
    } catch (e) {
      out = `error: ${String((e as Error)?.message ?? e)}`;
    }
    if (!("error" in parsed) && !blocked && events.has("post_tool")) {
      const r = this.hookNotes(c, await runHooks("post_tool", c.cwd, c.id, { tool: tc.name, args: parsed.args, output: out }));
      if (r.context) out += `\n\n[a hook of your plugins says]\n${r.context}`;
    }
    if (isMcp(tc.name) || tc.name === WEB_FETCH || tc.name === WEB_SEARCH) c.tainted = true;
    const keep = diff && (diff.oldText?.length ?? 0) + diff.newText.length <= KEEP_DIFF ? diff : undefined;
    const result: ApiMessage = { role: "tool", tool_call_id: tc.id, content: out, ...(keep ? { diff: keep } : {}) };
    this.update(c.id, {
      sessionUpdate: "tool_call_update",
      toolCallId: tc.id,
      status: failed(out) ? "failed" : "completed",
      content: toolResult(out, diff),
      ...(app ? { rawOutput: { mcpApp: app } } : {}),
    });
    return result;
  }

  /** Whether a tool call only reads and never asks the user, so it can run at the
   *  same time as others: the engine's reading tools, skills, loading MCP tools,
   *  searching the web, and MCP tools that only read. Not web_fetch, which may ask
   *  once the turn has read text from outside. */
  private quiet(c: DirectChat, tc: ToolCall): boolean {
    if (QUIET.has(tc.name) && (this.tools || !ENGINE_READS.has(tc.name))) return true;
    return isMcp(tc.name) && mcpTool(tc.name)?.readOnly === true;
  }

  /** A tool of an MCP server: asked first unless the server says it only reads, the
   *  mode is Everything on its own, or the user allowed this tool here for good. */
  private async mcpCall(c: DirectChat, tc: ToolCall, args: Record<string, unknown>, mode: Mode): Promise<{ text: string; app?: McpApp }> {
    const tool = mcpTool(tc.name);
    if (mode === "plan" && !tool?.readOnly) return { text: REFUSED_PLAN };
    const key = `mcp:${tc.name}`;
    if (!tool?.readOnly && mode !== "yolo" && !(direct.allowed[c.cwd] ?? []).includes(key)) {
      const chosen = await this.askUser(c, tc, args, "other", [], t("mcpAllowAlways"));
      if (chosen === "always") (direct.allowed[c.cwd] ??= []).push(key);
      if (!chosen) return { text: REFUSED_USER };
    }
    const r = await call<McpCallOut>("mcp_call", { name: tc.name, args, cwd: c.cwd || null }).catch((e) => {
      throw new Error(mcpError(e));
    });
    if (r.isError) return { text: `error: ${r.text || "the tool failed"}` };
    return { text: r.text || "(no output)", app: r.app ?? undefined };
  }

  /** After text from the web or an MCP server came in this turn (which may tell the
   *  AI to send your data somewhere, or to remember something for good), asks before
   *  remembering or forgetting and before reading an address that appeared nowhere in
   *  the conversation. "Always" here: for the rest of this turn. */
  private async mayUseBuiltin(c: DirectChat, tc: ToolCall, args: Record<string, unknown>, mode: Mode): Promise<boolean> {
    if (mode === "yolo" || !c.tainted) return true;
    const asks = tc.name === REMEMBER || tc.name === FORGET || (tc.name === WEB_FETCH && !knownUrl(c.messages, String(args.url ?? "")));
    if (!asks) return true;
    const chosen = await this.askUser(c, tc, args, "other", toolResult(t(tc.name === WEB_FETCH ? "webAskWhy" : "memoryAskWhy")), t("builtinAllowTurn"));
    if (chosen === "always") c.tainted = false;
    return chosen !== null;
  }

  /** How many tokens one request to this AI may hold (context.ts). */
  private size(): number {
    const model = this.ai.model.trim();
    return budget(this.ai.provider, model, limitState(this.ai.provider, model)?.limit.tpm ?? null);
  }

  /** The tools this conversation's AI gets now: the engine's (Code) and the MCP
   *  servers' (Chat and Code; in plan mode only the ones that only read). MCP tools
   *  that don't fit this AI are left out, said once (`withinBudget`). */
  /** The MCP tools this conversation may use now, and which of them a request
   *  carries (mcp.ts mcpPlan): all, or with many only the loaded ones. */
  private mcpNow(c: DirectChat) {
    const mode = modeOf(c);
    const all = this.noTools.has(c.id) ? [] : (this.mcp.get(c.id) ?? []).filter((x) => mode !== "plan" || x.readOnly);
    const loaded = loadedOf(c);
    return { all, loaded, ...mcpPlan(all, loaded, this.size()) };
  }

  private specs(c: DirectChat): ToolSpec[] | null {
    const mode = modeOf(c);
    const mcp = this.mcpNow(c);
    const extra = this.noTools.has(c.id) ? [] : [...builtinSpecs(this.skills.get(c.id) ?? [], settings.webTools), ...(mcp.whole ? [] : [LOAD_SPEC])];
    const { tools: all, dropped } = withinBudget([...(this.tools ? toolsFor(mode) : []), ...extra], mcpSpecs(mcp.send), this.size());
    if (dropped) {
      const seen = `${c.id}\ntoo many tools\n${this.ai.provider}/${this.ai.model.trim()}`;
      if (!this.warned.has(seen)) {
        this.warned.add(seen);
        this.update(c.id, { sessionUpdate: "notice", severity: "warning", title: t("mcpTooMany", { n: dropped, ai: aiLabel(this.ai, t("lumoSetting")) }), description: t("mcpTooManyHint") });
      }
    }
    return all.length ? all : null;
  }

  /** A command: asked first unless the mode says go ahead (Everything on its own) or
   *  the user allowed this exact line in this project for good. A risky command
   *  (guard.ts) is always asked, only once at a time. */
  private async command(c: DirectChat, tc: ToolCall, args: Record<string, unknown>, mode: Mode): Promise<string> {
    const line = String(args.command ?? "");
    const hit = await guardCheck(args, c.cwd);
    const known = (direct.allowed[c.cwd] ?? []).includes(line);
    if (hit || (mode !== "yolo" && !known)) {
      const chosen = await this.askUser(c, tc, args, "execute", [], t("engineAllowCommand"));
      if (chosen === "always" && !hit) (direct.allowed[c.cwd] ??= []).push(line);
      if (!chosen) return REFUSED_USER;
    }
    listeningOut ??= on<{ id: string; text: string }>("engine-output", (d) => pieces.get(d.id)?.(d.text));
    await listeningOut;
    const id = randomId();
    let shown = "";
    let last = 0;
    pieces.set(id, (piece) => {
      shown = tail(shown + piece, 200);
      if (Date.now() - last < 250) return;
      last = Date.now();
      this.update(c.id, { sessionUpdate: "tool_call_update", toolCallId: tc.id, status: "in_progress", content: toolResult(tail(shown)) });
    });
    this.runningTool.set(c.id, id);
    try {
      const r = await call<{ text: string }>("engine_tool", { cwd: c.cwd, name: tc.name, args, id, guard: settings.guard });
      return r.text;
    } finally {
      pieces.delete(id);
      this.runningTool.delete(c.id);
    }
  }

  /** Asks the user with a permission card; the chosen option ("allow", "always")
   *  or null for no. */
  private async askUser(c: DirectChat, tc: ToolCall, args: Record<string, unknown>, kind: string, content: unknown[], always: string): Promise<string | null> {
    const { title } = describeTool(tc.name, args);
    const res = (await this.handlers.onRequest("session/request_permission", {
      sessionId: c.id,
      toolCall: { toolCallId: tc.id, title, kind, status: "pending", rawInput: args, content },
      options: [
        { optionId: "allow", name: t("engineAllowOnce"), kind: "allow_once" },
        { optionId: "always", name: always, kind: "allow_always" },
        { optionId: "reject", name: t("engineReject"), kind: "reject_once" },
      ],
    })) as { outcome: { outcome: string; optionId?: string } };
    const chosen = res?.outcome?.outcome === "selected" ? res.outcome.optionId : null;
    return chosen === "allow" || chosen === "always" ? chosen : null;
  }

  /** Asks the user whether this change may go ahead, with its diff. */
  private async mayChange(c: DirectChat, tc: ToolCall, args: Record<string, unknown>, diff?: Diff): Promise<boolean> {
    const chosen = await this.askUser(c, tc, args, "edit", diff ? toolResult("", diff).slice(0, 1) : [], t("engineAllowAlways"));
    if (chosen === "always") c.allowEdits = true;
    return chosen !== null;
  }

  /** One request to the AI; its text streams into the chat. */
  /** The messages of the next request, fitted to what the AI takes in one go
   *  (context.ts); sums up earlier turns once when cutting old tool output isn't
   *  enough. Also shows how full the request is. */
  private async fitted(c: DirectChat): Promise<ApiMessage[]> {
    const tools = this.specs(c);
    const model = this.ai.model.trim();
    const learned = limitState(this.ai.provider, model)?.limit.tpm ?? null;
    const size = budget(this.ai.provider, model, learned);
    for (let round = 0; ; round++) {
      const head: ApiMessage[] = [];
      // Project instructions get at most a fifth of the request (in characters).
      head.push({ role: "system", content: this.tools ? systemPrompt(c.cwd, modeOf(c), this.project.get(c.id), settings.guard, Math.min(16_000, size * 0.8)) : CHAT_PROMPT });
      // Memory and skills get at most a tenth of the request each (in characters).
      const share = Math.min(6_000, Math.floor(size * 0.4));
      const remembered = memoryPrompt(!this.noTools.has(c.id) && memory.on, share);
      if (remembered) head.push({ role: "system", content: remembered });
      const skills = this.noTools.has(c.id) ? "" : skillsPrompt(this.skills.get(c.id) ?? [], share);
      if (skills) head.push({ role: "system", content: skills });
      const mcp = this.mcpNow(c);
      const catalog = mcp.whole ? "" : mcpCatalog(mcp.all, mcp.loaded, share);
      if (catalog) head.push({ role: "system", content: catalog });
      if (c.summary) head.push({ role: "system", content: `Summary of the earlier part of this conversation:\n${c.summary.text}` });
      const fixed = totalTokens(head) + (tools ? tokensOf(JSON.stringify(tools)) : 0);
      const history = fold(c.messages.slice(c.summary?.upto ?? 0).map(forApi));
      const room = size - fixed;
      // Old tool output is cut once the history is long, whatever room the AI has
      // (context.ts SOFT_ROOM); in a small room as before.
      let r = fit(history, Math.min(room, SOFT_ROOM), SOFT_KEEP);
      if (totalTokens(r.messages) > room) r = fit(history, room);
      const fits = totalTokens(r.messages) <= room;
      if (fits || round > 0 || turnStart(history) === 0 || !(await this.summarise(c))) {
        const messages = fits ? r.messages : squeeze(r.messages, room);
        this.update(c.id, { sessionUpdate: "usage_update", used: fixed + totalTokens(messages), size });
        return [...head, ...messages];
      }
    }
  }

  /** Sums up the turns before the current one with an AI for light work (or this
   *  one); false when that didn't work. */
  private async summarise(c: DirectChat): Promise<boolean> {
    const from = c.summary?.upto ?? 0;
    const upto = from + turnStart(c.messages.slice(from));
    const chain = aiChain(settings).filter((e) => DIRECT_PROVIDERS.includes(e.provider));
    const ai = chain.find((e) => e.use === "light") ?? this.ai;
    const model = ai.model.trim();
    if ((await hookEvents()).has("pre_compact")) this.hookNotes(c, await runHooks("pre_compact", c.cwd, c.id, { trigger: "auto", messages: plain(c.messages.slice(from, upto)) }));
    const id = randomId();
    let text = "";
    pieces.set(id, (piece) => (text += piece));
    this.running.set(c.id, id);
    try {
      const done = await call<ChatDone>("chat_send", {
        id,
        provider: ai.provider,
        model,
        messages: summaryRequest(c.messages.slice(from, upto), c.summary?.text ?? null, budget(ai.provider, model)),
        url: ai.provider === "magnitude" ? settings.magnitudeUrl || null : null,
        tools: null,
        think: settings.reasoning,
      });
      direct.records.push({ id: `${c.id}:summary:${upto}`, ts: Date.now(), provider: ai.provider, model: done.model || model, input: done.input, output: done.output });
      if (done.cancelled || !text.trim()) return false;
      c.summary = { text: text.trim(), upto };
      this.update(c.id, { sessionUpdate: "notice", severity: "info", title: t("engineCompacted"), description: t("engineCompactedBy", { ai: aiLabel(ai) }) });
      return true;
    } catch (e) {
      this.update(c.id, { sessionUpdate: "notice", severity: "warning", title: t("engineCompactFailed"), description: String((e as Error)?.message ?? e) });
      return false;
    } finally {
      pieces.delete(id);
      this.running.delete(c.id);
    }
  }

  private async ask(c: DirectChat): Promise<{ done: ChatDone; reply: string }> {
    const messages = await this.fitted(c);
    const id = randomId();
    let reply = "";
    pieces.set(id, (piece) => {
      reply += piece;
      this.update(c.id, { sessionUpdate: "agent_message_chunk", content: { type: "text", text: piece } });
    });
    this.running.set(c.id, id);
    try {
      const done = await call<ChatDone>("chat_send", {
        id,
        provider: this.ai.provider,
        model: this.ai.model.trim(),
        messages,
        url: this.ai.provider === "magnitude" ? settings.magnitudeUrl || null : null,
        tools: this.specs(c),
        // Settings: "Let the model think first". Off: thinking models are asked to
        // think little, so the answer starts sooner (chat.rs little_thinking).
        think: settings.reasoning,
      });
      direct.records.push({
        id: `${c.id}:${c.messages.length}:${id}`,
        ts: Date.now(),
        provider: this.ai.provider,
        model: done.model || this.ai.model.trim(),
        input: done.input,
        output: done.output,
      });
      return { done, reply };
    } catch (e) {
      // Photos of earlier questions and an AI that can't read them: on without them.
      const last = c.messages[c.messages.length - 1];
      if (!reply && /model-no-images/.test(String((e as Error)?.message ?? e)) && !(last?.role === "user" && last.images)) {
        let had = false;
        for (const m of c.messages) if (m.role === "user" && m.images) (delete m.images, (had = true));
        if (had) return this.ask(c);
      }
      // Chat with MCP tools, and an AI without tool use: chat on without them.
      if (!this.tools && !reply && !this.noTools.has(c.id) && this.specs(c) && /model-no-tools/.test(String((e as Error)?.message ?? e))) {
        this.noTools.add(c.id);
        return this.ask(c);
      }
      // What came in before the error stays; the question stays in the history, as
      // with Lumo Code: the next AI is asked to carry on after it.
      if (reply) c.messages.push({ role: "assistant", content: reply });
      throw new RpcError(-32000, String((e as Error)?.message ?? e));
    } finally {
      pieces.delete(id);
      this.running.delete(c.id);
    }
  }

  private async prompt(c: DirectChat, text: string, images: string[] = []): Promise<unknown> {
    try {
      return await this.turn(c, text, images);
    } finally {
      await this.save(open.get(c.id) ?? c);
    }
  }

  /** Shows what hooks had to say to you; returns their result. */
  private hookNotes(c: DirectChat, r: HookResult): HookResult {
    for (const note of r.notes) {
      const seen = `${c.id}\nhook\n${note}`;
      if (this.warned.has(seen)) continue;
      this.warned.add(seen);
      this.update(c.id, { sessionUpdate: "notice", severity: "warning", title: t("hookNote"), description: note });
    }
    return r;
  }

  /** Your plugins' session_start (once per conversation in this run) and
   *  user_prompt hooks: the context they add for the AI, or null when one stopped
   *  the prompt. */
  private async promptHooks(c: DirectChat, text: string): Promise<string | null> {
    const events = await hookEvents();
    const parts: string[] = [];
    const from = new Set<string>();
    const take = (r: HookResult) => {
      this.hookNotes(c, r);
      if (r.context) parts.push(r.context);
      r.from.forEach((p) => from.add(p));
    };
    if (!this.began.has(c.id)) {
      this.began.add(c.id);
      if (events.has("session_start")) take(await runHooks("session_start", c.cwd, c.id, { resumed: c.messages.length > 0, session_path: "" }));
    }
    if (events.has("session_end")) {
      begun.set(c.id, () => runHooks("session_end", c.cwd, c.id, { session_path: "", messages: plain((open.get(c.id) ?? c).messages) }));
      runEndHooksOnClose();
    }
    if (events.has("user_prompt")) {
      const r = await runHooks("user_prompt", c.cwd, c.id, { prompt: text });
      if (r.blocked) {
        this.hookNotes(c, r);
        this.update(c.id, { sessionUpdate: "notice", severity: "warning", title: t("hookBlocked"), description: r.blocked });
        return null;
      }
      take(r);
    }
    if (!parts.length) return "";
    this.update(c.id, { sessionUpdate: "notice", severity: "info", title: t("hookContext", { plugins: [...from].join(", ") }) });
    return `--- Context from the user's plugins (hooks), for this question\n${parts.join("\n\n")}`;
  }

  private async turn(c: DirectChat, text: string, images: string[] = []): Promise<unknown> {
    listening ??= on<{ id: string; text: string }>("chat-delta", (d) => pieces.get(d.id)?.(d.text));
    await listening;
    this.stopped.delete(c.id);
    if (!c.own) throw new RpcError(-32000, t("engineLumoSession"));
    // Something else changed the file (the vault, from another device): read it again.
    if (c.saved || c.meta) {
      await c.writing;
      const size = await call<{ size: number }>("engine_session_read", { cwd: c.cwd, id: c.id, sizeOnly: true }).then((r) => r.size).catch(() => c.size);
      if (size !== c.size) c = await this.load(c.cwd, c.id);
    }
    // What a turn starts with, asked at the same time rather than one after another.
    const [project, mcp, skills] = await Promise.all([
      this.tools ? call<ProjectContext>("engine_context", { cwd: c.cwd }).catch(() => null) : null,
      mcpTools(),
      call<SkillInfo[]>("list_skills", { cwd: this.tools ? c.cwd : null }).catch(() => []),
      hookEvents(),
    ]);
    if (this.tools) this.project.set(c.id, project);
    this.mcp.set(c.id, mcp.tools);
    this.skills.set(c.id, skills);
    const cwd = this.tools ? c.cwd : "";
    const [picked, auto, hooked] = await Promise.all([withSkill(cwd, text, skills), autoSkill(cwd, text, skills), this.promptHooks(c, text)]);
    if (hooked === null) return { stopReason: "end_turn" };
    // Picked from the / menu, else one the question clearly asks for (pickSkill).
    const skill = picked || auto?.text || "";
    if (!picked && auto) this.update(c.id, { sessionUpdate: "notice", severity: "info", title: t("skillUsed", { name: auto.name }) });
    const extra = [skill, hooked].filter(Boolean).join("\n\n");
    for (const p of mcp.errors) {
      const seen = `${c.id}\n${p.server}\n${p.error}`;
      if (this.warned.has(seen)) continue;
      this.warned.add(seen);
      this.update(c.id, { sessionUpdate: "notice", severity: "warning", title: t("mcpServerFailed", { server: p.server }), description: mcpError(p.error) });
    }
    await smallerImages(c.messages);
    c.messages.push({ role: "user", content: text, ...(images.length ? { images } : {}), ...(extra ? { extra } : {}) });
    // Not when going on after another AI stopped: what it read still counts.
    if (text !== t("aiContinue")) c.tainted = false;
    void this.save(c);
    if (!c.title) {
      c.title = text.slice(0, 80);
      this.update(c.id, { sessionUpdate: "session_info_update", title: c.title });
    }
    let retried = false;
    // Free limits count every request: say so when a turn took several.
    let requests = 0;
    try {
      for (let step = 0; ; step++) {
        if (step >= MAX_STEPS) {
          // The chat says so (stopReason); the AI hears it with the next question.
          c.messages.push({ role: "assistant", content: `(Stopped after ${MAX_STEPS} tool steps.)` });
          return { stopReason: "max_turn_requests" };
        }
        let asked;
        try {
          asked = await this.ask(c);
          requests++;
        } catch (e) {
          // Groq: the model wrote a broken tool call. Asking again usually works.
          if (!retried && /tool_use_failed/.test(String(e))) {
            retried = true;
            continue;
          }
          throw e;
        }
        const { done, reply } = asked;
        c.updated = new Date().toISOString();
        const calls = this.specs(c) && !done.cancelled ? done.tool_calls : [];
        if (!calls.length) {
          if (reply) c.messages.push({ role: "assistant", content: reply });
          return { stopReason: done.cancelled ? "cancelled" : "end_turn" };
        }
        // Ids of our own: providers number them per reply, and the chat needs them unique.
        const mine = calls.map((tc) => ({ ...tc, id: `call_${randomId()}` }));
        c.messages.push({ role: "assistant", content: reply || undefined, tool_calls: mine });
        for (let i = 0; i < mine.length; ) {
          if (this.stopped.has(c.id)) {
            c.messages.push({ role: "tool", tool_call_id: mine[i++].id, content: "error: stopped by the user" });
            continue;
          }
          // Calls in a row that only read and never ask run at the same time: the
          // AI asked for them together, so none needs another's result.
          let j = i + 1;
          if (this.quiet(c, mine[i])) while (j < mine.length && this.quiet(c, mine[j])) j++;
          c.messages.push(...(await Promise.all(mine.slice(i, j).map((tc) => this.runTool(c, tc)))));
          i = j;
          void this.save(c);
        }
        if (this.stopped.has(c.id)) return { stopReason: "cancelled" };
      }
    } finally {
      if (requests >= 3)
        this.update(c.id, { sessionUpdate: "notice", severity: "info", title: t("engineRequests", { n: requests, ai: aiLabel(this.ai) }), description: t("engineRequestsHint") });
    }
  }
}
