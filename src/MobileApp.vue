<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<!-- The phone app (phase 4, step 6). Lumo Code doesn't run on a phone, so this is a
     chat app of its own that talks to the free AIs directly (src/mobile/phone.ts,
     src-tauri/src/chat.rs). Screens: the chats, one chat, the computer's conversations
     (from the sync folder), where the phone goes on in one of them, and the settings
     (⚙): the AIs, syncing with the computer, and the version. -->
<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import { call, openExternal } from "./lib/bridge";
import { aiLabel, KEY_PAGES, PROVIDER_NAMES, type AiEntry } from "./lib/fallback";
import { freeAi, freeLimits } from "./lib/freeAis";
import { t } from "./lib/i18n";
import { allRecords, limitState } from "./lib/limits";
import {
  browseComputer, catchUp, chatOf, deleteChat, freshen, remoteState, shareChat, newChat, openComputer as openRemote, phone, PHONE_PROVIDERS, pullFromComputer, searchComputer, send, sendToComputer, startPulling, stop, urlFor,
  type ComputerHit, type PhoneChat,
  watchModels,
} from "./mobile/phone";
import type { Remote } from "./lib/sync";
import Markdown from "./components/Markdown.vue";
import { photoOf } from "./lib/photos";
import MemoryCard from "./components/MemoryCard.vue";
import { canListen, listen } from "./mobile/speech";
import AiCost from "./components/AiCost.vue";
import { connectRemote, explainRemote, forgetRemote, plainHttp } from "./lib/remote";
import { roundEvery } from "./lib/pace";
import { apkUpdate, checkApkUpdate, installApkUpdate, startApkUpdateChecks } from "./mobile/update";
import { onBackButtonPress } from "@tauri-apps/api/app";
import { statusLine, tickStatus } from "./lib/syncStatus";

type Screen =
  | { name: "chats" }
  | { name: "chat"; id: string }
  | { name: "computer" }
  | { name: "conv"; conv: Remote }
  | { name: "settings" }
  | { name: "ais" }
  | { name: "sync" };
const screen = ref<Screen>({ name: "chats" });

/** One line under each settings entry: what is set up now. */
const aisSummary = computed(() =>
  phone.chain.length ? t("mobileAisCount", { n: phone.chain.length, ai: aiLabel(phone.chain[0]) }) : t("mobileAisNone"),
);
const syncSummary = computed(() => {
  const c = phone.computer;
  const how = c.url ? t("mobileSyncVia", { where: hostOf(c.url) }) : c.from ? t("mobileSyncViaFolder") : "";
  if (!how) return t("mobileSyncNone");
  if (phoneStatus.value) return `${how} · ${phoneStatus.value.text}`;
  return c.from ? `${how} · ${t("mobileSyncFrom", { from: c.from })}` : how;
});
/** Where to make a key for `provider`. */
const keyPageOf = (provider: string) => freeAi(provider)?.keyPage ?? KEY_PAGES[provider];

/** How the WebDAV rounds go: "Gesynct, 12 s geleden" or what's wrong since when. */
const phoneStatus = computed(() =>
  phone.computer.url ? statusLine(remoteState.last || null, remoteState.error, remoteState.since, remoteState.network) : null);
// While the sync page or the settings menu is open: a fresh round, and a clock for "… geleden".
let stopTick: (() => void) | null = null;
watch(
  () => screen.value.name === "sync" || screen.value.name === "settings",
  (on) => {
    if (on && !stopTick) {
      stopTick = tickStatus();
      void freshen(true);
    } else if (!on && stopTick) {
      stopTick();
      stopTick = null;
    }
  },
);
onUnmounted(() => stopTick?.());

/** Android's back button: one screen up, the way the ‹ buttons go; on the chats
 *  screen the app goes to the background. */
function goBack() {
  const s = screen.value;
  if (naming.value !== null) return void (naming.value = null);
  if (s.name === "chat") back();
  else if (s.name === "conv") void openComputer();
  else if (s.name === "ais" || s.name === "sync") screen.value = { name: "settings" };
  else if (s.name !== "chats") screen.value = { name: "chats" };
  else void call("phone_background").catch(() => {});
}
let backButton: { unregister: () => Promise<void> } | null = null;
onMounted(() => {
  void watchModels();
  // Only in the app itself: in a browser during development there is no back button.
  onBackButtonPress(goBack).then((l) => (backButton = l), () => {});
});
onUnmounted(() => void backButton?.unregister());

function hostOf(url: string): string {
  try {
    return new URL(url).host;
  } catch {
    return url;
  }
}

const chat = computed<PhoneChat | undefined>(() => {
  const s = screen.value;
  return s.name === "chat" ? phone.chats.find((c) => c.id === s.id) : undefined;
});

// Opening a chat shows what was added on the computer at once.
watch(chat, (c) => void (c && catchUp(c)));

function openNew() {
  screen.value = { name: "chat", id: newChat().id };
}

// --- one chat -------------------------------------------------------------------

const draft = ref("");
const list = ref<HTMLElement | null>(null);

