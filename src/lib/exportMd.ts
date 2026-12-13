// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// A conversation as Markdown, for "Export conversation".

import { diffLines } from "diff";
import type { Item } from "./transcript";

export interface ExportLabels {
  you: string;
  lumo: string;
  thought: string;
  tool: string;
  folder: string;
  exported: string;
}

function fence(text: string, lang = ""): string {
  const longest = Math.max(2, ...(text.match(/`+/g) ?? []).map((m) => m.length));
  const f = "`".repeat(longest + 1);
  return `${f}${lang}\n${text.replace(/\n$/, "")}\n${f}`;
}

/** Only the changed lines of a diff, with - and +. */
function changedLines(oldText: string | null | undefined, newText: string): string {
  const out: string[] = [];
  for (const part of diffLines(oldText ?? "", newText)) {
    if (!part.added && !part.removed) continue;
    for (const line of part.value.replace(/\n$/, "").split("\n")) out.push((part.added ? "+" : "-") + line);
  }
  return out.join("\n");
}

export function toMarkdown(title: string, cwd: string | null, items: Item[], l: ExportLabels, now = new Date()): string {
  const out: string[] = [`# ${title}`, ""];
  if (cwd) out.push(`${l.folder}: \`${cwd}\`  `);
  out.push(`${l.exported}: ${now.toISOString().slice(0, 16).replace("T", " ")}`, "");
  for (const it of items) {
    switch (it.type) {
      case "user": {
        out.push(`## ${l.you}`, "", it.text);
        if (it.attachments?.length) out.push("", ...it.attachments.map((a) => `- 📎 ${a.name}`));
        out.push("");
        break;
      }
      case "agent":
        out.push(`## ${l.lumo}`, "", it.text, "");
        break;
      case "thought":
        out.push(`<details><summary>${l.thought}</summary>`, "", it.text, "", "</details>", "");
        break;
      case "tool": {
        const status = it.tool.status ? ` (${it.tool.status})` : "";
        out.push(`**${l.tool}:** ${it.tool.title}${status}`, "");
        for (const c of it.tool.content) {
          if (c.type === "diff") out.push(`\`${c.path}\``, "", fence(changedLines(c.oldText, c.newText), "diff"), "");
        }
        break;
      }
      case "error":
        out.push(`> ⚠ ${it.text}`, "");
        break;
      case "notice":
        out.push(`> ${it.title}${it.description ? ": " + it.description : ""}`, "");
        break;
    }
  }
  return out.join("\n").replace(/\n{3,}/g, "\n\n").trim() + "\n";
}

/** A file name from a title: letters, digits and dashes. */
export function exportFileName(title: string): string {
  const slug = title.toLowerCase().normalize("NFKD").replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "").slice(0, 60);
  return (slug || "conversation") + ".md";
}
