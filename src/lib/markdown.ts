// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Markdown as HTML for the chat (Markdown.vue): one parser for all messages, and
// code blocks coloured once. While an answer streams in, the blocks above the last
// one come back unchanged with every piece; colouring them again each time (and
// guessing their language, which tries every language) took most of the time.

import { Marked } from "marked";
import DOMPurify from "dompurify";
import hljs from "highlight.js/lib/common";

const coloured = new Map<string, string>();
const COLOURED_MAX = 300;
/** Guessing a block's language tries them all: not for long blocks. */
const AUTO_MAX = 20_000;

const escape = (s: string) => s.replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);

function colour(text: string, lang: string | undefined): string {
  const key = `${lang ?? ""}\u0000${text}`;
  const hit = coloured.get(key);
  if (hit !== undefined) return hit;
  const language = lang && hljs.getLanguage(lang) ? lang : undefined;
  const html = language ? hljs.highlight(text, { language }).value : text.length <= AUTO_MAX ? hljs.highlightAuto(text).value : escape(text);
  if (coloured.size >= COLOURED_MAX) coloured.delete(coloured.keys().next().value!);
  coloured.set(key, html);
  return html;
}

const marked = new Marked({
  gfm: true,
  breaks: false,
  renderer: {
    code({ text, lang }) {
      const label = lang ? `<span class="code-lang">${DOMPurify.sanitize(lang)}</span>` : "";
      return `<pre class="code">${label}<code class="hljs">${colour(text, lang)}</code></pre>`;
    },
  },
});

/** The HTML for a message's Markdown, without the unsafe parts (DOMPurify). */
export const markdownHtml = (text: string): string => DOMPurify.sanitize(marked.parse(text, { async: false }) as string);

/** Only the parsing and colouring, for tests and measuring (no DOM needed). */
export const markdownRaw = (text: string): string => marked.parse(text, { async: false }) as string;
