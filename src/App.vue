<!-- Mindbench: desktop app for the Lumo Code coding agent.
     Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE. -->
<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import { call, openLumoChat, pickFolder } from "./lib/bridge";
import { CHAT_ARGS, chatDir } from "./lib/chat";
import { agentFor, agents, errorMessage, type SessionView } from "./lib/agent";
import { t } from "./lib/i18n";
import { aiChain, projects, settings } from "./lib/settings";
import Sidebar from "./components/Sidebar.vue";
import ChatView from "./components/ChatView.vue";
import SettingsView from "./components/SettingsView.vue";
import ExtensionsView from "./components/ExtensionsView.vue";
import UsageView from "./components/UsageView.vue";
import { startUsagePolling, summarise, usage, usesLumo } from "./lib/usage";
import { DIRECT_PROVIDERS, direct, engine } from "./lib/direct";
import { useDirect } from "./lib/engineMode";
import { updateLimits } from "./lib/limits";
import { startUpdateChecks } from "./lib/updater";
import PlanBadge from "./components/PlanBadge.vue";
import type { SkillInfo } from "./components/Composer.vue";
import SearchView from "./components/SearchView.vue";
import DevicesView from "./components/DevicesView.vue";
import { deleteEverywhere, startSync, sync } from "./lib/sync";
import { keepServerAddresses } from "./lib/ai";
import { refreshEndings } from "./lib/modelWatch";
import { keepGuard } from "./lib/guard";
import CommandPalette, { type Command } from "./components/CommandPalette.vue";
import { actionFor, keysOf, type Action } from "./lib/shortcuts";
import { checkForUpdates } from "./lib/updater";

type View = "welcome" | "chat" | "extensions" | "settings" | "usage" | "search" | "devices";
const view = ref<View>("welcome");
/** Only Lumo in the list and not signed in to Proton: nothing to talk to yet. */
const noAi = computed(() =>
  engine.direct
    ? !aiChain(settings).some((e) => DIRECT_PROVIDERS.includes(e.provider))
    : usage.plan === "signed-out" && aiChain(settings).every((e) => !e.provider || e.provider === "lumo"),
);
const activeProject = ref<string | null>(projects.list[0] ?? null);
const area = ref<"chat" | "code">(localStorage.getItem("mindbench.area") === "chat" ? "chat" : "code");
const chatCwd = ref<string | null>(null);
/** The folder the open screen belongs to: Mindbench's chat folder or a project. */
const currentCwd = computed(() => (area.value === "chat" ? chatCwd.value : activeProject.value));
const session = shallowRef<SessionView | null>(null);
const skills = ref<SkillInfo[]>([]);
const lumoFound = ref<string | null>("…");
const failure = ref("");
const chatView = ref<InstanceType<typeof ChatView>>();
const paletteOpen = ref(false);
/** A conversation from another device to show under Other devices (from search). */
const remoteId = ref<string | null>(null);
/** Mindbench's own plan-check sessions are left out of search. */
const planDir = ref<string | null>(null);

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

async function renameSession(cwd: string, id: string, name: string) {
  failure.value = "";
  try {
    await agents.get(cwd)?.renameSession(id, name);
  } catch (e) {
    failure.value = errorMessage(e);
  }
}

/** Deletes a conversation, after asking: with sync on, on every device. */
async function removeSession(cwd: string, id: string, title: string) {
  const everywhere = !!settings.syncDir.trim() && sync.sharing;
  if (!confirm(t(everywhere ? "sessionDeleteAskSync" : "sessionDeleteAsk", { title }))) return;
  failure.value = "";
  try {
    await deleteEverywhere(id);
    await agents.get(cwd)?.deleteSession(id);
  } catch (e) {
    failure.value = errorMessage(e);
  }
}

// The open conversation was deleted (here or on another device): close it.
watch(
  () => session.value?.gone,
  (gone) => {
    if (!gone) return;
    session.value = null;
    view.value = "welcome";
  },
);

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

/** Opens a session found by search, in Chat or in its project. */
async function openFound(cwd: string, id: string) {
  if (cwd === chatCwd.value) {
    if (area.value !== "chat") await setArea("chat");
  } else {
    if (!projects.list.includes(cwd)) projects.list.unshift(cwd);
    if (area.value !== "code") {
      area.value = "code";
      localStorage.setItem("mindbench.area", "code");
    }
    if (activeProject.value !== cwd) await selectProject(cwd);
  }
  await openSession(cwd, id);
}

