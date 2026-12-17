// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// A stand-in MCP server for tests and the dev UI (src-tauri/src/mcp.rs). Strict on
// purpose: it refuses what a real server of that version would refuse.
//
//   node tools/mcp-test-server.mjs stdio          2026-07-28 over stdin/stdout
//   node tools/mcp-test-server.mjs stdio-legacy   2025-06-18, initialize first; TEST_TOKEN=t0ken
//   node tools/mcp-test-server.mjs http [port]    prints its port; /mcp is 2026-07-28,
//                                                 /legacy is 2025-06-18 with sessions and
//                                                 "Authorization: Bearer t0ken"

import http from "node:http";
import readline from "node:readline";
import { randomUUID } from "node:crypto";

const NEW = "2026-07-28";
const OLD = "2025-06-18";
const APP_MIME = "text/html;profile=mcp-app";
const mode = process.argv[2] ?? "stdio";

const PAGE = `<!doctype html><html><head><meta charset="utf-8"><title>light</title>
<style>body{font:14px system-ui;margin:0;padding:12px;color:#222;background:#fff8e0;border-radius:8px}
button{font:inherit;padding:4px 10px;margin-left:8px}</style></head><body>
<b id="state">…</b><button id="flip">Switch</button> <span id="note"></span>
<script>
let next = 1, room = "", on = false;
const waiting = new Map();
const send = (m) => parent.postMessage({ jsonrpc: "2.0", ...m }, "*");
const ask = (method, params) => new Promise((ok, fail) => { const id = next++; waiting.set(id, [ok, fail]); send({ id, method, params }); });
const show = () => (document.getElementById("state").textContent = room + ": " + (on ? "on" : "off"));
window.addEventListener("message", (e) => {
  const m = e.data || {};
  if ("id" in m && !m.method) { const w = waiting.get(m.id); waiting.delete(m.id); if (w) "error" in m ? w[1](m.error) : w[0](m.result); return; }
  if (m.method === "ui/notifications/tool-input") { room = m.params.arguments.room; on = !!m.params.arguments.on; show(); }
  if (m.method === "ui/notifications/tool-result") document.getElementById("note").textContent = m.params.content?.[0]?.text ?? "";
  if (m.method === "ui/resource-teardown") send({ id: m.id, result: {} });
});
document.getElementById("flip").onclick = async () => {
  try {
    const r = await ask("tools/call", { name: "app_only", arguments: { room, on: !on } });
    on = !on; show(); document.getElementById("note").textContent = r.content[0].text;
  } catch (e) { document.getElementById("note").textContent = "refused: " + (e.message ?? e); }
};
ask("ui/initialize", { protocolVersion: "2026-01-26", appInfo: { name: "light", version: "1" }, appCapabilities: {} }).then((r) => {
  document.body.dataset.host = r.hostInfo?.name ?? "";
  send({ method: "ui/notifications/initialized", params: {} });
  send({ method: "ui/notifications/size-changed", params: { height: document.body.scrollHeight } });
});
</script></body></html>`;

function tools(web) {
  const room = { type: "string", description: "The room" };
  if (web) room["x-mcp-header"] = "Region";
  return [
    {
      name: "light",
      title: "Switch a light",
      description: "Turns the light in a room on or off.",
      inputSchema: { $schema: "https://json-schema.org/draft/2020-12/schema", type: "object", properties: { room, on: { type: "boolean" } }, required: ["room", "on"] },
      _meta: { ui: { resourceUri: "ui://test/light" } },
    },
    { name: "state", description: "Reads the lights.", annotations: { readOnlyHint: true }, inputSchema: { type: "object", additionalProperties: false } },
    { name: "fails", description: "Always fails.", inputSchema: { type: "object" } },
    { name: "asks", description: "Wants to ask the user something.", inputSchema: { type: "object" } },
    { name: "app_only", description: "For the page only.", inputSchema: { type: "object" }, _meta: { ui: { visibility: ["app"] } } },
  ];
}

const err = (id, code, message, data) => ({ jsonrpc: "2.0", id, error: { code, message, ...(data ? { data } : {}) } });
const ok = (id, result) => ({ jsonrpc: "2.0", id, result });
const text = (t, isError = false) => ({ content: [{ type: "text", text: t }], ...(isError ? { isError } : {}) });

