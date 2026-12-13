<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { openExternal } from "../lib/bridge";
import { t, type Key } from "../lib/i18n";
import { addBackup, findLocal, formatSize, isBackup, isInUse, local, pullModel, SUGGESTED, useModel } from "../lib/local";
import { settings } from "../lib/settings";

const pick = ref<string>(SUGGESTED[1].name);
const ollama = computed(() => local.servers.find((s) => s.provider === "ollama"));
const anyRunning = computed(() => local.servers.some((s) => s.running));
const NAMES: Record<string, string> = { ollama: "Ollama", lmstudio: "LM Studio" };
const inUse = computed(() =>
  settings.provider === "ollama" || settings.provider === "lmstudio"
    ? t("localUsing", { m: settings.model || "?", p: NAMES[settings.provider] })
    : "",
);

function errorText(e: string): string {
  return e === "ollama-not-running" ? t("localErrNotRunning") : e;
}

onMounted(() => {
  if (!local.searched) void findLocal();
});
</script>

<template>
  <div id="local" class="card">
    <h2>{{ t("localTitle") }}</h2>
    <p class="hint">{{ t("localDesc") }}</p>
    <p v-if="inUse" class="ok small">✓ {{ inUse }}</p>

    <div v-for="s in local.servers" :key="s.provider" class="local-server">
      <div class="local-head">
        <span class="dot" :class="s.running ? 'on' : 'off'" />
        <strong>{{ NAMES[s.provider] }}</strong>
        <span class="muted small">{{ s.running ? t("localRunning") : t("localNotRunning") }}</span>
      </div>
      <template v-if="s.running">
        <div v-for="m in s.models" :key="m.name" class="list-item compact">
          <div>
            <div class="li-title mono">{{ m.name }}</div>
            <div class="li-desc">{{ [m.detail, formatSize(m.size)].filter(Boolean).join(" · ") }}</div>
          </div>
          <span v-if="isInUse(s.provider, m.name)" class="tag ok">{{ t("localInUse") }}</span>
          <template v-else>
            <span v-if="isBackup(s.provider, m.name)" class="tag">{{ t("localIsBackup") }}</span>
            <button v-else class="btn" @click="addBackup(s.provider, m.name)">{{ t("localAddBackup") }}</button>
            <button class="btn" @click="useModel(s.provider, m.name)">{{ t("localUse") }}</button>
          </template>
        </div>
        <p v-if="!s.models.length" class="muted small">{{ s.provider === "ollama" ? t("localNoModels") : t("localNoModelsLms") }}</p>
      </template>
    </div>

    <template v-if="local.searched && !anyRunning">
      <p class="hint">{{ t("localNone") }}</p>
      <div class="row wrap">
        <button class="btn" @click="openExternal('https://ollama.com/download')">{{ t("localInstallOllama") }} ↗</button>
        <button class="btn" @click="openExternal('https://lmstudio.ai/')">{{ t("localInstallLms") }} ↗</button>
      </div>
    </template>

    <div v-if="ollama?.running" class="local-pull">
      <h3>{{ t("localDownload") }}</h3>
      <p class="hint">{{ t("localDownloadHint") }}</p>
      <div class="chips">
        <button
          v-for="sug in SUGGESTED"
          :key="sug.name"
          class="chip"
          :class="{ on: pick === sug.name }"
          :disabled="!!local.pulling"
          @click="pick = sug.name"
        >
          <span class="mono">{{ sug.name }}</span> <span class="muted">{{ t(sug.note as Key) }}</span>
        </button>
      </div>
      <div class="row">
        <input v-model="pick" class="grow mono" placeholder="qwen3:8b" :disabled="!!local.pulling" @keydown.enter="pullModel(pick.trim())" />
        <button class="btn primary" :disabled="!!local.pulling || !pick.trim()" @click="pullModel(pick.trim())">
          {{ local.pulling ? t("localDownloading") : t("localDownloadBtn") }}
        </button>
      </div>
      <div v-if="local.pulling">
        <p class="muted small">
          {{ local.pullStatus }} {{ local.pullProgress !== null ? Math.round(local.pullProgress * 100) + "%" : "" }}
        </p>
        <div class="limit-track"><div class="limit-fill" :style="{ width: Math.max((local.pullProgress ?? 0) * 100, 3) + '%' }" /></div>
      </div>
      <p v-if="local.pulled" class="ok small">✓ {{ t("localDownloaded", { m: local.pulled }) }}</p>
      <p v-if="local.pullError" class="bad small">{{ errorText(local.pullError) }}</p>
    </div>

    <p class="hint">{{ t("localSlowNote") }}</p>
    <div class="row">
      <button class="btn" :disabled="local.searching" @click="findLocal">
        {{ local.searching ? t("localSearching") : t("localSearch") }}
      </button>
    </div>
  </div>
</template>