function newHere() {
  const cwd = area.value === "chat" ? chatCwd.value : activeProject.value;
  if (cwd) void newSession(cwd);
  else if (area.value === "code") void addProject();
}

function doAction(a: Action) {
  switch (a) {
    case "palette":
      paletteOpen.value = !paletteOpen.value;
      break;
    case "new":
      newHere();
      break;
    case "search":
      view.value = "search";
      break;
    case "settings":
      view.value = "settings";
      break;
    case "chat":
      void setArea("chat");
      break;
    case "code":
      void setArea("code");
      break;
    case "export":
      if (view.value === "chat") void chatView.value?.exportChat();
      break;
    case "changes":
      if (view.value === "chat" && area.value === "code") chatView.value?.toggleChanges();
      break;
  }
}

function onKey(e: KeyboardEvent) {
  const a = actionFor(e);
  if (!a) return;
  e.preventDefault();
  if (a !== "palette") paletteOpen.value = false;
  doAction(a);
}

const commands = computed<Command[]>(() => {
  const list: Command[] = [
    { id: "new", label: t(area.value === "chat" ? "newChat" : "newSession"), keys: keysOf("new"), run: newHere },
    { id: "search", label: t("searchTitle"), keys: keysOf("search"), run: () => doAction("search") },
  ];
  if (view.value === "chat" && session.value) {
    if (area.value === "code") list.push({ id: "changes", label: t("cmdChanges"), keys: keysOf("changes"), run: () => doAction("changes") });
    list.push({ id: "export", label: t("cmdExport"), keys: keysOf("export"), run: () => doAction("export") });
  }
  list.push(
    area.value === "chat"
      ? { id: "code", label: t("cmdCode"), keys: keysOf("code"), run: () => doAction("code") }
      : { id: "chat", label: t("cmdChat"), keys: keysOf("chat"), run: () => doAction("chat") },
    ...(usesLumo() ? [{ id: "lumo-chat", label: t("openLumoChat"), run: () => void openLumoChat() }] : []),
    { id: "add", label: t("addProject"), run: () => void addProject() },
    { id: "usage", label: t("usageTitle"), run: () => (view.value = "usage") },
    { id: "devices", label: t("devicesTitle"), run: () => (view.value = settings.syncDir ? "devices" : "settings") },
    { id: "extensions", label: t("extensions"), run: () => (view.value = "extensions") },
    { id: "settings", label: t("settings"), keys: keysOf("settings"), run: () => (view.value = "settings") },
    { id: "updates", label: t("cmdUpdates"), run: () => ((view.value = "settings"), void checkForUpdates()) },
  );
  for (const p of projects.list) {
    const name = p.split(/[\\/]/).filter(Boolean).pop() ?? p;
    list.push({ id: "p:" + p, label: t("cmdProject", { n: name }), detail: p, run: () => void openProject(p) });
  }
  for (const s of agent.value?.sessionList.slice(0, 15) ?? []) {
    const cwd = currentCwd.value!;
    list.push({ id: "s:" + s.sessionId, label: t("cmdOpenSession", { n: s.title ?? s.sessionId.slice(0, 8) }), run: () => void openSession(cwd, s.sessionId) });
  }
  return list;
});

