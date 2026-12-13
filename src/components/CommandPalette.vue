<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from "vue";
import { t } from "../lib/i18n";

export interface Command {
  id: string;
  label: string;
  /** e.g. "Ctrl+K". */
  keys?: string;
  /** Shown faintly after the label, e.g. a folder. */
  detail?: string;
  run: () => void;
}

const props = defineProps<{ commands: Command[] }>();
const emit = defineEmits<{ close: [] }>();

const query = ref("");
const picked = ref(0);
const input = ref<HTMLInputElement>();
const listEl = ref<HTMLElement>();

/** Every word of the query must appear in the label or detail. */
const shown = computed(() => {
  const words = query.value.toLowerCase().split(/\s+/).filter(Boolean);
  return props.commands.filter((c) => {
    const hay = (c.label + " " + (c.detail ?? "")).toLowerCase();
    return words.every((w) => hay.includes(w));
  });
});

watch(query, () => (picked.value = 0));
watch(picked, () =>
  void nextTick(() => listEl.value?.querySelector(".pal-item.on")?.scrollIntoView({ block: "nearest" })),
);

function runAt(i: number) {
  const c = shown.value[i];
  if (!c) return;
  emit("close");
  c.run();
}

function onKey(e: KeyboardEvent) {
  const n = shown.value.length;
  if (e.key === "Escape") return e.preventDefault(), emit("close");
  if (!n) return;
  if (e.key === "ArrowDown") return e.preventDefault(), (picked.value = (picked.value + 1) % n);
  if (e.key === "ArrowUp") return e.preventDefault(), (picked.value = (picked.value + n - 1) % n);
  if (e.key === "Enter") return e.preventDefault(), runAt(picked.value);
}

onMounted(() => input.value?.focus());
</script>

<template>
  <div class="pal-backdrop" @mousedown.self="emit('close')">
    <div class="palette" role="dialog" aria-modal="true">
      <input ref="input" v-model="query" class="pal-input" :placeholder="t('palettePlaceholder')" @keydown="onKey" />
      <div ref="listEl" class="pal-list" role="listbox">
        <button
          v-for="(c, i) in shown"
          :key="c.id"
          class="pal-item"
          :class="{ on: i === picked }"
          role="option"
          :aria-selected="i === picked"
          @mousemove="picked = i"
          @click="runAt(i)"
        >
          <span class="pal-label">{{ c.label }}</span>
          <span v-if="c.detail" class="pal-detail">{{ c.detail }}</span>
          <span class="spacer" />
          <kbd v-if="c.keys">{{ c.keys }}</kbd>
        </button>
        <p v-if="!shown.length" class="muted small pal-none">{{ t("paletteNone") }}</p>
      </div>
    </div>
  </div>
</template>
