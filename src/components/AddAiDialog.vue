<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later.
     Adding or changing an AI in three steps: pick a provider, set it up (sign in to
     Proton, or an API key, or a local model that runs), then pick one of the models
     that provider really offers. -->
<script setup lang="ts">
import { computed, nextTick, onMounted, ref } from "vue";
import { restartAll } from "../lib/agent";
import {
  forgetKey,
  errorMessage,
  hasKey,
  loadModels,
  modelLists,
  openKeyPage,
  PROVIDER_INFO,
  providerInfo,
  saveKey,
  setServer,
  setupProblem,
  signInProton,
} from "../lib/ai";
import { PROVIDER_NAMES } from "../lib/fallback";
import { freeAi, freeLimits } from "../lib/freeAis";
import { t } from "../lib/i18n";
import { saveSettings, settings } from "../lib/settings";
import { refreshUsage } from "../lib/usage";

const props = defineProps<{
  /** Start with this provider (skips the first step). */
  provider?: string;
  /** "main", "backup" (a new one) or the index of the backup to change. */
  target: "main" | "backup" | number;
}>();
const emit = defineEmits<{ close: [] }>();

type Step = "provider" | "setup" | "model";
const step = ref<Step>("provider");
const chosen = ref("");
const info = computed(() => providerInfo(chosen.value));
const models = computed(() => modelLists[chosen.value]);
const problem = computed(() => setupProblem(models.value?.error ?? ""));
/** Signed in, but the Proton plan has no Lumo API. */
const noPlan = computed(() => /is on the free plan|needs a plan that includes/i.test(models.value?.error ?? ""));

const key = ref("");
const keySaved = ref(false);
const busy = ref(false);
const error = ref("");
const filter = ref("");
const pick = ref("");
const other = ref("");
const keyInput = ref<HTMLInputElement | null>(null);
/** A model server of your own (Magnitude): its address. */
const url = ref(settings.magnitudeUrl);

const name = (p: string) => PROVIDER_NAMES[p] ?? p;

const free = computed(() => freeAi(chosen.value));
/** Free models first. */
const shown = computed(() => {
  const words = filter.value.toLowerCase().split(/\s+/).filter(Boolean);
  const all = (models.value?.models ?? []).filter((m) => words.every((w) => m.toLowerCase().includes(w)));
  return [...all.filter(isFree), ...all.filter((m) => !isFree(m))];
});
function isFree(m: string): boolean {
  return !!freeLimits(chosen.value, m);
}
/** "100 a day, 10 a minute" for a model with known free limits. */
function freeText(m: string): string {
  const l = freeLimits(chosen.value, m);
  if (!l) return "";
  const parts = [l.rpd && t("aiFreePerDay", { n: l.rpd }), l.rpm && t("aiFreePerMinute", { n: l.rpm })].filter(Boolean);
  return parts.length ? `${t("aiFree")}: ${parts.join(", ")}` : t("aiFree");
}

/** Picks a provider and checks whether it works as it is. */
async function choose(p: string) {
  chosen.value = p;
  error.value = "";
  key.value = "";
  step.value = "setup";
  keySaved.value = (info.value.kind === "key" || info.value.kind === "server") && (await hasKey(p));
  // Not set up yet: no list to fetch, ask for the address first.
  if (info.value.kind === "server" && !settings.magnitudeUrl) return;
  const l = await loadModels(p, true);
  const current = props.target === "main" ? settings : typeof props.target === "number" ? settings.backups[props.target] : null;
  pick.value = current?.provider === p ? current.model : "";
  if (!l.error && l.models.length) step.value = "model";
  else if (info.value.kind === "key") void nextTick(() => keyInput.value?.focus());
}

async function checkKey() {
  if (!key.value.trim()) return;
  busy.value = true;
  error.value = "";
  try {
    await saveKey(chosen.value, key.value);
    key.value = "";
    keySaved.value = true;
    step.value = "model";
  } catch (e) {
    error.value = errorMessage(e);
  } finally {
    busy.value = false;
  }
}

async function connect() {
  busy.value = true;
  error.value = "";
  try {
    await setServer(chosen.value, url.value, key.value);
    settings.magnitudeUrl = url.value.trim();
    saveSettings();
    key.value = "";
    keySaved.value = true;
    step.value = "model";
  } catch (e) {
    error.value = errorMessage(e);
  } finally {
    busy.value = false;
  }
}

async function removeKey() {
  await forgetKey(chosen.value);
  keySaved.value = false;
  step.value = "setup";
}

