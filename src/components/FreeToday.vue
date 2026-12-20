<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<!-- How much free use the AI list has left today, all free AIs together. -->
<script setup lang="ts">
import { computed } from "vue";
import { fmtTokens, freeToday } from "../lib/freeUse";
import { t } from "../lib/i18n";
import { aiChain, settings } from "../lib/settings";

defineProps<{ compact?: boolean }>();
const left = computed(() => freeToday(aiChain(settings)));
</script>

<template>
  <p v-if="!left.ais" class="small free-today muted" :class="{ compact }">{{ t("freeTodayNone") }}</p>
  <!-- The small card names the AIs without a known limit itself (UsageCard). -->
  <p v-else-if="compact" v-show="left.counted" class="small free-today compact" :title="t('freeToday', { requests: left.requests, tokens: fmtTokens(left.tokens), n: left.counted })">
    {{ t("freeTodayShort", { requests: left.requests }) }}
  </p>
  <p v-else class="small free-today">
    <template v-if="left.counted">{{ t("freeToday", { requests: left.requests, tokens: fmtTokens(left.tokens), n: left.counted }) }}</template>
    <span v-if="left.unknown" class="muted">{{ left.counted ? " " : "" }}{{ t("freeTodayUnknown", { n: left.unknown }) }}</span>
  </p>
</template>
