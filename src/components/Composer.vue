<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import type { AvailableCommand, SessionConfigOption } from "@agentclientprotocol/sdk";
import { t } from "../lib/i18n";
import { settings } from "../lib/settings";
import { band, limitRows, usage as totals } from "../lib/usage";
import LimitBars from "./LimitBars.vue";

export interface SkillInfo {
  name: string;
  description: string;
  path: string;
  scope: string;
}

const props = defineProps<{
  busy: boolean;
  commands: AvailableCommand[];
  skills: SkillInfo[];
  configOptions: SessionConfigOption[];
  usage: { used: number; size: number; cost?: { amount: number; currency: string } | null } | null;
  /** A chat without a project: always read-only, so no mode picker. */
  chat?: boolean;
}>();
const emit = defineEmits<{ send: [text: string]; stop: []; option: [id: string, value: string]; openUsage: [] }>();

const text = ref("");
const area = ref<HTMLTextAreaElement>();
const picked = ref(0);

interface Suggestion {
  label: string;
  description: string;
  insert: string;
  kind: "command" | "skill";
}

const suggestions = computed<Suggestion[]>(() => {
  const m = /^\/(\S*)$/.exec(text.value);
  if (!m) return [];
  const q = m[1].toLowerCase();
  const cmds = props.commands.map((c) => ({
    label: "/" + c.name,
    description: c.description,
    insert: "/" + c.name + " ",
    kind: "command" as const,
  }));
  const skills = props.skills.map((s) => ({
    label: s.name,
    description: s.description,
    insert: `Use the skill \`${s.name}\`: `,
    kind: "skill" as const,
  }));
  return [...cmds, ...skills].filter((s) => s.label.toLowerCase().replace(/^\//, "").includes(q)).slice(0, 12);
});

watch(suggestions, () => (picked.value = 0));

function autosize() {
  const el = area.value;
  if (!el) return;
  el.style.height = "auto";
  el.style.height = Math.min(el.scrollHeight, 260) + "px";
}

function choose(s: Suggestion) {
  text.value = s.insert;
  void nextTick(() => {
    area.value?.focus();
    autosize();
  });
}

function send() {
  const v = text.value.trim();
  if (!v || props.busy) return;
  emit("send", v);
  text.value = "";
  void nextTick(autosize);
}

function onKey(e: KeyboardEvent) {
  const list = suggestions.value;
  if (list.length) {
    if (e.key === "ArrowDown") return e.preventDefault(), (picked.value = (picked.value + 1) % list.length);
    if (e.key === "ArrowUp") return e.preventDefault(), (picked.value = (picked.value + list.length - 1) % list.length);
    if (e.key === "Tab" || (e.key === "Enter" && !e.shiftKey)) {
      e.preventDefault();
      return choose(list[picked.value]);
    }
  }
  if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
    e.preventDefault();
    send();
  }
}

const selects = computed(() => props.configOptions.filter((o) => o.type === "select" && !(props.chat && o.category === "mode")));
const rows = computed(() => limitRows(t, settings, props.usage));
/** The ring shows the fullest bar, like a fuel gauge for whatever runs out first. */
const ringPct = computed(() => Math.max(0, ...rows.value.map((r) => r.pct ?? 0)));
const showLimits = ref(false);

function optionsOf(o: SessionConfigOption): { value: string; name: string }[] {
  if (o.type !== "select") return [];
  const opts = o.options as unknown as Array<{ value?: string; name: string; options?: { value: string; name: string }[] }>;
  return opts.flatMap((x) => (x.options ? x.options : [{ value: x.value!, name: x.name }]));
}

defineExpose({ focus: () => area.value?.focus() });
</script>

<template>
  <div class="composer">
    <div v-if="suggestions.length" class="suggest">
      <button
        v-for="(s, i) in suggestions"
        :key="s.kind + s.label"
        class="suggest-item"
        :class="{ on: i === picked }"
        @mousedown.prevent="choose(s)"
      >
        <span class="suggest-kind">{{ s.kind === "skill" ? t("skills") : "" }}</span>
        <span class="suggest-label">{{ s.label }}</span>
        <span class="suggest-desc">{{ s.description }}</span>
      </button>
    </div>
    <textarea
      ref="area"
      v-model="text"
      rows="1"
      :placeholder="t(chat ? 'chatPlaceholder' : 'placeholder')"
      @input="autosize"
      @keydown="onKey"
    />
    <div class="composer-bar">
      <label v-for="o in selects" :key="o.id" class="opt" :title="o.description ?? ''">
        <span>{{ o.category === "mode" ? t("mode") : o.category === "model" ? t("model") : o.name }}</span>
        <select :value="(o as any).currentValue" @change="emit('option', o.id, ($event.target as HTMLSelectElement).value)">
          <option v-for="v in optionsOf(o)" :key="v.value" :value="v.value">{{ v.name }}</option>
        </select>
      </label>
      <span class="spacer" />
      <span v-if="usage?.cost" class="usage">{{ usage.cost.amount.toLocaleString(undefined, { style: "currency", currency: usage.cost.currency }) }}</span>
      <div class="ring-wrap">
        <button class="ring-btn" :class="band(ringPct)" :title="t('limitsHeader')" @click="showLimits = !showLimits">
          <svg viewBox="0 0 36 36" width="20" height="20">
            <circle cx="18" cy="18" r="14" fill="none" stroke="var(--line)" stroke-width="5" />
            <circle
              class="ring-fill" cx="18" cy="18" r="14" fill="none" stroke-width="5" stroke-linecap="round"
              :stroke-dasharray="`${(ringPct * 88) / 100} 88`" transform="rotate(-90 18 18)"
            />
          </svg>
        </button>
        <template v-if="showLimits">
          <div class="pop-backdrop" @click="showLimits = false" />
          <div class="limits-pop">
            <div class="pop-head">
              <span class="muted">{{ t("limitsHeader") }} · {{ totals.provider || "lumo" }}</span>
              <button class="link-btn" @click="showLimits = false; emit('openUsage')">{{ t("seeAll") }} →</button>
            </div>
            <LimitBars :rows="rows" />
          </div>
        </template>
      </div>
      <button v-if="busy" class="btn danger" @click="emit('stop')">■ {{ t("stop") }}</button>
      <button v-else class="btn primary" :disabled="!text.trim()" @click="send">{{ t("send") }} ↵</button>
    </div>
  </div>
</template>
