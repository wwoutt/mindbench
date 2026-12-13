<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<script setup lang="ts">
import { computed } from "vue";
import { t, type Key } from "../lib/i18n";
import { usage } from "../lib/usage";

// Status always shows an icon and words, never colour alone.
const look = computed(() => {
  switch (usage.plan) {
    case "ok":
      return { icon: "✓", cls: "good" };
    case "no-api":
      return { icon: "!", cls: "warn" };
    case "signed-out":
      return { icon: "!", cls: "warn" };
    case "error":
      return { icon: "×", cls: "bad" };
    case "checking":
      return { icon: "…", cls: "neutral" };
    default:
      return { icon: "●", cls: "neutral" };
  }
});
const label = computed(() => t(`plan_${usage.plan}` as Key, { p: usage.provider }));
</script>

<template>
  <span class="plan-badge" :class="look.cls"><span class="pb-icon">{{ look.icon }}</span>{{ label }}</span>
</template>
