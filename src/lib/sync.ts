// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Conversations, settings and keys across devices, through a folder the user
// syncs themselves (Syncthing, Nextcloud, a network share), all encrypted with
// the user's passphrase. Every few seconds a round writes out what this device's
// conversations gained and takes in what the other devices' gained (vault.rs), so
// a conversation can be continued on any device: the same conversation, not a copy.
// Settings and keys go in a file of their own (share.rs).

import { reactive, watch } from "vue";
import { call } from "./bridge";
import { shareLimits } from "./limits";
import { projects, saveSettings, settings, type Settings } from "./settings";
import { agents, restartAll, turnHooks, type SessionView } from "./agent";
import { modelLists } from "./ai";
import { t } from "./i18n";
import { randomId } from "./id";
import { mirrorRemote } from "./remote";
import { roundEvery } from "./pace";
import { syncMemory } from "./memory";

/** A conversation from a project that has no folder on this device yet. */
export interface Remote {
  id: string;
  sessionId: string;
  device: string;
  /** "chat", "git:<remote>" or "dir:<name>": the same on every device. */
  project: string;
  name: string;
  cwd: string;
  title: string;
  ts: number;
}

/** A branch of a conversation that lost to a newer one (two devices went on at once). */
export interface Fork {
  file: string;
  title: string;
  ts: number;
}

export interface Step {
  kind: "user" | "assistant" | "tool" | "compaction";
  text: string;
  tools: string[];
  error: boolean;
  ts: number;
}

interface Tick {
  pushed: number;
  total: number;
  changed: { sessionId: string; cwd: string }[];
  busy: { sessionId: string; device: string }[];
  others: { sessionId: string; device: string }[];
  unmapped: Remote[];
  forks: Fork[];
  forked: number;
  /** Session files taken away: deleted on some device. */
  deleted: { sessionId: string; cwd: string }[];
}

export const sync = reactive({
  busy: false,
  /** When the last round finished, in ms. */
  last: null as number | null,
  total: 0,
  /** An error code from the Rust side (sync-missing, sync-no-passphrase, …) or a message. */
  error: "",
  /** When the rounds started going wrong (ms); 0 while they work. */
  errorSince: 0,
  /** A passphrase is set on this device: sync is on. */
  sharing: false,
  /** Who wrote the shared settings last, and when (ms). */
  sharedFrom: null as string | null,
  sharedTs: 0,
  shareError: "",
  /** Conversations another device is working on now: session id → device. */
  remoteBusy: {} as Record<string, string>,
  /** Conversations whose last turn was on another device: session id → device. */
  lastOn: {} as Record<string, string>,
  /** Session id → when it last got turns from another device (ms), for open views to reload. */
  changedAt: {} as Record<string, number>,
  unmapped: [] as Remote[],
  forks: [] as Fork[],
  /** How many people use the sync folder, each in their own space (people.rs),
   *  and whether this device's passphrase opens one. */
  people: { count: 0, mine: false },
});

// Since when it goes wrong: set on the first failed round, cleared by a good one.
watch(
  () => sync.error,
  (e) => (sync.errorSince = e ? sync.errorSince || Date.now() : 0),
);

/** Who uses the sync folder (people.rs sync_people). */
export async function loadPeople(): Promise<void> {
  if (!settings.syncDir) return void (sync.people = { count: 0, mine: false });
  try {
    sync.people = await call<{ count: number; mine: boolean }>("sync_people", { dir: settings.syncDir });
  } catch {
    sync.people = { count: 0, mine: false };
  }
}

/** The settings shared between devices. Paths (sync folder, lumo, projects) and
 *  the device name stay per device. */
const SHARED = [
  "provider", "model", "mainUse", "backups", "autoSwitch", "freeFirst", "paidUse", "bySize", "privacy", "localOnly", "webSearch",
  "reasoning", "fullReplies", "notify", "autoUpdate", "dailyBudget", "weeklyBudget", "magnitudeUrl",
] as const satisfies readonly (keyof Settings)[];
/** The ones that change how Lumo Code starts: taking them over restarts it. */
const LAUNCH = ["provider", "model", "backups", "freeFirst", "privacy", "localOnly", "webSearch", "reasoning", "fullReplies"];
const APPLIED = "mindbench.sharedApplied";
const HEARTBEAT_MS = 20_000;

