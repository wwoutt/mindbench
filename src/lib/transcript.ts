// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Turns ACP `session/update` notifications into what the chat shows: messages,
// tool calls, the plan, available commands, modes and usage. Plain functions on a
// plain object, so Vue can make it reactive and tests can run without a UI.

import type {
  AvailableCommand,
  ContentBlock,
  PermissionOption,
  PlanEntry,
  SessionConfigOption,
  SessionMode,
  SessionUpdate,
  ToolCallContent,
  ToolCallLocation,
  ToolCallStatus,
  ToolKind,
} from "@agentclientprotocol/sdk";

export interface PermissionAsk {
  options: PermissionOption[];
  /** The option picked, or "cancelled"; unset while waiting. */
  answer?: string;
}

export interface ToolState {
  id: string;
  title: string;
  kind?: ToolKind | null;
  status?: ToolCallStatus | null;
  content: ToolCallContent[];
  locations: ToolCallLocation[];
  rawInput?: unknown;
  rawOutput?: unknown;
  permission?: PermissionAsk;
  /** Why this call needs your OK (guard.ts), when it does. */
  guard?: { category: string; detail: string };
  /** You allowed it after Mindbench held it back. */
  guardAllowed?: boolean;
}

/** An image or file sent with a message; `url` is set for images. */
export interface UserAttachment {
  name: string;
  url?: string;
}

export type Item =
  | { type: "user"; key: number; text: string; attachments?: UserAttachment[] }
  | { type: "agent"; key: number; text: string; by?: string }
  | { type: "thought"; key: number; text: string }
  | { type: "tool"; key: number; tool: ToolState }
  | { type: "notice"; key: number; severity: string; title: string; description?: string | null }
  | { type: "error"; key: number; text: string };

export interface TranscriptState {
  items: Item[];
  plan: PlanEntry[];
  commands: AvailableCommand[];
  configOptions: SessionConfigOption[];
  modes: SessionMode[];
  currentModeId: string | null;
  usage: { used: number; size: number; cost?: { amount: number; currency: string } | null } | null;
  title: string | null;
  /** The last error says the AI ran out and a backup AI is set: offer to switch. */
  canSwitchAi?: boolean;
}

let keyCounter = 0;
const nextKey = () => ++keyCounter;

export function emptyTranscript(): TranscriptState {
  return {
    items: [],
    plan: [],
    commands: [],
    configOptions: [],
    modes: [],
    currentModeId: null,
    usage: null,
    title: null,
  };
}

export function textOf(block: ContentBlock | undefined | null): string {
  if (!block) return "";
  switch (block.type) {
    case "text":
      return block.text;
    case "resource_link":
      return `[${block.name}](${block.uri})`;
    case "resource":
      return "text" in block.resource ? block.resource.text : `(${block.resource.uri})`;
    case "image":
      return "(image)";
    default:
      return "";
  }
}

/** Appends a chunk to the last item if it is of the same type, else starts a new one. */
function appendChunk(s: TranscriptState, type: "user" | "agent" | "thought", text: string) {
  const last = s.items[s.items.length - 1];
  if (last && last.type === type) last.text += text;
  else s.items.push({ type, key: nextKey(), text });
}

/** The tool call with this id in the current turn. Ids are only unique within a
 *  turn (some providers count from 0 again), so the search stops at the user's
 *  last message. */
export function findTool(s: TranscriptState, id: string): ToolState | undefined {
  for (let i = s.items.length - 1; i >= 0; i--) {
    const it = s.items[i];
    if (it.type === "tool" && it.tool.id === id) return it.tool;
    if (it.type === "user") break;
  }
  return undefined;
}

/** Adds a tool call, or updates it if it is already there (fields that are set replace). */
export function upsertTool(s: TranscriptState, u: Partial<ToolState> & { id: string }): ToolState {
  let tool = findTool(s, u.id);
  if (!tool) {
    tool = { id: u.id, title: u.title ?? u.id, content: [], locations: [] };
    s.items.push({ type: "tool", key: nextKey(), tool });
    tool = (s.items[s.items.length - 1] as { tool: ToolState }).tool;
  }
  if (u.title != null) tool.title = u.title;
  if (u.kind != null) tool.kind = u.kind;
  if (u.status != null) tool.status = u.status;
  if (u.content != null) tool.content = u.content;
  if (u.locations != null) tool.locations = u.locations;
  if (u.rawInput !== undefined) tool.rawInput = u.rawInput;
  if (u.rawOutput !== undefined) tool.rawOutput = u.rawOutput;
  return tool;
}

