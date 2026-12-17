<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<script setup lang="ts">
import { guardState } from "../lib/guard";
import { onMounted, ref } from "vue";
import { call } from "../lib/bridge";
import { restartAll } from "../lib/agent";
import { lang, setLang, t, type Lang } from "../lib/i18n";
import { saveSettings, settings } from "../lib/settings";
import { checkForUpdates, downloadPortable, installUpdate, RELEASES_URL, updates } from "../lib/updater";
import { openExternal } from "../lib/bridge";
import Markdown from "./Markdown.vue";
import LocalModels from "./LocalModels.vue";
import AiChain from "./AiChain.vue";
import SyncCard from "./SyncCard.vue";
import MemoryCard from "./MemoryCard.vue";
import { sync } from "../lib/sync";
import { keyLabel, SHORTCUTS } from "../lib/shortcuts";
import { refreshUsage } from "../lib/usage";

const found = ref<string | null>(null);

// Searching the web with Brave's API instead of DuckDuckGo (web.rs): its key, in the keyring.
const braveSet = ref(false);
const braveKey = ref("");
async function setBrave(key: string) {
  braveSet.value = await call<boolean>("web_search_key", { key }).catch(() => braveSet.value);
  braveKey.value = "";
}
onMounted(async () => (braveSet.value = await call<boolean>("web_search_key", { key: null }).catch(() => false)));
const saved = ref(false);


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

    <LocalModels />

    <AiChain />

    <div class="card">
      <label class="check"><input v-model="settings.guard" type="checkbox" /> 🛡 {{ t("guard") }}</label>
      <p class="muted small">{{ t("guardHint") }}</p>
      <p v-if="guardState.error" class="error small">{{ t("guardError", { e: guardState.error }) }}</p>
      <label class="check"><input v-model="settings.localOnly" type="checkbox" /> {{ t("localOnly") }}</label>
      <label class="check"><input v-model="settings.privacy" type="checkbox" /> {{ t("privacy") }}</label>
      <label class="check"><input v-model="settings.webSearch" type="checkbox" /> {{ t("webSearch") }}</label>
      <label class="check"><input v-model="settings.webTools" type="checkbox" /> {{ t("webTools") }}</label>
      <p class="muted small">{{ t("webToolsHint") }}</p>
      <div v-if="settings.webTools" class="row brave">
        <span class="small">{{ braveSet ? t("braveKeySet") : t("braveKey") }}</span>
        <input v-if="!braveSet" v-model="braveKey" type="password" autocomplete="off" :placeholder="t('braveKeyHint')" />
        <button v-if="!braveSet" class="btn small-btn" :disabled="!braveKey.trim()" @click="setBrave(braveKey)">{{ t("mcpSave") }}</button>
        <button v-else class="btn small-btn" @click="setBrave('')">{{ t("braveKeyRemove") }}</button>
      </div>
      <label class="check"><input v-model="settings.reasoning" type="checkbox" /> {{ t("reasoning") }}</label>
      <label class="check"><input v-model="settings.fullReplies" type="checkbox" /> {{ t("fullReplies") }}</label>
      <label class="check"><input v-model="settings.notify" type="checkbox" @change="saveSettings()" /> {{ t("notify") }}</label>
    </div>

    <SyncCard />

    <MemoryCard :synced="!!settings.syncDir && sync.sharing" />

    <div class="card">
      <label class="field">
        <span>{{ t("lumoPath") }}</span>
        <input v-model="settings.lumoPath" placeholder="~/.local/bin/lumo" @change="check" />
      </label>
      <p class="hint" :class="found ? 'ok' : 'bad'">{{ found ? `${t("lumoFound")}: ${found}` : t("lumoMissing") }}</p>
      <label class="field">
        <span>{{ t("engineChoice") }}</span>
        <select v-model="settings.engine" @change="saveSettings()">
          <option value="auto">{{ t("engineAuto") }}</option>
          <option value="lumo">{{ t("engineLumo") }}</option>
          <option value="mindbench">{{ t("engineMindbench") }}</option>
        </select>
      </label>
      <p class="muted small">{{ t("engineChoiceHint") }}</p>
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
          <template v-else-if="updates.portable">
            <p class="muted small">{{ t("updatePortable") }}</p>
            <div class="row">
              <button class="btn primary" @click="installUpdate">{{ t("updateNow") }}</button>
              <button v-if="updates.error" class="btn" @click="downloadPortable">{{ t("updateDownload") }}</button>
            </div>
          </template>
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

    <div class="card">
      <h2>{{ t("shortcuts") }}</h2>
      <div class="shortcut-list">
        <template v-for="sc in SHORTCUTS" :key="sc.keys">
          <kbd>{{ keyLabel(sc.keys) }}</kbd><span>{{ t(sc.label).replace("…", "") }}</span>
        </template>
      </div>
      <p class="hint">{{ t("shortcutsHint") }}</p>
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

<style scoped>
.brave { gap: 8px; align-items: center; flex-wrap: wrap; margin: 4px 0 8px; }
.brave input { flex: 1; min-width: 180px; }
</style>
