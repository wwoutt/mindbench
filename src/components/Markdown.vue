<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<script setup lang="ts">
import { computed } from "vue";
import { Marked } from "marked";
import DOMPurify from "dompurify";
import hljs from "highlight.js/lib/common";
import { openExternal } from "../lib/bridge";

const props = defineProps<{ text: string }>();

const marked = new Marked({
  gfm: true,
  breaks: false,
  renderer: {
    code({ text, lang }) {
      const language = lang && hljs.getLanguage(lang) ? lang : undefined;
      const html = language
        ? hljs.highlight(text, { language }).value
        : hljs.highlightAuto(text).value;
      const label = lang ? `<span class="code-lang">${DOMPurify.sanitize(lang)}</span>` : "";
      return `<pre class="code">${label}<code class="hljs">${html}</code></pre>`;
    },
  },
});

const html = computed(() => DOMPurify.sanitize(marked.parse(props.text, { async: false }) as string));

function onClick(e: MouseEvent) {
  const a = (e.target as HTMLElement).closest("a");
  if (!a) return;
  e.preventDefault();
  const href = a.getAttribute("href");
  if (href && /^https?:\/\//.test(href)) void openExternal(href);
}
</script>

<template>
  <div class="md" v-html="html" @click="onClick" />
</template>
