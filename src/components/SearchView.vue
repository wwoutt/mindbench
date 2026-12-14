<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import { call } from "../lib/bridge";
import { ago, t } from "../lib/i18n";
import { projects } from "../lib/settings";
import { searchRemote } from "../lib/sync";

interface Hit {
  cwd: string;
  sessionId: string;
  title: string;
  snippet: string;
  role: string;
  matches: number;
  ts: number;
  /** A conversation from another device, in a project with no folder here yet. */
  remote?: { id: string; device: string; name: string };
}

const props = defineProps<{ chatCwd: string | null; skipCwd: string | null }>();
const emit = defineEmits<{ open: [cwd: string, sessionId: string]; remote: [id: string] }>();

const query = ref(sessionStorage.getItem("mindbench.search") ?? "");
const hits = ref<Hit[]>([]);
const busy = ref(false);
const searched = ref("");
const input = ref<HTMLInputElement>();
let timer: ReturnType<typeof setTimeout> | undefined;
let run = 0;

async function search() {
  const q = query.value.trim();
  sessionStorage.setItem("mindbench.search", q);
  if (q.length < 2) {
    hits.value = [];
    searched.value = "";
    return;
  }
  const mine = ++run;
  busy.value = true;
  try {
    // Here (Lumo Code's folder, including conversations from other devices in a
    // project here) and, encrypted in the sync folder, the ones not linked yet.
    const places = props.chatCwd ? [...projects.list, props.chatCwd] : [...projects.list];
    const [here, elsewhere] = await Promise.all([
      call<Hit[]>("search_sessions", { query: q, skipCwd: props.skipCwd, places }),
      searchRemote<Hit>(q).catch(() => [] as Hit[]),
    ]);
    if (mine === run) {
      hits.value = [...here, ...elsewhere].sort((a, b) => b.ts - a.ts);
      searched.value = q;
    }
  } finally {
    if (mine === run) busy.value = false;
  }
}

watch(query, () => {
  clearTimeout(timer);
  timer = setTimeout(search, 250);
});

/** The snippet in parts, with the matches marked. */
function parts(text: string): { text: string; hit: boolean }[] {
  const q = searched.value.toLowerCase();
  if (!q) return [{ text, hit: false }];
  const out: { text: string; hit: boolean }[] = [];
  const lower = text.toLowerCase();
  let i = 0;
  for (let at = lower.indexOf(q); at >= 0; at = lower.indexOf(q, at + q.length)) {
    if (at > i) out.push({ text: text.slice(i, at), hit: false });
    out.push({ text: text.slice(at, at + q.length), hit: true });
    i = at + q.length;
  }
  if (i < text.length) out.push({ text: text.slice(i), hit: false });
  return out;
}

function place(cwd: string): string {
  if (cwd === props.chatCwd) return "Chat";
  return cwd.split(/[\\/]/).filter(Boolean).pop() ?? cwd;
}

const empty = computed(() => !busy.value && searched.value && !hits.value.length);

onMounted(() => {
  input.value?.focus();
  input.value?.select();
  if (query.value) void search();
});
</script>

<template>
  <section class="page">
    <h1>{{ t("searchTitle") }}</h1>
    <input ref="input" v-model="query" class="search-input" type="search" :placeholder="t('searchPlaceholder')" @keydown.enter="search" />
    <p class="hint">{{ t("searchHint") }}</p>
    <p v-if="busy" class="muted"><span class="dots" /></p>
    <p v-if="empty" class="muted">{{ t("searchNone") }}</p>
    <div class="list">
      <button v-for="h in hits" :key="h.sessionId" class="list-item hit" @click="h.remote ? emit('remote', h.remote.id) : emit('open', h.cwd, h.sessionId)">
        <div class="hit-text">
          <div class="li-title">{{ h.title || h.sessionId.slice(0, 8) }}</div>
          <div class="li-desc">
            <span class="tag">{{ h.remote ? h.remote.name : place(h.cwd) }}</span>
            <span v-if="h.remote" class="muted">🖥 {{ t("searchNotLinked", { device: h.remote.device }) }} · </span>
            {{ ago(new Date(h.ts).toISOString()) }} · {{ t("searchMatches", { n: h.matches }) }}
          </div>
          <div class="hit-snippet">
            <span class="muted">{{ h.role === "user" ? t("exportYou") : "Lumo" }}: </span>
            <template v-for="(p, i) in parts(h.snippet)" :key="i"><mark v-if="p.hit">{{ p.text }}</mark><template v-else>{{ p.text }}</template></template>
          </div>
        </div>
      </button>
    </div>
  </section>
</template>
