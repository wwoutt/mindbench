<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<!-- The MCP servers of Mindbench's own engine (src-tauri/src/mcp.rs): add, test,
     turn off, remove, give a missing or new secret, take over Lumo Code's, sign in
     to GitHub (src-tauri/src/github.rs). -->
<script setup lang="ts">
import { onMounted, onUnmounted, reactive, ref } from "vue";
import { call, openExternal } from "../lib/bridge";
import { t } from "../lib/i18n";
import { forgetMcpTools, mcpError, parsePairs, type McpServer, type McpTool, type McpProblem } from "../lib/mcp";

const servers = ref<McpServer[]>([]);
const form = reactive({ name: "", url: "", command: "", extra: "" });
const error = ref("");
const note = ref("");
const busy = ref(false);
/** Per server: what testing it gave. */
const tested = reactive<Record<string, string>>({});
/** Per server and secret: what you typed. */
const secrets = reactive<Record<string, string>>({});
/** Servers whose secrets you're replacing. */
const replacing = reactive<Record<string, boolean>>({});
/** Signing in to GitHub: the code to type in, while waiting. */
const github = ref<{ userCode: string; verificationUri: string } | null>(null);

async function load() {
  servers.value = await call<McpServer[]>("mcp_list").catch((e) => ((error.value = mcpError(e)), []));
}

async function run(f: () => Promise<unknown>) {
  busy.value = true;
  error.value = note.value = "";
  try {
    await f();
    forgetMcpTools();
    await load();
  } catch (e) {
    error.value = mcpError(e);
  } finally {
    busy.value = false;
  }
}

const add = () =>
  run(async () => {
    const url = form.url.trim();
    await call("mcp_add", {
      name: form.name.trim(),
      url,
      command: url ? "" : form.command.trim(),
      headers: url ? parsePairs(form.extra, ":") : [],
      env: url ? [] : parsePairs(form.extra, "="),
    });
    const name = form.name.trim();
    Object.assign(form, { name: "", url: "", command: "", extra: "" });
    await test(name);
  });

async function test(name: string) {
  tested[name] = "…";
  const r = await call<{ tools: McpTool[]; errors: McpProblem[] }>("mcp_tools").catch((e) => ({ tools: [], errors: [{ server: name, error: String(e) }] }));
  const problem = r.errors.find((p) => p.server === name);
  const mine = r.tools.filter((x) => x.server === name);
  tested[name] = problem ? `⚠ ${mcpError(problem.error)}` : `✓ ${t("mcpToolCount", { n: mine.length })}: ${mine.map((x) => x.name).join(", ")}`;
}

const saveSecret = (s: McpServer, key: string) =>
  run(async () => {
    await call("mcp_set_secret", { name: s.name, key, value: secrets[`${s.name}/${key}`] ?? "" });
    delete secrets[`${s.name}/${key}`];
    replacing[s.name] = false;
    await test(s.name);
  });

/** GitHub's device flow: show the code, open the page, wait, then test. */
const githubLogin = () =>
  run(async () => {
    const code = await call<{ userCode: string; verificationUri: string; deviceCode: string; interval: number; expiresIn: number }>("github_login_start");
    github.value = code;
    await copyCode();
    void openExternal(code.verificationUri);
    try {
      const name = await call<string>("github_login_finish", { deviceCode: code.deviceCode, interval: code.interval, expiresIn: code.expiresIn });
      note.value = t("githubDone", { name });
      void test(name);
    } finally {
      github.value = null;
    }
  });
const copyCode = () => navigator.clipboard?.writeText(github.value?.userCode ?? "").catch(() => {});
const githubCancel = () => void call("github_login_cancel");
onUnmounted(() => github.value && githubCancel());

const importLumo = () =>
  run(async () => {
    const r = await call<{ added: string[]; skipped: string[] }>("mcp_import_lumo");
    note.value = t("mcpImported", { added: r.added.join(", ") || "—", skipped: r.skipped.join(", ") || "—" });
  });

onMounted(load);
</script>

