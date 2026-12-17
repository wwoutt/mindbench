// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Calls into the Rust side. In the app that is Tauri's invoke/listen. When the UI
// runs in an ordinary browser during development (`npm run dev:browser`), the same
// commands go to tools/dev-bridge.mjs over HTTP instead, so the UI can be tried and
// screenshotted without a desktop window.

import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export const inTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
const DEV_BRIDGE = "http://127.0.0.1:1421";

export async function call<T>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
  if (inTauri) return invoke<T>(cmd, args);
  const res = await fetch(`${DEV_BRIDGE}/invoke`, { method: "POST", body: JSON.stringify({ cmd, args }) });
  if (!res.ok) throw await res.text();
  return (await res.json()) as T;
}

/** Where an MCP tool's page is served (mcp.rs, the `mcpapp` protocol). */
export const mcpAppUrl = (id: string) => (inTauri ? convertFileSrc(id, "mcpapp") : `/mcpapp/${id}`);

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

/** Opens a web address in the browser, or a file with its default program (an
 *  editor for code). Programs and scripts are shown in their folder instead. */
export async function openExternal(target: string): Promise<void> {
  if (!inTauri) return void window.open(target, "_blank");
  if (/^https?:\/\//.test(target)) {
    const { openUrl } = await import("@tauri-apps/plugin-opener");
    return openUrl(target);
  }
  return call("open_path", { path: target });
}

/** Shows a file in the file manager. */
export async function revealPath(path: string): Promise<void> {
  if (!inTauri) return;
  const { revealItemInDir } = await import("@tauri-apps/plugin-opener");
  return revealItemInDir(path);
}

/** Saves text through a save dialog (a download in the browser). Returns where, or
 *  null when cancelled. */
export async function saveTextFile(name: string, contents: string): Promise<string | null> {
  if (inTauri) return call<string | null>("save_text_file", { name, contents });
  const a = document.createElement("a");
  a.href = URL.createObjectURL(new Blob([contents], { type: "text/markdown" }));
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 1000);
  return name;
}
