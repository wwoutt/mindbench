// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// The phone app's own state (phase 4, steps 6b-6d): its AIs in order, its chats,
// the model replies of the last day (for the free limits) and the sync folder it
// takes keys from and has the computer's conversations in. Kept on the phone only
// (localStorage); keys are not here but on the Rust side (secrets.rs). The phone
// goes on in the computer's conversations themselves: its turns go into the sync
// folder as part of the same conversation (vault.rs `Vault::append`).

import { reactive, watch } from "vue";
import { call, on } from "../lib/bridge";
import { aiLabel, switchReason, type AiEntry } from "../lib/fallback";
import { daysLeft, isGone, noteGone, refreshEndings } from "../lib/modelWatch";
import { t } from "../lib/i18n";
import { randomId } from "../lib/id";
import { budget, fit, squeeze, summaryRequest, totalTokens, turnStart } from "../lib/context";
import type { ApiMessage } from "../lib/direct";
import { memoryPrompt, syncMemory } from "../lib/memory";
import { allRecords, firstWithRoom, limits, limitState, noteLimitError, type UseRecord } from "../lib/limits";
import type { Remote, Step } from "../lib/sync";
import { explainRemote, mirrorRemote } from "../lib/remote";

export interface PhoneMessage {
  role: "user" | "assistant" | "notice";
  content: string;
  /** Which AI wrote it (assistant), e.g. "Groq (openai/gpt-oss-120b)". */
  ai?: string;
  /** Photos with a question, small (photos.ts THUMB_MAX), as data addresses. */
  images?: string[];
  /** The same, for the sync folder (assistant). */
  provider?: string;
  model?: string;
}

export interface PhoneChat {
  id: string;
  title: string;
  updated: number;
  messages: PhoneMessage[];
  /** In the sync folder too (see `shareChat`): the conversation's id there, and how
   *  many of its turns (`turnsIn`) are in it. */
  cid?: string;
  synced?: number;
  /** Deleted on the computer: kept here, not shared again. */
  unshared?: boolean;
}

/** The AIs the phone can talk to itself (chat.rs). */
export const PHONE_PROVIDERS = ["groq", "gemini", "openrouter", "lumoapi", "magnitude"];

const STORE = "mindbench.phone";
const KEEP_MS = 25 * 3_600_000;

interface FromComputer {
  /** The sync folder, as Syncthing put it on the phone; or, with `url`, the
   *  phone's private copy of the folder on a WebDAV server (remote.ts). */
  dir: string;
  url?: string;
  user?: string;
  /** The computer that wrote the shared file, and when; null before the first time. */
  from: string | null;
  ts: number;
  /** Magnitude's address (ai.rs magnitude_base): typed here or from the computer. */
  magnitudeUrl?: string;
}

/** The address to send with chat_* for this provider (only Magnitude has one). */
export const urlFor = (provider: string) => (provider === "magnitude" ? phone.computer.magnitudeUrl || null : null);

/** A summary of the earlier part of a computer conversation, for the free AIs'
 *  small requests: of its first `upto` messages (see `turnsOf`). */
interface Summary {
  upto: number;
  text: string;
}

