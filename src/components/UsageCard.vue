<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<script setup lang="ts">
import { computed } from "vue";
import { t } from "../lib/i18n";
import { settings } from "../lib/settings";
import { limitRows, mainAiName, refreshUsage, usage, usesLumo } from "../lib/usage";
import LimitBars from "./LimitBars.vue";
import PlanBadge from "./PlanBadge.vue";
import FreeToday from "./FreeToday.vue";

defineProps<{ active: boolean }>();
const emit = defineEmits<{ open: [] }>();

const rows = computed(() => limitRows(t, settings));
</script>

<template>
  <div class="usage-card" :class="{ on: active }" role="button" tabindex="0" @click="emit('open')" @keydown.enter="emit('open')">
    <div class="uc-head">
      <span>{{ t("limitsHeader") }} · {{ mainAiName() }}</span>
      <button class="icon-btn" :class="{ spin: usage.loading }" :title="t('refresh')" @click.stop="refreshUsage(true)">↻</button>
    </div>
    <PlanBadge v-if="usesLumo() && usage.plan !== 'not-lumo'" />
    <LimitBars :rows="rows" compact />
    <FreeToday compact />
  </div>
</template>
