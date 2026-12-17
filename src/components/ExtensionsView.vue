<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<script setup lang="ts">
import { onMounted, ref, watch } from "vue";
import { call, openExternal as openPath } from "../lib/bridge";
import { t } from "../lib/i18n";
import { settings } from "../lib/settings";
import { refreshUsage } from "../lib/usage";
import type { SkillInfo } from "./Composer.vue";
import ClaudeSkills from "./ClaudeSkills.vue";
import McpServers from "./McpServers.vue";

const props = defineProps<{ project: string | null; skills: SkillInfo[] }>();
const emit = defineEmits<{ skillsChanged: [] }>();

type Tab = "skills" | "plugins" | "mcp" | "account";
const tab = ref<Tab>("skills");
const output = ref("");
const running = ref(false);

interface CliOutput {
  code: number | null;
  stdout: string;
  stderr: string;
}

/** Runs `lumo <args>` in the current project and shows what it printed. */
async function lumo(args: string[], show = true): Promise<CliOutput> {
  running.value = true;
  try {
    const out = await call<CliOutput>("lumo_cli", { args, cwd: props.project, lumo: settings.lumoPath || null });
    if (show) output.value = (out.stdout + (out.stderr ? "\n" + out.stderr : "")).trim();
    return out;
  } catch (e) {
    output.value = String(e);
    return { code: null, stdout: "", stderr: String(e) };
  } finally {
    running.value = false;
  }
}

const pluginSource = ref("");
const pluginName = ref("");
const mcpName = ref("");
const mcpTarget = ref("");
const mcpCommand = ref("");
const skillName = ref("");
const skillDesc = ref("");
const skillScope = ref<"project" | "global">("project");
const skillError = ref("");

async function refresh() {
  output.value = "";
  if (tab.value === "plugins") await lumo(["plugin", "list"]);
  else if (tab.value === "mcp") await lumo(["mcp", "list"]);
  else if (tab.value === "account") await lumo(["whoami"]);
  else emit("skillsChanged");
}

watch(tab, refresh);
onMounted(refresh);

async function addPlugin() {
  if (!pluginSource.value.trim()) return;
  await lumo(["plugin", "add", pluginSource.value.trim()]);
  pluginSource.value = "";
}

async function removePlugin() {
  if (!pluginName.value.trim()) return;
  await lumo(["plugin", "remove", pluginName.value.trim()]);
  pluginName.value = "";
}

async function addMcp() {
  const name = mcpName.value.trim();
  if (!name) return;
  const args = ["mcp", "add", name];
  if (mcpCommand.value.trim()) args.push("--", ...mcpCommand.value.trim().split(/\s+/));
  else if (mcpTarget.value.trim()) args.push(mcpTarget.value.trim());
  await lumo(args);
  mcpName.value = mcpTarget.value = mcpCommand.value = "";
}

async function mcpAction(action: "remove" | "enable" | "disable" | "tools" | "login") {
  if (!mcpName.value.trim()) return;
  await lumo(["mcp", action, mcpName.value.trim()]);
}

async function createSkill() {
  skillError.value = "";
  try {
    const path = await call<string>("create_skill", {
      name: skillName.value,
      description: skillDesc.value,
      cwd: skillScope.value === "project" ? props.project : null,
    });
    skillName.value = skillDesc.value = "";
    emit("skillsChanged");
    void openPath(path);
  } catch (e) {
    skillError.value = String(e);
  }
}
</script>

