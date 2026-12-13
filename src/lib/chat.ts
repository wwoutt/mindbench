// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Chats without a project: Lumo Code in a folder of Mindbench's own, read-only
// (`--mode plan`, so it changes no files) and with the `minimal` harness, whose
// short prompt sets no coding rules.

import { call } from "./bridge";

export const CHAT_ARGS = ["--harness", "minimal", "--mode", "plan"];

let dir: Promise<string> | null = null;

export function chatDir(): Promise<string> {
  dir ??= call<string>("chat_dir");
  return dir;
}
