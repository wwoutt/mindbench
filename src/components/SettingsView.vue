<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<script setup lang="ts">
import { onMounted, ref } from "vue";
import { call } from "../lib/bridge";
import { restartAll } from "../lib/agent";
import { lang, setLang, t, type Lang } from "../lib/i18n";
import { PROVIDERS, saveSettings, settings } from "../lib/settings";
import { checkForUpdates, installUpdate, RELEASES_URL, updates } from "../lib/updater";
import { openExternal } from "../lib/bridge";
import Markdown from "./Markdown.vue";
import { refreshUsage } from "../lib/usage";

const found = ref<string | null>(null);
const lumoProvider = ref("");
const saved = ref(false);

onMounted(async () => {
  lumoProvider.value = (await call<{ provider: string | null }>("lumo_config")).provider ?? "";
});

async function check() {
  found.value = await call<string | null>("lumo_path", { lumo: settings.lumoPath || null });
}

function save() {
  saveSettings();
  restartAll();
  void refreshUsage(true);
  saved.value = true;
  setTimeout(() => (saved.value = false), 1500);
  void check();
}

onMounted(check);
</script>

<template>
  <section class="page">
    <h1>{{ t("settings") }}</h1>

    <div class="card">
      <label class="field">
        <span>{{ t("provider") }}</span>
        <select v-model="settings.provider">
          <option v-for="p in PROVIDERS" :key="p" :value="p">{{ p || t("lumoSetting") + (lumoProvider ? ` (${lumoProvider})` : "") }}</option>
        </select>
      </label>
      <p class="hint">{{ t("providerHint") }}</p>
      <label class="field">
        <span>{{ t("modelOverride") }}</span>
        <input v-model="settings.model" placeholder="lumo-lite, qwen3, …" />
      </label>
    </div>

    <div class="card">
      <label class="check"><input v-model="settings.localOnly" type="checkbox" /> {{ t("localOnly") }}</label>
      <label class="check"><input v-model="settings.privacy" type="checkbox" /> {{ t("privacy") }}</label>
      <label class="check"><input v-model="settings.webSearch" type="checkbox" /> {{ t("webSearch") }}</label>
      <label class="check"><input v-model="settings.reasoning" type="checkbox" /> {{ t("reasoning") }}</label>
      <label class="check"><input v-model="settings.fullReplies" type="checkbox" /> {{ t("fullReplies") }}</label>
    </div>

    <div class="card">
      <label class="field">
        <span>{{ t("lumoPath") }}</span>
        <input v-model="settings.lumoPath" placeholder="~/.local/bin/lumo" @change="check" />
      </label>
      <p class="hint" :class="found ? 'ok' : 'bad'">{{ found ? `${t("lumoFound")}: ${found}` : t("lumoMissing") }}</p>
      <label class="field">
        <span>{{ t("language") }}</span>
        <select :value="lang" @change="setLang(($event.target as HTMLSelectElement).value as Lang)">
          <option value="nl">Nederlands</option>
          <option value="en">English</option>
        </select>
      </label>
    </div>

    <div id="updates" class="card">
      <h2>{{ t("updates") }}</h2>
      <p class="muted small">{{ t("version") }} {{ updates.current || "0.1.0" }}</p>
      <template v-if="updates.supported">
        <label class="check"><input v-model="settings.autoUpdate" type="checkbox" @change="saveSettings()" /> {{ t("autoUpdate") }}</label>
        <div v-if="updates.available" class="update-box">
          <strong>{{ t("updateAvailable", { v: updates.available.version }) }}</strong>
          <details v-if="updates.available.notes" open>
            <summary>{{ t("updateNotes") }}</summary>
            <Markdown :text="updates.available.notes" />
          </details>
          <p class="hint">{{ t("updateRestartNote") }}</p>
          <div v-if="updates.installing">
            <p class="muted small">{{ t("installing") }} {{ updates.progress !== null ? Math.round(updates.progress * 100) + "%" : "" }}</p>
            <div class="limit-track"><div class="limit-fill" :style="{ width: Math.max((updates.progress ?? 0) * 100, 3) + '%' }" /></div>
          </div>
          <button v-else class="btn primary" @click="installUpdate">{{ t("updateNow") }}</button>
        </div>
        <div class="row">
          <button class="btn" :disabled="updates.checking || updates.installing" @click="checkForUpdates">
            {{ updates.checking ? t("checking") : t("checkNow") }}
          </button>
          <span v-if="updates.upToDate && !updates.checking" class="ok small">✓ {{ t("upToDate") }}</span>
          <button class="link-btn small" @click="openExternal(RELEASES_URL)">{{ t("allReleases") }} ↗</button>
        </div>
        <p v-if="updates.error" class="bad small">{{ updates.error }}</p>
      </template>
      <p v-else class="hint">{{ t("updateDesktopOnly") }}</p>
    </div>

    <div class="row">
      <button class="btn primary" @click="save">{{ t("save") }}</button>
      <span v-if="saved" class="muted">{{ t("saved") }}</span>
    </div>

    <p class="muted small about">
      Mindbench {{ updates.current || "0.1.0" }} · {{ t("fork") }} · {{ t("notOfficial") }}
    </p>
  </section>
</template>
