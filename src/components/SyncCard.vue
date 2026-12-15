<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { pickFolder } from "../lib/bridge";
import { lang, t, type Key } from "../lib/i18n";
import { saveSettings, settings } from "../lib/settings";
import { deviceName, loadPeople, setPassphrase, sync, syncNow } from "../lib/sync";

const ERRORS: Record<string, Key> = {
  "sync-missing": "syncMissing",
  "sync-not-absolute": "syncNotAbsolute",
  "sync-overlaps-lumo": "syncOverlaps",
  "sync-wrong-passphrase": "shareWrongPassphrase",
  "sync-passphrase-short": "sharePassphraseShort",
  "sync-bad-file": "shareBadFile",
  "sync-no-passphrase": "shareNoPassphrase",
  "sync-gone": "syncGone",
  "sync-not-yours": "peopleNotYours",
};
const explain = (code: string) => (ERRORS[code] ? t(ERRORS[code]) : code);
const error = computed(() => (sync.error ? explain(sync.error) : ""));

const pass = ref("");
const pass2 = ref("");
const passError = ref("");
const editing = ref(false);
/** Someone new in a sync folder others already use: a space of their own. */
const newPerson = ref(false);
/** Others use the folder too, or this device could be someone new there. */
const others = computed(() => sync.people.count > (sync.people.mine ? 1 : 0));

async function share() {
  passError.value = "";
  if (pass.value !== pass2.value) return void (passError.value = t("sharePassphraseMismatch"));
  try {
    await setPassphrase(pass.value, newPerson.value);
    pass.value = pass2.value = "";
    newPerson.value = false;
    editing.value = false;
  } catch (e) {
    passError.value = explain(String(e));
  }
}

async function stopSharing() {
  await setPassphrase("");
  editing.value = false;
}

async function choose() {
  const dir = await pickFolder();
  if (dir) {
    settings.syncDir = dir;
    changed();
  }
}

function changed() {
  saveSettings();
  sync.error = "";
  void loadPeople();
  void syncNow();
}

function stop() {
  settings.syncDir = "";
  saveSettings();
  sync.last = null;
  sync.error = "";
}

const clock = (ms: number) => new Date(ms).toLocaleTimeString(lang.value, { hour: "2-digit", minute: "2-digit", second: "2-digit" });

onMounted(() => {
  void deviceName();
  void loadPeople();
});
</script>

<template>
  <div id="sync" class="card">
    <h2>{{ t("syncTitle") }}</h2>
    <p class="hint">{{ t("syncIntro") }}</p>
    <label class="field">
      <span>{{ t("syncFolder") }}</span>
      <div class="row">
        <input v-model.lazy="settings.syncDir" :placeholder="t('syncFolderPlaceholder')" @change="changed" />
        <button class="btn" @click="choose">{{ t("syncChoose") }}</button>
      </div>
    </label>
    <label class="field">
      <span>{{ t("syncDevice") }}</span>
      <input v-model.lazy="settings.deviceName" @change="changed" />
    </label>
    <p class="hint">{{ t("syncDeviceHint") }}</p>
    <template v-if="settings.syncDir">
      <template v-if="sync.sharing">
        <p v-if="error" class="bad small">{{ error }}</p>
        <p v-else-if="sync.last" class="ok small">✓ {{ t("syncDone", { n: sync.total, time: clock(sync.last) }) }}</p>
        <div class="row">
          <button class="btn" :disabled="sync.busy" @click="syncNow">{{ sync.busy ? t("checking") : t("syncNow") }}</button>
          <button class="link-btn small" @click="stop">{{ t("syncStop") }}</button>
        </div>
        <p class="hint">{{ t("syncFastTip") }}</p>
      </template>

      <h3 class="share-head">{{ t("shareTitle") }}</h3>
      <p class="hint">{{ t("shareIntro") }}</p>
      <template v-if="sync.sharing && !editing">
        <p v-if="sync.people.mine && sync.people.count > 1" class="ok small people">
          👤 {{ t("peopleYours", { n: sync.people.count }) }}
        </p>
        <p v-if="sync.people.count > 1" class="hint small">{{ t("peopleSameLogin") }}</p>
        <p v-if="sync.shareError" class="bad small">{{ explain(sync.shareError) }}</p>
        <p v-else-if="sync.sharedFrom" class="ok small">
          ✓ {{ t("shareStatus", { device: sync.sharedFrom, time: new Date(sync.sharedTs).toLocaleString(lang) }) }}
        </p>
        <div class="row">
          <button class="btn" @click="editing = true">{{ t("shareChange") }}</button>
          <button class="link-btn small" @click="stopSharing">{{ t("shareStop") }}</button>
        </div>
      </template>
      <form v-else class="share-form" @submit.prevent="share">
        <label class="field">
          <span>{{ t("sharePassphrase") }}</span>
          <input v-model="pass" type="password" autocomplete="new-password" minlength="10" required />
        </label>
        <label class="field">
          <span>{{ t("sharePassphraseAgain") }}</span>
          <input v-model="pass2" type="password" autocomplete="new-password" minlength="10" required />
        </label>
        <p class="hint">{{ t("sharePassphraseHint") }}</p>
        <fieldset v-if="others" class="people-choice">
          <legend>{{ sync.people.count === 1 ? t("peopleWhoOne") : t("peopleWho", { n: sync.people.count }) }}</legend>
          <label class="check">
            <input v-model="newPerson" type="radio" :value="false" />
            <span>{{ editing && sync.people.mine ? t("peopleSameChange") : t("peopleSame") }}</span>
          </label>
          <label class="check">
            <input v-model="newPerson" type="radio" :value="true" />
            <span>{{ t("peopleNew") }}</span>
          </label>
          <p class="hint">{{ t("peopleHint") }}</p>
        </fieldset>
        <p v-if="passError" class="bad small">{{ passError }}</p>
        <div class="row">
          <button class="btn primary" type="submit">{{ t("shareStart") }}</button>
          <button v-if="editing" class="link-btn small" type="button" @click="editing = false">{{ t("cancel") }}</button>
        </div>
      </form>
    </template>
  </div>
</template>
