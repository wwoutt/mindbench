// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// The phone app's own state (phase 4, steps 6b-6d): its AIs in order, its chats,
// the model replies of the last day (for the free limits) and the sync folder it
// takes keys from and reads the computer's conversations in (never writes). Kept on the phone only (localStorage); keys are not here but on
// the Rust side (secrets.rs).

import { reactive, watch } from "vue";
import { call, on } from "../lib/bridge";
import { aiLabel, switchReason, type AiEntry } from "../lib/fallback";
import { t } from "../lib/i18n";
import { firstWithRoom, limits, noteLimitError, type UseRecord } from "../lib/limits";
import type { Remote, Step } from "../lib/sync";

export interface PhoneMessage {
  role: "user" | "assistant" | "notice";
  content: string;
  /** Which AI wrote it (assistant), e.g. "Groq (openai/gpt-oss-120b)". */
  ai?: string;
}

export interface PhoneChat {
  id: string;
  title: string;
  updated: number;
  messages: PhoneMessage[];
}

/** The AIs the phone can talk to itself (chat.rs). */
export const PHONE_PROVIDERS = ["groq", "gemini", "openrouter", "magnitude"];

const STORE = "mindbench.phone";
const KEEP_MS = 25 * 3_600_000;

interface FromComputer {
  /** The sync folder, as Syncthing put it on the phone. */
  dir: string;
  /** The computer that wrote the shared file, and when; null before the first time. */
  from: string | null;
  ts: number;
  /** Magnitude's address (ai.rs magnitude_base): typed here or from the computer. */
  magnitudeUrl?: string;
}

/** The address to send with chat_* for this provider (only Magnitude has one). */
export const urlFor = (provider: string) => (provider === "magnitude" ? phone.computer.magnitudeUrl || null : null);

function load(): { chain: AiEntry[]; chats: PhoneChat[]; records: UseRecord[]; computer: FromComputer } {
  const none = { dir: "", from: null, ts: 0 };
  try {
    const v = JSON.parse(localStorage.getItem(STORE) ?? "{}");
    return { chain: v.chain ?? [], chats: v.chats ?? [], records: v.records ?? [], computer: v.computer ?? none };
  } catch {
    return { chain: [], chats: [], records: [], computer: none };
  }
}

export const phone = reactive({
  ...load(),
  /** A reply is coming in, per chat id. */
  busy: {} as Record<string, string>,
});

// The free limits count this phone's replies (limits.ts).
limits.mine = phone.records;

watch(
  () => [phone.chain, phone.chats, phone.records, phone.computer],
  () => {
    const cutoff = Date.now() - KEEP_MS;
    if (phone.records.some((r) => r.ts < cutoff)) phone.records = phone.records.filter((r) => r.ts >= cutoff);
    limits.mine = phone.records;
    localStorage.setItem(STORE, JSON.stringify({ chain: phone.chain, chats: phone.chats, records: phone.records, computer: phone.computer }));
  },
  { deep: true },
);

const randomId = () => [...crypto.getRandomValues(new Uint8Array(8))].map((b) => b.toString(16).padStart(2, "0")).join("");

export function newChat(): PhoneChat {
  const c: PhoneChat = { id: randomId(), title: "", updated: Date.now(), messages: [] };
  phone.chats.unshift(c);
  return phone.chats[0];
}

export function deleteChat(id: string) {
  phone.chats = phone.chats.filter((c) => c.id !== id);
}

// Pieces of replies coming in, by request id.
const pieces = new Map<string, (text: string) => void>();
let listening = false;

/** AIs left after an error, and until when they aren't picked again. */
const parked = new Map<string, number>();
const PARK_MS = 3_600_000;
const key = (e: AiEntry) => `${e.provider}/${e.model}`;

/** Sends `text` in `chat` and streams the answer in. Takes the first AI of the chain
 *  with room left (limits.ts); on a limit or a key problem, moves on to the next. */
export async function send(chat: PhoneChat, text: string): Promise<void> {
  if (!listening) {
    listening = true;
    await on<{ id: string; text: string }>("chat-delta", (p) => pieces.get(p.id)?.(p.text));
  }
  chat.messages.push({ role: "user", content: text });
  chat.title ||= text.slice(0, 60);
  chat.updated = Date.now();
  const history = chat.messages.filter((m) => m.role !== "notice").map((m) => ({ role: m.role, content: m.content }));
  let from: string | null = null;
  for (;;) {
    const chain = phone.chain;
    const i =
      firstWithRoom(chain, 0, new Date(), (j) => (parked.get(key(chain[j])) ?? 0) > Date.now()) ??
      chain.findIndex((e) => (parked.get(key(e)) ?? 0) <= Date.now());
    if (i === null || i < 0) {
      chat.messages.push({ role: "notice", content: t(chain.length ? "mobileAllOut" : "mobileNoAis") });
      return;
    }
    const ai = chain[i];
    const label = aiLabel(ai);
    if (from) chat.messages.push({ role: "notice", content: t("aiSwitched", { from, to: label }) });
    chat.messages.push({ role: "assistant", content: "", ai: label });
    const reply = chat.messages[chat.messages.length - 1];
    const id = randomId();
    pieces.set(id, (piece) => (reply.content += piece));
    phone.busy[chat.id] = id;
    try {
      const done = await call<{ model: string; input: number; output: number; cancelled: boolean }>("chat_send", {
        id,
        provider: ai.provider,
        model: ai.model,
        messages: history,
        url: urlFor(ai.provider),
      });
      phone.records.push({ id: `${chat.id}:${chat.messages.length}`, ts: Date.now(), provider: ai.provider, model: ai.model, input: done.input, output: done.output });
      chat.updated = Date.now();
      return;
    } catch (e) {
      const msg = String(e);
      noteLimitError(ai.provider, ai.model, msg);
      chat.messages.pop(); // the empty reply
      if (switchReason(msg) && chain.length > 1) {
        parked.set(key(ai), Date.now() + PARK_MS);
        from = label;
        continue;
      }
      chat.messages.push({ role: "notice", content: `${label}: ${msg}` });
      return;
    } finally {
      pieces.delete(id);
      delete phone.busy[chat.id];
    }
  }
}