export function applyUpdate(s: TranscriptState, u: SessionUpdate): void {
  switch (u.sessionUpdate) {
    case "user_message_chunk":
      userChunk(s, u.content);
      break;
    case "agent_message_chunk":
      appendChunk(s, "agent", textOf(u.content));
      break;
    case "agent_thought_chunk":
      appendChunk(s, "thought", textOf(u.content));
      break;
    case "tool_call":
    case "tool_call_update":
      upsertTool(s, {
        id: u.toolCallId,
        title: u.title ?? undefined,
        kind: u.kind,
        status: u.status,
        content: u.content ?? undefined,
        locations: u.locations ?? undefined,
        rawInput: u.rawInput,
        rawOutput: u.rawOutput,
      });
      break;
    case "plan":
      s.plan = u.entries;
      break;
    case "plan_removed":
      s.plan = [];
      break;
    case "available_commands_update":
      s.commands = u.availableCommands;
      break;
    case "current_mode_update":
      s.currentModeId = u.currentModeId;
      for (const o of s.configOptions)
        if (o.category === "mode" && o.type === "select") o.currentValue = u.currentModeId;
      break;
    case "config_option_update":
      s.configOptions = u.configOptions;
      break;
    case "session_info_update":
      if (u.title !== undefined) s.title = u.title ?? null;
      break;
    case "usage_update":
      s.usage = { used: u.used, size: u.size, cost: u.cost ?? null };
      break;
    case "notice":
      s.items.push({
        type: "notice",
        key: nextKey(),
        severity: u.severity,
        title: u.title,
        description: u.description,
      });
      break;
    default:
      // Newer updates (compaction, subagents, ...) aren't shown yet.
      break;
  }
}

/** A replayed part of the user's message: images and files become attachments,
 *  links to mentioned files are left out (the `@path` is in the text already). */
/** A message of the user's, as a conversation is loaded again. Lumo Code and the
 *  own engine send each message's text as one piece, so text after text is a new
 *  message (two in a row: a question, then "go on" after a switch to another AI);
 *  an attachment goes with the message before it. */
function userChunk(s: TranscriptState, block: ContentBlock) {
  if (block.type === "text") {
    const last = s.items[s.items.length - 1];
    if (last?.type === "user" && !last.text) last.text = block.text;
    else s.items.push({ type: "user", key: nextKey(), text: block.text });
    return;
  }
  if (block.type === "resource_link") return;
  let last = s.items[s.items.length - 1];
  if (!last || last.type !== "user") {
    s.items.push({ type: "user", key: nextKey(), text: "" });
    last = s.items[s.items.length - 1];
  }
  const item = last as Extract<Item, { type: "user" }>;
  const att: UserAttachment =
    block.type === "image"
      ? { name: "image", url: `data:${block.mimeType};base64,${block.data}` }
      : block.type === "resource"
        ? { name: decodeURIComponent(block.resource.uri.split("/").pop() || "file") }
        : { name: block.type };
  (item.attachments ??= []).push(att);
}

/** The user's own prompt, shown at once (the agent doesn't echo it back live). */
export function addUserMessage(s: TranscriptState, text: string, attachments?: UserAttachment[]): void {
  s.items.push({ type: "user", key: nextKey(), text, ...(attachments?.length ? { attachments } : {}) });
}

/** Marks the last answer of the turn with the AI that gave it ("Groq · … · free"). */
export function stampAnswer(s: TranscriptState, by: string): void {
  for (let i = s.items.length - 1; i >= 0; i--) {
    const it = s.items[i];
    if (it.type === "user") return;
    if (it.type === "agent") {
      it.by ??= by;
      return;
    }
  }
}

export function addNotice(s: TranscriptState, severity: string, title: string, description?: string): void {
  s.items.push({ type: "notice", key: nextKey(), severity, title, description: description ?? null });
}

export function addError(s: TranscriptState, text: string): void {
  s.items.push({ type: "error", key: nextKey(), text });
}
