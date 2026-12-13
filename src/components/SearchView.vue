<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import { call } from "../lib/bridge";
import { ago, t } from "../lib/i18n";

interface Hit {
  cwd: string;
  sessionId: string;
  title: string;
  snippet: string;
  role: string;
  matches: number;
  ts: number;
}

const props = defineProps<{ chatCwd: string | null; skipCwd: string | null }>();
const emit = defineEmits<{ open: [cwd: string, sessionId: string] }>();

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
    const res = await call<Hit[]>("search_sessions", { query: q, skipCwd: props.skipCwd });
    if (mine === run) {
      hits.value = res;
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
      <button v-for="h in hits" :key="h.sessionId" class="list-item hit" @click="emit('open', h.cwd, h.sessionId)">
        <div class="hit-text">
          <div class="li-title">{{ h.title || h.sessionId.slice(0, 8) }}</div>
          <div class="li-desc">
            <span class="tag">{{ place(h.cwd) }}</span>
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
