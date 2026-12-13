<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<script setup lang="ts">
import { computed, ref } from "vue";
import { call, inTauri, openExternal, revealPath } from "../lib/bridge";
import { isReverted, markReverted, relativePath, sessionChanges, type FileChange } from "../lib/changes";
import { t } from "../lib/i18n";
import type { Item } from "../lib/transcript";

const props = defineProps<{ items: Item[]; cwd: string }>();
const emit = defineEmits<{ close: [] }>();

const files = computed(() => sessionChanges(props.items));
const asking = ref<string | null>(null);
const errors = ref<Record<string, string>>({});

async function revert(f: FileChange) {
  asking.value = null;
  errors.value = { ...errors.value, [f.path]: "" };
  try {
    await call("revert_file", { cwd: props.cwd, path: f.path, expected: f.latest, original: f.original });
    markReverted(f);
  } catch (e) {
    errors.value = { ...errors.value, [f.path]: e === "changed-since" ? t("changeChangedSince") : String(e) };
  }
}
</script>

<template>
  <aside class="changes-panel">
    <div class="changes-head">
      <strong>{{ t("changes") }}</strong>
      <span class="muted small">{{ files.length }}</span>
      <span class="spacer" />
      <button class="icon-btn" :aria-label="t('no')" @click="emit('close')">×</button>
    </div>
    <p class="hint">{{ files.length ? t("changesHint") : t("changesNone") }}</p>
    <div v-for="f in files" :key="f.path" class="change" :class="{ done: isReverted(f) }">
      <div class="change-path mono" :title="f.path">{{ relativePath(f.path, cwd) }}</div>
      <div class="change-meta small">
        <span v-if="f.original === null" class="tag">{{ t("changeNewFile") }}</span>
        <span class="ok">+{{ f.added }}</span> <span class="bad">−{{ f.removed }}</span>
        <span v-if="isReverted(f)" class="tag">{{ t("changeReverted") }}</span>
      </div>
      <div v-if="!isReverted(f)" class="row wrap change-actions">
        <button class="btn small-btn" @click="openExternal(f.path)">{{ t("changeOpen") }}</button>
        <button v-if="inTauri" class="btn small-btn" @click="revealPath(f.path)">{{ t("changeShow") }}</button>
        <template v-if="asking === f.path">
          <span class="small">{{ f.original === null ? t("changeRevertNew") : t("changeRevertAsk") }}</span>
          <button class="btn small-btn danger" @click="revert(f)">{{ t("yes") }}</button>
          <button class="btn small-btn" @click="asking = null">{{ t("no") }}</button>
        </template>
        <button v-else class="btn small-btn" @click="asking = f.path">↶ {{ t("changeRevert") }}</button>
      </div>
      <p v-if="errors[f.path]" class="bad small">{{ errors[f.path] }}</p>
    </div>
  </aside>
</template>
