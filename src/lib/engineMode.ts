// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Whether Mindbench runs without Lumo Code (direct.ts), on its own so that light
// modules (usage.ts) can ask without loading the engine.

import { reactive } from "vue";

/** Whether chats and Code run without Lumo Code (set at start when it isn't found). */
export const engine = reactive({ direct: false });

/** Whether to use the own engine: chosen, or "auto" without Lumo Code. Choosing
 *  Lumo Code without it installed shows that it's missing. */
export const useDirect = (choice: string, lumoFound: boolean) => choice === "mindbench" || (choice !== "lumo" && !lumoFound);

/** The AIs Mindbench can talk to itself (chat.rs `direct`). */
export const DIRECT_PROVIDERS = ["groq", "gemini", "openrouter", "openai", "lumoapi", "magnitude", "ollama", "lmstudio"];
