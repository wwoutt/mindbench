// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// How often to look for what the other devices wrote. Nothing tells Mindbench when
// another device writes (neither Syncthing nor a WebDAV server sends word), so it
// looks now and then: often while you are at it, rarely when it's quiet, so a
// server, a battery and a data plan aren't used for nothing. What this device
// writes goes out at once after each answer anyway (sync.ts turnHooks.after).

/** Fast rounds go on this long after the last sign of activity. */
export const ACTIVE_MS = 2 * 60_000;
/** The round time while active. */
export const FAST_MS = 2_000;
/** In the background, rounds come at most this often. */
export const HIDDEN_MS = 2 * 60_000;
/** The choices for the quiet round time, in seconds (Settings › Other devices). */
export const IDLE_CHOICES = [10, 30, 60, 300];
export const IDLE_DEFAULT = 30;

export interface Pace {
  now: number;
  /** Last typing, click, answer, or change from another device (ms). */
  lastActivity: number;
  /** The quiet round time, in seconds. */
  idleSec: number;
  /** The window isn't visible. */
  hidden: boolean;
  /** Another device is running a turn: its answer should show soon. */
  othersBusy: boolean;
  fastMs?: number;
}

/** Milliseconds between two rounds now. */
export function roundEvery(p: Pace): number {
  const fast = p.fastMs ?? FAST_MS;
  const idle = Math.max((p.idleSec > 0 ? p.idleSec : IDLE_DEFAULT) * 1000, fast);
  if (p.hidden) return Math.max(idle, HIDDEN_MS);
  if (p.othersBusy || p.now - p.lastActivity < ACTIVE_MS) return fast;
  return idle;
}
