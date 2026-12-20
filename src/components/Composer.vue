<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import type { AvailableCommand, SessionConfigOption } from "@agentclientprotocol/sdk";
import { t } from "../lib/i18n";
import { settings } from "../lib/settings";
import { band, limitRows, usage as totals } from "../lib/usage";
import LimitBars from "./LimitBars.vue";
import { call } from "../lib/bridge";
import { warmLocalAi } from "../lib/localAi";
import { formatBytes, matchFiles, MAX_IMAGE, MAX_TEXT, mentionAt, mentionsIn, readAttachment, type Attachment } from "../lib/attachments";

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
  /** The project folder, for `@` file mentions (none in a chat). */
  cwd?: string | null;
  /** Sending is off for now, e.g. while another device works on the conversation. */
  blocked?: boolean;
}>();
const emit = defineEmits<{
  send: [text: string, attachments: Attachment[], mentions: string[]];
  stop: [];
  option: [id: string, value: string];
  openUsage: [];
}>();

const text = ref("");
const area = ref<HTMLTextAreaElement>();
const fileInput = ref<HTMLInputElement>();
const picked = ref(0);
const caret = ref(0);
const attachments = ref<Attachment[]>([]);
const attachError = ref("");
// Counts dragenter/dragleave, which also fire for every child the drag passes over.
const dragDepth = ref(0);
const dragging = computed(() => dragDepth.value > 0);
const hasFiles = (e: DragEvent) => Array.from(e.dataTransfer?.types ?? []).includes("Files");

// The project's files, for `@`: loaded when `@` is first typed, kept for a minute.
const files = ref<string[]>([]);
let filesFor = "";
let filesAt = 0;
async function loadFiles() {
  const cwd = props.cwd;
  if (!cwd || (filesFor === cwd && Date.now() - filesAt < 60_000)) return;
  filesFor = cwd;
  filesAt = Date.now();
  try {
    files.value = await call<string[]>("project_files", { cwd });
  } catch {
    files.value = [];
  }
}

interface Suggestion {
  label: string;
  description: string;
  insert: string;
  kind: "command" | "skill" | "prompt" | "file";
}

const mention = computed(() => (props.cwd ? mentionAt(text.value, caret.value) : null));
watch(mention, (m) => m && void loadFiles());

const suggestions = computed<Suggestion[]>(() => {
  if (mention.value) {
    return matchFiles(files.value, mention.value.query).map((f) => ({
      label: f.slice(f.lastIndexOf("/") + 1),
      description: f,
      insert: "@" + f + " ",
      kind: "file" as const,
    }));
  }
  const m = /^\/(\S*)$/.exec(text.value);
  if (!m) return [];
  const q = m[1].toLowerCase();
  const cmds = props.commands.map((c) => ({
    label: "/" + c.name,
    description: c.description,
    insert: "/" + c.name + " ",
    kind: "command" as const,
  }));
  const skills = props.skills.map((s) =>
    s.scope.startsWith("prompt")
      ? { label: "/" + s.name, description: s.description, insert: "/" + s.name + " ", kind: "prompt" as const }
      : { label: s.name, description: s.description, insert: `Use the skill \`${s.name}\`: `, kind: "skill" as const },
  );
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
  let pos = s.insert.length;
  if (s.kind === "file" && mention.value) {
    const { start } = mention.value;
    text.value = text.value.slice(0, start) + s.insert + text.value.slice(caret.value);
    pos = start + s.insert.length;
  } else {
    text.value = s.insert;
  }
  void nextTick(() => {
    area.value?.focus();
    area.value?.setSelectionRange(pos, pos);
    caret.value = pos;
    autosize();
  });
}

function trackCaret() {
  caret.value = area.value?.selectionStart ?? text.value.length;
}

const canSend = computed(() => !!text.value.trim() || attachments.value.length > 0);

function send() {
  if (!canSend.value || props.busy || props.blocked) return;
  const v = text.value.trim();
  emit("send", v, attachments.value, mentionsIn(v, new Set(files.value)));
  text.value = "";
  attachments.value = [];
  attachError.value = "";
  void nextTick(autosize);
}

async function addFiles(list: FileList | File[] | null | undefined) {
  attachError.value = "";
  for (const file of Array.from(list ?? [])) {
    try {
      attachments.value.push(await readAttachment(file));
    } catch (e) {
      const max = formatBytes(file.type.startsWith("image/") ? MAX_IMAGE : MAX_TEXT);
      attachError.value = e === "too-big" ? t("attachTooBig", { name: file.name, max }) : t("attachUnsupported", { name: file.name || "?" });
    }
  }
}

function onPaste(e: ClipboardEvent) {
  const pasted = Array.from(e.clipboardData?.files ?? []);
  if (!pasted.length) return; // plain text: the textarea pastes it itself
  e.preventDefault();
  void addFiles(pasted);
}

function onDrop(e: DragEvent) {
  dragDepth.value = 0;
  if (!e.dataTransfer?.files.length) return;
  e.preventDefault();
  void addFiles(e.dataTransfer.files);
}

function onPick(e: Event) {
  const input = e.target as HTMLInputElement;
  void addFiles(input.files);
  input.value = "";
}

function imageUrl(a: Attachment): string {
  return `data:${a.mimeType};base64,${a.data}`;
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
  <div
    class="composer"
    :class="{ dragging }"
    @dragenter="hasFiles($event) && dragDepth++"
    @dragleave="hasFiles($event) && (dragDepth = Math.max(0, dragDepth - 1))"
    @dragover="hasFiles($event) && $event.preventDefault()"
    @drop="onDrop"
  >
    <div v-if="dragging" class="drop-hint">{{ t("dropHere") }}</div>
    <div v-if="suggestions.length" class="suggest">
      <button
        v-for="(s, i) in suggestions"
        :key="s.kind + s.label"
        class="suggest-item"
        :class="{ on: i === picked }"
        @mousedown.prevent="choose(s)"
      >
        <span class="suggest-kind">{{ s.kind === "skill" ? t("skills") : s.kind === "prompt" ? t("prompts") : s.kind === "file" ? "@" : "" }}</span>
        <span class="suggest-label">{{ s.label }}</span>
        <span class="suggest-desc">{{ s.description }}</span>
      </button>
    </div>
    <div v-if="attachments.length" class="attachments">
      <div v-for="(a, i) in attachments" :key="i" class="attachment" :title="a.name">
        <img v-if="a.kind === 'image'" :src="imageUrl(a)" alt="" />
        <span v-else class="att-icon">📄</span>
        <span class="att-name">{{ a.name }}</span>
        <button class="att-x" :aria-label="t('remove')" @click="attachments.splice(i, 1)">×</button>
      </div>
    </div>
    <p v-if="attachError" class="bad small att-error">{{ attachError }}</p>
    <textarea
      ref="area"
      v-model="text"
      rows="1"
      :placeholder="t(chat ? 'chatPlaceholder' : 'placeholder')"
      @input="autosize(); trackCaret(); warmLocalAi()"
      @keyup="trackCaret"
      @click="trackCaret"
      @keydown="onKey"
      @paste="onPaste"
    />
    <div class="composer-bar">
      <button class="icon-btn" :title="t('attach')" :aria-label="t('attach')" @click="fileInput?.click()">📎</button>
      <input ref="fileInput" type="file" multiple hidden @change="onPick" />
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
      <button v-else class="btn primary" :disabled="!canSend || blocked" @click="send">{{ t("send") }} ↵</button>
    </div>
  </div>
</template>
