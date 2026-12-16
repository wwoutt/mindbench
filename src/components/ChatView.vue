<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<script setup lang="ts">
import { errorMessage } from "../lib/ai";
import { computed, nextTick, onMounted, ref, watch } from "vue";
import type { AgentConnection, SessionView } from "../lib/agent";
import { t, type Key } from "../lib/i18n";
import Markdown from "./Markdown.vue";
import ToolCard from "./ToolCard.vue";
import Composer, { type SkillInfo } from "./Composer.vue";
import { promptBlocks, type Attachment } from "../lib/attachments";
import ChangesPanel from "./ChangesPanel.vue";
import { sessionChanges } from "../lib/changes";
import { exportFileName, toMarkdown } from "../lib/exportMd";
import { saveTextFile } from "../lib/bridge";
import { aiLabel } from "../lib/fallback";
import { aiChain, settings } from "../lib/settings";
import { sync } from "../lib/sync";
import { fits, routing, taskKinds, type TaskKind } from "../lib/tasks";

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

/** Another device works on this conversation now. */
const elsewhere = computed(() => sync.remoteBusy[props.session.id] ?? null);
const lastOn = computed(() => sync.lastOn[props.session.id] ?? null);

// A turn arrived from another device: show it (Lumo Code reads the file again).
// Not while that device is still at it: loading in another folder makes Lumo
// Code write a line, which would split the conversation mid-turn.
let reloading = false;
watch(
  () => [sync.changedAt[props.session.id], elsewhere.value],
  async () => {
    if (props.session.busy || props.session.loaded || elsewhere.value || reloading) return;
    reloading = true;
    try {
      await props.agent.loadSession(props.session.id);
    } finally {
      reloading = false;
    }
  },
);

function errorText(text: string) {
  return text.startsWith("stopReason_") ? t(text as Key) : errorMessage(text);
}

const chain = computed(() => aiChain(settings));

/** Light or heavy work for this conversation, by hand; "" = guessed per message. */
const taskKind = computed({
  get: () => taskKinds[props.session.id] ?? "",
  set: (v: TaskKind | "") => {
    if (v) taskKinds[props.session.id] = v;
    else delete taskKinds[props.session.id];
  },
});
const switching = ref(false);

/** Runs this conversation on another AI of the chain from here on. */
async function switchAi(index: number) {
  if (index === props.agent.aiIndex || props.session.busy) return;
  switching.value = true;
  try {
    await props.agent.useAi(index);
    await props.agent.loadSession(props.session.id);
  } finally {
    switching.value = false;
  }
}

async function nextAi() {
  await props.agent.moveToNextAi(props.session);
}

const showChanges = ref(false);
const changeCount = computed(() => (props.chat ? 0 : sessionChanges(state.value.items).length));
const saved = ref("");

async function exportChat() {
  const md = toMarkdown(title.value, props.chat ? null : props.session.cwd, state.value.items, {
    you: t("exportYou"),
    lumo: aiLabel(props.agent.ai, "AI"),
    thought: t("thought"),
    tool: t("exportTool"),
    folder: t("exportFolder"),
    exported: t("exportExported"),
  });
  const where = await saveTextFile(exportFileName(title.value), md).catch((e) => String(e));
  if (where) {
    saved.value = t("exportSaved", { p: where });
    setTimeout(() => (saved.value = ""), 4000);
  }
}

defineExpose({ exportChat, toggleChanges: () => (showChanges.value = !showChanges.value && !props.chat) });

async function send(text: string, attachments: Attachment[], mentions: string[]) {
  stick.value = true;
  const extra = promptBlocks(attachments, mentions, props.chat ? null : props.session.cwd);
  const shown = attachments.map((a) => ({ name: a.name, url: a.kind === "image" ? `data:${a.mimeType};base64,${a.data}` : undefined }));
  const say = text || t("seeAttachment");
  if (props.session.planFirst && !props.chat) await props.agent.planFirst(props.session, say, extra, shown);
  else await props.agent.prompt(props.session, say, extra, shown);
}

/** The AI that carries out a plan: the first one marked for light work (if any is
 *  marked), else the one in use. */
const planRunner = computed(() => {
  const c = chain.value;
  if (!routing(c)) return null;
  const i = c.findIndex((e) => e.use === "light");
  const e = c[i >= 0 ? i : c.findIndex((x) => fits(x, "light"))];
  return e ? aiLabel(e, t("lumoSetting")) : null;
});

function togglePlanFirst() {
  props.session.planFirst = !props.session.planFirst;
}
</script>