// Photos with the next question (photos.ts): from the camera or the gallery.
const MAX_PHOTOS = 4;
const photos = ref<{ full: string; thumb: string }[]>([]);
const photoError = ref("");
async function addPhotos(ev: Event) {
  const input = ev.target as HTMLInputElement;
  photoError.value = "";
  for (const f of [...(input.files ?? [])].slice(0, MAX_PHOTOS - photos.value.length)) {
    try {
      photos.value.push(await photoOf(f));
    } catch {
      photoError.value = t("mobilePhotoFailed", { name: f.name });
    }
  }
  input.value = "";
}

// Speaking instead of typing (speech.ts): the text is added to the question.
const listening = ref(false);
async function speak() {
  if (listening.value) return;
  listening.value = true;
  photoError.value = "";
  try {
    const said = (await listen(t("locale"))).trim();
    if (said) draft.value = draft.value.trim() ? `${draft.value.trimEnd()} ${said}` : said;
  } catch {
    photoError.value = t("mobileNoSpeech");
  } finally {
    listening.value = false;
  }
}

async function submit() {
  const text = draft.value.trim() || (photos.value.length ? t("mobilePhotoAsk") : "");
  if (!text || !chat.value || phone.busy[chat.value.id]) return;
  draft.value = "";
  const taken = photos.value;
  photos.value = [];
  const c = chat.value;
  await send(c, text, undefined, taken);
  // On the computer too (phone.ts shareChat).
  void shareChat(c);
}

watch(
  () => chat.value?.messages.map((m) => m.content.length).join(","),
  () => nextTick(() => list.value?.scrollTo({ top: list.value.scrollHeight })),
);

function back() {
  // A chat with nothing in it isn't kept.
  if (chat.value && !chat.value.messages.length) deleteChat(chat.value.id);
  screen.value = { name: "chats" };
}

/** Renaming the open chat: tap its title. */
const naming = ref<string | null>(null);
/** The name field takes the keyboard as soon as it shows. */
const focusField = (el: unknown) => {
  if (el instanceof HTMLInputElement && document.activeElement !== el) el.focus();
};
function saveName(c: PhoneChat) {
  if (naming.value === null) return;
  c.title = naming.value.replace(/\s+/g, " ").trim() || c.messages.find((m) => m.role === "user")?.content.slice(0, 80) || "";
  naming.value = null;
}

function removeChat(c: PhoneChat) {
  if (!confirm(t("mobileDeleteChat"))) return;
  deleteChat(c.id);
  screen.value = { name: "chats" };
}

// --- the AIs --------------------------------------------------------------------

interface Adding {
  provider: string;
  key: string;
  models: string[];
  model: string;
  error: string;
  checking: boolean;
}
const adding = ref<Adding | null>(null);

async function startAdd(provider: string) {
  adding.value = { provider, key: "", models: [], model: "", error: "", checking: true };
  // A key already on the phone (and for Magnitude an address): straight to the models.
  if ((provider !== "magnitude" || urlFor(provider)) && (await call<boolean>("ai_has_key", { provider }).catch(() => false))) {
    await loadModels(() => call<string[]>("chat_models", { provider, url: urlFor(provider) }));
  } else adding.value.checking = false;
}

async function loadModels(get: () => Promise<string[]>) {
  const a = adding.value!;
  a.checking = true;
  a.error = "";
  try {
    a.models = sortModels(a.provider, await get());
    a.model = a.models[0] ?? "";
  } catch (e) {
    a.error = explain(e);
  } finally {
    a.checking = false;
  }
}

/** The free models first, with their limits known; for OpenRouter only its free ones. */
function sortModels(provider: string, ids: string[]): string[] {
  const list = provider === "openrouter" ? ids.filter((m) => m.endsWith(":free")) : ids;
  const known = (m: string) => (freeAi(provider)?.models.some((x) => x.id === m) ? 0 : 1);
  return [...list].sort((a, b) => known(a) - known(b) || a.localeCompare(b));
}

function saveKey() {
  const a = adding.value!;
  const key = a.key;
  a.key = "";
  void loadModels(() => call<string[]>("chat_set_key", { provider: a.provider, key, url: urlFor(a.provider) }));
}

function addAi() {
  const a = adding.value!;
  if (!a.model) return;
  phone.chain.push({ provider: a.provider, model: a.model });
  adding.value = null;
}

function moveUp(i: number) {
  if (i > 0) [phone.chain[i - 1], phone.chain[i]] = [phone.chain[i], phone.chain[i - 1]];
}

/** "12 of 100 today", or what is known. */
function usedText(e: AiEntry): string {
  const s = limitState(e.provider, e.model, allRecords());
  if (!s) return "";
  if (s.hit) return t("limitUsedUpNow");
  return s.limit.rpd ? t("mobileUsedOf", { n: s.used.rpd, max: s.limit.rpd }) : t("mobileUsed", { n: s.used.rpd });
}

function modelNote(provider: string, m: string): string {
  const l = freeLimits(provider, m);
  return l?.rpd ? ` · ${t("aiFreePerDay", { n: l.rpd })}` : "";
}

