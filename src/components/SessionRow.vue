<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<!-- A conversation in the sidebar: open it, rename it in place, or delete it. -->
<script setup lang="ts">
import { nextTick, ref } from "vue";
import { ago, t } from "../lib/i18n";
import { sync } from "../lib/sync";

const props = defineProps<{ id: string; title: string | null | undefined; updatedAt?: string | null; fallback: string; on: boolean; busy: boolean }>();
const emit = defineEmits<{ open: []; rename: [name: string]; remove: [] }>();

const editing = ref(false);
const draft = ref("");
const field = ref<HTMLInputElement | null>(null);

async function edit() {
  draft.value = props.title ?? "";
  editing.value = true;
  await nextTick();
  field.value?.focus();
  field.value?.select();
}

function save() {
  if (!editing.value) return;
  editing.value = false;
  if (draft.value.trim() !== (props.title ?? "").trim()) emit("rename", draft.value);
}
</script>

<template>
  <div class="session-row" :class="{ on }">
    <input
      v-if="editing"
      ref="field"
      v-model="draft"
      class="session-edit"
      :placeholder="t('renamePlaceholder')"
      :aria-label="t('rename')"
      @keydown.enter.prevent="save"
      @keydown.esc.prevent="editing = false"
      @blur="save"
    />
    <button v-else class="session" :class="{ on }" @click="emit('open')" @dblclick.prevent="edit">
      <span class="session-title">{{ title || fallback }}</span>
      <span v-if="sync.remoteBusy[id]" class="elsewhere-mark busy" :title="t('syncBusyHere', { device: sync.remoteBusy[id] })">⇄</span>
      <span v-else-if="sync.lastOn[id]" class="elsewhere-mark" :title="t('syncLastOn', { device: sync.lastOn[id] })">⇄</span>
      <span class="session-time">{{ ago(updatedAt) }}</span>
      <span v-if="busy" class="dot busy" />
    </button>
    <template v-if="!editing">
      <button class="icon-btn quiet" :disabled="busy" :title="t('rename')" :aria-label="t('rename')" @click="edit">✎</button>
      <button class="icon-btn quiet" :disabled="busy" :title="t('delete')" :aria-label="t('delete')" @click="emit('remove')">🗑</button>
    </template>
  </div>
</template>
