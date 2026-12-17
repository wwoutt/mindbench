// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// One line on how sync is doing, the same on the computer and the phone:
// "Gesynct, 12 s geleden", or what is wrong and since when.

import { ref } from "vue";
import { lang, t, type Key } from "./i18n";
import { explainRemote } from "./remote";
import { sync } from "./sync";

/** The clock the status lines run on; ticks every few seconds while one is shown. */
export const now = ref(Date.now());
let users = 0;
let timer: ReturnType<typeof setInterval> | null = null;
/** Call while a status line is on screen; the returned function stops it again. */
export function tickStatus(): () => void {
  users++;
  timer ??= setInterval(() => (now.value = Date.now()), 5_000);
  now.value = Date.now();
  return () => {
    if (--users === 0 && timer) {
      clearInterval(timer);
      timer = null;
    }
  };
}

const clock = (ms: number) => new Date(ms).toLocaleTimeString(lang.value, { hour: "2-digit", minute: "2-digit" });

/** "12 s geleden", "4 min geleden", or a time of day for anything older. */
export function ago(ms: number, at = now.value): string {
  const s = Math.max(0, Math.round((at - ms) / 1000));
  if (s < 60) return t("agoSeconds", { n: Math.max(s, 1) });
  if (s < 3600) return t("agoMinutes", { n: Math.floor(s / 60) });
  return t("agoAt", { time: clock(ms) });
}

export type Status = { ok: boolean; text: string } | null;

/** The line to show. `error` is already in words; `since` is when it started. */
export function statusLine(last: number | null, error: string, since: number, network: boolean, at = now.value): Status {
  if (error) {
    // A short hiccup isn't news; one that lasts says since when.
    const lasting = since && at - since >= 60_000;
    if (network) return { ok: false, text: lasting ? t("syncUnreachableSince", { time: clock(since) }) : t("syncUnreachable") };
    return { ok: false, text: lasting ? `${error} ${t("syncErrorSince", { time: clock(since) })}` : error };
  }
  return last ? { ok: true, text: t("syncedAgo", { ago: ago(last, at) }) } : null;
}

const SYNC_ERRORS: Record<string, Key> = {
  "sync-missing": "syncMissing",
  "sync-not-absolute": "syncNotAbsolute",
  "sync-overlaps-lumo": "syncOverlaps",
  "sync-wrong-passphrase": "shareWrongPassphrase",
  "sync-passphrase-short": "sharePassphraseShort",
  "sync-bad-file": "shareBadFile",
  "sync-no-passphrase": "shareNoPassphrase",
  "sync-gone": "syncGone",
  "sync-not-yours": "peopleNotYours",
};
/** A sync error code (Rust side or WebDAV) in words. */
export const explainSync = (code: string) => (SYNC_ERRORS[code] ? t(SYNC_ERRORS[code]) : (explainRemote(code) ?? code));

/** The computer's line, from the rounds in sync.ts. */
export const desktopStatus = (): Status =>
  statusLine(sync.last, sync.error ? explainSync(sync.error) : "", sync.errorSince, sync.error.startsWith("network:"));
