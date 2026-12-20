<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<script setup lang="ts">
import { computed } from "vue";
import { t } from "../lib/i18n";
import { settings } from "../lib/settings";
import { fmtTokens } from "../lib/freeUse";
import { cardRows, limitRows, refreshUsage, todayPerAi, usage, usesLumo } from "../lib/usage";
import LimitBars from "./LimitBars.vue";
import PlanBadge from "./PlanBadge.vue";
import FreeToday from "./FreeToday.vue";

defineProps<{ active: boolean }>();
const emit = defineEmits<{ open: [] }>();

// Small: the tokens of all AIs together and per AI; a limit only once it's half used
// (all of them on the usage screen).
const bars = computed(() => cardRows(limitRows(t, settings)));
const day = computed(() => usage.today.input + usage.today.output);
const week = computed(() => fmtTokens(usage.thisWeek.input + usage.thisWeek.output));
const perAi = computed(() => todayPerAi(usage.todayByProvider));
const perAiLine = computed(() => perAi.value.map((x) => `${x.name} ${fmtTokens(x.tokens)}`).join(" · "));
const perAiTitle = computed(() => perAi.value.map((x) => `${x.name}: ${fmtTokens(x.tokens)} ${t("tokens")} · ${x.calls} ${t("requests")}`).join("\n"));
</script>

<template>
  <div class="usage-card" :class="{ on: active }" role="button" tabindex="0" @click="emit('open')" @keydown.enter="emit('open')">
    <div class="uc-head">
      <span>{{ t("usageAllAis") }}</span>
      <button class="icon-btn" :class="{ spin: usage.loading }" :title="t('refresh')" @click.stop="refreshUsage(true)">↻</button>
    </div>
    <PlanBadge v-if="usesLumo() && usage.plan !== 'not-lumo'" />
    <div class="uc-total">
      <span v-if="day">{{ t("today") }} <strong>{{ fmtTokens(day) }}</strong> {{ t("tokens") }}</span>
      <span v-else class="muted">{{ t("usageNoneToday") }}</span>
      <span class="muted">{{ t("usageWeek", { n: week }) }}</span>
    </div>
    <p v-if="perAiLine" class="uc-line muted" :title="perAiTitle">{{ perAiLine }}</p>
    <LimitBars v-if="bars.length" :rows="bars" compact />
    <FreeToday compact />
  </div>
</template>
