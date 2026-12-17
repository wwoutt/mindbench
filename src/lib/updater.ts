// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Updates from GitHub Releases through Tauri's updater: it reads latest.json of
// the newest release, checks the download's signature against the public key in
// tauri.conf.json, installs it and restarts the app. The portable Windows version
// replaces its own mindbench.exe instead (portable_update.rs), with the same check.

import { reactive } from "vue";
import type { Update } from "@tauri-apps/plugin-updater";
import { call, inTauri, openExternal } from "./bridge";
import { t } from "./i18n";
import { settings } from "./settings";

export const RELEASES_URL = "https://github.com/wwoutt/mindbench/releases";

export const updates = reactive({
  supported: inTauri,
  current: "",
  checking: false,
  /** The newer version on GitHub, if there is one. */
  available: null as null | { version: string; notes: string; date: string },
  /** Download progress 0-1 while installing; null otherwise. */
  progress: null as number | null,
  installing: false,
  error: "",
  checkedAt: 0,
  /** "upToDate" after a check that found nothing. */
  upToDate: false,
  /** The portable Windows version (portable.rs): it replaces its own program
   *  instead of installing one (portable_update.rs). */
  portable: false,
});

let pending: Update | null = null;

export async function loadVersion(): Promise<void> {
  if (!inTauri) return;
  const { getVersion } = await import("@tauri-apps/api/app");
  updates.current = await getVersion();
  updates.portable = await call<boolean>("is_portable").catch(() => false);
}

export async function checkForUpdates(): Promise<void> {
  if (!inTauri || updates.checking || updates.installing) return;
  updates.checking = true;
  updates.error = "";
  try {
    const { check } = await import("@tauri-apps/plugin-updater");
    const u = await check();
    pending = u;
    updates.available = u ? { version: u.version, notes: u.body ?? "", date: u.date ?? "" } : null;
    updates.upToDate = !u;
    updates.checkedAt = Date.now();
  } catch (e) {
    updates.error = String(e);
  } finally {
    updates.checking = false;
  }
}

/** Downloads and installs the update, then restarts Mindbench. Running agents are
 * stopped by the restart; their sessions stay saved by Lumo Code. */
export async function installUpdate(): Promise<void> {
  if (updates.portable) return installPortable();
  if (!pending || updates.installing) return;
  updates.installing = true;
  updates.error = "";
  updates.progress = 0;
  let total = 0;
  let done = 0;
  try {
    await pending.downloadAndInstall((ev) => {
      if (ev.event === "Started") total = ev.data.contentLength ?? 0;
      else if (ev.event === "Progress") {
        done += ev.data.chunkLength;
        updates.progress = total ? Math.min(1, done / total) : null;
      } else if (ev.event === "Finished") updates.progress = 1;
    });
    const { relaunch } = await import("@tauri-apps/plugin-process");
    await relaunch();
  } catch (e) {
    updates.error = String(e);
    updates.installing = false;
    updates.progress = null;
  }
}

/** The portable version: the new mindbench.exe in place of this one (installing
 *  would put a second, installed copy next to it); then it starts and this quits. */
async function installPortable(): Promise<void> {
  if (!updates.available || updates.installing) return;
  updates.installing = true;
  updates.error = "";
  updates.progress = 0;
  const { listen } = await import("@tauri-apps/api/event");
  const stop = await listen<{ done: number; total: number }>("portable-update-progress", (e) => {
    updates.progress = e.payload.total ? Math.min(1, e.payload.done / e.payload.total) : null;
  });
  try {
    await call("portable_update_install", { version: updates.available.version });
  } catch (e) {
    const code = String(e);
    updates.error = code.startsWith("update-no-write")
      ? t("updatePortableNoWrite")
      : code === "update-bad-signature" || code === "update-bad-zip"
        ? t("apkBadSignature")
        : code;
    updates.installing = false;
    updates.progress = null;
  } finally {
    stop();
  }
}

/** By hand, when updating itself didn't work (a folder it may not write in). */
export const downloadPortable = () => openExternal(`${RELEASES_URL}/latest`);

/** Checks shortly after start and every 6 hours, unless switched off. */
export function startUpdateChecks(): void {
  if (!inTauri) return;
  void loadVersion();
  const tick = () => settings.autoUpdate && void checkForUpdates();
  setTimeout(tick, 8_000);
  setInterval(tick, 6 * 60 * 60 * 1000);
}
