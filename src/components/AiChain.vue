<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<script setup lang="ts">
import { onMounted, ref } from "vue";
import { call } from "../lib/bridge";
import { NEEDS_MODEL, PROVIDER_NAMES } from "../lib/fallback";
import { t } from "../lib/i18n";
import { PROVIDERS, settings } from "../lib/settings";

const lumoProvider = ref("");
onMounted(async () => {
  lumoProvider.value = (await call<{ provider: string | null }>("lumo_config").catch(() => ({ provider: null }))).provider ?? "";
});

function name(p: string): string {
  return p ? (PROVIDER_NAMES[p] ?? p) : t("lumoSetting") + (lumoProvider.value ? ` (${lumoProvider.value})` : "");
}

function add() {
  settings.backups.push({ provider: settings.provider === "ollama" ? "anthropic" : "ollama", model: "" });
}

function move(i: number, by: number) {
  const j = i + by;
  if (j < 0 || j >= settings.backups.length) return;
  const list = settings.backups;
  [list[i], list[j]] = [list[j], list[i]];
}
</script>

<template>
  <div id="ai-chain" class="card">
    <h2>{{ t("aiChainTitle") }}</h2>
    <p class="hint">{{ t("aiChainDesc") }}</p>

    <div class="ai-row main">
      <span class="ai-num">1</span>
      <div class="ai-fields">
        <span class="ai-role">{{ t("aiMain") }}</span>
        <div class="row">
          <select v-model="settings.provider" :aria-label="t('provider')">
            <option v-for="p in PROVIDERS" :key="p" :value="p">{{ name(p) }}</option>
          </select>
          <input v-model="settings.model" class="grow" :placeholder="t('modelOverride')" :aria-label="t('modelOverride')" />
        </div>
        <p v-if="NEEDS_MODEL.has(settings.provider) && !settings.model.trim()" class="bad small">{{ t("aiModelNeeded") }}</p>
      </div>
    </div>

    <div v-for="(b, i) in settings.backups" :key="i" class="ai-row">
      <span class="ai-num">{{ i + 2 }}</span>
      <div class="ai-fields">
        <span class="ai-role">{{ t("aiBackup", { n: i + 1 }) }}</span>
        <div class="row">
          <select v-model="b.provider" :aria-label="t('provider')">
            <option v-for="p in PROVIDERS.filter((x) => x)" :key="p" :value="p">{{ name(p) }}</option>
          </select>
          <input v-model="b.model" class="grow" :placeholder="t('modelOverride')" :aria-label="t('modelOverride')" />
          <button class="icon-btn" :disabled="i === 0" :title="t('aiUp')" :aria-label="t('aiUp')" @click="move(i, -1)">↑</button>
          <button class="icon-btn" :disabled="i === settings.backups.length - 1" :title="t('aiDown')" :aria-label="t('aiDown')" @click="move(i, 1)">↓</button>
          <button class="icon-btn" :title="t('remove')" :aria-label="t('remove')" @click="settings.backups.splice(i, 1)">×</button>
        </div>
        <p v-if="NEEDS_MODEL.has(b.provider) && !b.model.trim()" class="bad small">{{ t("aiModelNeeded") }}</p>
      </div>
    </div>

    <div class="row">
      <button class="btn" @click="add">{{ t("aiAdd") }}</button>
    </div>
    <label class="check"><input v-model="settings.autoSwitch" type="checkbox" /> {{ t("aiAutoSwitch") }}</label>
    <p class="hint">{{ t("aiKeysNote") }}</p>
  </div>
</template>
