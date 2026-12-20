<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import { call } from "../lib/bridge";
import { loadModels, modelLists, providerInfo, setupProblem } from "../lib/ai";
import { NEEDS_MODEL, PROVIDER_NAMES } from "../lib/fallback";
import { t } from "../lib/i18n";
import { freeModelsOf } from "../lib/freeAis";
import { PROVIDERS, aiChain, settings } from "../lib/settings";
import { sizeOf, type TaskUse } from "../lib/tasks";
import { cancelLocalAi, downloadLocalAi, localAi, measureLocalAi, refreshLocalAi, removeLocalAi } from "../lib/localAi";
import { formatBytes } from "../lib/attachments";
import AddAiDialog from "./AddAiDialog.vue";
import AiCost from "./AiCost.vue";
import ModelFate from "./ModelFate.vue";
import { refreshEndings } from "../lib/modelWatch";
import FreeToday from "./FreeToday.vue";

const lumoProvider = ref("");
/** The open "add or change an AI" dialog. */
const dialog = ref<{ provider?: string; target: "main" | "backup" | number } | null>(null);

onMounted(async () => {
  void refreshLocalAi();
  lumoProvider.value = (await call<{ provider: string | null }>("lumo_config").catch(() => ({ provider: null }))).provider ?? "";
  // The model lists of every AI in the chain, for the model fields.
  for (const p of new Set([settings.provider, ...settings.backups.map((b) => b.provider)])) void loadModels(p);
});

// End dates for the models of the chain (ModelFate), also right after adding an
// OpenRouter or Gemini AI here.
watch(
  () => [settings.provider, ...settings.backups.map((b) => b.provider)].join(),
  () => void refreshEndings([settings, ...settings.backups]),
  { immediate: true },
);

function name(p: string): string {
  return p ? (PROVIDER_NAMES[p] ?? p) : t("lumoSetting") + (lumoProvider.value ? ` (${lumoProvider.value})` : "");
}

/** A short state of the provider: how many models, or what's missing. */
function state(p: string): { text: string; bad: boolean } | null {
  const l = modelLists[p];
  if (!l || l.loading) return l?.loading ? { text: t("aiChecking"), bad: false } : null;
  if (!l.error) return { text: (l.note === "known-claude" ? t("aiKnownClaude") : t("aiModelCount", { n: l.models.length })), bad: false };
  const why = setupProblem(l.error);
  return { text: why === "key" ? t("aiNeedsKey") : why === "signin" ? t("aiNeedsSignIn") : why === "offline" ? t("aiOffline") : l.error, bad: true };
}

/** The provider an AI really uses: Lumo Code's own for "". */
const real = (p: string) => p || lumoProvider.value;

function canSetUp(p: string): boolean {
  return providerInfo(real(p)).kind !== "none";
}

const USES: { value: TaskUse; label: "taskUseAll" | "taskUseLight" | "taskUseHeavy" }[] = [
  { value: "all", label: "taskUseAll" },
  { value: "light", label: "taskUseLight" },
  { value: "heavy", label: "taskUseHeavy" },
];

/** Per provider in the list whose free limits count per model: the free models not
 *  in the list yet, each one more daily allowance with the same key. */
