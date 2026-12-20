// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Tools of the own engine besides the project tools (engine.ts) and MCP (mcp.ts), in
// Chat and Code alike: skills (lib.rs skill_read), reading web pages and searching
// the web (web.rs). All of them only read; none is asked first.

import { call } from "./bridge";
import type { ToolSpec } from "./direct";
import { forget, memory, remember } from "./memory";

export interface SkillInfo {
  name: string;
  description: string;
  path: string;
  scope: string;
}

export const SKILL_TOOL = "skill";
export const WEB_FETCH = "web_fetch";
export const WEB_SEARCH = "web_search";
export const REMEMBER = "remember";
export const FORGET = "forget";
const NAMES = new Set([SKILL_TOOL, WEB_FETCH, WEB_SEARCH, REMEMBER, FORGET]);

export const isBuiltin = (name: string): boolean => NAMES.has(name);

const SKILL_SPEC: ToolSpec = {
  type: "function",
  function: {
    name: SKILL_TOOL,
    description:
      "Load one of the user's skills (listed in the instructions) before a task it is for, then follow it. `file`: another file of that skill.",
    parameters: {
      type: "object",
      properties: { name: { type: "string" }, file: { type: "string", description: "E.g. reference/forms.md" } },
      required: ["name"],
    },
  },
};

const WEB_SPECS: ToolSpec[] = [
  {
    type: "function",
    function: {
      name: WEB_SEARCH,
      description: "Search the web: titles, addresses, snippets. For recent events or facts you aren't sure of; read a page with web_fetch.",
      parameters: { type: "object", properties: { query: { type: "string" } }, required: ["query"] },
    },
  },
  {
    type: "function",
    function: {
      name: WEB_FETCH,
      description: "Read a web page as text. Long pages in parts: `start` gives the next.",
      parameters: { type: "object", properties: { url: { type: "string" }, start: { type: "integer" } }, required: ["url"] },
    },
  },
];

const MEMORY_SPECS: ToolSpec[] = [
  {
    type: "function",
    function: {
      name: REMEMBER,
      description: "Remember a short, lasting fact about the user for later conversations (on all their devices).",
      parameters: { type: "object", properties: { fact: { type: "string", description: "One fact, e.g. \"Prefers answers in Dutch\"" } }, required: ["fact"] },
    },
  },
  {
    type: "function",
    function: {
      name: FORGET,
      description: "Forget a remembered fact, by its id (the [id] before it).",
      parameters: { type: "object", properties: { id: { type: "string" } }, required: ["id"] },
    },
  },
];

/** The tools for these skills and, with `web`, the web tools; the memory tools
 *  when memory is on. */
export function builtinSpecs(skills: SkillInfo[], web: boolean): ToolSpec[] {
  return [...(skills.length ? [SKILL_SPEC] : []), ...(web ? WEB_SPECS : []), ...(memory.on ? MEMORY_SPECS : [])];
}

/** The list of skills for the instructions (names and what each is for), at most
 *  `maxChars` long: past that only names, and past that only how many more. */
/** A prompt template (`/name` in the menu), not a skill for the AI. */
export const isPrompt = (s: SkillInfo) => s.scope.startsWith("prompt");

export function skillsPrompt(all: SkillInfo[], maxChars = 6_000): string {
  const skills = all.filter((s) => !isPrompt(s));
  if (!skills.length) return "";
  let out = `The user's skills. When a task fits one, load it with the ${SKILL_TOOL} tool first and follow it:`;
  let i = 0;
  for (; i < skills.length; i++) {
    const line = `\n- ${skills[i].name}: ${(skills[i].description || "").replace(/\s+/g, " ").slice(0, 160)}`;
    if (out.length + line.length > maxChars) break;
    out += line;
  }
  if (i === skills.length) return out;
  let names = "\nMore skills (by name):";
  for (; i < skills.length; i++) {
    const name = ` ${skills[i].name},`;
    if (out.length + names.length + name.length + 24 > maxChars) break;
    names += name;
  }
  if (names.endsWith(",")) out += names.slice(0, -1);
  return i < skills.length ? `${out}\n(and ${skills.length - i} more)` : out;
}