// --- from the computer (step 6c) -------------------------------------------------

const ERRORS: Record<string, Parameters<typeof t>[0]> = {
  "sync-missing": "syncMissing",
  "sync-not-absolute": "syncNotAbsolute",
  "sync-wrong-passphrase": "mobileWrongPassphrase",
  "sync-bad-file": "shareBadFile",
  "sync-no-passphrase": "mobileWrongPassphrase",
  "sync-no-file": "mobileNoShareFile",
  "magnitude-bad-url": "magnitudeBadUrl",
};
const explain = (e: unknown) => {
  const code = String(e).replace(/^Error: /, "");
  if (/\b421\b|invalid host header/i.test(code)) return t("magnitudeHost");
  return ERRORS[code] ? t(ERRORS[code]) : code;
};

const access = ref(true);
const found = ref<string[] | null>(null);
const pass = ref("");
const pulling = ref(false);
const pullError = ref("");
const pullNote = ref("");
/** The passphrase is asked the first time, and again when the kept one no longer fits. */
const askPass = computed(() => !phone.computer.from || pullError.value === t("mobileWrongPassphrase"));

async function checkAccess() {
  access.value = await call<boolean>("phone_files_access").catch(() => false);
  if (access.value && found.value === null) await findFolders();
}

async function findFolders() {
  found.value = await call<string[]>("phone_find_sync").catch(() => []);
  if (!phone.computer.dir && found.value.length) phone.computer.dir = found.value[0];
}

/** The sync folder in a folder Syncthing keeps here, or on a WebDAV server. */
// The built-in WebDAV way first; the Syncthing folder only when that is set up already.
const way = ref<"folder" | "server">(phone.computer.dir && !phone.computer.url ? "folder" : "server");
const server = ref({ url: phone.computer.url ?? "", user: phone.computer.user ?? "", password: "" });
const connecting = ref(false);

async function connect() {
  connecting.value = true;
  pullError.value = pullNote.value = "";
  try {
    const url = server.value.url.trim();
    const dir = await connectRemote(url, server.value.user.trim(), server.value.password);
    // Another place: the computer's file is read there again.
    Object.assign(phone.computer, { url, user: server.value.user.trim(), dir, from: null, ts: 0 });
    server.value.password = "";
  } catch (e) {
    pullError.value = explainRemote(e) ?? explain(e);
  } finally {
    connecting.value = false;
  }
}

function disconnect() {
  void forgetRemote();
  Object.assign(phone.computer, { url: "", user: "", dir: "", from: null, ts: 0 });
  way.value = "server";
}

async function pull() {
  pulling.value = true;
  pullError.value = pullNote.value = "";
  try {
    const added = await pullFromComputer(pass.value || undefined);
    pass.value = "";
    pullNote.value = t("mobilePulled", { n: added });
  } catch (e) {
    pullError.value = explain(e);
  } finally {
    pulling.value = false;
  }
}

onMounted(() => {
  void checkAccess();
  startPulling();
  startApkUpdateChecks();
  // Back from Android's settings page: look again.
  document.addEventListener("visibilitychange", () => document.visibilityState === "visible" && void checkAccess());
});

// --- the computer's conversations (step 6d) --------------------------------------

const convs = ref<Remote[] | null>(null);
const hits = ref<ComputerHit[] | null>(null);
const query = ref("");
const loading = ref(false);
const convError = ref("");
/** The computer conversation that is open, shown as a chat; null while it loads. */
const remote = ref<PhoneChat | null>(null);
/** Another device running a turn in it now. */
const remoteBusy = ref<string | null>(null);
const remoteDraft = ref("");
const remoteList = ref<HTMLElement | null>(null);
let stepsSeen = 0;

function fail(e: unknown) {
  const code = String(e).replace(/^Error: /, "");
  convError.value = code === "sync-no-vault" ? t("mobileNoVault") : explain(code);
}

async function openComputer() {
  screen.value = { name: "computer" };
  convError.value = "";
  if (!phone.computer.from) return;
  loading.value = true;
  try {
    convs.value = await browseComputer();
  } catch (e) {
    fail(e);
  } finally {
    loading.value = false;
  }
}

let searchTimer = 0;
watch(query, (q) => {
  clearTimeout(searchTimer);
  if (q.trim().length < 2) return void (hits.value = null);
  searchTimer = window.setTimeout(async () => {
    try {
      hits.value = await searchComputer(q);
    } catch (e) {
      fail(e);
    }
  }, 300);
});

async function openConv(conv: Remote) {
  screen.value = { name: "conv", conv };
  remote.value = null;
  remoteBusy.value = null;
  stepsSeen = 0;
  convError.value = "";
  await refresh();
}

