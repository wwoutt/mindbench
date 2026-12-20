// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Long conversations in the own engine (docs/own-engine.md, step 5): how much one
// request to an AI may hold, and making the conversation fit. Two limits count: the
// model's context window, and on a free plan the tokens per minute (Groq's free plan
// takes 8,000 a minute, so one request can't be bigger). Old tool output is cut
// first; when that isn't enough the earlier turns are summed up (direct.ts).

import type { ApiMessage } from "./direct";
import { freeLimits } from "./freeAis";

/** Roughly how many tokens a text is (about four characters a token). */
export const tokensOf = (text: string) => Math.ceil(text.length / 4);

/** What an image costs an AI, roughly (Gemini: 258 a tile, OpenAI: up to ~1,100 for
 *  a large photo): on the safe side. */
export const IMAGE_TOKENS = 1_000;

/** Tokens of one message, its tool calls and images included, plus a little for the
 *  wrapping. */
export function messageTokens(m: ApiMessage): number {
  let n = 4 + tokensOf(m.content ?? "");
  if (m.role === "user") n += (m.images?.length ?? 0) * IMAGE_TOKENS + tokensOf(m.extra ?? "");
  if (m.role === "assistant") for (const tc of m.tool_calls ?? []) n += 8 + tokensOf(tc.name) + tokensOf(tc.arguments);
  return n;
}

export const totalTokens = (ms: ApiMessage[]) => ms.reduce((n, m) => n + messageTokens(m), 0);

/** The context windows of models, by a part of their name; the first that fits. */
const WINDOWS: [RegExp, number][] = [
  [/gemini/i, 1_000_000],
  [/gpt-oss|llama-3\.[13]|llama-4|deepseek|qwen3|kimi|gpt-4\.1|gpt-5|o[34]-/i, 128_000],
  [/gpt-4o|mistral|mixtral/i, 32_000],
];

/** The context window of a model, in tokens: known ones, else a careful guess. A
 *  model on this computer gets little (Ollama starts models with a small window). */
export function contextWindow(provider: string, model: string): number {
  if (provider === "ollama" || provider === "lmstudio") return 8_000;
  return WINDOWS.find(([re]) => re.test(model))?.[1] ?? 32_000;
}

/** Room left for the reply. */
const REPLY = 2_000;

/** How many tokens one request may hold: the window, and on a free plan the tokens
 *  per minute (`learnedTpm`: what a limit error said, when known). */
export function budget(provider: string, model: string, learnedTpm?: number | null): number {
  const window = Math.floor(contextWindow(provider, model) * 0.75);
  const tpm = learnedTpm ?? freeLimits(provider, model)?.tpm ?? null;
  const perMinute = tpm ? Math.floor(tpm * 0.85) : Infinity;
  return Math.max(1_000, Math.min(window, perMinute) - REPLY);
}

/** A tool result cut to `chars`, with a note for the AI. */
function shorten(text: string, chars: number): string {
  if (text.length <= chars) return text;
  return `${text.slice(0, chars)}\n[… older tool output shortened (${text.length} characters); run the tool again if you need it]`;
}

/** Makes `messages` fit in `room` tokens by cutting old tool output: all but the
 *  last `keep` tool results, first to 1,500 characters, then to 300. Returns the
 *  messages (new objects where cut) and whether they fit. */
export function fit(messages: ApiMessage[], room: number, keep = 2): { messages: ApiMessage[]; fits: boolean } {
  let out = messages;
  const toolAt = messages.flatMap((m, i) => (m.role === "tool" ? [i] : []));
  const old = new Set(toolAt.slice(0, Math.max(0, toolAt.length - keep)));
  for (const chars of [1_500, 300]) {
    if (totalTokens(out) <= room) return { messages: out, fits: true };
    out = out.map((m, i) => (old.has(i) && m.role === "tool" ? { role: "tool", tool_call_id: m.tool_call_id, content: shorten(m.content, chars) } : m));
  }
  return { messages: out, fits: totalTokens(out) <= room };
}

/** Tool output in history above this many tokens gets the older results cut
 *  (`fit`, all but the last `SOFT_KEEP`), with every AI: the whole history goes with
 *  each step, so a long read stays a cost on every step after it, also with an AI
 *  whose window could take it all (Gemini: a million tokens). */
export const SOFT_ROOM = 24_000;
export const SOFT_KEEP = 4;
/** Tool output of questions before the last one is cut to this many characters. */
const FOLD_OLD = 800;
/** Tools that only read: when the same call comes again, its older result goes. */
const READS = new Set(["read_file", "list_dir", "find_files", "search", "web_fetch", "web_search", "skill", "load_tools"]);

/** Leaves out what the AI no longer needs, before every request, whatever room it
 *  has (so also on an AI with a large window):
 *  - the result of a reading call that was made again later (the same file read
 *    again, the same search): only the newest stays;
 *  - tool output of the questions before the last one, cut to FOLD_OLD characters:
 *    the AI used it and answered; it can run the tool again. The last question and
 *    the current one keep theirs, as follow-ups mostly go on with those.
 *  - in those questions, long texts in the AI's own calls (a file it wrote).
 *  The same history comes out the same each step, so an AI's prompt cache holds. */
