<!-- Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later. -->
<!-- An MCP tool's own page (MCP Apps), in a sandboxed frame: no access to Mindbench,
     its own origin and a strict policy (mcp.rs). It talks to Mindbench only with
     postMessage (JSON-RPC); calling a tool from the page needs your OK. -->
<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue";
import { call, mcpAppUrl, openExternal } from "../lib/bridge";
import { t } from "../lib/i18n";
import { mcpError, type McpApp } from "../lib/mcp";

const props = defineProps<{ app: McpApp }>();
const frame = ref<HTMLIFrameElement | null>(null);
const height = ref(160);
const url = mcpAppUrl(props.app.id);
/** A tool call of the page, waiting for your OK. */
const asking = ref<{ name: string; answer: (ok: boolean) => void } | null>(null);
/** Allowed for this page: its calls go ahead. */
let trusted = false;
function trust() {
  trusted = true;
  asking.value?.answer(true);
}

type Msg = { jsonrpc?: string; id?: string | number; method?: string; params?: Record<string, any>; result?: unknown; error?: unknown };

// A plain copy: Vue's reactive objects can't be posted.
const send = (m: Msg) => frame.value?.contentWindow?.postMessage(JSON.parse(JSON.stringify({ jsonrpc: "2.0", ...m })), "*");
const reply = (id: Msg["id"], result: unknown) => send({ id, result });
const refuse = (id: Msg["id"], message: string, code = -32000) => send({ id, error: { code, message } });

function mayCall(name: string): Promise<boolean> {
  if (trusted) return Promise.resolve(true);
  return new Promise((resolve) => {
    asking.value = {
      name,
      answer: (ok) => {
        asking.value = null;
        resolve(ok);
      },
    };
  });
}

async function request(m: Msg) {
  const p = m.params ?? {};
  try {
    switch (m.method) {
      case "ui/initialize":
        return reply(m.id, {
          protocolVersion: "2026-01-26",
          hostInfo: { name: "Mindbench", version: "1" },
          hostCapabilities: { serverTools: {}, serverResources: {}, openLinks: {} },
          hostContext: {
            theme: matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light",
            displayMode: "inline",
            availableDisplayModes: ["inline"],
            locale: navigator.language,
          },
        });
      case "ping":
        return reply(m.id, {});
      case "tools/call": {
        if (!(await mayCall(String(p.name)))) return refuse(m.id, "the user said no");
        return reply(m.id, await call("mcp_app_call", { server: props.app.server, name: String(p.name), args: p.arguments ?? {} }));
      }
      case "resources/read":
        return reply(m.id, await call("mcp_read", { server: props.app.server, uri: String(p.uri) }));
      case "ui/open-link":
        if (!/^https?:\/\//.test(String(p.url))) return refuse(m.id, "only http and https links");
        await openExternal(String(p.url));
        return reply(m.id, {});
      default:
        return refuse(m.id, `Mindbench doesn't offer ${m.method}`, -32601);
    }
  } catch (e) {
    refuse(m.id, mcpError(e));
  }
}

function onMessage(e: MessageEvent) {
  if (!frame.value || e.source !== frame.value.contentWindow) return;
  const m = e.data as Msg;
  if (!m || m.jsonrpc !== "2.0" || typeof m.method !== "string") return;
  if (m.id !== undefined) return void request(m);
  if (m.method === "ui/notifications/initialized") {
    send({ method: "ui/notifications/tool-input", params: { arguments: props.app.input } });
    send({ method: "ui/notifications/tool-result", params: props.app.result as Record<string, unknown> });
  } else if (m.method === "ui/notifications/size-changed") {
    const h = Number(m.params?.height);
    if (h > 0) height.value = Math.min(Math.max(Math.ceil(h) + 2, 40), 800);
  }
}

onMounted(() => window.addEventListener("message", onMessage));
onBeforeUnmount(() => {
  send({ id: "teardown", method: "ui/resource-teardown", params: {} });
  window.removeEventListener("message", onMessage);
});
</script>

<template>
  <div class="mcp-app" :class="{ border: app.border !== false }">
    <iframe
      ref="frame"
      :src="url"
      :style="{ height: height + 'px' }"
      sandbox="allow-scripts allow-forms"
      referrerpolicy="no-referrer"
      :title="app.tool"
    />
    <div v-if="asking" class="mcp-ask">
      <span>{{ t("mcpAppAsks", { tool: asking.name }) }}</span>
      <button class="btn small-btn primary" @click="asking.answer(true)">{{ t("engineAllowOnce") }}</button>
      <button class="btn small-btn" @click="trust">{{ t("mcpAppTrust") }}</button>
      <button class="btn small-btn" @click="asking.answer(false)">{{ t("engineReject") }}</button>
    </div>
  </div>
</template>

<style scoped>
.mcp-app {
  margin: 6px 0 4px;
}
.mcp-app.border iframe {
  border: 1px solid var(--line);
}
iframe {
  display: block;
  width: 100%;
  border: 0;
  border-radius: 8px;
  background: transparent;
}
.mcp-ask {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  margin-top: 6px;
  font-size: 13px;
}
</style>
