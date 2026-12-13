// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Calls into the Rust side. In the app that is Tauri's invoke/listen. When the UI
// runs in an ordinary browser during development (`npm run dev:browser`), the same
// commands go to tools/dev-bridge.mjs over HTTP instead, so the UI can be tried and
// screenshotted without a desktop window.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
const DEV_BRIDGE = "http://127.0.0.1:1421";

export async function call<T>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
  if (inTauri) return invoke<T>(cmd, args);
  const res = await fetch(`${DEV_BRIDGE}/invoke`, { method: "POST", body: JSON.stringify({ cmd, args }) });
  if (!res.ok) throw await res.text();
  return (await res.json()) as T;
}

let source: EventSource | null = null;

export async function on<T>(event: string, cb: (payload: T) => void): Promise<void> {
  if (inTauri) {
    await listen<T>(event, (e) => cb(e.payload));
    return;
  }
  source ??= new EventSource(`${DEV_BRIDGE}/events`);
  source.addEventListener(event, (m) => cb(JSON.parse((m as MessageEvent).data) as T));
}

export async function pickFolder(): Promise<string | null> {
  if (inTauri) {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const dir = await open({ directory: true, multiple: false });
    return typeof dir === "string" ? dir : null;
  }
  return window.prompt("Folder path") || null;
}

/** Lumo's own chat site, in a window of its own (a browser tab during development). */
export async function openLumoChat(): Promise<void> {
  if (inTauri) return call("open_lumo_chat");
  window.open("https://lumo.proton.me/", "_blank");
}

export async function openExternal(target: string): Promise<void> {
  const { openPath, openUrl } = await import("@tauri-apps/plugin-opener");
  if (!inTauri) return void window.open(target, "_blank");
  return /^https?:\/\//.test(target) ? openUrl(target) : openPath(target);
}
