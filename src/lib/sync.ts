// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Conversations across devices, through a folder the user syncs themselves
// (Syncthing, Nextcloud, a network share). This computer's Lumo Code sessions are
// copied into <folder>/<device>/; the other devices' sessions there are shown read
// only. Only session files go into the folder, never keys or sign-in data.

import { reactive } from "vue";
import { call } from "./bridge";
import { saveSettings, settings, type Settings } from "./settings";
import { restartAll } from "./agent";
import { modelLists } from "./ai";

export interface Remote {
  device: string;
  cwd: string;
  sessionId: string;
  title: string;
  ts: number;
  /** The file, relative to the sync folder. */
  path: string;
}

export interface Step {
  kind: "user" | "assistant" | "tool" | "compaction";
  text: string;
  tools: string[];
  error: boolean;
  ts: number;
}

export const sync = reactive({
  busy: false,
  /** When the last copy finished, in ms. */
  last: null as number | null,
  copied: 0,
  total: 0,
  /** An error code from the Rust side (sync-missing, …) or a message. */
  error: "",
  /** Settings and keys shared, encrypted: a passphrase is set on this device. */
  sharing: false,
  /** Who wrote the shared settings last, and when (ms). */
  sharedFrom: null as string | null,
  sharedTs: 0,
  shareError: "",
});

/** The settings shared between devices. Paths (sync folder, lumo, projects) and
 *  the device name stay per device. */
const SHARED = [
  "provider", "model", "backups", "autoSwitch", "privacy", "localOnly", "webSearch",
  "reasoning", "fullReplies", "notify", "autoUpdate", "dailyBudget", "weeklyBudget",
] as const satisfies readonly (keyof Settings)[];
/** The ones that change how Lumo Code starts: taking them over restarts it. */
const LAUNCH = ["provider", "model", "backups", "privacy", "localOnly", "webSearch", "reasoning", "fullReplies"];
const APPLIED = "mindbench.sharedApplied";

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
  } catch (e) {
    sync.shareError = String(e);
  }
}

/** Sets the passphrase on this device (empty: stop sharing) and shares at once.
 *  A device that shared before (a changed passphrase) takes over what is there
 *  if the new passphrase opens it, and otherwise writes with the new one: the
 *  file still has the old passphrase. A device joining only takes over, so a
 *  typo can't overwrite what the other devices shared. */
export async function setPassphrase(passphrase: string): Promise<void> {
  const change = sync.sharing && !!passphrase && !!localStorage.getItem(APPLIED);
  await call("share_passphrase_set", { passphrase });
  sync.sharing = !!passphrase;
  sync.shareError = "";
  if (!passphrase) {
    sync.sharedFrom = null;
    return;
  }
  if (change) {
    await shareRound();
    if (sync.shareError === "sync-wrong-passphrase") await shareRound(true);
    return;
  }
  localStorage.removeItem(APPLIED); // take over what the other devices shared first
  await shareRound();
}

let skipCwd: string | null = null;
let timer: ReturnType<typeof setInterval> | undefined;

/** This device's folder name: the one set in Settings, or the computer's name
 *  with four random characters, since many computers share a default name
 *  ("fedora", "bazzite") and two devices with one name can't see each other. */
export async function deviceName(): Promise<string> {
  if (!settings.deviceName.trim()) {
    const base = await call<string>("device_name").catch(() => "computer");
    const tag = [...crypto.getRandomValues(new Uint8Array(2))].map((b) => b.toString(16).padStart(2, "0")).join("");
    settings.deviceName = `${base.slice(0, 34)}-${tag}`; // names are cut at 40
    saveSettings();
  }
  return settings.deviceName.trim();
}

/** Copies this computer's new and grown conversations into the sync folder. */
export async function pushNow(): Promise<void> {
  if (!settings.syncDir.trim() || sync.busy) return;
  sync.busy = true;
  try {
    const r = await call<{ copied: number; total: number }>("sync_push", { dir: settings.syncDir, device: await deviceName(), skipCwd });
    Object.assign(sync, { copied: r.copied, total: r.total, last: Date.now(), error: "" });
    await shareRound();
  } catch (e) {
    sync.error = String(e);
  } finally {
    sync.busy = false;
  }
}

/** Copies at start and then every minute; the copy only touches files that changed. */
export function startSync(planCheckDir: string | null): void {
  skipCwd = planCheckDir;
  void call<boolean>("share_passphrase_has").then((has) => {
    sync.sharing = has;
    void pushNow();
  }, () => void pushNow());
  clearInterval(timer);
  timer = setInterval(() => void pushNow(), 60_000);
}

export async function listRemotes(): Promise<Remote[]> {
  if (!settings.syncDir.trim()) return [];
  return call<Remote[]>("sync_list", { dir: settings.syncDir, device: await deviceName() });
}

export function readRemote(path: string): Promise<Step[]> {
  return call<Step[]>("sync_read", { dir: settings.syncDir, path });
}