async function openProject(p: string) {
  if (area.value !== "code") await setArea("code");
  await selectProject(p);
  session.value = null;
  view.value = "welcome";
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
  window.addEventListener("keydown", onKey);
  startUpdateChecks();
  void refreshEndings([settings, ...settings.backups]);
  keepServerAddresses();
  keepGuard();
  lumoFound.value = await call<string | null>("lumo_path", { lumo: settings.lumoPath || null });
  // Without Lumo Code (or by choice), chats talk to the AI directly (direct.ts).
  engine.direct = useDirect(settings.engine, !!lumoFound.value);
  if (!engine.direct) startUsagePolling();
  else {
    usage.plan = "not-lumo";
    watch(
      () => direct.records.length,
      () => {
        Object.assign(usage, summarise(direct.records));
        void updateLimits(direct.records);
      },
      { immediate: true },
    );
  }
  chatCwd.value = await chatDir().catch(() => null);
  planDir.value = await call<string>("plan_check_dir").catch(() => null);
  startSync(planDir.value, chatCwd.value);
  if (!engine.direct) await setArea(area.value);
  else if (noAi.value) area.value = "chat";
  else await setArea(area.value);
});
onBeforeUnmount(() => window.removeEventListener("keydown", onKey));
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
      @rename="renameSession"
      @remove="removeSession"
      @add-project="addProject"
      @remove-project="removeProject"
      @select-project="selectProject"
      @view="(v) => { view = v; if (v === 'extensions') loadSkills(); }"
      @palette="paletteOpen = true"
    />
    <CommandPalette v-if="paletteOpen" :commands="commands" @close="paletteOpen = false" />

    <main class="main">
      <div v-if="failure || agent?.status === 'error' || agent?.status === 'stopped'" class="banner">
        <span>{{ agent?.status === "stopped" && !failure ? t("agentStopped") : t("error") + ": " + (failure || agent?.errorText) }}</span>
        <button class="btn" @click="retry">{{ t("restart") }}</button>
      </div>

      <ChatView v-if="view === 'chat' && session && agent" ref="chatView" :agent="agent" :session="session" :skills="area === 'chat' ? [] : skills" :chat="area === 'chat'" @open-usage="view = 'usage'" />
      <SettingsView v-else-if="view === 'settings'" />
      <SearchView v-else-if="view === 'search'" :chat-cwd="chatCwd" :skip-cwd="planDir" @open="openFound" @remote="(id) => ((remoteId = id), (view = 'devices'))" />
      <DevicesView v-else-if="view === 'devices'" :open-id="remoteId" @settings="view = 'settings'" @open="openFound" @shown="remoteId = null" />
      <UsageView v-else-if="view === 'usage'" @local-model="view = 'settings'" />
      <ExtensionsView v-else-if="view === 'extensions'" :project="activeProject" :skills="skills" @skills-changed="loadSkills" />
      <section v-else-if="area === 'chat'" class="welcome">
        <img src="/mindbench.svg" alt="" width="72" height="72" />
        <h1>{{ t("chatWelcome") }}</h1>
        <div class="choice-row">
          <div class="card choice">
            <h2>{{ t("ownChat") }}</h2>
            <p class="muted">{{ t(engine.direct ? "directChatNote" : "ownChatDesc") }}</p>
            <PlanBadge v-if="usage.plan !== 'not-lumo'" />
            <button class="btn primary" :disabled="!chatCwd || (!lumoFound && !engine.direct)" @click="newSession(chatCwd!)">+ {{ t("newChat") }}</button>
          </div>
          <div v-if="usesLumo()" class="card choice">
            <h2>{{ t("lumoChat") }}</h2>
            <p class="muted">{{ t("lumoChatDesc") }}</p>
            <button class="btn" @click="openLumoChat">{{ t("openLumoChat") }} ↗</button>
          </div>
        </div>
        <div v-if="noAi" class="card no-ai">
          <h2>{{ t("noAiTitle") }}</h2>
          <p class="muted">{{ t(engine.direct ? "directNoAi" : "noAiText") }}</p>
          <button class="btn primary" @click="view = 'settings'">{{ t("noAiButton") }}</button>
        </div>
      </section>
      <section v-else class="welcome">
        <img src="/mindbench.svg" alt="" width="72" height="72" />
        <h1>{{ t("welcomeTitle") }}</h1>
        <p>{{ t("welcomeText") }}</p>
        <p v-if="engine.direct" class="muted">{{ t("directCodeNote") }}</p>
        <p v-else-if="!lumoFound" class="bad">{{ t("lumoMissing") }}</p>
        <p v-else-if="agent?.status === 'starting'" class="muted">{{ t("starting") }}</p>
        <div v-if="noAi" class="card no-ai">
          <h2>{{ t("noAiTitle") }}</h2>
          <p class="muted">{{ t(engine.direct ? "directNoAi" : "noAiText") }}</p>
          <button class="btn primary" @click="view = 'settings'">{{ t("noAiButton") }}</button>
        </div>
        <div class="row center">
          <button class="btn primary" @click="addProject">{{ t("pickFolder") }}</button>
          <button v-if="activeProject" class="btn" @click="newSession(activeProject)">+ {{ t("newSession") }}</button>
        </div>
      </section>
    </main>
  </div>
</template>