async function signIn() {
  busy.value = true;
  error.value = "";
  try {
    await signInProton();
    if (!modelLists.lumo?.error) step.value = "model";
  } catch (e) {
    error.value = String(e);
  } finally {
    busy.value = false;
  }
}

async function retry() {
  error.value = "";
  const l = await loadModels(chosen.value, true);
  if (!l.error && l.models.length) step.value = "model";
}

const model = computed(() => other.value.trim() || pick.value);

function apply(as: "main" | "backup" | number) {
  const entry = { provider: chosen.value, model: model.value };
  if (as === "main") {
    settings.provider = entry.provider;
    settings.model = entry.model;
  } else if (as === "backup") settings.backups.push(entry);
  else settings.backups[as] = entry;
  saveSettings();
  // A running Lumo Code keeps its AI; only a new main AI needs a restart.
  if (as === "main") {
    restartAll();
    void refreshUsage(true);
  }
  emit("close");
}

function onKey(e: KeyboardEvent) {
  if (e.key === "Escape") emit("close");
}

onMounted(() => {
  if (props.provider) void choose(props.provider);
});
</script>

<template>
  <div class="pal-backdrop" @mousedown.self="emit('close')" @keydown="onKey">
    <div class="palette add-ai" role="dialog" aria-modal="true" :aria-label="t('aiDialogTitle')">
      <header class="add-ai-head">
        <button v-if="step !== 'provider' && !props.provider" class="icon-btn" :aria-label="t('back')" @click="step = 'provider'">←</button>
        <h2>{{ step === "provider" ? t("aiDialogTitle") : name(chosen) }}</h2>
        <ol class="steps" aria-hidden="true">
          <li :class="{ on: step === 'provider' }">1</li>
          <li :class="{ on: step === 'setup' }">2</li>
          <li :class="{ on: step === 'model' }">3</li>
        </ol>
        <button class="icon-btn" :aria-label="t('close')" @click="emit('close')">×</button>
      </header>

      <!-- 1. Provider -->
      <div v-if="step === 'provider'" class="add-ai-body">
        <p class="hint">{{ t("aiPickProvider") }}</p>
        <div class="provider-grid">
          <button v-for="p in PROVIDER_INFO" :key="p.id" class="provider-card" @click="choose(p.id)">
            <strong>{{ name(p.id) }}</strong>
            <span class="muted small">{{ t(`aiKind_${p.kind}`) }}</span>
          </button>
        </div>
      </div>

      <!-- 2. Set up -->
      <div v-else-if="step === 'setup'" class="add-ai-body">
        <p v-if="models?.loading && !busy" class="muted">{{ t("aiChecking") }}</p>
        <template v-else>
          <template v-if="info.kind === 'proton'">
            <template v-if="noPlan">
              <p>{{ t("aiProtonNoPlan") }}</p>
              <p class="muted small">{{ models?.error }}</p>
            </template>
            <template v-else>
              <p>{{ t("aiProtonSignIn") }}</p>
              <p class="hint">{{ t("aiProtonPlan") }}</p>
              <p v-if="models?.error" class="bad small">{{ models.error }}</p>
            </template>
            <div class="row">
              <button class="btn" :class="{ primary: !noPlan }" :disabled="busy" @click="signIn">
                {{ busy ? t("aiWaitBrowser") : noPlan ? t("aiProtonOther") : t("aiProtonButton") }}
              </button>
              <button class="btn" :disabled="busy" @click="retry">{{ t("aiCheckAgain") }}</button>
            </div>
          </template>

          <template v-else-if="info.kind === 'key'">
            <p>{{ t("aiKeyAsk", { name: name(chosen) }) }}</p>
            <p v-if="free" class="hint">{{ t("aiFreeKey", { name: name(chosen) }) }}</p>
            <p v-else-if="chosen === 'lumoapi'" class="hint">{{ t("aiLumoApiKey") }}</p>
            <p v-if="free?.trainsOnFree" class="warning small">{{ t("aiTrainsOnFree", { name: name(chosen) }) }}</p>
            <p v-if="keySaved && problem === 'key'" class="bad small">{{ t("aiKeyRejected") }}</p>
            <p v-else-if="models?.error && problem !== 'key'" class="bad small">{{ models.error }}</p>
            <form class="row" @submit.prevent="checkKey">
              <input
                ref="keyInput"
                v-model="key"
                class="grow"
                type="password"
                autocomplete="off"
                spellcheck="false"
                :placeholder="t('aiKeyPlaceholder')"
                :aria-label="t('aiKeyPlaceholder')"
              />
              <button class="btn primary" type="submit" :disabled="busy || !key.trim()">{{ busy ? t("aiChecking") : t("aiKeyCheck") }}</button>
            </form>
            <p v-if="error" class="bad small">{{ error }}</p>
            <p class="hint">
              <a href="#" @click.prevent="openKeyPage(info)">{{ t("aiKeyMake", { name: name(chosen) }) }}</a>
              · {{ t("aiKeyWhere") }}
            </p>
            <p v-if="keySaved" class="hint"><a href="#" @click.prevent="removeKey">{{ t("aiKeyForget") }}</a></p>
          </template>

          <template v-else-if="info.kind === 'server'">
            <p>{{ t("aiServerAsk", { name: name(chosen) }) }}</p>
            <p class="hint">{{ t("aiServerHint") }}</p>
            <p v-if="models?.error && settings.magnitudeUrl" class="bad small">{{ errorMessage(models.error) }}</p>
            <form class="server-form" @submit.prevent="connect">
              <label class="field">
                <span>{{ t("aiServerUrl") }}</span>
                <input v-model="url" spellcheck="false" autocomplete="off" placeholder="http://192.168.1.10:10100" />
              </label>
              <label class="field">
                <span>{{ keySaved ? t("aiServerKeySaved") : t("aiServerKey") }}</span>
                <input v-model="key" type="password" autocomplete="off" spellcheck="false" />
              </label>
              <div class="row">
                <button class="btn primary" type="submit" :disabled="busy || !url.trim() || (!key.trim() && !keySaved)">
                  {{ busy ? t("aiChecking") : t("aiServerConnect") }}
                </button>
              </div>
            </form>
            <p v-if="error" class="bad small">{{ error }}</p>
            <p v-if="keySaved" class="hint"><a href="#" @click.prevent="removeKey">{{ t("aiKeyForget") }}</a></p>
          </template>

          <template v-else-if="info.kind === 'local'">
            <p>{{ t("aiLocalNotRunning", { name: name(chosen) }) }}</p>
            <p v-if="models?.error" class="muted small">{{ models.error }}</p>
            <p v-else class="muted small">{{ t("aiLocalNoModels") }}</p>
            <button class="btn" @click="retry">{{ t("aiCheckAgain") }}</button>
          </template>
          <p v-if="error && info.kind !== 'key' && info.kind !== 'server'" class="bad small">{{ error }}</p>
        </template>
      </div>

      <!-- 3. Model -->
      <div v-else class="add-ai-body">
        <p class="ok small">
          <template v-if="models?.note === 'known-claude'">{{ t("aiKnownClaude") }}</template>
          <template v-else>✓ {{ t("aiReady", { name: name(chosen), n: models?.models.length ?? 0 }) }}</template>
          <template v-if="info.kind === 'key'"> · <a href="#" @click.prevent="step = 'setup'">{{ t("aiKeyChange") }}</a></template>
          <template v-else-if="info.kind === 'server'"> · <a href="#" @click.prevent="step = 'setup'">{{ t("aiServerChange") }}</a></template>
        </p>
        <p v-if="free?.trainsOnFree" class="warning small">{{ t("aiTrainsOnFree", { name: name(chosen) }) }}</p>
        <input v-model="filter" class="pal-search" :placeholder="t('aiFilterModels')" :aria-label="t('aiFilterModels')" />
        <div class="model-list" role="listbox" :aria-label="t('aiModels')">
          <button
            v-for="m in shown"
            :key="m"
            class="model-item"
            role="option"
            :aria-selected="pick === m && !other.trim()"
            :class="{ on: pick === m && !other.trim() }"
            @click="(pick = m), (other = '')"
            @dblclick="apply(target)"
          >{{ m }}<span v-if="isFree(m)" class="muted small"> · {{ freeText(m) }}</span></button>
          <p v-if="!shown.length" class="muted small">{{ t("aiNoMatch") }}</p>
        </div>
        <label class="field">
          <span class="small muted">{{ t("aiOtherModel") }}</span>
          <input v-model="other" placeholder="…" />
        </label>
        <div class="row end">
          <template v-if="target === 'backup'">
            <button class="btn" :disabled="!model" @click="apply('main')">{{ t("aiMakeMain") }}</button>
            <button class="btn primary" :disabled="!model" @click="apply('backup')">{{ t("aiAddAsBackup") }}</button>
          </template>
          <button v-else class="btn primary" :disabled="!model" @click="apply(target)">{{ target === "main" ? t("aiUseAsMain") : t("aiSave") }}</button>
        </div>
      </div>
    </div>
  </div>
</template>
