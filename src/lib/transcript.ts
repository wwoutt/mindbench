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
}

export type Item =
  | { type: "user"; key: number; text: string }
  | { type: "agent"; key: number; text: string }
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

export function findTool(s: TranscriptState, id: string): ToolState | undefined {
  for (let i = s.items.length - 1; i >= 0; i--) {
    const it = s.items[i];
    if (it.type === "tool" && it.tool.id === id) return it.tool;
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
      appendChunk(s, "user", textOf(u.content));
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

/** The user's own prompt, shown at once (the agent doesn't echo it back live). */
export function addUserMessage(s: TranscriptState, text: string): void {
  s.items.push({ type: "user", key: nextKey(), text });
}

export function addError(s: TranscriptState, text: string): void {
  s.items.push({ type: "error", key: nextKey(), text });
}