const moreFree = computed(() => {
  const chain = aiChain(settings);
  return [...new Set(chain.map((e) => e.provider))].flatMap((p) => {
    const have = new Set(chain.filter((e) => e.provider === p).map((e) => e.model.trim().replace(/^models\//, "")));
    const models = freeModelsOf(p, modelLists[p]?.models ?? []).filter((m) => !have.has(m.replace(/^models\//, "")));
    return models.length ? [{ provider: p, models }] : [];
  });
});

function addFree(x: { provider: string; models: string[] }) {
  for (const model of x.models) settings.backups.push({ provider: x.provider, model });
}

/** "By size: light work" for an AI on "all work" whose size the name tells. */
function guess(use: TaskUse | undefined, model: string): string {
  const size = settings.bySize && (use ?? "all") === "all" ? sizeOf(model) : null;
  return size ? t("bySizeGuess", { use: t(size === "light" ? "taskUseLight" : "taskUseHeavy") }) : "";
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
    <FreeToday />

    <div class="ai-row main">
      <span class="ai-num">1</span>
      <div class="ai-fields">
        <span class="ai-role">{{ t("aiMain") }}</span>
        <div class="row">
          <select v-model="settings.provider" :aria-label="t('provider')" @change="loadModels(settings.provider)">
            <option v-for="p in PROVIDERS" :key="p" :value="p">{{ name(p) }}</option>
          </select>
          <input v-model="settings.model" class="grow" list="models-main" :placeholder="t('modelOverride')" :aria-label="t('modelOverride')" />
          <datalist id="models-main"><option v-for="m in modelLists[settings.provider]?.models ?? []" :key="m" :value="m" /></datalist>
          <button v-if="canSetUp(settings.provider)" class="btn" @click="dialog = { provider: real(settings.provider), target: 'main' }">{{ t("aiSetUp") }}</button>
        </div>
        <label class="row small ai-use">
          {{ t("taskUse") }}
          <select v-model="settings.mainUse"><option v-for="u in USES" :key="u.value" :value="u.value">{{ t(u.label) }}</option></select>
          <span class="muted">{{ guess(settings.mainUse, settings.model) }}</span>
        </label>
        <AiCost :provider="real(settings.provider)" :model="settings.model" :models="modelLists[settings.provider]?.models" @use-free="(m) => (settings.model = m)" />
        <ModelFate :provider="real(settings.provider)" :model="settings.model" :models="modelLists[settings.provider]?.models" @replace="(m) => (settings.model = m)" />
        <p v-if="state(settings.provider)" class="small" :class="state(settings.provider)!.bad ? 'bad' : 'muted'">{{ state(settings.provider)!.text }}</p>
        <p v-if="NEEDS_MODEL.has(settings.provider) && !settings.model.trim()" class="bad small">{{ t("aiModelNeeded") }}</p>
      </div>
    </div>

    <div v-for="(b, i) in settings.backups" :key="i" class="ai-row">
      <span class="ai-num">{{ i + 2 }}</span>
      <div class="ai-fields">
        <span class="ai-role">{{ t("aiBackup", { n: i + 1 }) }}</span>
        <div class="row">
          <select v-model="b.provider" :aria-label="t('provider')" @change="loadModels(b.provider)">
            <option v-for="p in PROVIDERS.filter((x) => x)" :key="p" :value="p">{{ name(p) }}</option>
          </select>
          <input v-model="b.model" class="grow" :list="`models-${i}`" :placeholder="t('modelOverride')" :aria-label="t('modelOverride')" />
          <datalist :id="`models-${i}`"><option v-for="m in modelLists[b.provider]?.models ?? []" :key="m" :value="m" /></datalist>
          <button v-if="canSetUp(b.provider)" class="btn" @click="dialog = { provider: b.provider, target: i }">{{ t("aiSetUp") }}</button>
          <button class="icon-btn" :disabled="i === 0" :title="t('aiUp')" :aria-label="t('aiUp')" @click="move(i, -1)">↑</button>
          <button class="icon-btn" :disabled="i === settings.backups.length - 1" :title="t('aiDown')" :aria-label="t('aiDown')" @click="move(i, 1)">↓</button>
          <button class="icon-btn" :title="t('remove')" :aria-label="t('remove')" @click="settings.backups.splice(i, 1)">×</button>
        </div>
        <label class="row small ai-use">
          {{ t("taskUse") }}
          <select :value="b.use ?? 'all'" @change="b.use = ($event.target as HTMLSelectElement).value as TaskUse">
            <option v-for="u in USES" :key="u.value" :value="u.value">{{ t(u.label) }}</option>
          </select>
          <span class="muted">{{ guess(b.use, b.model) }}</span>
        </label>
        <AiCost :provider="b.provider" :model="b.model" :models="modelLists[b.provider]?.models" @use-free="(m) => (b.model = m)" />
        <ModelFate :provider="b.provider" :model="b.model" :models="modelLists[b.provider]?.models" @replace="(m) => (b.model = m)" />
        <p v-if="state(b.provider)" class="small" :class="state(b.provider)!.bad ? 'bad' : 'muted'">{{ state(b.provider)!.text }}</p>
        <p v-if="NEEDS_MODEL.has(b.provider) && !b.model.trim()" class="bad small">{{ t("aiModelNeeded") }}</p>
      </div>
    </div>

    <div class="row">
      <button class="btn primary" @click="dialog = { target: 'backup' }">{{ t("aiAdd") }}</button>
      <button v-for="x in moreFree" :key="x.provider" class="btn" :title="t('freeMoreWhy', { name: name(x.provider) })" @click="addFree(x)">
        {{ t("freeMoreAdd", { n: x.models.length, name: name(x.provider) }) }}
      </button>
    </div>
    <p v-if="moreFree.length" class="hint">{{ t("freeMoreWhy", { name: moreFree.map((x) => name(x.provider)).join(", ") }) }}</p>
    <label class="check"><input v-model="settings.autoSwitch" type="checkbox" /> {{ t("aiAutoSwitch") }}</label>
    <label class="check"><input v-model="settings.freeFirst" type="checkbox" /> {{ t("freeFirst") }}</label>
    <label class="check"><input v-model="settings.bySize" type="checkbox" /> {{ t("bySize") }}</label>
    <template v-if="localAi.available">
      <label class="check" :title="t('localAiWhy', { size: formatBytes(localAi.bytes) })">
        <input v-model="settings.localAi" type="checkbox" :disabled="!localAi.ready" /> {{ t("localAi") }}
      </label>
      <div class="row small">
        <template v-if="localAi.downloading">
          <span>{{ t("localAiGetting", { done: formatBytes(localAi.done), size: formatBytes(localAi.bytes) }) }}</span>
          <button class="btn" @click="cancelLocalAi">{{ t("localAiCancel") }}</button>
        </template>
        <button v-else-if="!localAi.ready" class="btn" @click="downloadLocalAi">{{ t("localAiGet", { size: formatBytes(localAi.bytes) }) }}</button>
        <template v-else>
          <button class="btn" @click="measureLocalAi">{{ t("localAiTest") }}</button>
          <button class="btn" @click="removeLocalAi">{{ t("localAiRemove") }}</button>
        </template>
      </div>
      <p v-if="localAi.speed" class="hint" :class="{ bad: localAi.speed.sort_ms > 500 }">
        {{ t(localAi.speed.sort_ms > 500 ? "localAiSlow" : "localAiSpeed", { ms: localAi.speed.sort_ms, load: localAi.speed.load_ms + localAi.speed.start_ms }) }}
      </p>
      <p v-if="localAi.error" class="hint bad">{{ localAi.error === "local-ai-bad-download" ? t("localAiBadDownload") : localAi.error }}</p>
      <p v-if="!localAi.ready && !localAi.downloading" class="hint">{{ t("localAiWhy", { size: formatBytes(localAi.bytes) }) }}</p>
    </template>
    <label class="row small">
      {{ t("paidUse") }}
      <select v-model="settings.paidUse">
        <option value="yes">{{ t("paidUseYes") }}</option>
        <option value="ask">{{ t("paidUseAsk") }}</option>
        <option value="no">{{ t("paidUseNo") }}</option>
      </select>
    </label>
    <p class="hint">{{ t("taskUseHint") }}</p>
    <p class="hint">{{ t("aiKeysNote") }}</p>

    <AddAiDialog v-if="dialog" :provider="dialog.provider" :target="dialog.target" @close="dialog = null" />
  </div>
</template>