export function stop(chat: PhoneChat) {
  const id = phone.busy[chat.id];
  if (id) void call("chat_cancel", { id });
}

/** Takes the keys (and with `addAis` the AIs) from the computer's shared file in the
 *  sync folder. Read only: the phone never writes it. `passphrase`: newly typed;
 *  without, the one kept on the phone. Returns how many AIs were added. */
export async function pullFromComputer(passphrase?: string, addAis = true): Promise<number> {
  const r = await call<{ settings: Record<string, unknown>; from: string; ts: number }>("share_pull", {
    dir: phone.computer.dir,
    passphrase: passphrase ?? null,
  });
  phone.computer.from = r.from;
  phone.computer.ts = r.ts;
  const s = r.settings as { provider?: string; model?: string; backups?: AiEntry[]; magnitudeUrl?: string };
  // The computer's address for Magnitude: best a tunnel's https one, that works away from home too.
  if (s.magnitudeUrl) phone.computer.magnitudeUrl = s.magnitudeUrl;
  if (!addAis) return 0;
  const theirs = [{ provider: s.provider ?? "", model: s.model ?? "" }, ...(s.backups ?? [])]
    .map((e) => ({ provider: e.provider, model: (e.model ?? "").trim() }))
    .filter((e) => PHONE_PROVIDERS.includes(e.provider) && e.model);
  let added = 0;
  for (const e of theirs)
    if (!phone.chain.some((x) => x.provider === e.provider && x.model === e.model)) {
      phone.chain.push(e);
      added++;
    }
  return added;
}

/** Keys changed on the computer: take them again now and then, quietly. */
export function startPulling() {
  const quietly = () => {
    if (phone.computer.dir && phone.computer.from && document.visibilityState === "visible")
      pullFromComputer(undefined, false).catch(() => {});
  };
  quietly();
  document.addEventListener("visibilitychange", quietly);
}

// --- the computer's conversations (step 6d) ---------------------------------------

/** The name the phone's own (local) vault state goes by; it writes nothing shared. */
const PHONE_DEVICE = "phone";

export interface ComputerHit {
  title: string;
  snippet: string;
  ts: number;
  remote?: { id: string; device: string; name: string };
}

const where = () => ({ dir: phone.computer.dir, device: PHONE_DEVICE });
export const browseComputer = () => call<Remote[]>("vault_browse", where());
export const readComputer = (id: string) => call<Step[]>("vault_read", { ...where(), id });
export const searchComputer = (query: string) => call<ComputerHit[]>("vault_search", { ...where(), query });

/** How much of a computer conversation goes along as context: the free AIs allow
 *  only a few thousand tokens a minute (Groq: 8000), so the newest ~12000 characters. */
const CONTEXT_CHARS = 12_000;

/** The messages of a computer conversation as chat history: user and assistant
 *  text only (tool calls and their output stay out), one message per turn, the
 *  newest within CONTEXT_CHARS, starting with a question. */
export function historyOf(steps: Step[]): { messages: PhoneMessage[]; dropped: number } {
  const turns: PhoneMessage[] = [];
  for (const s of steps) {
    if ((s.kind !== "user" && s.kind !== "assistant") || !s.text.trim()) continue;
    const last = turns[turns.length - 1];
    if (last?.role === s.kind) last.content += "\n\n" + s.text.trim();
    else turns.push({ role: s.kind, content: s.text.trim() });
  }
  let i = turns.length;
  for (let size = 0; i > 0 && size + turns[i - 1].content.length <= CONTEXT_CHARS; i--) size += turns[i - 1].content.length;
  if (i === turns.length && i > 0) i--; // one long last turn still goes
  while (i < turns.length && turns[i].role !== "user") i++;
  return { messages: turns.slice(i), dropped: i };
}

/** Starts a phone chat that goes on from a computer conversation. */
export function continueOnPhone(conv: Remote, steps: Step[]): PhoneChat {
  const { messages, dropped } = historyOf(steps);
  const c = newChat();
  c.title = conv.title;
  c.messages.push({ role: "notice", content: t(dropped ? "mobileContinuedPart" : "mobileContinued", { device: conv.device, n: dropped }) });
  for (const m of messages) c.messages.push(m.role === "assistant" ? { ...m, ai: `Lumo Code · ${conv.device}` } : m);
  return c;
}