function sharedSettings(): Record<string, unknown> {
  return Object.fromEntries(SHARED.map((k) => [k, settings[k]]));
}

interface Shared {
  settings: Record<string, unknown> | null;
  from: string | null;
  ts: number;
  wrote: boolean;
}

/** Takes over newer settings and keys from another device, then shares this
 *  device's if they changed. Keys never pass through here: Rust moves them
 *  between the keyring and the encrypted file. */
async function shareRound(force = false): Promise<void> {
  if (!sync.sharing) return;
  try {
    const since = Number(localStorage.getItem(APPLIED) ?? 0);
    const r = await call<Shared>("share_sync", { dir: settings.syncDir, device: await deviceName(), settings: sharedSettings(), since, force });
    if (r.settings) {
      const before = JSON.stringify(LAUNCH.map((k) => settings[k as keyof Settings]));
      for (const k of SHARED) if (k in r.settings) (settings as Record<string, unknown>)[k] = r.settings[k];
      saveSettings();
      for (const k of Object.keys(modelLists)) delete modelLists[k]; // keys may have changed
      if (JSON.stringify(LAUNCH.map((k) => settings[k as keyof Settings])) !== before) restartAll();
    }
    if (r.settings || r.wrote) localStorage.setItem(APPLIED, String(r.ts));
    Object.assign(sync, { sharedFrom: r.from, sharedTs: r.ts, shareError: "" });
    void syncMemory(settings.syncDir, await deviceName());
  } catch (e) {
    sync.shareError = String(e);
  }
}

/** Sets the passphrase on this device (empty: stop syncing) and syncs at once.
 *  A device that synced before (a changed passphrase) takes over what is there
 *  if the new passphrase opens it, and otherwise writes with the new one: the
 *  files still have the old passphrase. A device joining only takes over, so a
 *  typo can't overwrite what the other devices shared. */
/** Sets this device's passphrase. In a sync folder others use too, it says whose
 *  space this is; `newPerson` makes a space of your own (people.rs). */
export async function setPassphrase(passphrase: string, newPerson = false): Promise<void> {
  const change = sync.sharing && !!passphrase && !!localStorage.getItem(APPLIED) && !newPerson;
  try {
    await call("share_passphrase_set", { passphrase, dir: settings.syncDir || null, device: await deviceName(), newPerson });
  } finally {
    void loadPeople();
  }
  sync.sharing = !!passphrase;
  sync.shareError = "";
  sync.error = "";
  if (!passphrase) {
    sync.sharedFrom = null;
    return;
  }
  if (change) {
    await shareRound();
    if (sync.shareError === "sync-wrong-passphrase") await shareRound(true);
  } else {
    localStorage.removeItem(APPLIED); // take over what the other devices shared first
    await shareRound();
  }
  await syncNow();
  void shareLimits();
}

let skipCwd: string | null = null;
let chatCwd: string | null = null;
let timer: ReturnType<typeof setInterval> | undefined;
let running: Promise<void> | null = null;
/** The local step of a round (vault_tick), which writes the conversation files. */
let ticking: Promise<unknown> | null = null;
/** When the last round started, and the last sign of activity (pace.ts). */
let lastRound = 0;
/** When the last round ended well. */
let lastDone = 0;
/** A turn waits for a whole round (the server's part included) only when the last
 *  one is older than this; else only for the local step. */
const FRESH_MS = 10_000;
let lastActivity = Date.now();
const active = () => (lastActivity = Date.now());
/** Turns running here, per session (a switch to the next AI nests a turn). */
const turns = new Map<string, number>();
const heartbeats = new Map<string, ReturnType<typeof setInterval>>();

/** This device's name: the one set in Settings, or the computer's name with four
 *  random characters, since many computers share a default name ("fedora"). */
