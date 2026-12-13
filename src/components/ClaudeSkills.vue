<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { call } from "../lib/bridge";
import { t } from "../lib/i18n";

interface ClaudeSkill {
  name: string;
  description: string;
  dir: string;
  source: "personal" | "plugin";
  linked: boolean;
  taken: boolean;
}

const emit = defineEmits<{ changed: [] }>();
const list = ref<ClaudeSkill[]>([]);
const picked = ref<Set<string>>(new Set());
const busy = ref(false);
const error = ref("");

const linkable = computed(() => list.value.filter((s) => !s.linked && !s.taken));
const allPicked = computed(() => linkable.value.length > 0 && linkable.value.every((s) => picked.value.has(s.dir)));

async function load() {
  try {
    list.value = await call<ClaudeSkill[]>("claude_skills");
  } catch (e) {
    error.value = String(e);
  }
}

function toggle(dir: string) {
  const next = new Set(picked.value);
  if (next.has(dir)) next.delete(dir);
  else next.add(dir);
  picked.value = next;
}

function toggleAll() {
  picked.value = allPicked.value ? new Set() : new Set(linkable.value.map((s) => s.dir));
}

async function run(fn: () => Promise<unknown>) {
  busy.value = true;
  error.value = "";
  try {
    await fn();
    await load();
    emit("changed");
  } catch (e) {
    error.value = String(e);
  } finally {
    busy.value = false;
  }
}

function link() {
  return run(async () => {
    await call("link_claude_skills", { dirs: [...picked.value] });
    picked.value = new Set();
  });
}

function unlink(dir: string) {
  return run(() => call("unlink_claude_skill", { dir }));
}

onMounted(load);
</script>

<template>
  <div class="card">
    <h2>{{ t("claudeSkills") }}</h2>
    <p class="hint">{{ t("claudeSkillsHint") }}</p>
    <p v-if="!list.length" class="muted small">{{ t("claudeSkillsNone") }}</p>
    <template v-else>
      <div class="row">
        <label v-if="linkable.length" class="check"><input type="checkbox" :checked="allPicked" @change="toggleAll" /> {{ t("claudeSelectAll") }}</label>
        <span class="spacer" />
        <button class="btn primary" :disabled="busy || !picked.size" @click="link">{{ t("claudeLink", { n: picked.size }) }}</button>
      </div>
      <div class="skill-pick">
        <label v-for="s in list" :key="s.dir" class="skill-row" :class="{ off: s.taken }">
          <input v-if="!s.linked" type="checkbox" :disabled="s.taken" :checked="picked.has(s.dir)" @change="toggle(s.dir)" />
          <span v-else class="ok">✓</span>
          <span class="skill-text">
            <span class="li-title">{{ s.name }}</span>
            <span class="tag">{{ s.source === "personal" ? t("claudePersonal") : t("claudePlugin") }}</span>
            <span v-if="s.linked" class="tag ok">{{ t("claudeLinked") }}</span>
            <span v-if="s.taken" class="tag">{{ t("claudeTaken") }}</span>
            <span class="li-desc">{{ s.description }}</span>
          </span>
          <button v-if="s.linked" class="link-btn small" :disabled="busy" @click.prevent="unlink(s.dir)">{{ t("claudeUnlink") }}</button>
        </label>
      </div>
      <p class="hint">{{ t("claudeToolsNote") }}</p>
    </template>
    <p v-if="error" class="bad small">{{ error }}</p>
  </div>
</template>
