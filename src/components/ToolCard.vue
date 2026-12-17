<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<script setup lang="ts">
import { computed, ref } from "vue";
import type { ToolState } from "../lib/transcript";
import { textOf } from "../lib/transcript";
import { t, type Key } from "../lib/i18n";
import DiffView from "./DiffView.vue";
import McpApp from "./McpApp.vue";
import type { McpApp as McpAppInfo } from "../lib/mcp";
import { heldBack } from "../lib/guard";

const props = defineProps<{ tool: ToolState; busy?: boolean }>();
const emit = defineEmits<{ answer: [optionId: string | null]; allowHeld: [] }>();

const ICONS: Record<string, string> = {
  read: "📄",
  edit: "✎",
  delete: "🗑",
  move: "⇄",
  search: "⌕",
  execute: "›_",
  think: "💭",
  fetch: "🌐",
  switch_mode: "⇆",
  other: "•",
};

const asking = computed(() => !!props.tool.permission && !props.tool.permission.answer);
const hasDiff = computed(() => props.tool.content.some((c) => c.type === "diff"));
const open = ref(false);
/** Held back by the guard (guard.ts): needs your OK for this exact call. */
const held = computed(() => (props.tool.permission ? null : heldBack(props.tool)));
const risk = computed(() => props.tool.guard ?? held.value);
/** An MCP tool's own page (MCP Apps), shown under the card without opening it. */
const app = computed(() => (props.tool.rawOutput as { mcpApp?: McpAppInfo } | undefined)?.mcpApp);
const expanded = computed(() => open.value || asking.value || hasDiff.value);

const statusClass = computed(() => props.tool.status ?? "pending");
const answerName = computed(() => {
  const p = props.tool.permission;
  if (!p?.answer) return "";
  if (p.answer === "cancelled") return t("cancelled");
  return p.options.find((o) => o.optionId === p.answer)?.name ?? p.answer;
});

function json(v: unknown) {
  return typeof v === "string" ? v : JSON.stringify(v, null, 2);
}
</script>

<template>
  <div class="tool" :class="[statusClass, { asking, risky: !!risk && (asking || (held && !tool.guardAllowed)) }]">
    <button class="tool-head" @click="open = !open">
      <span class="tool-icon">{{ ICONS[tool.kind ?? "other"] ?? "•" }}</span>
      <span class="tool-title">{{ tool.title }}</span>
      <span class="tool-status" :class="statusClass">{{ tool.status ?? "pending" }}</span>
      <span class="chev" :class="{ open: expanded }">›</span>
    </button>

    <div v-if="expanded" class="tool-body">
      <div v-if="tool.locations.length && !hasDiff" class="tool-locs">
        <code v-for="l in tool.locations" :key="l.path + (l.line ?? '')">{{ l.path }}{{ l.line ? ":" + l.line : "" }}</code>
      </div>
      <template v-for="(c, i) in tool.content" :key="i">
        <DiffView v-if="c.type === 'diff'" :path="c.path" :old-text="c.oldText" :new-text="c.newText" />
        <pre v-else-if="c.type === 'content'" class="tool-out">{{ textOf(c.content) }}</pre>
        <div v-else-if="c.type === 'terminal'" class="tool-out">terminal {{ c.terminalId }}</div>
      </template>
      <details v-if="tool.rawInput !== undefined && !hasDiff" class="tool-raw">
        <summary>{{ t("input") }}</summary>
        <pre>{{ json(tool.rawInput) }}</pre>
      </details>
    </div>

    <McpApp v-if="app" :key="app.id" :app="app" />

    <div v-if="risk && (asking || held)" class="guard-why">
      🛡 <strong>{{ t(held ? "guardHeld" : "guardAsks") }}</strong> {{ t(`guardCat_${risk.category}` as Key) }}
      <code>{{ risk.detail }}</code>
    </div>
    <div v-if="held" class="perm">
      <span v-if="tool.guardAllowed" class="perm-done">{{ t("guardAllowedOnce") }}</span>
      <template v-else>
        <span class="perm-q">{{ t("guardOnlyYou") }}</span>
        <div class="perm-buttons">
          <button class="btn" :disabled="busy" @click="emit('allowHeld')">{{ t("guardAllowOnce") }}</button>
        </div>
      </template>
    </div>
    <div v-if="tool.permission" class="perm">
      <template v-if="asking">
        <span class="perm-q">{{ t("permissionAsked") }}</span>
        <div class="perm-buttons">
          <button
            v-for="o in tool.permission.options"
            :key="o.optionId"
            :class="o.kind.startsWith('allow') ? (o.kind === 'allow_once' ? 'btn primary' : 'btn') : 'btn danger'"
            @click="emit('answer', o.optionId)"
          >
            {{ o.name }}
          </button>
        </div>
      </template>
      <span v-else class="perm-done">{{ t("answered") }}: {{ answerName }}</span>
    </div>
  </div>
</template>