export function fold(messages: ApiMessage[]): ApiMessage[] {
  const call = new Map<string, string>();
  for (const m of messages) if (m.role === "assistant") for (const tc of m.tool_calls ?? []) if (READS.has(tc.name)) call.set(tc.id, `${tc.name}\n${canonical(tc.arguments)}`);
  const newest = new Map<string, number>();
  messages.forEach((m, i) => m.role === "tool" && call.has(m.tool_call_id) && newest.set(call.get(m.tool_call_id)!, i));
  const users = messages.flatMap((m, i) => (m.role === "user" ? [i] : []));
  const keepFrom = users.length >= 2 ? users[users.length - 2] : 0;
  return messages.map((m, i) => {
    if (m.role !== "tool") {
      if (i < keepFrom && m.role === "assistant" && m.tool_calls?.some((tc) => tc.arguments.length > FOLD_OLD))
        return { ...m, tool_calls: m.tool_calls.map((tc) => ({ ...tc, arguments: foldArgs(tc.arguments) })) };
      return m;
    }
    const key = call.get(m.tool_call_id);
    if (key !== undefined && newest.get(key) !== i) return { role: "tool", tool_call_id: m.tool_call_id, content: "[the same call was made again later; see its newer result]" };
    if (i < keepFrom && m.content.length > FOLD_OLD) return { role: "tool", tool_call_id: m.tool_call_id, content: shorten(m.content, FOLD_OLD) };
    return m;
  });
}

/** A call's arguments with long texts (a whole file written, a big edit) left out,
 *  still as JSON. */
function foldArgs(args: string): string {
  if (args.length <= FOLD_OLD) return args;
  try {
    const v = JSON.parse(args);
    if (!v || typeof v !== "object" || Array.isArray(v)) return args;
    for (const [k, x] of Object.entries(v)) if (typeof x === "string" && x.length > 300) v[k] = `[… ${x.length} characters, left out]`;
    return JSON.stringify(v);
  } catch {
    return args;
  }
}

/** Arguments as the same text however the AI wrote them (spaces, key order). */
function canonical(args: string): string {
  try {
    const v = JSON.parse(args || "{}");
    if (v && typeof v === "object" && !Array.isArray(v)) return JSON.stringify(Object.keys(v).sort().map((k) => [k, v[k]]));
  } catch {
    // Not JSON: as written.
  }
  return args.trim();
}

/** The last resort when even `fit` and a summary aren't enough (one huge tool
 *  result, or a small model): cuts every tool result, the newest too, to an equal
 *  share of what's left. */
export function squeeze(messages: ApiMessage[], room: number): ApiMessage[] {
  const tools = messages.filter((m) => m.role === "tool").length;
  if (!tools) return messages;
  const rest = totalTokens(messages.filter((m) => m.role !== "tool"));
  const chars = Math.max(800, Math.floor(((room - rest) * 4) / tools) - 200);
  return messages.map((m) => (m.role === "tool" ? { role: "tool", tool_call_id: m.tool_call_id, content: shorten(m.content, chars) } : m));
}

/** Where the current turn starts: the last message from the user. Everything before
 *  it can be summed up without breaking a tool call from its result. */
export function turnStart(messages: ApiMessage[]): number {
  for (let i = messages.length - 1; i >= 0; i--) if (messages[i].role === "user") return i;
  return 0;
}

/** The request that sums up earlier turns, as plain text (tool calls written out
 *  short), cut from the front to fit `room` tokens. */
export function summaryRequest(earlier: ApiMessage[], previous: string | null, room: number): ApiMessage[] {
  const lines: string[] = [];
  if (previous) lines.push(`(Summary of what came before)\n${previous}`);
  for (const m of earlier) {
    if (m.role === "user") lines.push(`USER: ${m.content}`);
    else if (m.role === "assistant") {
      if (m.content) lines.push(`ASSISTANT: ${m.content}`);
      for (const tc of m.tool_calls ?? []) lines.push(`TOOL CALL ${tc.name} ${tc.arguments.slice(0, 300)}`);
    } else if (m.role === "tool") lines.push(`TOOL RESULT: ${shorten(m.content, 600)}`);
  }
  const ask =
    "Sum up this conversation between a user and a coding assistant, so the assistant can carry on without it. Keep: what the user wants, decisions made, files read or changed and how, commands run and what came out, what is still open. Leave out chatter. Write it as short notes, in the user's language.";
  let text = lines.join("\n\n");
  const max = Math.max(500, room - tokensOf(ask) - 200) * 4;
  if (text.length > max) text = "[… the start is left out]\n" + text.slice(text.length - max);
  return [
    { role: "system", content: ask },
    { role: "user", content: text },
  ];
}