/** Reads the open conversation again: turns from the computer come in while it's open. */
async function refresh() {
  const s = screen.value;
  // An open chat of the phone's own that's on the computer too: what was added there.
  if (s.name === "chat") return void (chat.value && catchUp(chat.value));
  if (s.name !== "conv" || (remote.value && phone.busy[remote.value.id])) return;
  try {
    const opened = await openRemote(s.conv.id);
    if (screen.value !== s || (remote.value && phone.busy[remote.value.id])) return;
    // Only when it changed: a notice shown here stays until then.
    if (stepsSeen && opened.steps.length !== stepsSeen) lastActivity = Date.now();
    if (!remote.value || opened.steps.length !== stepsSeen) remote.value = chatOf(s.conv, opened.steps);
    stepsSeen = opened.steps.length;
    remoteBusy.value = opened.busy;
    convError.value = "";
  } catch (e) {
    fail(e);
  }
}

// An open computer conversation is read again often while something happens
// (typing, a turn here or on the computer), less when it's quiet (lib/pace.ts).
let refreshing = 0;
let lastRefresh = 0;
let lastActivity = Date.now();
const touch = () => (lastActivity = Date.now());
onMounted(() => {
  for (const ev of ["keydown", "pointerdown"]) window.addEventListener(ev, touch, { passive: true });
  refreshing = window.setInterval(() => {
    if (document.visibilityState !== "visible") return;
    const sending = Object.keys(phone.busy).length > 0;
    const every = roundEvery({ now: Date.now(), lastActivity: sending ? Date.now() : lastActivity, idleSec: 30, hidden: false, othersBusy: !!remoteBusy.value, fastMs: 3_000 });
    if (Date.now() - lastRefresh < every) return;
    lastRefresh = Date.now();
    void refresh();
  }, 1_000);
});
onUnmounted(() => {
  clearInterval(refreshing);
  for (const ev of ["keydown", "pointerdown"]) window.removeEventListener(ev, touch);
});

async function submitRemote() {
  const s = screen.value;
  const text = remoteDraft.value.trim();
  if (s.name !== "conv" || !text || !remote.value || phone.busy[remote.value.id] || remoteBusy.value) return;
  remoteDraft.value = "";
  // Not saved: the question goes back in the box.
  if (!(await sendToComputer(s.conv, remote.value, text)) && !remoteDraft.value) remoteDraft.value = text;
}

watch(
  () => remote.value?.messages.map((m) => m.content.length).join(","),
  () => nextTick(() => remoteList.value?.scrollTo({ top: remoteList.value.scrollHeight })),
);

function openHit(h: ComputerHit) {
  const conv = convs.value?.find((c) => c.id === h.remote?.id);
  if (conv) void openConv(conv);
}

