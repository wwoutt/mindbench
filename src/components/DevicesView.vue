<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { ago, t } from "../lib/i18n";
import { listRemotes, readRemote, type Remote, type Step } from "../lib/sync";
import Markdown from "./Markdown.vue";

const props = defineProps<{ chatCwd: string | null }>();
const emit = defineEmits<{ settings: [] }>();

const remotes = ref<Remote[]>([]);
const loading = ref(true);
const error = ref("");
const open = ref<Remote | null>(null);
const steps = ref<Step[]>([]);

/** The conversations per device, devices with the newest conversation first. */
const byDevice = computed(() => {
  const map = new Map<string, Remote[]>();
  for (const r of remotes.value) map.set(r.device, [...(map.get(r.device) ?? []), r]);
  return [...map.entries()];
});

/** The project folder's name, or "Chat" for Mindbench's chat folder (its path differs per device). */
function place(cwd: string): string {
  if (cwd === props.chatCwd || /mindbench[^\\/]*[\\/]chats$/i.test(cwd)) return "Chat";
  return cwd.split(/[\\/]/).filter(Boolean).pop() ?? cwd;
}

async function load() {
  loading.value = true;
  error.value = "";
  try {
    remotes.value = await listRemotes();
  } catch (e) {
    error.value = String(e);
  } finally {
    loading.value = false;
  }
}

async function show(r: Remote) {
  open.value = r;
  steps.value = [];
  try {
    steps.value = await readRemote(r.path);
  } catch (e) {
    error.value = String(e);
  }
}

onMounted(load);
</script>

<template>
  <section v-if="open" class="page">
    <div class="page-head">
      <button class="btn" @click="open = null">← {{ t("devicesBack") }}</button>
      <div>
        <div class="li-title">{{ open.title || open.sessionId.slice(0, 8) }}</div>
        <div class="li-desc">{{ t("devicesReadOnly", { device: open.device }) }} · <span class="tag">{{ place(open.cwd) }}</span></div>
      </div>
    </div>
    <p v-if="error" class="bad small">{{ error }}</p>
    <div class="transcript-inner remote">
      <template v-for="(s, i) in steps" :key="i">
        <div v-if="s.kind === 'user'" class="msg user"><div class="bubble">{{ s.text }}</div></div>
        <template v-else-if="s.kind === 'assistant'">
          <div v-if="s.text.trim()" class="msg agent"><Markdown :text="s.text" /></div>
        </template>
        <div v-else-if="s.kind === 'tool'" class="remote-tool" :class="{ bad: s.error }">
          <span class="tool-icon">⚙</span> <code>{{ s.tools[0] }}</code> {{ s.text }}
        </div>
        <div v-else-if="s.kind === 'compaction'" class="msg notice">{{ t("devicesCompacted") }}</div>
      </template>
    </div>
  </section>

  <section v-else class="page">
    <div class="page-head">
      <h1>{{ t("devicesTitle") }}</h1>
      <button class="btn" :disabled="loading" @click="load">↻</button>
    </div>
    <p class="hint">{{ t("devicesIntro") }}</p>
    <p v-if="error" class="bad small">{{ error }}</p>
    <p v-if="loading" class="muted"><span class="dots" /></p>
    <div v-else-if="!remotes.length" class="card">
      <p class="muted">{{ t("devicesNone") }}</p>
      <button class="link-btn small" @click="emit('settings')">{{ t("syncTitle") }} →</button>
    </div>
    <div v-for="[device, list] in byDevice" :key="device" class="device-group">
      <h2>🖥 {{ device }}</h2>
      <div class="list">
        <button v-for="r in list" :key="r.path" class="list-item hit" @click="show(r)">
          <div class="hit-text">
            <div class="li-title">{{ r.title || r.sessionId.slice(0, 8) }}</div>
            <div class="li-desc"><span class="tag">{{ place(r.cwd) }}</span> {{ ago(new Date(r.ts).toISOString()) }}</div>
          </div>
        </button>
      </div>
    </div>
  </section>
</template>
