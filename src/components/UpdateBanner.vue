<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<script setup lang="ts">
import { t } from "../lib/i18n";
import { installUpdate, updates } from "../lib/updater";

const emit = defineEmits<{ details: [] }>();
</script>

<template>
  <div v-if="updates.available" class="update-banner" role="status">
    <div class="ub-line">
      <span class="ub-dot" aria-hidden="true">↑</span>
      <span class="ub-text">{{ t("updateAvailable", { v: updates.available.version }) }}</span>
    </div>
    <div v-if="updates.installing" class="limit-track" role="progressbar" :aria-valuenow="Math.round((updates.progress ?? 0) * 100)">
      <div class="limit-fill" :style="{ width: Math.max((updates.progress ?? 0) * 100, 3) + '%' }" />
    </div>
    <div v-else class="row">
      <button class="btn primary small" @click="installUpdate">{{ t("updateNow") }}</button>
      <button class="link-btn small" @click="emit('details')">{{ t("details") }}</button>
    </div>
    <p v-if="updates.error" class="bad small">{{ updates.error }}</p>
  </div>
</template>
