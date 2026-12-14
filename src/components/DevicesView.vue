<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { pickFolder } from "../lib/bridge";
import { ago, t } from "../lib/i18n";
import { settings } from "../lib/settings";
import { deleteFork, linkProject, readFork, readRemote, sync, type Fork, type Remote, type Step } from "../lib/sync";
import Markdown from "./Markdown.vue";

const props = defineProps<{ openId?: string | null }>();
const emit = defineEmits<{ settings: []; open: [cwd: string, sessionId: string]; shown: [] }>();

/** What is being read; `remote` when it can be continued after linking its project. */
const open = ref<{ title: string; from: string; remote?: Remote } | null>(null);
const steps = ref<Step[]>([]);
const error = ref("");
const linking = ref("");

/** Conversations per project, the project with the newest conversation first. */
const byProject = computed(() => {
  const map = new Map<string, Remote[]>();
  for (const r of [...sync.unmapped].sort((a, b) => b.ts - a.ts)) map.set(r.project, [...(map.get(r.project) ?? []), r]);
  return [...map.entries()];
});

/** Where the project is recognised by: its git remote or its folder name. */
function known(project: string): string {
  if (project.startsWith("git:")) return t("devicesByGit", { remote: project.slice(4) });
  return t("devicesByFolder", { name: project.replace(/^dir:/, "") });
}

async function link(project: string, list: Remote[]) {
  const dir = await pickFolder();
  if (!dir) return;
  linking.value = project;
  error.value = "";
  try {
    await linkProject(project, dir);
    emit("open", dir, list[0].sessionId); // the newest one, now in that project
  } catch (e) {
    error.value = String(e);
  } finally {
    linking.value = "";
  }
}

async function show(title: string, from: string, read: () => Promise<Step[]>, remote?: Remote) {
  open.value = { title, from, remote };
  steps.value = [];
  error.value = "";
  try {
    steps.value = await read();
  } catch (e) {
    error.value = String(e);
  }
}

function showRemote(r: Remote) {
  void show(r.title || r.sessionId.slice(0, 8), t("devicesReadOnly", { device: r.device }), () => readRemote(r.id), r);
}

// Opened from search: show that conversation at once.
onMounted(() => {
  const r = props.openId ? sync.unmapped.find((x) => x.id === props.openId) : undefined;
  if (r) showRemote(r);
  emit("shown");
});

async function removeFork(f: Fork) {
  if (!confirm(t("devicesForkDeleteAsk"))) return;
  await deleteFork(f.file).catch((e) => (error.value = String(e)));
}
</script>

<template>
  <section v-if="open" class="page">
    <div class="page-head">
      <button class="btn" @click="open = null">← {{ t("devicesBack") }}</button>
      <div>
        <div class="li-title">{{ open.title }}</div>
        <div class="li-desc">{{ open.from }}</div>
      </div>
      <button v-if="open.remote" class="btn primary push-right" :disabled="linking === open.remote.project" @click="link(open.remote.project, [open.remote])">
        {{ t("devicesLinkToContinue") }}
      </button>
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
    </div>
    <p class="hint">{{ t("devicesIntro") }}</p>
    <p v-if="error" class="bad small">{{ error }}</p>
    <div v-if="!settings.syncDir || !sync.sharing" class="card">
      <p class="muted">{{ t("devicesOff") }}</p>
      <button class="link-btn small" @click="emit('settings')">{{ t("syncTitle") }} →</button>
    </div>
    <div v-else-if="!byProject.length && !sync.forks.length" class="card">
      <p class="muted">{{ t("devicesNone") }}</p>
    </div>

    <div v-for="[project, list] in byProject" :key="project" class="device-group">
      <div class="row spread">
        <div>
          <h2>{{ list[0].name }}</h2>
          <div class="li-desc">{{ known(project) }}</div>
        </div>
        <button class="btn primary" :disabled="linking === project" @click="link(project, list)">{{ t("devicesLink") }}</button>
      </div>
      <div class="list">
        <button
          v-for="r in list"
          :key="r.id"
          class="list-item hit"
          @click="showRemote(r)"
        >
          <div class="hit-text">
            <div class="li-title">{{ r.title || r.sessionId.slice(0, 8) }}</div>
            <div class="li-desc">🖥 {{ r.device }} · {{ ago(new Date(r.ts).toISOString()) }}</div>
          </div>
        </button>
      </div>
    </div>

    <div v-if="sync.forks.length" class="device-group">
      <h2>{{ t("devicesForks") }}</h2>
      <p class="hint">{{ t("devicesForksIntro") }}</p>
      <div class="list">
        <div v-for="f in sync.forks" :key="f.file" class="list-item hit">
          <button class="hit-text link-like" @click="show(f.title || f.file, t('devicesForkFrom', { time: ago(new Date(f.ts).toISOString()) }), () => readFork(f.file))">
            <div class="li-title">{{ f.title || f.file }}</div>
            <div class="li-desc">{{ t("devicesForkFrom", { time: ago(new Date(f.ts).toISOString()) }) }}</div>
          </button>
          <button class="icon-btn quiet" :title="t('devicesForkDelete')" @click="removeFork(f)">×</button>
        </div>
      </div>
    </div>
  </section>
</template>
