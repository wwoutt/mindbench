import { describe, expect, it } from "vitest";
import { Marked } from "marked";
import hljs from "highlight.js/lib/common";
import { markdownRaw } from "./markdown";

// An answer with six code blocks without a language, streamed in pieces of 20 characters.
// Kept small: the old way takes seconds on a slow CI runner.
const code = "function add(a, b) {\n  const total = a + b; // sum\n  return total;\n}\n".repeat(6);
const answer = Array.from({ length: 6 }, (_, i) => `## Step ${i}\n\nWhat happens here, with **stress**.\n\n\`\`\`\n${code}\`\`\`\n`).join("\n");
const pieces = Array.from({ length: Math.ceil(answer.length / 20) }, (_, i) => answer.slice(0, (i + 1) * 20));

describe("markdown while an answer streams in", () => {
  it("gives the same HTML as colouring every block again", () => {
    const old = new Marked({ gfm: true, renderer: { code: ({ text }) => `<pre class="code"><code class="hljs">${hljs.highlightAuto(text).value}</code></pre>` } });
    for (const text of [answer, answer.slice(0, 1234)]) expect(markdownRaw(text)).toBe(old.parse(text, { async: false }));
  });

  it("takes a fraction of the time", () => {
    const old = new Marked({ gfm: true, renderer: { code: ({ text }) => `<pre><code>${hljs.highlightAuto(text).value}</code></pre>` } });
    let t = performance.now();
    for (const p of pieces) old.parse(p, { async: false });
    const before = performance.now() - t;
    // Pieces about every 20 ms, laid out at most every 80 ms: every fourth, and the last.
    t = performance.now();
    pieces.forEach((p, i) => (i % 4 === 3 || i === pieces.length - 1) && markdownRaw(p));
    const after = performance.now() - t;
    console.log(`streamed answer of ${answer.length} characters in ${pieces.length} pieces: ${before.toFixed(0)} ms before, ${after.toFixed(0)} ms now`);
    expect(after).toBeLessThan(before / 4);
  }, 30_000);
});
