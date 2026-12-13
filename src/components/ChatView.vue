<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from "vue";
import type { AgentConnection, SessionView } from "../lib/agent";
import { t, type Key } from "../lib/i18n";
import Markdown from "./Markdown.vue";
import ToolCard from "./ToolCard.vue";
import Composer, { type SkillInfo } from "./Composer.vue";

const props = defineProps<{ agent: AgentConnection; session: SessionView; skills: SkillInfo[]; chat?: boolean }>();
const emit = defineEmits<{ openUsage: [] }>();

const scroller = ref<HTMLElement>();
const composer = ref<InstanceType<typeof Composer>>();
const stick = ref(true);

const state = computed(() => props.session.state);
const title = computed(
  () => state.value.title ?? props.agent.sessionList.find((s) => s.sessionId === props.session.id)?.title ?? t(props.chat ? "newChat" : "newSession"),
);
const planDone = computed(() => state.value.plan.filter((p) => p.status === "completed").length);
const lastIsAgentText = computed(() => {
  const last = state.value.items[state.value.items.length - 1];
  return last && (last.type === "agent" || last.type === "tool");
});

function onScroll() {
  const el = scroller.value!;
  stick.value = el.scrollHeight - el.scrollTop - el.clientHeight < 80;
}

function toBottom() {
  if (!stick.value) return;
  void nextTick(() => scroller.value?.scrollTo({ top: scroller.value.scrollHeight }));
}

watch(() => [state.value.items.length, JSON.stringify(state.value.items[state.value.items.length - 1] ?? "").length], toBottom);
watch(() => props.session.id, () => {
  stick.value = true;
  toBottom();
  composer.value?.focus();
});
onMounted(() => {
  toBottom();
  composer.value?.focus();
});

function errorText(text: string) {
  return text.startsWith("stopReason_") ? t(text as Key) : text;
}

async function send(text: string) {
  stick.value = true;
  await props.agent.prompt(props.session, text);
}
</script>

<template>
  <section class="chat">
    <header class="chat-head">
      <div class="chat-title">{{ title }}</div>
      <div v-if="!chat" class="chat-path">{{ session.cwd }}</div>
    </header>

    <div ref="scroller" class="transcript" @scroll="onScroll">
      <div class="transcript-inner">
        <template v-for="it in state.items" :key="it.key">
          <div v-if="it.type === 'user'" class="msg user"><div class="bubble">{{ it.text }}</div></div>
          <div v-else-if="it.type === 'agent'" class="msg agent"><Markdown :text="it.text" /></div>
          <details v-else-if="it.type === 'thought'" class="msg thought">
            <summary>{{ t("thought") }}</summary>
            <Markdown :text="it.text" />
          </details>
          <ToolCard
            v-else-if="it.type === 'tool'"
            :tool="it.tool"
            @answer="(o) => agent.answerPermission(session.id, it.tool.id, o)"
          />
          <div v-else-if="it.type === 'notice'" class="msg notice" :class="it.severity">
            <strong>{{ it.title }}</strong> <span v-if="it.description">{{ it.description }}</span>
          </div>
          <div v-else-if="it.type === 'error'" class="msg error">{{ errorText(it.text) }}</div>
        </template>
        <div v-if="session.busy && !lastIsAgentText" class="msg thinking"><span class="dots" />{{ t("thinking") }}</div>
      </div>
    </div>

    <div class="chat-foot">
      <details v-if="state.plan.length" class="plan" open>
        <summary>{{ t("plan") }} <span class="muted">{{ planDone }}/{{ state.plan.length }}</span></summary>
        <ul>
          <li v-for="(p, i) in state.plan" :key="i" :class="p.status">
            <span class="plan-mark">{{ p.status === "completed" ? "✓" : p.status === "in_progress" ? "◐" : "○" }}</span>
            {{ p.content }}
          </li>
        </ul>
      </details>
      <Composer
        ref="composer"
        :busy="session.busy"
        :commands="state.commands"
        :skills="skills"
        :config-options="state.configOptions"
        :usage="state.usage"
        :chat="chat"
        @send="send"
        @stop="agent.cancel(session)"
        @option="(id, v) => agent.setOption(session, id, v)"
        @open-usage="emit('openUsage')"
      />
    </div>
  </section>
</template>
