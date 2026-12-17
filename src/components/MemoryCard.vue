<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<!-- Memory across conversations (memory.ts): on/off, the facts, adding and forgetting. -->
<script setup lang="ts">
import { computed, ref } from "vue";
import { t } from "../lib/i18n";
import { facts, forget, MAX_FACT, memory, remember } from "../lib/memory";

/** `synced`: memory goes along with sync (null: don't say, the phone). */
const props = defineProps<{ readOnly?: boolean; synced?: boolean | null }>();
const draft = ref("");
const note = ref("");
const list = computed(() => [...facts()].reverse());

function add() {
  const r = remember(draft.value);
  note.value = typeof r === "string" ? (r === "empty" ? "" : t(r === "known" ? "memoryKnown" : "memoryFull")) : "";
  if (typeof r !== "string") draft.value = "";
}
</script>

<template>
  <div class="card memory">
    <h2>🧠 {{ t("memoryTitle") }}</h2>
    <label class="check"><input v-model="memory.on" type="checkbox" /> {{ t("memoryOn") }}</label>
    <p class="muted small">{{ t(props.readOnly ? "memoryHintPhone" : "memoryHint") }}</p>
    <template v-if="memory.on">
      <p v-if="!list.length" class="muted small">{{ t("memoryEmpty") }}</p>
      <ul v-else class="facts">
        <li v-for="f in list" :key="f.id">
          <span>{{ f.text }}</span>
          <button v-if="!props.readOnly" class="icon-btn small" :aria-label="t('memoryForget')" :title="t('memoryForget')" @click="forget(f.id)">✕</button>
        </li>
      </ul>
      <form v-if="!props.readOnly" class="row add" @submit.prevent="add">
        <input v-model="draft" :maxlength="MAX_FACT" :placeholder="t('memoryAddHint')" />
        <button class="btn small-btn" :disabled="!draft.trim()">{{ t("memoryAdd") }}</button>
      </form>
      <p v-if="note" class="bad small">{{ note }}</p>
      <p v-if="props.synced !== null && props.synced !== undefined" class="muted small">{{ props.synced ? t("memorySynced") : t("memoryLocal") }}</p>
      <p v-if="memory.error" class="bad small">{{ memory.error }}</p>
    </template>
  </div>
</template>

<style scoped>
.facts { list-style: none; padding: 0; margin: 8px 0; display: flex; flex-direction: column; gap: 4px; }
.facts li { display: flex; justify-content: space-between; align-items: center; gap: 8px; padding: 4px 8px; border: 1px solid var(--line); border-radius: 6px; }
.add { gap: 8px; }
.add input { flex: 1; }
</style>