export async function deviceName(): Promise<string> {
  if (!settings.deviceName.trim()) {
    const base = await call<string>("device_name").catch(() => "computer");
    settings.deviceName = `${base.slice(0, 34)}-${randomId(2)}`; // names are cut at 40
    saveSettings();
  }
  return settings.deviceName.trim();
}

/** The project folders here, with the project key for the ones linked by hand. */
function places(): { path: string; key?: string }[] {
  const byPath = new Map<string, string>();
  for (const [key, path] of Object.entries(settings.projectLinks)) byPath.set(path, key);
  return projects.list.map((path) => (byPath.has(path) ? { path, key: byPath.get(path) } : { path }));
}

function loadedHere(id: string): SessionView[] {
  return [...agents.values()].flatMap((a) => (a.sessions.has(id) ? [a.sessions.get(id)!] : []));
}

function apply(r: Tick): void {
  const touched = new Set<string>();
  for (const c of r.changed) {
    touched.add(c.cwd);
    // Lumo Code must read the file again before the next turn (see agent.ts).
    for (const s of loadedHere(c.sessionId)) if (!s.busy) s.loaded = false;
    sync.changedAt[c.sessionId] = Date.now();
  }
  // Another device is at it: keep looking often for a while.
  if (r.changed.length || r.deleted?.length) active();
  // Deleted on another device: gone from the lists here, and closed if open.
  for (const d of r.deleted ?? []) for (const a of agents.values()) a.forget(d.sessionId);
  // New conversations from elsewhere show up in their project's list.
  for (const cwd of touched) void agents.get(cwd)?.listSessions().catch(() => {});
  sync.remoteBusy = Object.fromEntries(r.busy.map((b) => [b.sessionId, b.device]));
  sync.lastOn = Object.fromEntries(r.others.map((b) => [b.sessionId, b.device]));
  sync.unmapped = r.unmapped;
  sync.forks = r.forks;
  Object.assign(sync, { total: r.total, last: Date.now(), error: "" });
}

/** One round: write out what changed here, take in what changed elsewhere. */
export function syncNow(): Promise<void> {
  if (running) return running;
  if (!settings.syncDir.trim() || !sync.sharing) return Promise.resolve();
  sync.busy = true;
  lastRound = Date.now();
  running = (async () => {
    try {
      // On a WebDAV server: take in what changed there first, and after the round
      // send what it wrote here at once (remote.ts).
      if (settings.syncUrl) {
        await mirrorRemote(settings.syncUrl, settings.syncUser, false, settings.syncSeed);
        if (settings.syncSeed) {
          settings.syncSeed = "";
          saveSettings();
        }
      }
      const device = await deviceName();
      const args = { places: places(), chat: chatCwd, skip: skipCwd, locked: [...turns.keys()] };
      ticking = call<Tick>("vault_tick", { dir: settings.syncDir, device, args });
      try {
        apply((await ticking) as Tick);
      } finally {
        ticking = null;
      }
      await shareRound();
      if (settings.syncUrl) await mirrorRemote(settings.syncUrl, settings.syncUser, true);
      lastDone = Date.now();
    } catch (e) {
      sync.error = String(e);
    } finally {
      sync.busy = false;
      running = null;
    }
  })();
  return running;
}

/** Deletes a conversation on the other devices too (with sync on): a mark in the
 *  sync folder; each device takes its file away in its next round (vault.rs). */
export async function deleteEverywhere(id: string): Promise<void> {
  if (!settings.syncDir.trim() || !sync.sharing) return;
  await call("vault_delete", { dir: settings.syncDir, device: await deviceName(), sessionId: id });
  if (settings.syncUrl) void syncNow();
}

function markBusy(id: string, on: boolean): void {
  if (!settings.syncDir.trim() || !sync.sharing) return;
  void deviceName()
    .then((device) => call("vault_busy", { dir: settings.syncDir, device, sessionId: id, on }))
    // On a server, the other devices should see the mark at once.
    .then(async () => {
      if (settings.syncUrl && on) await mirrorRemote(settings.syncUrl, settings.syncUser, true);
    })
    .catch(() => {});
}

