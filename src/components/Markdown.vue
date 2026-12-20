<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<script setup lang="ts">
import { computed, onBeforeUnmount, shallowRef, watch } from "vue";
import { openExternal } from "../lib/bridge";
import { markdownHtml } from "../lib/markdown";

const props = defineProps<{ text: string }>();

// While an answer streams in, it is laid out at most every RENDER_MS instead of for
// each piece: a long answer comes in hundreds of pieces, and each layout does all of
// it again. The last piece always shows.
const RENDER_MS = 80;
const shown = shallowRef(props.text);
let timer: ReturnType<typeof setTimeout> | null = null;
let lastAt = 0;
function show() {
  timer = null;
  lastAt = performance.now();
  shown.value = props.text;
}
watch(
  () => props.text,
  () => {
    if (timer !== null) return;
    const wait = RENDER_MS - (performance.now() - lastAt);
    if (wait <= 0) show();
    else timer = setTimeout(show, wait);
  },
);
onBeforeUnmount(() => timer !== null && clearTimeout(timer));

const html = computed(() => markdownHtml(shown.value));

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
