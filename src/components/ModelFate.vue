<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<!-- Under an AI of the chain: its model is gone, stops soon, or isn't in the
     provider's list any more, with a replacement to switch to (modelWatch.ts). -->
<script setup lang="ts">
import { computed } from "vue";
import { t } from "../lib/i18n";
import { daysLeft, endingOf, forgetGone, isGone, modelWatch, replacementFor } from "../lib/modelWatch";

const props = defineProps<{ provider: string; model: string; models?: string[] }>();
const emit = defineEmits<{ replace: [model: string] }>();

const entry = computed(() => ({ provider: props.provider, model: props.model }));
const bare = (m: string) => m.trim().replace(/^models\//, "");

const fate = computed(() => {
  // Read so the view follows changes.
  void modelWatch.gone;
  if (!props.provider || !props.model.trim()) return null;
  const models = props.models ?? [];
  const suggest = replacementFor(entry.value, models);
  if (isGone(entry.value)) return { kind: "gone" as const, text: t("modelGone"), suggest };
  const left = daysLeft(entry.value);
  if (left !== null && left <= 60) return { kind: "ending" as const, text: t("modelEnding", { date: endingOf(entry.value)!, days: left }), suggest };
  // Listed by the provider no more (only when its list came in).
  if (models.length > 20 && !models.some((m) => bare(m) === bare(props.model))) return { kind: "unlisted" as const, text: t("modelUnlisted"), suggest };
  return null;
});
</script>

<template>
  <p v-if="fate" class="small model-fate" :class="fate.kind === 'ending' ? 'muted' : 'bad'">
    ⚠ {{ fate.text }}
    <template v-if="fate.suggest">
      {{ t("modelSuggest") }}
      <button class="btn small-btn" @click="emit('replace', fate.suggest!)">{{ fate.suggest }}</button>
    </template>
    <span v-else-if="fate.kind !== 'ending'">{{ t("modelPickOther") }}</span>
    <button v-if="fate.kind === 'gone'" class="btn small-btn" @click="forgetGone(entry)">{{ t("modelTryAgain") }}</button>
  </p>
</template>

<style scoped>
.model-fate {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
}
</style>