// Before a turn: the file mustn't be touched while Lumo Code writes, so wait for a
// round's local step; and for the whole round (what the server has) only when the
// last one is a while ago: rounds come every few seconds while you are at it, so
// waiting for the server each time would only hold up the answer. Refuse while
// another device is at it.
turnHooks.before = async (s) => {
  active();
  const n = turns.get(s.id) ?? 0;
  if (n === 0) {
    if (Date.now() - lastDone > FRESH_MS) await running;
    else await ticking?.catch(() => {});
    if (sync.remoteBusy[s.id]) return t("syncBusyElsewhere", { device: sync.remoteBusy[s.id] });
    markBusy(s.id, true);
    heartbeats.set(s.id, setInterval(() => markBusy(s.id, true), HEARTBEAT_MS));
  }
  turns.set(s.id, n + 1);
  return null;
};

turnHooks.after = (s) => {
  active();
  const n = (turns.get(s.id) ?? 1) - 1;
  if (n > 0) return void turns.set(s.id, n);
  turns.delete(s.id);
  clearInterval(heartbeats.get(s.id));
  heartbeats.delete(s.id);
  markBusy(s.id, false);
  void syncNow(); // hand the finished turn over at once
};

/** Starts syncing: a round at once, then often while you are at it and less when
 *  it's quiet (pace.ts), and at once when the window comes back. */
export function startSync(planCheckDir: string | null, chatDir: string | null): void {
  skipCwd = planCheckDir;
  chatCwd = chatDir;
  // A folder saved as "~/…" before Mindbench understood that: the real path now.
  if (settings.syncDir.trim().startsWith("~"))
    void call<string>("path_expand", { path: settings.syncDir }).then((p) => {
      settings.syncDir = p;
      saveSettings();
    }, () => {});
  void call<boolean>("share_passphrase_has").then(
    (has) => {
      sync.sharing = has;
      void syncNow();
      void shareLimits();
    },
    () => {},
  );
  clearInterval(timer);
  timer = setInterval(() => {
    if (running) return;
    const every = roundEvery({
      now: Date.now(),
      lastActivity,
      idleSec: settings.syncIdle,
      hidden: document.visibilityState === "hidden",
      othersBusy: Object.keys(sync.remoteBusy).length > 0,
    });
    if (Date.now() - lastRound >= every) void syncNow();
  }, 1_000);
  if (!listening) {
    listening = true;
    for (const ev of ["keydown", "pointerdown"]) window.addEventListener(ev, active, { passive: true });
    document.addEventListener("visibilitychange", onVisible);
  }
}

let listening = false;
function onVisible() {
  if (document.visibilityState !== "visible") return;
  active();
  void syncNow();
}

// During development a hot reload replaces this module: stop the old one's rounds,
// or two loops would each take half of the changes.
import.meta.hot?.dispose(() => {
  clearInterval(timer);
  for (const ev of ["keydown", "pointerdown"]) window.removeEventListener(ev, active);
  document.removeEventListener("visibilitychange", onVisible);
});

/** Links a project from another device to a folder here; its conversations follow. */
export async function linkProject(project: string, folder: string): Promise<void> {
  const links = Object.fromEntries(Object.entries(settings.projectLinks).filter(([, p]) => p !== folder));
  settings.projectLinks = { ...links, [project]: folder };
  saveSettings();
  if (!projects.list.includes(folder)) projects.list.unshift(folder);
  await syncNow();
}

export async function readRemote(id: string): Promise<Step[]> {
  return call<Step[]>("vault_read", { dir: settings.syncDir, device: await deviceName(), id });
}

/** Searches the conversations from projects with no folder here, in the sync folder. */
export async function searchRemote<T>(query: string): Promise<T[]> {
  if (!settings.syncDir.trim() || !sync.sharing) return [];
  return call<T[]>("vault_search", { dir: settings.syncDir, device: await deviceName(), query });
}

export async function readFork(file: string): Promise<Step[]> {
  return call<Step[]>("vault_fork_read", { dir: settings.syncDir, device: await deviceName(), file });
}

export async function deleteFork(file: string): Promise<void> {
  await call("vault_fork_delete", { dir: settings.syncDir, device: await deviceName(), file });
  sync.forks = sync.forks.filter((f) => f.file !== file);
}
