<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<!-- The MCP servers of Mindbench's own engine (src-tauri/src/mcp.rs): add, test,
     turn off, remove, give a missing secret, take over Lumo Code's. -->
<script setup lang="ts">
import { onMounted, reactive, ref } from "vue";
import { call } from "../lib/bridge";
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
  });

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
      <p v-if="tested[s.name]" class="hint">{{ tested[s.name] }}</p>
    </div>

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
