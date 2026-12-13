// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// A desktop notification when Lumo finishes a long task or asks for permission
// while you are working in another window.

import { inTauri } from "./bridge";
import { settings } from "./settings";

/** Tasks shorter than this don't notify: you are probably still watching. */
export const LONG_TASK_MS = 15_000;

export function appInBackground(): boolean {
  return document.hidden || !document.hasFocus();
}

let allowed: boolean | null = null;

async function permitted(): Promise<boolean> {
  if (allowed !== null) return allowed;
  if (inTauri) {
    const n = await import("@tauri-apps/plugin-notification");
    allowed = (await n.isPermissionGranted()) || (await n.requestPermission()) === "granted";
  } else {
    allowed = "Notification" in window && (Notification.permission === "granted" || (await Notification.requestPermission()) === "granted");
  }
  return allowed;
}

export async function notify(title: string, body: string): Promise<void> {
  if (!settings.notify || !appInBackground()) return;
  try {
    if (!(await permitted())) return;
    if (inTauri) {
      const n = await import("@tauri-apps/plugin-notification");
      n.sendNotification({ title, body });
    } else {
      new Notification(title, { body });
    }
  } catch {
    // Notifications are a nicety: never let them break a session.
  }
}
