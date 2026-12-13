<!-- Mindbench: desktop app for the Lumo Code coding agent.
     Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE. -->
<script setup lang="ts">
import { computed, onMounted, ref, shallowRef } from "vue";
import { call, openLumoChat, pickFolder } from "./lib/bridge";
import { CHAT_ARGS, chatDir } from "./lib/chat";
import { agentFor, agents, errorMessage, type SessionView } from "./lib/agent";
import { t } from "./lib/i18n";
import { projects, settings } from "./lib/settings";
import Sidebar from "./components/Sidebar.vue";
import ChatView from "./components/ChatView.vue";
import SettingsView from "./components/SettingsView.vue";
import ExtensionsView from "./components/ExtensionsView.vue";
import UsageView from "./components/UsageView.vue";
import { startUsagePolling, usage } from "./lib/usage";
import { startUpdateChecks } from "./lib/updater";
import PlanBadge from "./components/PlanBadge.vue";
import type { SkillInfo } from "./components/Composer.vue";

type View = "welcome" | "chat" | "extensions" | "settings" | "usage";
const view = ref<View>("welcome");
const activeProject = ref<string | null>(projects.list[0] ?? null);
const area = ref<"chat" | "code">(localStorage.getItem("mindbench.area") === "chat" ? "chat" : "code");
const chatCwd = ref<string | null>(null);
/** The folder the open screen belongs to: Mindbench's chat folder or a project. */
const currentCwd = computed(() => (area.value === "chat" ? chatCwd.value : activeProject.value));
const session = shallowRef<SessionView | null>(null);
const skills = ref<SkillInfo[]>([]);
const lumoFound = ref<string | null>("…");
const failure = ref("");

const agent = computed(() => (currentCwd.value ? agents.get(currentCwd.value) ?? null : null));

async function loadSkills() {
  skills.value = await call<SkillInfo[]>("list_skills", { cwd: activeProject.value });
}

async function withAgent<T>(cwd: string, fn: (a: Awaited<ReturnType<typeof agentFor>>) => Promise<T>): Promise<T | undefined> {
  failure.value = "";
  try {
    return await fn(await agentFor(cwd, cwd === chatCwd.value ? CHAT_ARGS : []));
  } catch (e) {
    failure.value = agents.get(cwd)?.errorText || errorMessage(e);
  }
}

async function selectProject(cwd: string) {
  activeProject.value = cwd;
  void loadSkills();
  await withAgent(cwd, (a) => a.listSessions());
}

async function setArea(a: "chat" | "code") {
  area.value = a;
  localStorage.setItem("mindbench.area", a);
  session.value = null;
  view.value = "welcome";
  if (a === "chat" && chatCwd.value) await withAgent(chatCwd.value, (x) => x.listSessions());
  else if (a === "code" && activeProject.value) await selectProject(activeProject.value);
}

async function newSession(cwd: string) {
  if (cwd !== chatCwd.value && activeProject.value !== cwd) await selectProject(cwd);
  const s = await withAgent(cwd, (a) => a.newSession());
  if (s) {
    session.value = s;
    view.value = "chat";
  }
}

async function openSession(cwd: string, id: string) {
  if (cwd !== chatCwd.value) activeProject.value = cwd;
  view.value = "chat";
  const s = await withAgent(cwd, async (a) => {
    const p = a.loadSession(id);
    session.value = a.sessions.get(id) ?? null; // show the replay as it arrives
    return p;
  });
  if (s) session.value = s;
}

async function addProject() {
  const dir = await pickFolder();
  if (!dir) return;
  if (!projects.list.includes(dir)) projects.list.unshift(dir);
  await selectProject(dir);
}

function removeProject(cwd: string) {
  projects.list = projects.list.filter((p) => p !== cwd);
  agents.get(cwd)?.stop();
  agents.delete(cwd);
  if (activeProject.value === cwd) {
    activeProject.value = projects.list[0] ?? null;
    session.value = null;
    view.value = "welcome";
  }
}

async function retry() {
  if (area.value === "chat") return void (chatCwd.value && (await withAgent(chatCwd.value, (x) => x.listSessions())));
  if (activeProject.value) await selectProject(activeProject.value);
}

onMounted(async () => {
  startUpdateChecks();
  lumoFound.value = await call<string | null>("lumo_path", { lumo: settings.lumoPath || null });
  if (lumoFound.value) startUsagePolling();
  chatCwd.value = await chatDir().catch(() => null);
  if (lumoFound.value) await setArea(area.value);
});
</script>

<template>
  <div class="app">
    <Sidebar
      :view="view"
      :active-project="activeProject"
      :active-session="session?.id ?? null"
      :area="area"
      :chat-cwd="chatCwd"
      @area="setArea"
      @lumo-chat="openLumoChat"
      @new-session="newSession"
      @open="openSession"
      @add-project="addProject"
      @remove-project="removeProject"
      @select-project="selectProject"
      @view="(v) => { view = v; if (v === 'extensions') loadSkills(); }"
    />

    <main class="main">
      <div v-if="failure || agent?.status === 'error' || agent?.status === 'stopped'" class="banner">
        <span>{{ agent?.status === "stopped" && !failure ? t("agentStopped") : t("error") + ": " + (failure || agent?.errorText) }}</span>
        <button class="btn" @click="retry">{{ t("restart") }}</button>
      </div>

      <ChatView v-if="view === 'chat' && session && agent" :agent="agent" :session="session" :skills="area === 'chat' ? [] : skills" :chat="area === 'chat'" @open-usage="view = 'usage'" />
      <SettingsView v-else-if="view === 'settings'" />
      <UsageView v-else-if="view === 'usage'" />
      <ExtensionsView v-else-if="view === 'extensions'" :project="activeProject" :skills="skills" @skills-changed="loadSkills" />
      <section v-else-if="area === 'chat'" class="welcome">
        <img src="/mindbench.svg" alt="" width="72" height="72" />
        <h1>{{ t("chatWelcome") }}</h1>
        <div class="choice-row">
          <div class="card choice">
            <h2>{{ t("ownChat") }}</h2>
            <p class="muted">{{ t("ownChatDesc") }}</p>
            <PlanBadge v-if="usage.plan !== 'not-lumo'" />
            <button class="btn primary" :disabled="!chatCwd || !lumoFound" @click="newSession(chatCwd!)">+ {{ t("newChat") }}</button>
          </div>
          <div class="card choice">
            <h2>{{ t("lumoChat") }}</h2>
            <p class="muted">{{ t("lumoChatDesc") }}</p>
            <button class="btn" @click="openLumoChat">{{ t("openLumoChat") }} ↗</button>
          </div>
        </div>
        <p v-if="!lumoFound" class="bad">{{ t("lumoMissing") }}</p>
      </section>
      <section v-else class="welcome">
        <img src="/mindbench.svg" alt="" width="72" height="72" />
        <h1>{{ t("welcomeTitle") }}</h1>
        <p>{{ t("welcomeText") }}</p>
        <p v-if="!lumoFound" class="bad">{{ t("lumoMissing") }}</p>
        <p v-else-if="agent?.status === 'starting'" class="muted">{{ t("starting") }}</p>
        <div class="row center">
          <button class="btn primary" @click="addProject">{{ t("pickFolder") }}</button>
          <button v-if="activeProject" class="btn" @click="newSession(activeProject)">+ {{ t("newSession") }}</button>
        </div>
      </section>
    </main>
  </div>
</template>
