// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// The phone app's updates from Mindbench's GitHub releases (src-tauri/src/apk_update.rs):
// look for a newer release now and then, and on a tap download it, check that it is
// Mindbench's own (signed with the update key and the same Android certificate) and
// hand it to Android's installer, which asks the user to confirm.

import { reactive } from "vue";
import { call, inTauri, on } from "../lib/bridge";
import { t } from "../lib/i18n";

export const apkUpdate = reactive({
  current: "",
  /** The newer version, if a release has one with a phone app in it. */
  available: null as null | { version: string; notes: string },
  checking: false,
  installing: false,
  /** 0-1 while downloading. */
  progress: null as number | null,
  /** Android's "Install unknown apps" still has to be allowed for Mindbench. */
  needsPermission: false,
  error: "",
});

type Found = { current: string; version: string; notes: string; available: boolean };

/** What the Rust side's error codes mean to the user. */
export function explainUpdateError(e: unknown): string {
  const s = String(e);
  const known: Record<string, string> = {
    "update-bad-signature": t("apkBadSignature"),
    "update-other-signer": t("apkBadSignature"),
    "update-other-app": t("apkBadSignature"),
    "update-not-newer": t("apkNotNewer"),
    "update-unreadable": t("apkUnreadable"),
  };
  return known[s] ?? (s.startsWith("network:") ? t("apkNetwork") : s);
}

let lastCheck = 0;

export async function checkApkUpdate(force = false): Promise<void> {
  if (apkUpdate.checking || apkUpdate.installing) return;
  if (!force && Date.now() - lastCheck < 6 * 60 * 60 * 1000) return;
  lastCheck = Date.now();
  apkUpdate.checking = true;
  apkUpdate.error = "";
  try {
    const f = await call<Found>("android_update_check");
    apkUpdate.current = f.current;
    apkUpdate.available = f.available ? { version: f.version, notes: f.notes } : null;
  } catch (e) {
    // Offline is normal on a phone: only a check the user asked for says so.
    if (force) apkUpdate.error = explainUpdateError(e);
  } finally {
    apkUpdate.checking = false;
  }
}

export async function installApkUpdate(): Promise<void> {
  const v = apkUpdate.available?.version;
  if (!v || apkUpdate.installing) return;
  apkUpdate.installing = true;
  apkUpdate.error = "";
  apkUpdate.progress = 0;
  try {
    const r = await call<string>("android_update_install", { version: v });
    apkUpdate.needsPermission = r === "needs-permission";
  } catch (e) {
    apkUpdate.error = explainUpdateError(e);
  } finally {
    apkUpdate.installing = false;
    apkUpdate.progress = null;
  }
}

/** Looks shortly after start and, at most every 6 hours, when the app comes back. */
export function startApkUpdateChecks(): void {
  if (!inTauri) return;
  void on<{ done: number; total: number }>("apk-update-progress", (p) => {
    apkUpdate.progress = p.total ? Math.min(1, p.done / p.total) : null;
  });
  setTimeout(() => void checkApkUpdate(), 8_000);
  document.addEventListener("visibilitychange", () => document.visibilityState === "visible" && void checkApkUpdate());
}