function load(): { chain: AiEntry[]; chats: PhoneChat[]; records: UseRecord[]; computer: FromComputer; summaries: Record<string, Summary> } {
  const none = { dir: "", from: null, ts: 0 };
  try {
    const v = JSON.parse(localStorage.getItem(STORE) ?? "{}");
    return { chain: v.chain ?? [], chats: v.chats ?? [], records: v.records ?? [], computer: v.computer ?? none, summaries: v.summaries ?? {} };
  } catch {
    return { chain: [], chats: [], records: [], computer: none, summaries: {} };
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
  () => [phone.chain, phone.chats, phone.records, phone.computer, phone.summaries],
  () => {
    const cutoff = Date.now() - KEEP_MS;
    if (phone.records.some((r) => r.ts < cutoff)) phone.records = phone.records.filter((r) => r.ts >= cutoff);
    limits.mine = phone.records;
    const { chain, chats, records, computer, summaries } = phone;
    try {
      localStorage.setItem(STORE, JSON.stringify({ chain, chats, records, computer, summaries }));
    } catch {
      // Full (photos take room): keep only the photos of the newest chat, then retry.
      const newest = Math.max(...chats.map((c) => c.updated));
      for (const c of chats) if (c.updated < newest) for (const m of c.messages) delete m.images;
      try {
        localStorage.setItem(STORE, JSON.stringify({ chain, chats, records, computer, summaries }));
      } catch {
        /* still full: kept in memory until the app closes */
      }
    }
  },
  { deep: true },
);


export function newChat(): PhoneChat {
  const c: PhoneChat = { id: randomId(), title: "", updated: Date.now(), messages: [] };
  phone.chats.unshift(c);
  return phone.chats[0];
}

export function deleteChat(id: string) {
  const c = phone.chats.find((x) => x.id === id);
  phone.chats = phone.chats.filter((x) => x.id !== id);
  // Gone on the computer too, as a conversation deleted there goes everywhere.
  if (c?.cid && phone.computer.dir)
    void call("vault_delete", { ...where(), sessionId: c.id })
      .then(() => freshen(true))
      .catch(() => {});
}

// Pieces of replies coming in, by request id.
const pieces = new Map<string, (text: string) => void>();
let listening: Promise<unknown> | null = null;
const listen = () => (listening ??= on<{ id: string; text: string }>("chat-delta", (p) => pieces.get(p.id)?.(p.text)));

type Done = { model: string; input: number; output: number; cancelled: boolean };

/** What an AI answered, for the sync folder. */
export interface Answer {
  text: string;
  provider: string;
  model: string;
  input: number;
  output: number;
}

/** AIs left after an error, and until when they aren't picked again. */
const parked = new Map<string, number>();
const PARK_MS = 3_600_000;
const key = (e: AiEntry) => `${e.provider}/${e.model}`;

/** Sends `text` in `chat` and streams the answer in. Takes the first AI of the chain
 *  with room left (limits.ts); on a limit or a key problem, moves on to the next.
 *  `historyFor`: what goes to that AI (default: the chat's messages). Null when no
 *  AI answered (a notice in the chat says why). */
export async function send(
  chat: PhoneChat,
  text: string,
  historyFor?: (ai: AiEntry) => Promise<ApiMessage[]>,
  photos: { full: string; thumb: string }[] = [],
): Promise<Answer | null> {
  await listen();
  chat.messages.push({ role: "user", content: text, ...(photos.length ? { images: photos.map((p) => p.thumb) } : {}) });
  chat.title ||= text.slice(0, 60);
  chat.updated = Date.now();
  // Earlier photos as kept (small), this question's as taken.
  let history: ApiMessage[] = chat.messages
    .filter((m) => m.role !== "notice")
    .map((m) => (m.role === "user" ? { role: "user", content: m.content, ...(m.images?.length ? { images: m.images } : {}) } : { role: "assistant", content: m.content }));
  // What Mindbench remembers about the user (memory.ts), read only on the phone.
  const remembered = memoryPrompt(false);
  if (remembered) history.unshift({ role: "system", content: remembered });
  const asked = history[history.length - 1];
  if (photos.length && asked.role === "user") asked.images = photos.map((p) => p.full);
  let from: string | null = null;
  let why: "aiSwitched" | "mobileNoPhotosSwitched" = "aiSwitched";
  // AIs that can't read the photos of this question: skipped for it only.
  const blind = new Set<string>();
  for (;;) {
    const chain = phone.chain;
    // Parked for a while after an error; a model that is gone for good (modelWatch.ts).
    const out = (e: AiEntry) => (parked.get(key(e)) ?? 0) > Date.now() || isGone(e) || blind.has(key(e));
    const i = firstWithRoom(chain, 0, new Date(), (j) => out(chain[j])) ?? chain.findIndex((e) => !out(e));
    if (i === null || i < 0) {
      chat.messages.push({ role: "notice", content: t(blind.size ? "mobileNoPhotoAi" : chain.length ? "mobileAllOut" : "mobileNoAis") });
      return null;
    }
    const ai = chain[i];
    const label = aiLabel(ai);
    if (from) chat.messages.push({ role: "notice", content: t(why, { from, to: label }) });
    chat.messages.push({ role: "assistant", content: "", ai: label });
    const reply = chat.messages[chat.messages.length - 1];
    const id = randomId();
    pieces.set(id, (piece) => (reply.content += piece));
    phone.busy[chat.id] = id;
    try {
      const messages = historyFor ? await historyFor(ai) : history;
      const done = await call<Done>("chat_send", { id, provider: ai.provider, model: ai.model, messages, url: urlFor(ai.provider) });
      phone.records.push({ id: `${chat.id}:${chat.messages.length}`, ts: Date.now(), provider: ai.provider, model: ai.model, input: done.input, output: done.output });
      chat.updated = Date.now();
      Object.assign(reply, { provider: ai.provider, model: done.model || ai.model });
      // A model that goes away soon (OpenRouter's end dates): said once a day.
      const left = daysLeft(ai);
      const warned = `${key(ai)}\n${new Date().toDateString()}`;
      if (left !== null && left <= 14 && !endWarned.has(warned)) {
        endWarned.add(warned);
        chat.messages.push({ role: "notice", content: `${t("aiEnding", { ai: label, days: left })}. ${t("mobileEndingHint")}` });
      }
      return { text: reply.content, provider: ai.provider, model: done.model || ai.model, input: done.input, output: done.output };
    } catch (e) {
      const msg = String(e);
      noteLimitError(ai.provider, ai.model, msg);
      noteGone(ai, msg);
      chat.messages.pop(); // the empty reply
      if (/model-no-images/.test(msg)) {
        // Photos of earlier questions: this one goes on without them.
        if (!photos.length && !historyFor && history.some((m) => m.role === "user" && m.images)) {
          history = history.map((m) => (m.role === "user" ? { role: "user", content: m.content } : m));
          continue;
        }
        blind.add(key(ai));
        from = label;
        why = "mobileNoPhotosSwitched";
        continue;
      }
      if (switchReason(msg) && chain.length > 1) {
        parked.set(key(ai), Date.now() + PARK_MS);
        from = label;
        why = "aiSwitched";
        continue;
      }
      chat.messages.push({ role: "notice", content: `${label}: ${msg}` });
      return null;
    } finally {
      pieces.delete(id);
      delete phone.busy[chat.id];
    }
  }
}

const endWarned = new Set<string>();

/** At the start: which free models are going away (modelWatch.ts), at most once a week. */
export const watchModels = () => refreshEndings(phone.chain);

export function stop(chat: PhoneChat) {
  const id = phone.busy[chat.id];
  if (id) void call("chat_cancel", { id });
}

/** Takes the keys (and with `addAis` the AIs) from the computer's shared file in the
 *  sync folder. Read only: the phone never writes it. `passphrase`: newly typed;
 *  without, the one kept on the phone. Returns how many AIs were added. */
export async function pullFromComputer(passphrase?: string, addAis = true): Promise<number> {
  await freshen(true);
  void syncMemory(phone.computer.dir, "phone", true);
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
  if (added) void watchModels();
  return added;
}

/** Keys changed on the computer: take them again now and then, quietly. */
export function startPulling() {
  const quietly = () => {
    if (phone.computer.dir && phone.computer.from && document.visibilityState === "visible") {
      pullFromComputer(undefined, false).catch(() => {});
      void shareAll();
    }
  };
  quietly();
  document.addEventListener("visibilitychange", quietly);
}

// --- the phone's own chats on the computer -------------------------------------------

/** The turns of a chat as the sync folder has them: questions and answers with text. */
export const turnsIn = (chat: PhoneChat) => chat.messages.filter((m) => m.role !== "notice" && m.content.trim());

const sharing = new Set<string>();

/** A chat begun on the phone goes into the sync folder too, so it shows up with the
 *  computer's chats and can go on there: its first turns start it there
 *  (`vault_start`), later ones are added (`vault_append`). Up to the last answer: a
 *  question without one waits. Quiet: what fails is tried again next time. */
export async function shareChat(chat: PhoneChat): Promise<void> {
  if (!phone.computer.dir || chat.unshared || sharing.has(chat.id) || phone.busy[chat.id]) return;
  const turns = turnsIn(chat);
  const end = turns.map((m) => m.role).lastIndexOf("assistant") + 1;
  const fresh = turns.slice(chat.synced ?? 0, end);
  if (!fresh.length) return;
  const said = fresh.map((m) =>
    m.role === "user" ? { kind: "user", text: m.content } : { kind: "assistant", text: m.content, provider: m.provider ?? "", model: m.model ?? m.ai ?? "" });
  sharing.add(chat.id);
  try {
    await freshen(true);
    if (chat.cid) await call("vault_append", { ...where(), id: chat.cid, said });
    else chat.cid = await call<string>("vault_start", { ...where(), sessionId: chat.id, said });
    chat.synced = end;
    await freshen(true);
  } catch (e) {
    // Offline, no passphrase yet, or busy on the computer: next time.
    if (String(e).includes("sync-gone")) chat.unshared = true;
  } finally {
    sharing.delete(chat.id);
  }
}

/** Takes in what the computer added to a shared chat. */
export async function catchUp(chat: PhoneChat): Promise<void> {
  if (!chat.cid || !phone.computer.dir || sharing.has(chat.id) || phone.busy[chat.id]) return;
  let opened: Opened;
  try {
    opened = await openComputer(chat.cid);
  } catch (e) {
    // Deleted on the computer: the phone keeps its copy, no longer shared.
    if (String(e).includes("sync-gone")) chat.unshared = true;
    return;
  }
  const theirs = opened.steps.filter((s) => (s.kind === "user" || s.kind === "assistant") && s.text.trim());
  const have = chat.synced ?? 0;
  // Only when the phone has nothing of its own waiting: else its turns go first.
  if (theirs.length <= have || turnsIn(chat).length !== have) return;
  for (const s of theirs.slice(have)) chat.messages.push({ role: s.kind as "user" | "assistant", content: s.text });
  chat.synced = theirs.length;
  chat.updated = Date.now();
}

/** All chats with turns not in the sync folder yet. */
export const shareAll = () => Promise.all(phone.chats.map((c) => shareChat(c)));

// --- the computer's conversations (step 6d) ---------------------------------------

export interface ComputerHit {
  title: string;
  snippet: string;
  ts: number;
  remote?: { id: string; device: string; name: string };
}

/** A computer conversation as the sync folder has it now. */
export interface Opened {
  steps: Step[];
  /** Another device running a turn in it right now. */
  busy: string | null;
}

/** The name the phone's turns and busy marks go by on the other devices. */
const where = () => ({ dir: phone.computer.dir, device: t("mobileDeviceName") });
export const browseComputer = () =>
  freshen()
    .then(() => call<Remote[]>("vault_browse", where()))
    // The phone's own chats are on its chats screen already.
    .then((list) => list.filter((r) => !phone.chats.some((c) => c.cid === r.id)));
export const openComputer = (id: string) => freshen().then(() => call<Opened>("vault_open", { ...where(), id }));
export const searchComputer = (query: string) => freshen().then(() => call<ComputerHit[]>("vault_search", { ...where(), query }));

/** With the sync folder on a WebDAV server: how the mirror rounds go. `error` is in
 *  words, `network` says the server couldn't be reached, `since` when it started
 *  going wrong, `last` when a round last worked (all ms). */
export const remoteState = reactive({ error: "", network: false, since: 0, last: 0 });
let lastMirror = 0;

/** With the sync folder on a WebDAV server: brings the phone's copy in step (at
 *  most every 3 seconds unless `now`). Offline the phone goes on with its copy. */
export async function freshen(now = false): Promise<void> {
  const c = phone.computer;
  if (!c.url || (!now && Date.now() - lastMirror < 3_000)) return;
  lastMirror = Date.now();
  try {
    await mirrorRemote(c.url, c.user ?? "", false);
    Object.assign(remoteState, { error: "", network: false, since: 0, last: Date.now() });
  } catch (e) {
    remoteState.error = explainRemote(e) ?? String(e);
    remoteState.network = String(e).startsWith("network:");
    remoteState.since ||= Date.now();
  }
}

/** A computer conversation shown as a chat: its text, with the tools it used as notices. */
export function chatOf(conv: Remote, steps: Step[]): PhoneChat {
  const messages: PhoneMessage[] = [];
  for (const s of steps) {
    if (s.kind === "user" && s.text.trim()) messages.push({ role: "user", content: s.text });
    else if (s.kind === "assistant") {
      if (s.text.trim()) messages.push({ role: "assistant", content: s.text });
      if (s.tools.length) messages.push({ role: "notice", content: `🔧 ${s.tools.join(", ")}` });
    } else if (s.kind === "compaction") messages.push({ role: "notice", content: t("devicesCompacted") });
  }
  return { id: conv.id, title: conv.title || conv.name, updated: conv.ts, messages };
}

/** A computer conversation as chat history: user and assistant text only (tool
 *  calls and their output stay out), one message per turn. */
export function turnsOf(steps: Step[]): ApiMessage[] {
  const turns: { role: "user" | "assistant"; content: string }[] = [];
  for (const s of steps) {
    if ((s.kind !== "user" && s.kind !== "assistant") || !s.text.trim()) continue;
    const last = turns[turns.length - 1];
    if (last?.role === s.kind) last.content += "\n\n" + s.text.trim();
    else turns.push({ role: s.kind, content: s.text.trim() });
  }
  return turns;
}

const ON_PHONE =
  "The user goes on with this conversation on their phone. Here you can't read or change files or run commands: answer from the conversation, and say what to do once they're back at the computer when that needs the files.";

/** Asks `ai` once, without streaming to a chat; the text of its answer. */
async function complete(ai: AiEntry, messages: ApiMessage[], what: string): Promise<string> {
  await listen();
  const id = randomId();
  let text = "";
  pieces.set(id, (piece) => (text += piece));
  try {
    const done = await call<Done>("chat_send", { id, provider: ai.provider, model: ai.model, messages, url: urlFor(ai.provider) });
    phone.records.push({ id: `${what}:${id}`, ts: Date.now(), provider: ai.provider, model: ai.model, input: done.input, output: done.output });
    return done.cancelled ? "" : text.trim();
  } finally {
    pieces.delete(id);
  }
}

/** The last resort when a summary isn't enough or doesn't come: the oldest
 *  messages left out, and a last message too long on its own cut from the front. */
export function cutTo(messages: ApiMessage[], room: number): ApiMessage[] {
  const out = [...messages];
  while (out.length > 1 && totalTokens(out) > room) out.shift();
  const last = out[out.length - 1];
  if (last && totalTokens(out) > room && typeof last.content === "string") {
    const chars = Math.max(1_000, room * 4 - 200);
    out[out.length - 1] = { ...last, content: `[…]\n${last.content.slice(-chars)}` } as ApiMessage;
  }
  return out;
}

/** What goes to `ai` for a turn in a computer conversation: the whole conversation
 *  when it fits that AI's request size (context.ts), else a summary of the earlier
 *  part (made once, by the same AI, and kept) and the rest, as the own engine does. */
export async function historyFor(cid: string, turns: ApiMessage[], ai: AiEntry, ask = complete): Promise<ApiMessage[]> {
  const model = ai.model.trim();
  const size = budget(ai.provider, model, limitState(ai.provider, model, allRecords())?.limit.tpm ?? null);
  for (let round = 0; ; round++) {
    const kept = phone.summaries[cid];
    const summary = kept && kept.upto < turns.length ? kept : undefined;
    const head: ApiMessage[] = [{ role: "system", content: ON_PHONE }];
    if (summary) head.push({ role: "system", content: `Summary of the earlier part of this conversation:\n${summary.text}` });
    const history = turns.slice(summary?.upto ?? 0);
    const room = size - totalTokens(head);
    const r = fit(history, room);
    if (r.fits || round > 0 || turnStart(history) === 0) return [...head, ...(r.fits ? r.messages : cutTo(squeeze(r.messages, room), room))];
    const upto = (summary?.upto ?? 0) + turnStart(history);
    const text = await ask(ai, summaryRequest(turns.slice(summary?.upto ?? 0, upto), summary?.text ?? null, size), `${cid}:summary:${upto}`).catch(() => "");
    if (!text) return [...head, ...cutTo(squeeze(r.messages, room), room)];
    phone.summaries[cid] = { upto, text };
  }
}

/** While the phone's turn runs, the other devices see it as busy (and wait). */
const HEARTBEAT_MS = 20_000;

/** Goes on in a computer conversation: the answer streams into `chat` (see
 *  `chatOf`), then question and answer go into the sync folder as the next turn
 *  of the same conversation. False when nothing was saved; a notice says why. */
export async function sendToComputer(conv: Remote, chat: PhoneChat, text: string): Promise<boolean> {
  const notice = (content: string) => chat.messages.push({ role: "notice", content });
  let opened: Opened;
  try {
    opened = await openComputer(conv.id);
  } catch (e) {
    notice(String(e));
    return false;
  }
  chat.messages = chatOf(conv, opened.steps).messages;
  if (opened.busy) {
    notice(t("syncBusyElsewhere", { device: opened.busy }));
    return false;
  }
  const mark = (on: boolean) =>
    call("vault_busy", { ...where(), sessionId: conv.sessionId, on })
      .then(() => freshen(true))
      .catch(() => {});
  await mark(true);
  const beat = setInterval(() => void mark(true), HEARTBEAT_MS);
  const at = chat.messages.length;
  try {
    const turns: ApiMessage[] = [...turnsOf(opened.steps), { role: "user", content: text }];
    const answer = await send(chat, text, (ai) => historyFor(conv.id, turns, ai));
    if (!answer?.text.trim()) {
      // Nothing to save: the question goes back to the box, the notices stay.
      chat.messages = [...chat.messages.slice(0, at), ...chat.messages.slice(at).filter((m) => m.role === "notice")];
      return false;
    }
    const { provider, model, input, output } = answer;
    const after = await call<Opened>("vault_append", {
      ...where(),
      id: conv.id,
      said: [
        { kind: "user", text },
        { kind: "assistant", text: answer.text, provider, model, input, output },
      ],
    });
    chat.messages = chatOf(conv, after.steps).messages;
    return true;
  } catch (e) {
    const msg = String(e).replace(/^Error: /, "");
    const busy = msg.match(/^sync-busy:(.*)$/);
    notice(t("mobileNotSaved", { error: busy ? t("syncBusyElsewhere", { device: busy[1] }) : msg }));
    return false;
  } finally {
    clearInterval(beat);
    await mark(false);
  }
}