/** A question that starts with "/<skill>" (the / menu): the skill's text, to go
 *  with it, so it works with AIs without tools too. Else "". */
export async function withSkill(cwd: string, text: string, skills: SkillInfo[]): Promise<string> {
  const m = /^\/([\w.:-]+)(?:\s|$)/.exec(text.trim());
  // A prompt template first, as in Lumo Code; its $ARGUMENTS is the rest of the line.
  const template = m && skills.find((s) => s.name === m[1] && isPrompt(s));
  if (template) {
    const body = await call<string>("skill_read", { cwd: cwd || null, name: template.name, file: null, prompt: true }).catch(() => null);
    const args = text.trim().slice(m[0].length).trim();
    return body === null ? "" : `--- The user's prompt template "/${template.name}" (do what it asks)\n${body.replaceAll("$ARGUMENTS", args)}`;
  }
  const skill = m && skills.find((s) => s.name === m[1] && !isPrompt(s));
  if (!skill) return "";
  const body = await call<string>("skill_read", { cwd: cwd || null, name: skill.name, file: null }).catch(() => null);
  return body === null ? "" : `--- The skill "${skill.name}" (follow it for this question)\n${body}`;
}

interface Page {
  url: string;
  title: string;
  text: string;
  next: number | null;
}

interface Hit {
  title: string;
  url: string;
  snippet: string;
}

/** Runs one of these tools; the text goes back to the AI. */
export async function runBuiltin(cwd: string, name: string, args: Record<string, unknown>): Promise<string> {
  try {
    if (name === REMEMBER) {
      if (!memory.on) return "error: memory is off";
      const r = remember(String(args.fact ?? ""));
      if (typeof r !== "string") return `Remembered [${r.id}].`;
      return r === "known" ? "Already remembered." : r === "full" ? "error: memory is full; forget something first" : "error: empty fact";
    }
    if (name === FORGET) return forget(String(args.id ?? "").replace(/[[\]]/g, "")) ? "Forgotten." : "error: no fact with that id";
    if (name === SKILL_TOOL) return await call<string>("skill_read", { cwd: cwd || null, name: String(args.name ?? ""), file: args.file ? String(args.file) : null });
    if (name === WEB_SEARCH) {
      const hits = await call<Hit[]>("web_search", { query: String(args.query ?? "") });
      return hits.length ? hits.map((h, i) => `${i + 1}. ${h.title}\n${h.url}\n${h.snippet}`).join("\n\n") : "(nothing found)";
    }
    if (name === WEB_FETCH) {
      const start = Number(args.start);
      const p = await call<Page>("web_fetch", { url: String(args.url ?? ""), start: Number.isFinite(start) && start > 0 ? Math.floor(start) : null });
      const more = p.next !== null ? `\n\n(More: call ${WEB_FETCH} with start ${p.next}.)` : "";
      return `${p.title ? `# ${p.title}\n` : ""}${p.url}\n\n${p.text || "(no text)"}${more}`;
    }
  } catch (e) {
    return `error: ${String((e as Error)?.message ?? e)}`;
  }
  return `error: unknown tool ${name}`;
}

/** The tool card's title and kind (ACP). */
export function describeBuiltin(name: string, args: Record<string, unknown>): { title: string; kind: string } {
  if (name === SKILL_TOOL) return { title: `Skill ${args.name ?? ""}${args.file ? ` · ${args.file}` : ""}`, kind: "read" };
  if (name === WEB_SEARCH) return { title: String(args.query ?? ""), kind: "search" };
  if (name === REMEMBER) return { title: `🧠 ${args.fact ?? ""}`, kind: "other" };
  if (name === FORGET) return { title: `🧠 ✕ ${args.id ?? ""}`, kind: "other" };
  return { title: String(args.url ?? ""), kind: "fetch" };
}
