<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<script setup lang="ts">
import { computed, ref } from "vue";
import { call, openExternal } from "../lib/bridge";
import { t } from "../lib/i18n";
import { saveSettings, settings } from "../lib/settings";
import { fmtTokens, limitRows, refreshUsage, usage, usesLumo, type Totals } from "../lib/usage";
import LimitBars from "./LimitBars.vue";
import PlanBadge from "./PlanBadge.vue";
import FreeToday from "./FreeToday.vue";

const UPGRADE_URL = "https://account.proton.me/lumo/dashboard";
const busy = ref(false);
const rows = computed(() => limitRows(t, settings));
// Free AIs unused today without a known limit: folded into one line.
const idle = computed(() => rows.value.filter((r) => r.idle));
const inUse = computed(() => rows.value.filter((r) => !r.idle));

function setBudget(key: "dailyBudget" | "weeklyBudget", value: string) {
  settings[key] = Math.max(0, Math.round(Number(value.replace(/[^\d]/g, "")) || 0));
  saveSettings();
}
const hover = ref<number | null>(null);

const tiles = computed(() => [
  { label: t("today"), v: usage.today },
  { label: t("last7"), v: usage.week },
  { label: t("last30"), v: usage.month },
]);
const total = (x: Totals) => x.input + x.output;
const maxDay = computed(() => Math.max(1, ...usage.days.map((d) => d.tokens)));
const providers = computed(() => Object.entries(usage.byProvider).sort((a, b) => total(b[1]) - total(a[1])));
const updated = computed(() =>
  usage.updatedAt ? t("updated", { t: new Date(usage.updatedAt).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" }) }) : "",
);
const shortDate = (d: string) => new Date(d + "T12:00:00").toLocaleDateString([], { day: "numeric", month: "short" });

async function signIn(action: "login" | "logout") {
  busy.value = true;
  try {
    await call("lumo_cli", { args: [action], cwd: null, lumo: settings.lumoPath || null });
  } finally {
    busy.value = false;
    await refreshUsage(true);
  }
}
const emit = defineEmits<{ localModel: [] }>();
</script>

<template>
  <section class="page">
    <div class="page-head">
      <h1>{{ t("usageTitle") }}</h1>
      <span class="muted small">{{ updated }}</span>
      <button class="btn" :disabled="usage.loading" @click="refreshUsage(true)">↻ {{ t("refresh") }}</button>
    </div>
    <p v-if="usage.error" class="bad small">{{ usage.error }}</p>

    <div v-if="usesLumo()" class="card">
      <div class="row wrap">
        <PlanBadge />
        <span v-if="usage.account" class="muted">{{ usage.account }}</span>
        <span v-if="usage.keyUntil" class="muted small">· {{ t("keyUntil") }} {{ usage.keyUntil }}</span>
        <span class="spacer" />
        <button v-if="usage.signedIn === false" class="btn primary" :disabled="busy" @click="signIn('login')">{{ t("login") }}</button>
      </div>
      <p v-if="usage.plan === 'no-api' || usage.plan === 'error'" class="plan-msg">{{ usage.planMessage }}</p>
      <div v-if="usage.plan === 'no-api'" class="row">
        <button class="btn" @click="openExternal(UPGRADE_URL)">{{ t("upgrade") }} ↗</button>
        <button class="btn primary" @click="emit('localModel')">{{ t("localSetUp") }}</button>
      </div>
    </div>

    <div class="card limits-card">
      <div class="pop-head">
        <h2>{{ t("limitsHeader") }} · {{ usage.provider || "lumo" }}</h2>
      </div>
      <FreeToday />
      <LimitBars :rows="inUse" />
      <details v-if="idle.length" class="idle-ais">
        <summary class="muted">{{ t("limitsIdleAll", { n: idle.length }) }}</summary>
        <LimitBars :rows="idle" />
      </details>
      <details class="budgets">
        <summary>{{ t("budgetsTitle") }}</summary>
        <div class="row wrap">
          <label class="field grow">
            <span>{{ t("dailyBudget") }}</span>
            <input inputmode="numeric" :value="settings.dailyBudget || ''" placeholder="0" @change="setBudget('dailyBudget', ($event.target as HTMLInputElement).value)" />
          </label>
          <label class="field grow">
            <span>{{ t("weeklyBudget") }}</span>
            <input inputmode="numeric" :value="settings.weeklyBudget || ''" placeholder="0" @change="setBudget('weeklyBudget', ($event.target as HTMLInputElement).value)" />
          </label>
        </div>
      </details>
    </div>

    <div class="tiles">
      <div v-for="tile in tiles" :key="tile.label" class="tile">
        <div class="tile-label">{{ tile.label }}</div>
        <div class="tile-value">{{ fmtTokens(total(tile.v)) }} <span class="tile-unit">{{ t("tokens") }}</span></div>
        <div class="tile-sub">
          {{ fmtTokens(tile.v.input) }} {{ t("input").toLowerCase() }} · {{ fmtTokens(tile.v.output) }}
          {{ t("output").toLowerCase() }} · {{ tile.v.calls }} {{ t("calls") }}
        </div>
      </div>
    </div>

    <div class="card">
      <h2>{{ t("perDay") }}</h2>
      <div class="bars" role="img" :aria-label="t('perDay')" @mouseleave="hover = null">
        <div
          v-for="(d, i) in usage.days"
          :key="d.date"
          class="bar-slot"
          @mouseenter="hover = i"
        >
          <div class="bar" :style="{ height: (d.tokens / maxDay) * 100 + '%' }" :class="{ zero: !d.tokens, on: hover === i }" />
        </div>
        <div
          v-if="hover !== null && usage.days[hover]"
          class="bar-tip"
          :style="{
            left: ((hover + 0.5) / usage.days.length) * 100 + '%',
            transform: hover < 2 ? 'translateX(-15%)' : hover > usage.days.length - 3 ? 'translateX(-85%)' : 'translateX(-50%)',
          }"
        >
          <strong>{{ shortDate(usage.days[hover].date) }}</strong><br />
          {{ fmtTokens(usage.days[hover].tokens) }} {{ t("tokens") }} · {{ usage.days[hover].calls }} {{ t("calls") }}
        </div>
      </div>
      <div v-if="usage.days.length" class="bar-axis">
        <span>{{ shortDate(usage.days[0].date) }}</span>
        <span>{{ t("today") }}</span>
      </div>
    </div>

    <div v-if="usesLumo()" class="card">
      <h2>{{ t("limitsTitle") }}</h2>
      <table v-if="usage.limits && typeof usage.limits === 'object'" class="table">
        <tbody><tr v-for="(v, k) in usage.limits" :key="k"><td>{{ k }}</td><td class="num">{{ v }}</td></tr></tbody>
      </table>
      <p v-else class="hint">{{ t("limitsNone") }}</p>
    </div>

    <div v-if="usage.keys.length" class="card">
      <h2>{{ t("serverUsage") }}</h2>
      <table class="table">
        <thead><tr><th>{{ t("keys") }}</th><th>{{ t("keyUntil") }}</th><th class="num">{{ t("tokens") }}</th><th class="num">{{ t("calls") }}</th></tr></thead>
        <tbody>
        <tr v-for="k in usage.keys" :key="k.name">
          <td>{{ k.name }} <span v-if="k.active" class="tag">{{ t("inUse") }}</span></td>
          <td>{{ k.expires }}</td>
          <td class="num">{{ fmtTokens(k.tokens) }}</td>
          <td class="num">{{ k.calls }}</td>
        </tr>
        </tbody>
      </table>
    </div>

    <div class="card">
      <h2>{{ t("byProvider") }}</h2>
      <table v-if="providers.length" class="table">
        <thead><tr><th>{{ t("provider") }}</th><th class="num">{{ t("input") }}</th><th class="num">{{ t("output") }}</th><th class="num">{{ t("calls") }}</th></tr></thead>
        <tbody>
        <tr v-for="[p, v] in providers" :key="p">
          <td>{{ p }}</td><td class="num">{{ fmtTokens(v.input) }}</td><td class="num">{{ fmtTokens(v.output) }}</td><td class="num">{{ v.calls }}</td>
        </tr>
        </tbody>
      </table>
      <p v-else class="hint">{{ t("noUsage") }}</p>
    </div>

    <p class="hint">{{ t("usageHint") }}</p>
  </section>
</template>
