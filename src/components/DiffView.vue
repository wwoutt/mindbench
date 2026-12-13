<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<script setup lang="ts">
import { computed } from "vue";
import { diffLines } from "diff";

const props = defineProps<{ path: string; oldText?: string | null; newText: string }>();

interface Line {
  sign: "+" | "-" | " ";
  text: string;
}

/** Changed lines with up to 3 lines of context around them; long unchanged stretches fold to "…". */
const lines = computed<(Line | null)[]>(() => {
  const all: Line[] = [];
  for (const part of diffLines(props.oldText ?? "", props.newText)) {
    const sign = part.added ? "+" : part.removed ? "-" : " ";
    const rows = part.value.replace(/\n$/, "").split("\n");
    for (const text of rows) all.push({ sign, text });
  }
  const keep = all.map((l) => l.sign !== " ");
  const near = all.map((_, i) => keep.slice(Math.max(0, i - 3), i + 4).some(Boolean));
  const out: (Line | null)[] = [];
  all.forEach((l, i) => {
    if (near[i]) out.push(l);
    else if (out[out.length - 1] !== null) out.push(null);
  });
  return out;
});

const stats = computed(() => {
  let add = 0, del = 0;
  for (const l of lines.value) if (l?.sign === "+") add++; else if (l?.sign === "-") del++;
  return { add, del };
});
</script>

<template>
  <div class="diff">
    <div class="diff-head">
      <span class="diff-path">{{ path }}</span>
      <span class="diff-add">+{{ stats.add }}</span>
      <span class="diff-del">−{{ stats.del }}</span>
    </div>
    <div class="diff-body">
      <template v-for="(l, i) in lines" :key="i">
        <div v-if="l === null" class="diff-gap">…</div>
        <div v-else class="diff-line" :class="{ add: l.sign === '+', del: l.sign === '-' }">
          <span class="diff-sign">{{ l.sign }}</span><span class="diff-text">{{ l.text }}</span>
        </div>
      </template>
    </div>
  </div>
</template>