<template>
  <section class="page">
    <h1>{{ t("extensions") }}</h1>
    <nav class="tabs">
      <button v-for="k in (['skills', 'plugins', 'mcp', 'account'] as Tab[])" :key="k" :class="{ on: tab === k }" @click="tab = k">
        {{ t(k) }}
      </button>
    </nav>

    <template v-if="tab === 'skills'">
      <p class="hint">{{ t("skillsHint") }}</p>
      <div v-if="!skills.length" class="card muted">{{ t("noSkills") }}</div>
      <div v-else class="list">
        <div v-for="s in skills" :key="s.path" class="list-item">
          <div>
            <div class="li-title">{{ s.name }} <span class="tag">{{ s.scope === "project" ? t("scopeProject") : "~/.lumo" }}</span></div>
            <div class="li-desc">{{ s.description }}</div>
          </div>
          <button class="btn" @click="openPath(s.path)">{{ t("open") }}</button>
        </div>
      </div>
      <ClaudeSkills @changed="emit('skillsChanged')" />
      <div class="card">
        <h2>{{ t("newSkill") }}</h2>
        <label class="field"><span>{{ t("skillName") }}</span><input v-model="skillName" placeholder="code-review" /></label>
        <label class="field"><span>{{ t("skillDescription") }}</span><input v-model="skillDesc" /></label>
        <label class="field">
          <span>{{ t("skillScope") }}</span>
          <select v-model="skillScope">
            <option value="project" :disabled="!project">{{ t("scopeProject") }}</option>
            <option value="global">{{ t("scopeGlobal") }}</option>
          </select>
        </label>
        <div class="row">
          <button class="btn primary" :disabled="!skillName.trim()" @click="createSkill">{{ t("add") }}</button>
          <span v-if="skillError" class="bad small">{{ skillError }}</span>
        </div>
      </div>
    </template>

    <template v-else-if="tab === 'plugins'">
      <div class="card">
        <div class="row">
          <input v-model="pluginSource" class="grow" :placeholder="t('pluginSource')" @keydown.enter="addPlugin" />
          <button class="btn primary" :disabled="running" @click="addPlugin">{{ t("add") }}</button>
        </div>
        <div class="row">
          <input v-model="pluginName" class="grow" placeholder="plugin" />
          <button class="btn danger" :disabled="running" @click="removePlugin">{{ t("remove") }}</button>
          <button class="btn" :disabled="running" @click="lumo(['plugin', 'update'])">{{ t("update") }}</button>
        </div>
      </div>
    </template>

    <template v-else-if="tab === 'mcp'">
      <McpServers />
      <h3>{{ t("mcpLumoTitle") }}</h3>
      <div class="card">
        <label class="field"><span>{{ t("mcpName") }}</span><input v-model="mcpName" /></label>
        <label class="field"><span>{{ t("mcpTarget") }}</span><input v-model="mcpTarget" placeholder="https://…/mcp" /></label>
        <label class="field"><span>{{ t("mcpCommand") }}</span><input v-model="mcpCommand" /></label>
        <div class="row wrap">
          <button class="btn primary" :disabled="running" @click="addMcp">{{ t("add") }}</button>
          <button class="btn" :disabled="running" @click="mcpAction('tools')">tools</button>
          <button class="btn" :disabled="running" @click="mcpAction('login')">login</button>
          <button class="btn" :disabled="running" @click="mcpAction('disable')">disable</button>
          <button class="btn" :disabled="running" @click="mcpAction('enable')">enable</button>
          <button class="btn danger" :disabled="running" @click="mcpAction('remove')">{{ t("remove") }}</button>
        </div>
      </div>
    </template>

    <template v-else>
      <div class="card row wrap">
        <button class="btn primary" :disabled="running" @click="lumo(['login']).then(() => refreshUsage(true))">{{ t("login") }}</button>
        <button class="btn" :disabled="running" @click="lumo(['vet'])">{{ t("vet") }}</button>
        <button class="btn danger" :disabled="running" @click="lumo(['logout']).then(() => refreshUsage(true))">{{ t("logout") }}</button>
      </div>
    </template>

    <div v-if="tab !== 'skills'" class="row">
      <button class="btn" :disabled="running" @click="refresh">{{ t("refresh") }}</button>
      <span v-if="running" class="dots" />
    </div>
    <pre v-if="output && tab !== 'skills'" class="cli">{{ output }}</pre>
  </section>
</template>