<template>
  <div class="card">
    <h3>{{ t("mcpOwnTitle") }}</h3>
    <p class="hint">{{ t("mcpOwnHint") }}</p>

    <p v-if="!servers.length" class="hint">{{ t("mcpEmpty") }}</p>
    <div v-for="s in servers" :key="s.name" class="mcp-server" :class="{ off: s.disabled }">
      <div class="row wrap">
        <strong>{{ s.name }}</strong>
        <code class="target">{{ s.target || "?" }}</code>
        <span class="grow" />
        <button class="btn small-btn" :disabled="busy || s.disabled" @click="test(s.name)">{{ t("mcpTest") }}</button>
        <button v-if="s.secrets.length > s.missing.length" class="btn small-btn" :disabled="busy" @click="replacing[s.name] = !replacing[s.name]">🔑 {{ t("mcpReplace") }}</button>
        <button class="btn small-btn" :disabled="busy" @click="run(() => call('mcp_enable', { name: s.name, on: s.disabled }))">
          {{ s.disabled ? t("mcpTurnOn") : t("mcpTurnOff") }}
        </button>
        <button class="btn small-btn danger" :disabled="busy" @click="run(() => call('mcp_remove', { name: s.name }))">{{ t("remove") }}</button>
      </div>
      <p v-if="s.kind === 'other'" class="hint">{{ t("mcpCantStart") }}</p>
      <div v-for="key in s.missing" :key="key" class="row wrap">
        <span class="hint">{{ t("mcpNeedsSecret", { key }) }}</span>
        <input v-model="secrets[`${s.name}/${key}`]" type="password" autocomplete="off" />
        <button class="btn small-btn" :disabled="busy || !secrets[`${s.name}/${key}`]" @click="saveSecret(s, key)">{{ t("mcpSave") }}</button>
      </div>
      <template v-if="replacing[s.name]">
        <p class="hint">{{ t("mcpReplaceHint") }}</p>
        <div v-for="key in s.secrets.filter((k) => !s.missing.includes(k))" :key="key" class="row wrap">
          <span class="hint">{{ key }}</span>
          <input v-model="secrets[`${s.name}/${key}`]" type="password" autocomplete="off" />
          <button class="btn small-btn" :disabled="busy || !secrets[`${s.name}/${key}`]" @click="saveSecret(s, key)">{{ t("mcpSave") }}</button>
        </div>
      </template>
      <p v-if="tested[s.name]" class="hint">{{ tested[s.name] }}</p>
    </div>

    <h4>GitHub</h4>
    <p class="hint">{{ t("githubHint") }}</p>
    <div v-if="github" class="github-code">
      <p class="hint">{{ t("githubCode", { url: github.verificationUri }) }}</p>
      <div class="row wrap">
        <code class="code">{{ github.userCode }}</code>
        <button class="btn small-btn" @click="openExternal(github.verificationUri)">{{ t("githubOpen") }}</button>
        <button class="btn small-btn" @click="copyCode">{{ t("githubCopy") }}</button>
        <button class="btn small-btn" @click="githubCancel">{{ t("cancel") }}</button>
      </div>
      <p class="hint">{{ t("githubWaiting") }} <span class="dots" /></p>
    </div>
    <button v-else class="btn" :disabled="busy" @click="githubLogin">{{ t("githubLogin") }}</button>

    <h4>{{ t("mcpAddTitle") }}</h4>
    <label class="field"><span>{{ t("mcpOwnName") }}</span><input v-model="form.name" placeholder="homeassistant" /></label>
    <label class="field"><span>{{ t("mcpOwnUrl") }}</span><input v-model="form.url" placeholder="http://homeassistant.local:8123/api/mcp" /></label>
    <label class="field"><span>{{ t("mcpOwnCommand") }}</span><input v-model="form.command" :disabled="!!form.url.trim()" placeholder="npx -y @modelcontextprotocol/server-memory" /></label>
    <label class="field">
      <span>{{ form.url.trim() ? t("mcpOwnHeaders") : t("mcpOwnEnv") }}</span>
      <textarea v-model="form.extra" rows="2" spellcheck="false" :placeholder="form.url.trim() ? 'Authorization: Bearer …' : 'API_TOKEN=…'" />
    </label>
    <p class="hint">{{ t("mcpOwnSecrets") }}</p>
    <p class="hint">{{ t("mcpOwnHa") }}</p>
    <div class="row wrap">
      <button class="btn primary" :disabled="busy || !form.name.trim() || !(form.url.trim() || form.command.trim())" @click="add">{{ t("add") }}</button>
      <button class="btn" :disabled="busy" @click="importLumo">{{ t("mcpImport") }}</button>
      <span v-if="busy" class="dots" />
    </div>
    <p v-if="note" class="hint">{{ note }}</p>
    <p v-if="error" class="bad small">{{ error }}</p>
  </div>
</template>

<style scoped>
.mcp-server {
  border-top: 1px solid var(--line);
  padding: 8px 0;
}
.mcp-server.off {
  opacity: 0.6;
}
.target {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  max-width: 50%;
}
.grow {
  flex: 1;
}
.code {
  font-size: 1.4em;
  letter-spacing: 0.1em;
  padding: 2px 8px;
}
textarea {
  width: 100%;
  font-family: var(--mono, monospace);
}
h3 {
  margin: 0 0 4px;
}
h4 {
  margin: 12px 0 6px;
}
</style>