<template>
  <section class="chat">
    <header class="chat-head">
      <div class="chat-head-text">
        <div class="chat-title">{{ title }}</div>
        <div v-if="!chat" class="chat-path">{{ session.cwd }}</div>
        <div v-if="lastOn && !elsewhere" class="chat-path">⇄ {{ t("syncLastOn", { device: lastOn }) }}</div>
      </div>
      <span v-if="saved" class="ok small">{{ saved }}</span>
      <label v-if="chain.length > 1" class="ai-pick" :title="t('aiInUse')">
        <span class="muted small">AI</span>
        <select :value="agent.aiIndex" :disabled="session.busy || switching" @change="switchAi(Number(($event.target as HTMLSelectElement).value))">
          <option v-for="(a, i) in chain" :key="i" :value="i">{{ i + 1 }}. {{ aiLabel(a, t("lumoSetting")) }}{{ agent.costWord(a) ? ` · ${agent.costWord(a)}` : "" }}</option>
        </select>
      </label>
      <select v-if="routing(chain)" v-model="taskKind" class="task-pick" :title="t('taskKind')" :aria-label="t('taskKind')">
        <option value="">{{ t("taskKindAuto") }}</option>
        <option value="light">{{ t("taskKindLight") }}</option>
        <option value="heavy">{{ t("taskKindHeavy") }}</option>
      </select>
      <button
        v-if="!chat"
        class="btn small-btn"
        :class="{ on: session.planFirst }"
        :aria-pressed="!!session.planFirst"
        :title="t(routing(chain) ? 'planFirstHint' : 'planFirstHintOne')"
        @click="togglePlanFirst"
      >
        📋 {{ t("planFirst") }}
      </button>
      <button v-if="!chat" class="btn small-btn" :class="{ on: showChanges }" title="Ctrl+J" @click="showChanges = !showChanges">
        {{ t("changes") }}<span v-if="changeCount" class="count">{{ changeCount }}</span>
      </button>
      <button class="btn small-btn" :disabled="!state.items.length" title="Ctrl+Shift+E" @click="exportChat">⤓ {{ t("exportChat") }}</button>
    </header>
    <ChangesPanel v-if="showChanges && !chat" :items="state.items" :cwd="session.cwd" @close="showChanges = false" />

    <div ref="scroller" class="transcript" @scroll="onScroll">
      <div class="transcript-inner">
        <template v-for="it in state.items" :key="it.key">
          <div v-if="it.type === 'user'" class="msg user">
            <div class="bubble">
              <div v-if="it.attachments?.length" class="bubble-atts">
                <template v-for="(a, i) in it.attachments" :key="i">
                  <img v-if="a.url" :src="a.url" :alt="a.name" class="bubble-img" />
                  <span v-else class="att-chip">📄 {{ a.name }}</span>
                </template>
              </div>
              {{ it.text }}
            </div>
          </div>
          <template v-else-if="it.type === 'agent'">
            <div class="msg agent"><Markdown :text="it.text" /></div>
            <div v-if="it.by" class="msg-by muted">{{ it.by }}</div>
          </template>
          <details v-else-if="it.type === 'thought'" class="msg thought">
            <summary>{{ t("thought") }}</summary>
            <Markdown :text="it.text" />
          </details>
          <ToolCard
            v-else-if="it.type === 'tool'"
            :tool="it.tool"
            :busy="session.busy || !!elsewhere"
            @answer="(o) => agent.answerPermission(session.id, it.tool.id, o)"
            @allow-held="agent.allowHeldBack(session, it.tool)"
          />
          <div v-else-if="it.type === 'notice'" class="msg notice" :class="it.severity">
            <strong>{{ it.title }}</strong> <span v-if="it.description">{{ it.description }}</span>
          </div>
          <div v-else-if="it.type === 'error'" class="msg error">{{ errorText(it.text) }}</div>
        </template>
        <div v-if="state.canSwitchAi && !session.busy" class="msg notice warning row">
          <span>{{ t("aiNextIs", { ai: aiLabel(chain[agent.aiIndex + 1] ?? chain[0], t("lumoSetting")) }) }}</span>
          <button class="btn primary small-btn" @click="nextAi">{{ t("aiNext") }} →</button>
        </div>
        <div v-if="session.planReady !== undefined && !session.busy && !chat" class="msg notice info row">
          <span>{{ t("planReady") }}</span>
          <button class="btn primary small-btn" :disabled="!!elsewhere" @click="agent.runPlan(session)">
            ▶ {{ planRunner ? t("planRunWith", { ai: planRunner }) : t("planRunBtn") }}
          </button>
        </div>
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
      <div v-if="elsewhere" class="msg notice warning elsewhere"><span class="dots" /> {{ t("syncBusyHere", { device: elsewhere }) }}</div>
      <Composer
        ref="composer"
        :busy="session.busy"
        :blocked="!!elsewhere"
        :commands="state.commands"
        :skills="skills"
        :config-options="state.configOptions"
        :usage="state.usage"
        :chat="chat"
        :cwd="chat ? null : session.cwd"
        @send="send"
        @stop="agent.cancel(session)"
        @option="(id, v) => agent.setOption(session, id, v)"
        @open-usage="emit('openUsage')"
      />
    </div>
  </section>
</template>
