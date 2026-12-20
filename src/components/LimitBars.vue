<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<script setup lang="ts">
import { t } from "../lib/i18n";
import { band, type LimitRow } from "../lib/usage";

defineProps<{ rows: LimitRow[]; compact?: boolean }>();
</script>

<template>
  <div class="limits" :class="{ compact }">
    <div v-for="r in rows" :key="r.id" class="limit" :title="r.detail">
      <div class="limit-line">
        <span class="limit-label">{{ compact ? (r.short ?? r.label) : r.label }}</span>
        <span class="limit-meta">
          <template v-if="r.reset && !compact">{{ r.reset }}</template>
          <strong v-if="r.pct !== null">{{ Math.round(r.pct) }}%</strong>
          <span v-else class="muted">{{ r.detail }}</span>
        </span>
      </div>
      <div v-if="r.pct !== null" class="limit-track" role="meter" :aria-valuenow="Math.round(r.pct)" aria-valuemin="0" aria-valuemax="100" :aria-label="r.label">
        <div class="limit-fill" :class="band(r.pct)" :style="{ width: Math.max(r.pct, 1.5) + '%' }" />
      </div>
      <div v-if="!compact && r.pct !== null" class="limit-detail">{{ r.detail }}</div>
    </div>
    <p v-if="!compact && !rows.some((r) => r.pct !== null && r.id !== 'context')" class="limit-hint">{{ t("setBudgets") }}</p>
  </div>
</template>
