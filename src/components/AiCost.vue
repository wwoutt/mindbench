<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<!-- What an AI of the list costs, and for a free one how much is left today. -->
<script setup lang="ts">
import { computed } from "vue";
import { freeTwin } from "../lib/freeAis";
import { aiStatus, fmtTokens } from "../lib/freeUse";
import { t } from "../lib/i18n";

const props = defineProps<{ provider: string; model: string; models?: string[] }>();
const emit = defineEmits<{ useFree: [model: string] }>();

const st = computed(() => aiStatus({ provider: props.provider, model: props.model }));
const twin = computed(() => freeTwin(props.provider, props.model, props.models ?? []));
const time = (ms: number) => new Date(ms).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });

const parts = computed(() => {
  const s = st.value;
  if (s.cost === "unknown") return [];
  if (s.cost === "own") return [t("costOwn"), t("costOwnNote")];
  if (s.cost === "paid") return [t("costPaid"), t("costPaidNote")];
  const out = [t("costFree")];
  if (s.out) out.push(s.out.until ? t("costOutUntil", { time: time(s.out.until) }) : t("costOut"));
  else {
    if (s.requestsLeft !== null) out.push(t("costLeftRequests", { left: s.requestsLeft, limit: s.requests ?? 0 }));
    if (s.tokensLeft !== null) out.push(t("costLeftTokens", { left: fmtTokens(s.tokensLeft) }));
    if (s.requestsLeft === null && s.tokensLeft === null) out.push(t("costNoNumbers"));
  }
  return out;
});
</script>

<template>
  <p v-if="parts.length" class="small ai-cost" :class="st.cost">
    <span class="cost-tag">{{ parts[0] }}</span>
    <span v-if="parts.length > 1" class="muted"> · {{ parts.slice(1).join(" · ") }}</span>
    <span v-if="st.trains" class="warning-text"> · {{ t("costTrains") }}</span>
    <template v-if="twin">
      <br />{{ t("freeTwin", { model: twin }) }}
      <button class="btn small-btn" @click="emit('useFree', twin)">{{ t("freeTwinUse") }}</button>
    </template>
  </p>
</template>
