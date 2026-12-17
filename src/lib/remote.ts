// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// The sync folder on a WebDAV server (src-tauri/src/remote.rs), for the computer
// (sync.ts) and the phone (mobile/phone.ts): the rest of Mindbench works on a
// private local copy, which a *mirror* round keeps in step with the server.

import { call } from "./bridge";
import { t, type Key } from "./i18n";

export interface Mirrored {
  up: number;
  down: number;
  deleted_here: number;
  deleted_there: number;
}

/** The local copy of the server folder `url`: the sync folder for the rest. */
export const remoteDir = (url: string) => call<string>("remote_dir", { url });

/** Tries the server folder with this password; when it works, keeps the password
 *  in the keyring and returns the local copy's folder. */
export async function connectRemote(url: string, user: string, password: string): Promise<string> {
  await call("remote_check", { url, user, password });
  await call("remote_password_set", { password });
  return remoteDir(url);
}

export const forgetRemote = () => call("remote_password_set", { password: "" });

/** One mirror round. `pushOnly`: only send what is new here, without listing the
 *  server. `seed`: an earlier sync folder whose files go along the first time. */
export const mirrorRemote = (url: string, user: string, pushOnly: boolean, seed?: string) =>
  call<Mirrored>("remote_mirror", { url, user, pushOnly, seed: seed || null });

/** Plain http sends the password readable to anyone on the network on the way. */
export function plainHttp(url: string): boolean {
  try {
    const u = new URL(url.trim());
    return u.protocol === "http:" && !["localhost", "127.0.0.1", "[::1]"].includes(u.hostname);
  } catch {
    return false;
  }
}

const ERRORS: Record<string, Key> = {
  "remote-bad-url": "remoteBadUrl",
  "remote-denied": "remoteDenied",
  "remote-full": "remoteFull",
  "remote-not-stored": "remoteNotStored",
  "remote-bad-answer": "remoteBadAnswer",
  "remote-not-folder": "remoteNotFolder",
};

/** A readable reason for one of remote.rs's error codes; null for other errors. */
export function explainRemote(e: unknown): string | null {
  const code = String(e);
  if (ERRORS[code]) return t(ERRORS[code]);
  if (code.startsWith("remote-http-")) return t("remoteHttp", { code: code.slice(12) });
  if (code.startsWith("network:")) return t("remoteNetwork");
  return null;
}
