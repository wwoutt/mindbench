<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<script setup lang="ts">
import { agents } from "../lib/agent";
import { ago, t } from "../lib/i18n";
import { keysOf } from "../lib/shortcuts";
import { projects, settings } from "../lib/settings";
import { sync } from "../lib/sync";
import UsageCard from "./UsageCard.vue";
import { usesLumo } from "../lib/usage";
import UpdateBanner from "./UpdateBanner.vue";

defineProps<{ view: string; activeProject: string | null; activeSession: string | null; area: "chat" | "code"; chatCwd: string | null }>();
const emit = defineEmits<{
  newSession: [cwd: string];
  open: [cwd: string, sessionId: string];
  addProject: [];
  removeProject: [cwd: string];
  selectProject: [cwd: string];
  view: [name: "extensions" | "settings" | "usage" | "search" | "devices"];
  palette: [];
  area: [area: "chat" | "code"];
  lumoChat: [];
}>();

function folderName(p: string) {
  return p.replace(/[\\/]+$/, "").split(/[\\/]/).pop() || p;
}
</script>

<template>
  <aside class="sidebar">
    <div class="brand">
      <img src="/mindbench.svg" alt="" width="22" height="22" />
      <span>Mindbench</span>
    </div>

    <div class="seg" role="tablist">
      <button role="tab" :aria-selected="area === 'chat'" :class="{ on: area === 'chat' }" @click="emit('area', 'chat')">{{ t("modeChat") }}</button>
      <button role="tab" :aria-selected="area === 'code'" :class="{ on: area === 'code' }" @click="emit('area', 'code')">{{ t("modeCode") }}</button>
    </div>

    <template v-if="area === 'chat'">
      <button class="btn primary wide" :disabled="!chatCwd" @click="emit('newSession', chatCwd!)">+ {{ t("newChat") }}</button>
      <button v-if="usesLumo()" class="side-link" @click="emit('lumoChat')">◐ {{ t("openLumoChat") }} ↗</button>
      <div class="side-section">
        <div class="side-label">{{ t("chats") }}</div>
        <div class="sessions flat">
          <div v-if="!chatCwd || !agents.get(chatCwd)?.sessionList.length" class="muted small pad">{{ t("noChats") }}</div>
          <button
            v-for="s in (chatCwd && agents.get(chatCwd)?.sessionList) || []"
            :key="s.sessionId"
            class="session"
            :class="{ on: view === 'chat' && s.sessionId === activeSession }"
            @click="emit('open', chatCwd!, s.sessionId)"
          >
            <span class="session-title">{{ s.title || t("newChat") }}</span>
            <span v-if="sync.remoteBusy[s.sessionId]" class="elsewhere-mark busy" :title="t('syncBusyHere', { device: sync.remoteBusy[s.sessionId] })">⇄</span>
            <span v-else-if="sync.lastOn[s.sessionId]" class="elsewhere-mark" :title="t('syncLastOn', { device: sync.lastOn[s.sessionId] })">⇄</span>
            <span class="session-time">{{ ago(s.updatedAt) }}</span>
            <span v-if="agents.get(chatCwd!)?.sessions.get(s.sessionId)?.busy" class="dot busy" />
          </button>
        </div>
      </div>
    </template>

    <template v-else>
    <button
      class="btn primary wide"
      :disabled="!activeProject && !projects.list.length"
      @click="emit('newSession', activeProject ?? projects.list[0])"
    >
      + {{ t("newSession") }}
    </button>

    <div class="side-section">
      <div class="side-label">
        {{ t("projects") }}
        <button class="icon-btn" :title="t('addProject')" @click="emit('addProject')">+</button>
      </div>
      <div v-for="p in projects.list" :key="p" class="project" :class="{ on: p === activeProject }">
        <div class="project-row" @click="emit('selectProject', p)">
          <span class="project-name" :title="p">{{ folderName(p) }}</span>
          <span v-if="agents.get(p)?.status === 'starting'" class="dot busy" />
          <span v-else-if="agents.get(p)?.status === 'error'" class="dot err" />
          <button class="icon-btn quiet" :title="t('newSession')" @click.stop="emit('newSession', p)">✎</button>
          <button class="icon-btn quiet" :title="t('removeProject')" @click.stop="emit('removeProject', p)">×</button>
        </div>
        <div v-if="p === activeProject" class="sessions">
          <div v-if="!agents.get(p)?.sessionList.length" class="muted small pad">{{ t("noSessions") }}</div>
          <button
            v-for="s in agents.get(p)?.sessionList ?? []"
            :key="s.sessionId"
            class="session"
            :class="{ on: view === 'chat' && s.sessionId === activeSession }"
            @click="emit('open', p, s.sessionId)"
          >
            <span class="session-title">{{ s.title || t("newSession") }}</span>
            <span v-if="sync.remoteBusy[s.sessionId]" class="elsewhere-mark busy" :title="t('syncBusyHere', { device: sync.remoteBusy[s.sessionId] })">⇄</span>
            <span v-else-if="sync.lastOn[s.sessionId]" class="elsewhere-mark" :title="t('syncLastOn', { device: sync.lastOn[s.sessionId] })">⇄</span>
            <span class="session-time">{{ ago(s.updatedAt) }}</span>
            <span v-if="agents.get(p)?.sessions.get(s.sessionId)?.busy" class="dot busy" />
          </button>
        </div>
      </div>
    </div>
    </template>

    <UpdateBanner @details="emit('view', 'settings')" />

    <UsageCard :active="view === 'usage'" @open="emit('view', 'usage')" />

    <div class="side-bottom">
      <button class="side-link" :class="{ on: view === 'search' }" :title="keysOf('search')" @click="emit('view', 'search')">
        ⌕ {{ t("search") }}
      </button>
      <button v-if="settings.syncDir" class="side-link" :class="{ on: view === 'devices' }" @click="emit('view', 'devices')">
        ⇄ {{ t("devicesTitle") }}<span v-if="sync.unmapped.length + sync.forks.length" class="count">{{ sync.unmapped.length + sync.forks.length }}</span>
      </button>
      <button class="side-link" :title="t('palettePlaceholder')" @click="emit('palette')">
        ⌘ {{ t("palettePlaceholder").replace("…", "") }} <span class="side-keys">{{ keysOf("palette") }}</span>
      </button>
      <button class="side-link" :class="{ on: view === 'extensions' }" @click="emit('view', 'extensions')">
        ✦ {{ t("extensions") }}
      </button>
      <button class="side-link" :class="{ on: view === 'settings' }" @click="emit('view', 'settings')">
        ⚙ {{ t("settings") }}
      </button>
    </div>
  </aside>
</template>