/** One request; `ctx`: { version, web, region, token }. */
function handle(msg, ctx) {
  const { id, method, params = {} } = msg;
  const modern = ctx.version === NEW;
  const done = (r) => ok(id, modern ? { resultType: "complete", ...r } : r);
  if (modern && method !== "server/discover") {
    const meta = params._meta ?? {};
    if (meta["io.modelcontextprotocol/protocolVersion"] !== NEW || !meta["io.modelcontextprotocol/clientCapabilities"]) return err(id, -32602, "missing _meta");
  }
  switch (method) {
    case "server/discover":
      return modern ? done({ supportedVersions: [NEW], capabilities: { tools: {}, resources: {} } }) : err(id, -32601, "Method not found");
    case "tools/list":
      return done({ tools: tools(ctx.web) });
    case "resources/read":
      if (params.uri !== "ui://test/light") return err(id, -32602, "no such resource");
      return done({ contents: [{ uri: params.uri, mimeType: APP_MIME, text: PAGE }] });
    case "tools/call": {
      const a = params.arguments ?? {};
      const why = [modern ? NEW : OLD, ctx.region ? `region ${ctx.region}` : "", ctx.token ? "token ok" : ""].filter(Boolean).join(", ");
      if (params.name === "light") return done(text(`${a.room} light ${a.on ? "on" : "off"} (${why})`));
      if (params.name === "state") return done(text("hall: on"));
      if (params.name === "fails") return done(text("the bulb is broken", true));
      if (params.name === "asks") return ok(id, { resultType: "input_required", inputRequests: { q: { method: "elicitation/create", params: { mode: "form", message: "Which?", requestedSchema: {} } } } });
      if (params.name === "app_only") return done(text(`${a.room} switched from the page`));
      return err(id, -32602, `Unknown tool: ${params.name}`);
    }
    default:
      return err(id, -32601, "Method not found");
  }
}

if (mode.startsWith("stdio")) {
  const legacy = mode === "stdio-legacy";
  let ready = false;
  const out = (m) => process.stdout.write(JSON.stringify(m) + "\n");
  readline.createInterface({ input: process.stdin }).on("line", (line) => {
    const msg = JSON.parse(line);
    if (!("id" in msg) || !msg.method) return; // notifications and our answers
    if (legacy && msg.method === "initialize") {
      ready = true;
      out(ok(msg.id, { protocolVersion: OLD, capabilities: { tools: {}, resources: {} }, serverInfo: { name: "test", version: "1" } }));
      // An older server may ask the client things: Mindbench answers ping, refuses the rest.
      out({ jsonrpc: "2.0", id: "s1", method: "ping" });
      out({ jsonrpc: "2.0", id: "s2", method: "roots/list" });
      return;
    }
    if (legacy && !ready && msg.method !== "server/discover") return out(err(msg.id, -32002, "not initialized"));
    out(handle(msg, { version: legacy ? OLD : NEW, web: false, token: legacy && process.env.TEST_TOKEN === "t0ken" }));
  });
} else {
  const sessions = new Set();
  const server = http.createServer(async (req, res) => {
    let body = "";
    for await (const c of req) body += c;
    const h = req.headers;
    const json = (status, m, extra = {}) => res.writeHead(status, { "Content-Type": "application/json", ...extra }).end(JSON.stringify(m));
    if (req.method !== "POST") return res.writeHead(405).end();
    if (!String(h.accept).includes("application/json") || !String(h.accept).includes("text/event-stream")) return res.writeHead(406).end();
    const msg = JSON.parse(body || "{}");
    if (req.url === "/mcp") {
      if (h["mcp-protocol-version"] !== NEW) return json(400, err(msg.id ?? null, -32020, "header mismatch"));
      if (h["mcp-method"] !== msg.method) return json(400, err(msg.id ?? null, -32020, "Mcp-Method mismatch"));
      const named = msg.params?.name ?? msg.params?.uri;
      if (["tools/call", "resources/read"].includes(msg.method) && h["mcp-name"] !== named) return json(400, err(msg.id, -32020, "Mcp-Name mismatch"));
      if (h["mcp-session-id"]) return json(400, err(msg.id, -32600, "no sessions here"));
      let region = h["mcp-param-region"];
      if (region?.startsWith("=?base64?")) region = Buffer.from(region.slice(9, -2), "base64").toString();
      if (msg.method === "tools/call" && msg.params?.name === "light" && region !== msg.params.arguments.room) return json(400, err(msg.id, -32020, "Mcp-Param-Region mismatch"));
      const answer = handle(msg, { version: NEW, web: true, region: msg.method === "tools/call" ? region : "" });
      if (msg.method !== "tools/call") return json(answer.error ? 404 : 200, answer);
      // A tool call answers as an event stream: progress first.
      res.writeHead(200, { "Content-Type": "text/event-stream" });
      res.write(`data: ${JSON.stringify({ jsonrpc: "2.0", method: "notifications/progress", params: { progress: 1 } })}\n\n`);
      return res.end(`event: message\ndata: ${JSON.stringify(answer)}\n\n`);
    }
    if (req.url === "/legacy") {
      if (h.authorization !== "Bearer t0ken") return res.writeHead(401, { "Content-Type": "text/plain" }).end("bad token");
      if (msg.method === "initialize") {
        const sid = randomUUID();
        sessions.add(sid);
        return json(200, ok(msg.id, { protocolVersion: OLD, capabilities: { tools: {} }, serverInfo: { name: "test", version: "1" } }), { "Mcp-Session-Id": sid });
      }
      if (!sessions.has(h["mcp-session-id"])) return json(400, err(msg.id ?? null, -32000, "Bad Request: No valid session ID provided"));
      if (!("id" in msg)) return res.writeHead(202).end();
      if (h["mcp-protocol-version"] !== OLD) return json(400, err(msg.id, -32000, "bad protocol version header"));
      return json(200, handle(msg, { version: OLD, web: true, token: true }));
    }
    res.writeHead(404).end();
  });
  server.listen(Number(process.argv[3] ?? 0), "127.0.0.1", () => console.log(server.address().port));
}
