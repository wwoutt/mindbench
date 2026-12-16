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
  <p class="small free-today" :class="{ compact }">
    <template v-if="left.ais">
      {{ t("freeToday", { requests: left.requests, tokens: fmtTokens(left.tokens), n: left.ais }) }}
      <span v-if="left.unknown" class="muted">{{ t("freeTodayUnknown", { n: left.unknown }) }}</span>
    </template>
    <span v-else class="muted">{{ t("freeTodayNone") }}</span>
  </p>
</template>