const time = (ts: number) => new Date(ts).toLocaleString([], { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
</script>

<template>
  <main class="m-app">
    <!-- the chats -->
    <section v-if="screen.name === 'chats'" class="m-screen">
      <header class="m-bar">
        <img src="/mindbench.svg" alt="" class="m-logo" />
        <h1>Mindbench</h1>
        <button class="icon-btn m-gear" :aria-label="t('settings')" :title="t('settings')" @click="screen = { name: 'settings' }">⚙</button>
      </header>
      <div class="m-scroll">
        <button class="btn primary m-wide" :disabled="!phone.chain.length" @click="openNew">{{ t("mobileNewChat") }}</button>
        <button v-if="phone.computer.from" class="btn m-wide" @click="openComputer">{{ t("mobileComputer") }}</button>
        <div v-if="apkUpdate.available" class="m-item m-update" role="status">
          <div class="m-item-title">{{ t("updateAvailable", { v: apkUpdate.available.version }) }}</div>
          <div v-if="apkUpdate.installing" class="limit-track" role="progressbar" :aria-valuenow="Math.round((apkUpdate.progress ?? 0) * 100)">
            <div class="limit-fill" :style="{ width: Math.max((apkUpdate.progress ?? 0) * 100, 3) + '%' }" />
          </div>
          <template v-else>
            <p v-if="apkUpdate.needsPermission" class="small warning">{{ t("apkNeedsPermission") }}</p>
            <button class="btn primary" @click="installApkUpdate">{{ t("apkInstall") }}</button>
          </template>
          <p class="muted small">{{ t("apkOnlyOwn") }}</p>
        </div>
        <p v-if="apkUpdate.error" class="bad small">{{ apkUpdate.error }}</p>
        <div v-if="!phone.chain.length" class="m-item">
          <p class="small">{{ t("mobileNoAis") }}</p>
          <div class="m-row wrap">
            <button class="btn primary" @click="screen = { name: 'sync' }">{{ t("mobileSetupPull") }}</button>
            <button class="btn" @click="screen = { name: 'ais' }">{{ t("mobileSetupAis") }}</button>
          </div>
        </div>
        <p v-else-if="!phone.chats.length" class="hint">{{ t("mobileNoChats") }}</p>
        <div v-for="c in phone.chats" :key="c.id" class="m-item" role="button" tabindex="0" @click="screen = { name: 'chat', id: c.id }">
          <div class="m-row">
            <div class="m-item-title grow">{{ c.title || t("mobileNewChat") }}</div>
            <button class="icon-btn" :aria-label="t('delete')" @click.stop="removeChat(c)">🗑</button>
          </div>
          <div class="muted small">{{ time(c.updated) }}</div>
        </div>
      </div>
    </section>

    <!-- the settings: a menu, each entry with what is set up now -->
    <section v-else-if="screen.name === 'settings'" class="m-screen">
      <header class="m-bar">
        <button class="icon-btn" :aria-label="t('mobileBack')" @click="screen = { name: 'chats' }">‹</button>
        <div class="m-bar-title">{{ t("settings") }}</div>
      </header>
      <div class="m-scroll">
        <div class="m-item m-nav" role="button" tabindex="0" @click="screen = { name: 'ais' }" @keydown.enter="screen = { name: 'ais' }">
          <div class="grow">
            <div class="m-item-title">{{ t("mobileAis") }}</div>
            <div class="muted small">{{ aisSummary }}</div>
          </div>
          <span class="m-chevron" aria-hidden="true">›</span>
        </div>
        <div class="m-item m-nav" role="button" tabindex="0" @click="screen = { name: 'sync' }" @keydown.enter="screen = { name: 'sync' }">
          <div class="grow">
            <div class="m-item-title">{{ t("mobileSyncTitle") }}</div>
            <div class="muted small">{{ syncSummary }}</div>
          </div>
          <span class="m-chevron" aria-hidden="true">›</span>
        </div>
        <MemoryCard read-only :synced="null" class="m-memory" />
        <div class="m-label">{{ t("mobileAbout") }}</div>
        <div class="m-item">
          <div class="m-item-title">Mindbench {{ apkUpdate.current }}</div>
          <p v-if="apkUpdate.available" class="small">{{ t("updateAvailable", { v: apkUpdate.available.version }) }}</p>
          <p v-else-if="apkUpdate.current && !apkUpdate.checking && !apkUpdate.error" class="muted small">{{ t("apkUpToDate") }}</p>
          <p v-if="apkUpdate.error" class="bad small">{{ apkUpdate.error }}</p>
          <button class="btn" :disabled="apkUpdate.checking" @click="checkApkUpdate(true)">{{ apkUpdate.checking ? t("apkChecking") : t("apkCheck") }}</button>
          <p class="muted small">{{ t("apkOnlyOwn") }}</p>
        </div>
      </div>
    </section>

    <!-- one chat -->
    <section v-else-if="screen.name === 'chat' && chat" class="m-screen">
      <header class="m-bar">
        <button class="icon-btn" :aria-label="t('mobileBack')" @click="back">‹</button>
        <input
          v-if="naming !== null"
          :ref="focusField"
          v-model="naming"
          class="m-bar-title m-name"
          :placeholder="t('renamePlaceholder')"
          :aria-label="t('rename')"
          @keydown.enter.prevent="saveName(chat)"
          @blur="saveName(chat)"
        />
        <div v-else class="m-bar-title" role="button" tabindex="0" :title="t('rename')" @click="chat.messages.length && (naming = chat.title)">{{ chat.title || t("mobileNewChat") }}</div>
        <button v-if="chat.messages.length && naming === null" class="icon-btn" :aria-label="t('rename')" @click="naming = chat.title">✎</button>
        <button v-if="chat.messages.length" class="icon-btn" :aria-label="t('delete')" @click="removeChat(chat)">🗑</button>
      </header>
      <div ref="list" class="m-scroll m-msgs">
        <p v-if="!chat.messages.length" class="hint">{{ t("mobileChatHint", { ai: phone.chain[0] ? aiLabel(phone.chain[0]) : "" }) }}</p>
        <div v-for="(m, i) in chat.messages" :key="i" class="m-msg" :class="m.role">
          <div v-if="m.role === 'assistant'" class="muted small">{{ m.ai }}</div>
          <Markdown v-if="m.role === 'assistant'" :text="m.content || '…'" />
          <div v-else class="m-text">{{ m.content }}</div>
          <div v-if="m.images?.length" class="m-photos">
            <img v-for="(src, j) in m.images" :key="j" :src="src" alt="" />
          </div>
        </div>
      </div>
      <div v-if="photos.length || photoError" class="m-photos m-taken">
        <span v-for="(p, j) in photos" :key="j" class="m-photo">
          <img :src="p.thumb" alt="" />
          <button type="button" class="icon-btn" :aria-label="t('delete')" @click="photos.splice(j, 1)">✕</button>
        </span>
        <span v-if="photoError" class="bad small">{{ photoError }}</span>
      </div>
      <form class="m-compose" @submit.prevent="submit">
        <span class="m-photo-btns">
          <label class="icon-btn" :class="{ off: photos.length >= MAX_PHOTOS }" :aria-label="t('mobilePhotoTake')">
            📷<input type="file" accept="image/*" capture="environment" hidden :disabled="photos.length >= MAX_PHOTOS" @change="addPhotos" />
          </label>
          <label class="icon-btn" :class="{ off: photos.length >= MAX_PHOTOS }" :aria-label="t('mobilePhotoPick')">
            🖼<input type="file" accept="image/*" multiple hidden :disabled="photos.length >= MAX_PHOTOS" @change="addPhotos" />
          </label>
        </span>
        <button v-if="canListen()" type="button" class="icon-btn" :class="{ off: listening }" :aria-label="t('mobileSpeak')" @click="speak">🎤</button>
        <textarea v-model="draft" rows="2" :placeholder="t('mobileAsk')" />
        <button v-if="phone.busy[chat.id]" type="button" class="btn" @click="stop(chat)">{{ t("mobileStop") }}</button>
        <button v-else type="submit" class="btn primary" :disabled="!draft.trim() && !photos.length">{{ t("mobileSend") }}</button>
      </form>
    </section>

    <!-- the computer's conversations -->
    <section v-else-if="screen.name === 'computer'" class="m-screen">
      <header class="m-bar">
        <button class="icon-btn" :aria-label="t('mobileBack')" @click="screen = { name: 'chats' }">‹</button>
        <div class="m-bar-title">{{ t("mobileComputer") }}</div>
      </header>
      <div class="m-scroll">
        <p v-if="!phone.computer.from" class="hint">{{ t("mobileComputerSetup") }}</p>
        <template v-else>
          <p class="hint">{{ t("mobileComputerIntro") }}</p>
          <input v-model="query" class="m-search" type="search" :placeholder="t('mobileComputerSearch')" />
          <p v-if="loading" class="muted small">{{ t("aiChecking") }}</p>
          <p v-if="convError" class="bad small">{{ convError }}</p>
          <template v-if="hits">
            <div v-for="h in hits" :key="h.remote?.id" class="m-item" role="button" tabindex="0" @click="openHit(h)">
              <div class="m-item-title">{{ h.title }}</div>
              <div class="small">{{ h.snippet }}</div>
              <div class="muted small">{{ h.remote?.name }} · {{ h.remote?.device }} · {{ time(h.ts) }}</div>
            </div>
            <p v-if="!hits.length" class="hint">{{ t("mobileComputerNone") }}</p>
          </template>
          <template v-else-if="convs">
            <div v-for="c in convs" :key="c.id" class="m-item" role="button" tabindex="0" @click="openConv(c)">
              <div class="m-item-title">{{ c.title || c.name }}</div>
              <div class="muted small">{{ c.name }} · {{ c.device }} · {{ time(c.ts) }}</div>
            </div>
            <p v-if="!convs.length && !convError" class="hint">{{ t("mobileComputerNone") }}</p>
          </template>
        </template>
      </div>
    </section>

    <!-- one of the computer's conversations: the phone goes on in it -->
    <section v-else-if="screen.name === 'conv'" class="m-screen">
      <header class="m-bar">
        <button class="icon-btn" :aria-label="t('mobileBack')" @click="openComputer">‹</button>
        <div class="m-bar-title">{{ screen.conv.title || screen.conv.name }}</div>
      </header>
      <div ref="remoteList" class="m-scroll m-msgs">
        <p class="muted small">{{ screen.conv.name }} · {{ screen.conv.device }} · {{ time(screen.conv.ts) }}</p>
        <p v-if="convError" class="bad small">{{ convError }}</p>
        <p v-else-if="!remote" class="muted small">{{ t("aiChecking") }}</p>
        <div v-for="(m, i) in remote?.messages ?? []" :key="i" class="m-msg" :class="m.role">
          <div v-if="m.role === 'assistant' && m.ai" class="muted small">{{ m.ai }}</div>
          <Markdown v-if="m.role === 'assistant'" :text="m.content || '…'" />
          <div v-else class="m-text">{{ m.content }}</div>
        </div>
        <p v-if="remoteBusy" class="small warning">{{ t("syncBusyElsewhere", { device: remoteBusy }) }}</p>
      </div>
      <form class="m-compose" @submit.prevent="submitRemote">
        <textarea v-model="remoteDraft" rows="2" :placeholder="t('mobileAsk')" />
        <button v-if="remote && phone.busy[remote.id]" type="button" class="btn" @click="stop(remote)">{{ t("mobileStop") }}</button>
        <button v-else type="submit" class="btn primary" :disabled="!remoteDraft.trim() || !remote || !!remoteBusy || !phone.chain.length">{{ t("mobileSend") }}</button>
      </form>
    </section>

    <!-- the AIs -->
    <section v-else-if="screen.name === 'ais'" class="m-screen">
      <header class="m-bar">
        <button class="icon-btn" :aria-label="t('mobileBack')" @click="screen = { name: 'settings' }">‹</button>
        <div class="m-bar-title">{{ t("mobileAis") }}</div>
      </header>
      <div class="m-scroll">
        <p class="hint">{{ t("mobileAisIntro") }}</p>
        <div v-for="(e, i) in phone.chain" :key="`${e.provider}/${e.model}`" class="m-item">
          <div class="m-row">
            <span class="m-item-title grow">{{ i + 1 }}. {{ aiLabel(e) }}</span>
            <button class="icon-btn" :disabled="i === 0" :aria-label="t('aiUp')" @click="moveUp(i)">↑</button>
            <button class="icon-btn" :aria-label="t('remove')" @click="phone.chain.splice(i, 1)">×</button>
          </div>
          <AiCost :provider="e.provider" :model="e.model" />
          <div class="muted small">{{ usedText(e) }}</div>
        </div>

        <div v-if="adding" class="m-item">
          <div class="m-item-title">{{ PROVIDER_NAMES[adding.provider] }}</div>
          <p v-if="freeAi(adding.provider)?.trainsOnFree" class="warning small">{{ t("aiTrainsOnFree", { name: PROVIDER_NAMES[adding.provider] }) }}</p>
          <template v-if="!adding.models.length">
            <template v-if="adding.provider === 'magnitude'">
              <p class="small">{{ t("aiServerAsk", { name: "Magnitude" }) }}</p>
              <p class="hint">{{ t("mobileServerHint") }}</p>
              <input v-model.trim="phone.computer.magnitudeUrl" type="url" autocomplete="off" spellcheck="false" :placeholder="t('aiServerUrl')" />
            </template>
            <p v-else class="small">
              {{ adding.provider === "lumoapi" ? t("aiLumoApiKeyPhone") : t("aiFreeKey", { name: PROVIDER_NAMES[adding.provider] }) }}
              <a v-if="keyPageOf(adding.provider)" href="#" @click.prevent="openExternal(keyPageOf(adding.provider)!)">{{ t("mobileGetKey") }}</a>
            </p>
            <input v-model="adding.key" type="password" autocomplete="off" :placeholder="adding.provider === 'magnitude' ? t('aiServerKey') : t('mobileKey')" />
            <div class="m-row">
              <button class="btn primary" :disabled="!adding.key.trim() || adding.checking || (adding.provider === 'magnitude' && !phone.computer.magnitudeUrl)" @click="saveKey">{{ adding.checking ? t("aiChecking") : t("mobileKeySave") }}</button>
              <button class="btn" @click="adding = null">{{ t("cancel") }}</button>
            </div>
          </template>
          <template v-else>
            <p class="ok small">{{ t("mobileKeyStored") }}</p>
            <select v-model="adding.model">
              <option v-for="m in adding.models" :key="m" :value="m">{{ m }}{{ modelNote(adding.provider, m) }}</option>
            </select>
            <div class="m-row">
              <button class="btn primary" :disabled="!adding.model" @click="addAi">{{ t("mobileAddAi") }}</button>
              <button class="btn" @click="adding = null">{{ t("cancel") }}</button>
            </div>
          </template>
          <p v-if="adding.error" class="bad small">{{ adding.error }}</p>
        </div>

        <template v-else>
          <div class="m-label">{{ t("mobileAddAi") }}</div>
          <div class="m-row wrap">
            <button v-for="p in PHONE_PROVIDERS" :key="p" class="btn" @click="startAdd(p)">{{ PROVIDER_NAMES[p] }}</button>
          </div>
        </template>
        <p class="hint">{{ t("mobileKeysNote") }}</p>
      </div>
    </section>

    <!-- syncing with the computer: its keys, AIs and conversations -->
    <section v-else class="m-screen">
      <header class="m-bar">
        <button class="icon-btn" :aria-label="t('mobileBack')" @click="screen = { name: 'settings' }">‹</button>
        <div class="m-bar-title">{{ t("mobileSyncTitle") }}</div>
      </header>
      <div class="m-scroll">
        <div class="m-item">
          <p class="small">{{ t("mobileFromPcIntro") }}</p>
          <div class="m-row wrap" role="radiogroup" :aria-label="t('syncWay')">
            <label class="check"><input v-model="way" type="radio" value="server" /> <span>{{ t("mobileWayServer") }}</span></label>
            <label class="check"><input v-model="way" type="radio" value="folder" :disabled="!!phone.computer.url" /> <span>{{ t("mobileWayFolder") }}</span></label>
          </div>
          <template v-if="way === 'server'">
            <template v-if="!phone.computer.url">
              <p class="hint">{{ t("mobileServerSame") }}</p>
              <input v-model.trim="server.url" type="url" autocomplete="off" spellcheck="false" :placeholder="t('remoteUrl')" />
              <p v-if="plainHttp(server.url)" class="warning small">{{ t("remoteHttpWarn") }}</p>
              <input v-model.trim="server.user" autocomplete="off" spellcheck="false" :placeholder="t('remoteUser')" />
              <input v-model="server.password" type="password" autocomplete="off" :placeholder="t('remotePassword')" />
              <button class="btn primary" :disabled="!server.url || connecting" @click="connect">{{ connecting ? t("aiChecking") : t("remoteConnect") }}</button>
            </template>
            <template v-else>
              <p class="ok small">✓ {{ t("remoteConnected", { url: phone.computer.url }) }}</p>
              <p v-if="phoneStatus" :class="phoneStatus.ok ? 'muted' : 'bad'" class="small">{{ phoneStatus.text }}</p>
              <input v-if="askPass" v-model="pass" type="password" autocomplete="off" :placeholder="t('mobilePassphrase')" />
              <div class="m-row wrap">
                <button class="btn primary" :disabled="(askPass && !pass) || pulling" @click="pull">{{ pulling ? t("aiChecking") : t("mobilePull") }}</button>
                <button class="btn" @click="disconnect">{{ t("syncStop") }}</button>
              </div>
              <p v-if="phone.computer.from" class="muted small">{{ t("mobilePulledFrom", { from: phone.computer.from, when: time(phone.computer.ts) }) }}</p>
              <p v-if="pullNote" class="ok small">{{ pullNote }}</p>
            </template>
            <p v-if="pullError" class="bad small">{{ pullError }}</p>
          </template>
          <template v-else-if="!access">
            <p class="small">{{ t("mobileAccessWhy") }}</p>
            <button class="btn primary" @click="call('phone_files_ask')">{{ t("mobileAccessAsk") }}</button>
          </template>
          <template v-else>
            <select v-if="found?.length" v-model="phone.computer.dir">
              <option v-for="d in found" :key="d" :value="d">{{ d }}</option>
            </select>
            <p v-else-if="found && !phone.computer.from" class="small warning">{{ t("mobileNoSyncFolder") }}</p>
            <input v-model.trim="phone.computer.dir" type="text" autocomplete="off" :placeholder="t('mobileSyncFolder')" />
            <input v-if="askPass" v-model="pass" type="password" autocomplete="off" :placeholder="t('mobilePassphrase')" />
            <div class="m-row wrap">
              <button class="btn primary" :disabled="!phone.computer.dir || (askPass && !pass) || pulling" @click="pull">
                {{ pulling ? t("aiChecking") : t("mobilePull") }}
              </button>
              <button class="btn" @click="findFolders">{{ t("mobileFind") }}</button>
            </div>
            <p v-if="phone.computer.from" class="muted small">{{ t("mobilePulledFrom", { from: phone.computer.from, when: time(phone.computer.ts) }) }}</p>
            <p v-if="pullNote" class="ok small">{{ pullNote }}</p>
            <p v-if="pullError" class="bad small">{{ pullError }}</p>
          </template>
        </div>
      </div>
    </section>
  </main>
</template>

<style scoped>
.m-app { height: 100%; display: flex; flex-direction: column; }
.m-screen { display: flex; flex-direction: column; height: 100%; padding-top: env(safe-area-inset-top); }
.m-gear { margin-left: auto; font-size: 1.4rem; }
.m-item.m-nav { flex-direction: row; align-items: center; gap: 0.75rem; cursor: pointer; text-align: left; }
.m-chevron { font-size: 1.6rem; opacity: 0.5; }
.m-bar { display: flex; align-items: center; gap: 10px; padding: 12px 14px; border-bottom: 1px solid var(--line); }
.m-bar h1 { font-size: 20px; margin: 0; flex: 1; }
.m-bar-title { flex: 1; font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.m-name { min-width: 0; padding: 4px 8px; font: inherit; font-weight: 600; }
.m-logo { width: 28px; height: 28px; }
.m-scroll { flex: 1; overflow-y: auto; padding: 14px; display: flex; flex-direction: column; gap: 10px; }
.m-wide { width: 100%; padding: 12px; font-size: 16px; }
.m-update { border-color: var(--accent); }
.m-item { background: var(--panel); border: 1px solid var(--line); border-radius: var(--radius); padding: 12px; display: flex; flex-direction: column; gap: 8px; }
.m-item-title { font-weight: 600; }
.m-row { display: flex; gap: 8px; align-items: center; }
.m-row.wrap { flex-wrap: wrap; }
.m-label { font-weight: 600; margin-top: 6px; }
.grow { flex: 1; }
.m-item input, .m-item select { width: 100%; font-size: 16px; padding: 10px; box-sizing: border-box; }
.m-msgs { gap: 12px; }
.m-msg.user { align-self: flex-end; background: var(--panel-2); border-radius: 14px; padding: 10px 12px; max-width: 85%; }
.m-msg.assistant { max-width: 100%; overflow-x: auto; }
.m-msg.notice { color: var(--accent); font-size: 13px; }
.m-text { white-space: pre-wrap; }
.m-search { width: 100%; font-size: 16px; padding: 10px; box-sizing: border-box; }
.m-compose { display: flex; gap: 8px; padding: 10px 12px calc(10px + env(safe-area-inset-bottom)); border-top: 1px solid var(--line); align-items: flex-end; }
.m-compose textarea { flex: 1; font-size: 16px; padding: 10px; resize: none; }
.icon-btn { font-size: 20px; min-width: 40px; min-height: 40px; }
.m-photo-btns { display: flex; flex-direction: column; }
.m-photo-btns label { display: flex; align-items: center; justify-content: center; cursor: pointer; }
.m-compose .off { opacity: 0.4; }
.m-memory { margin: 12px; }
.m-photos { display: flex; flex-wrap: wrap; gap: 6px; margin-top: 6px; }
.m-photos img { max-width: 120px; max-height: 120px; border-radius: 6px; object-fit: cover; }
.m-taken { padding: 6px 12px 0; align-items: center; }
.m-photo { position: relative; }
.m-photo img { width: 64px; height: 64px; }
.m-photo button { position: absolute; top: -8px; right: -8px; min-width: 28px; min-height: 28px; font-size: 14px; background: var(--bg); border-radius: 50%; }
</style>
