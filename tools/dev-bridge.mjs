// Mindbench development bridge. Copyright (C) 2026 wwoutt. GPL-3.0-or-later.
//
// Offers the Rust side's commands over HTTP on 127.0.0.1:1421, so the UI can run in
// an ordinary browser during development (`npm run dev:browser`). Mirrors
// src-tauri/src/lib.rs; it is never part of the app itself.
//
//   POST /invoke {cmd, args}  -> JSON result
//   GET  /events              -> server-sent events agent://line, agent://stderr, agent://exit

import { spawn, spawnSync } from "node:child_process";
import { existsSync, lstatSync, mkdirSync, readdirSync, readFileSync, realpathSync, renameSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { createCipheriv, createDecipheriv, randomBytes, scryptSync } from "node:crypto";
import http from "node:http";
import { homedir, hostname, tmpdir } from "node:os";
import path from "node:path";
import readline from "node:readline";

const PORT = 1421;
const home = homedir();
const lumoHome = process.env.LUMO_HOME ?? path.join(home, ".lumo");
const agents = new Map();
const clients = new Set();
let generation = 0;

// Sync folder (mirrors src-tauri/src/sync.rs).
const cleanDevice = (n) =>
  String(n ?? "").replace(/[^\p{L}\p{N} ._-]/gu, "").slice(0, 40).trim().replace(/^\.+|\.+$/g, "").trim() || "computer";
function syncRoot(dir) {
  const d = String(dir ?? "").trim();
  if (!path.isAbsolute(d)) throw "sync-not-absolute";
  if (!existsSync(d)) throw "sync-missing";
  const root = realpathSync(d);
  const lh = existsSync(lumoHome) ? realpathSync(lumoHome) : lumoHome;
  const within = (a, b) => a === b || a.startsWith(b + path.sep);
  if (within(root, lh) || within(lh, root)) throw "sync-overlaps-lumo";
  return root;
}
// Lumo Code's folder name for a project (mirrors vault.rs).
const lumoDirName = (cwd) => [...cwd].map((c) => (/[A-Za-z0-9_.-]/.test(c) ? c : "-")).join("").replace(/^-+/, "");
// The conversation sync runs the real Rust code: src-tauri/examples/vault_cli.rs,
// built with `cargo build --example vault_cli`, one long-running process.
const vaultBin = path.join(path.dirname(new URL(import.meta.url).pathname), "..", "src-tauri", "target", "debug", "examples", "vault_cli");
const vaultState = path.join(tmpdir(), `mindbench-dev-sync-${Buffer.from(lumoHome).toString("hex").slice(-16)}`);
let vaultProc = null;
const vaultWaiting = [];
async function vaultCall({ dir, device, pass, ...req }) {
  const root = req.cmd.startsWith("guard_") || req.cmd.startsWith("engine_") || req.cmd.startsWith("mcp_") || req.cmd.startsWith("local_ai_") || ["skill_read", "web_fetch", "web_search", "github_save", "list_skills", "plugin_hooks", "plugins_overview"].includes(req.cmd) || (req.cmd.startsWith("remote_") && !dir) ? "" : syncRoot(dir);
  pass ??= devPass;
  if (!pass && !["choose", "people"].includes(req.cmd)) throw "sync-no-passphrase";
  if (!vaultProc) {
    if (!existsSync(vaultBin)) throw "dev bridge: run `cargo build --example vault_cli` in src-tauri first";
    vaultProc = spawn(vaultBin, [], { stdio: ["pipe", "pipe", "inherit"] });
    readline.createInterface({ input: vaultProc.stdout }).on("line", (line) => {
      const r = JSON.parse(line);
      const w = vaultWaiting.shift();
      if ("err" in r) w.reject(r.err);
      else w.resolve(r.ok);
    });
    vaultProc.on("exit", () => (vaultProc = null));
  }
  const full = { ...req, root, sessions: path.join(lumoHome, "sessions"), state: vaultState, device: cleanDevice(device ?? ""), pass: pass ?? "" };
  return new Promise((resolve, reject) => {
    vaultWaiting.push({ resolve, reject });
    vaultProc.stdin.write(JSON.stringify(full) + "\n");
  });
}
// Shared settings (mirrors src-tauri/src/share.rs, but with scrypt and a 12-byte
// nonce: Node has no Argon2id or XChaCha20. Files from the dev bridge are dev-only.)
let devPass = null;
let devRemotePass = "";
let lastShared = null;
const shareFile = (root) => path.join(root, "mindbench-settings.enc");
function devSeal(pass, plain, from, ts) {
  const salt = randomBytes(16), nonce = randomBytes(12);
  const c = createCipheriv("chacha20-poly1305", scryptSync(pass, salt, 32), nonce, { authTagLength: 16 });
  c.setAAD(Buffer.from(`mindbench-settings:1:${from}:${ts}`));
  const data = Buffer.concat([c.update(plain), c.final(), c.getAuthTag()]);
  return { v: 1, kdf: "scrypt-dev", m: 0, t: 0, p: 0, salt: salt.toString("hex"), nonce: nonce.toString("hex"), data: data.toString("hex"), from, ts };
}
function devOpen(pass, e) {
  if (e.kdf !== "scrypt-dev") throw "sync-bad-file";
  const data = Buffer.from(e.data, "hex");
  const d = createDecipheriv("chacha20-poly1305", scryptSync(pass, Buffer.from(e.salt, "hex"), 32), Buffer.from(e.nonce, "hex"), { authTagLength: 16 });
  d.setAAD(Buffer.from(`mindbench-settings:${e.v}:${e.from}:${e.ts}`));
  d.setAuthTag(data.subarray(-16));
  try {
    return Buffer.concat([d.update(data.subarray(0, -16)), d.final()]);
  } catch {
    throw "sync-wrong-passphrase";
  }
}

const devMemory = { facts: [], ts: 0 };
const devCancelled = new Set();
let devFilesAccess = false;
let devPhonePass = "";
const devChatModels = (provider) =>
  ({ groq: ["openai/gpt-oss-120b", "openai/gpt-oss-20b", "test-limit-model"], gemini: ["gemini-2.5-flash", "gemini-2.5-pro"], lumoapi: ["lumo-lite", "lumo-max"], openrouter: ["openai/gpt-4o", "deepseek/deepseek-r1:free", "meta-llama/llama-3.3-70b-instruct:free", "z-ai/glm-5.2:free", "z-ai/glm-5.3:free", "~z-ai/glm-latest:free", "nvidia/nemotron-3.5-super:free"] })[provider] ?? [];

function emit(event, payload) {
  const data = `event: ${event}\ndata: ${JSON.stringify(payload)}\n\n`;
  for (const res of clients) res.write(data);
}

function findLumo(override) {
  // DEV_NO_LUMO=1: act as a computer without Lumo Code (src/lib/direct.ts).
  if (process.env.DEV_NO_LUMO === "1") return null;
  if (override) return override;
  if (process.env.LUMO_BIN) return process.env.LUMO_BIN;
  for (const dir of (process.env.PATH ?? "").split(path.delimiter)) {
    const p = path.join(dir, "lumo");
    if (dir && existsSync(p)) return p;
  }
  for (const p of [path.join(home, ".local/bin/lumo"), path.join(home, ".cargo/bin/lumo")]) if (existsSync(p)) return p;
  return null;
}

function frontMatter(text) {
  const lines = text.split("\n");
  if (lines[0]?.trim() !== "---") return {};
  const out = {};
  let block = null; // [key, lines] for `description: >` and the indented lines below it
  const flush = () => block && (out[block[0]] = block[1].join(" ").split(/\s+/).filter(Boolean).join(" "), (block = null));
  for (const line of lines.slice(1)) {
    if (line.trim() === "---") break;
    if (block && (/^\s/.test(line) || !line.trim())) {
      block[1].push(line.trim());
      continue;
    }
    flush();
    const i = line.indexOf(":");
    if (i <= 0) continue;
    const key = line.slice(0, i).trim();
    const value = line.slice(i + 1).trim();
    if (["", ">", ">-", "|", "|-"].includes(value)) block = [key, []];
    else out[key] = /^".*"$/.test(value) ? value.slice(1, -1).replace(/\\"/g, '"') : value.replace(/^'|'$/g, "");
  }
  flush();
  return out;
}

const claudeHome = process.env.CLAUDE_CONFIG_DIR ?? path.join(home, ".claude");

function findSkillDirs(dir, depth, out) {
  if (existsSync(path.join(dir, "SKILL.md"))) return void out.push(dir);
  if (depth === 0 || !existsSync(dir)) return;
  const subs = readdirSync(dir, { withFileTypes: true })
    .filter((e) => e.isDirectory() && !e.name.startsWith(".") && e.name !== "marketplaces" && e.name !== "node_modules")
    .map((e) => path.join(dir, e.name))
    .sort()
    .reverse();
  for (const sub of subs) findSkillDirs(sub, depth - 1, out);
}

function claudeSkills() {
  const target = path.join(lumoHome, "skills");
  const found = [];
  const personal = [];
  findSkillDirs(path.join(claudeHome, "skills"), 3, personal);
  const plugin = [];
  findSkillDirs(path.join(claudeHome, "plugins"), 7, plugin);
  for (const d of personal) found.push([d, "personal"]);
  for (const d of plugin) found.push([d, "plugin"]);
  const out = [];
  for (const [dir, source] of found) {
    const name = path.basename(dir);
    if (out.some((s) => s.name === name)) continue;
    const fm = frontMatter(readFileSync(path.join(dir, "SKILL.md"), "utf8"));
    const link = path.join(target, name);
    let exists = false;
    try {
      lstatSync(link);
      exists = true;
    } catch {}
    let linked = false;
    try {
      linked = exists && realpathSync(link) === realpathSync(dir);
    } catch {}
    out.push({ name, description: fm.description ?? "", dir, source, linked, taken: exists && !linked });
  }
  return out.sort((a, b) => (a.source !== "personal") - (b.source !== "personal") || a.name.toLowerCase().localeCompare(b.name.toLowerCase()));
}

async function getJson(url) {
  try {
    const r = await fetch(url, { signal: AbortSignal.timeout(3000) });
    return r.ok ? await r.json() : null;
  } catch {
    return null;
  }
}


const KEY_VARS = { anthropic: "ANTHROPIC_API_KEY", openai: "OPENAI_API_KEY", openrouter: "OPENROUTER_API_KEY", groq: "GROQ_API_KEY", gemini: "GEMINI_API_KEY", magnitude: "MAGNITUDE_API_KEY", lumoapi: "LUMO_API_KEY" };
const devKeys = new Map();
// Same as ai.rs: free AIs Lumo Code has no provider for go into providers.json,
// without changing what is there.
const EXTRA_PROVIDERS = {
  groq: { base_url: "https://api.groq.com/openai/v1", api_key_env: "GROQ_API_KEY" },
  gemini: { base_url: "https://generativelanguage.googleapis.com/v1beta/openai", api_key_env: "GEMINI_API_KEY" },
  lumoapi: { base_url: "https://lumo-api.proton.me/v1", api_key_env: "LUMO_API_KEY" },
};
function ensureProvider(id) {
  if (!EXTRA_PROVIDERS[id]) return;
  const file = path.join(lumoHome, "providers.json");
  let v = {};
  if (existsSync(file)) {
    const text = readFileSync(file, "utf8");
    if (text.trim()) try { v = JSON.parse(text); } catch { throw "providers-json-invalid"; }
  }
  if (typeof v !== "object" || Array.isArray(v) || !v) throw "providers-json-invalid";
  v.providers ??= {};
  if (v.providers[id]) return;
  v.providers[id] = EXTRA_PROVIDERS[id];
  mkdirSync(lumoHome, { recursive: true });
  writeFileSync(file + ".mindbench-new", JSON.stringify(v, null, 2) + "\n");
  renameSync(file + ".mindbench-new", file);
}
// Same as ai.rs magnitude_base / set_provider_url: Magnitude at an address of your own.
function magnitudeBase(url) {
  let u = String(url ?? "").trim().replace(/\/+$/, "");
  u = u.replace(/\/inference\/v1$/, "").replace(/\/+$/, "");
  const rest = u.replace(/^https?:\/\//, "");
  if (rest === u || !rest || /[\s?#@]/.test(rest)) throw "magnitude-bad-url";
  return `${u}/inference/v1`;
}
function setMagnitudeUrl(url) {
  const base = magnitudeBase(url);
  const file = path.join(lumoHome, "providers.json");
  let v = {};
  if (existsSync(file)) {
    const text = readFileSync(file, "utf8");
    if (text.trim()) try { v = JSON.parse(text); } catch { throw "providers-json-invalid"; }
  }
  v.providers ??= {};
  const mine = v.providers.magnitude;
  if (mine && mine.api_key_env !== "MAGNITUDE_API_KEY") return null;
  v.providers.magnitude = { base_url: base, api_key_env: "MAGNITUDE_API_KEY" };
  mkdirSync(lumoHome, { recursive: true });
  writeFileSync(file + ".mindbench-new", JSON.stringify(v, null, 2) + "\n");
  renameSync(file + ".mindbench-new", file);
  return null;
}
function aiModels(provider, key, lumo) {
  const bin = findLumo(lumo);
  if (!bin) throw "lumo-not-found";
  const env = { ...process.env, NO_COLOR: "1" };
  let real = provider;
  if (!real) try { real = JSON.parse(readFileSync(path.join(lumoHome, "config.json"), "utf8")).provider ?? ""; } catch {}
  ensureProvider(real);
  const k = key ?? devKeys.get(real);
  if (KEY_VARS[real] && k) env[KEY_VARS[real]] = k;
  const args = ["models", "--json", ...(provider ? ["--provider", provider] : [])];
  const r = spawnSync(bin, args, { encoding: "utf8", env, stdio: ["ignore", "pipe", "pipe"] });
  if (r.status !== 0) throw (r.stderr ?? "").trim().replace(/^Error: /, "");
  return [...new Set(JSON.parse(r.stdout || "[]").map((m) => m.id).filter(Boolean))].sort();
}


// Same as ai.rs: Lumo Code can't list Anthropic's models (no anthropic-version header).
const KNOWN_CLAUDE = ["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5", "claude-fable-5-2", "claude-opus-5", "claude-sonnet-5", "claude-opus-4-8", "claude-sonnet-4-6", "claude-haiku-4-5"];
async function fetchModels(provider, key, lumo) {
  try {
    return { models: aiModels(provider, key, lumo), note: null };
  } catch (e) {
    // No Lumo Code: the provider itself (ai.rs, chat.rs direct_models), faked here.
    if (e === "lumo-not-found" && ["groq", "gemini", "openrouter", "lumoapi"].includes(provider)) {
      if (key ? key.startsWith("bad") : !devKeys.has(provider)) throw key ? "HTTP 401: Invalid API Key" : "no API key stored";
      return { models: devChatModels(provider), note: null };
    }
    if (!String(e).includes("anthropic-version")) throw e;
    const k = key ?? devKeys.get("anthropic");
    if (!k) return { models: KNOWN_CLAUDE, note: "known-claude" };
    const r = await fetch("https://api.anthropic.com/v1/models?limit=1000", { headers: { "x-api-key": k, "anthropic-version": "2023-06-01" } });
    const body = await r.json().catch(() => null);
    if (!r.ok) throw `HTTP ${r.status}: ${body?.error?.message ?? ""}`;
    return { models: body.data.map((m) => m.id).sort(), note: null };
  }
}

let githubAttempt = 0;
const commands = {
  lumo_path: ({ lumo }) => findLumo(lumo),
  agent_start: ({ id, cwd, args, env, lumo }) => {
    agents.get(id)?.child.kill();
    const bin = findLumo(lumo);
    if (!bin) throw "lumo-not-found";
    if (!existsSync(cwd)) throw `folder not found: ${cwd}`;
    const gen = generation++;
    const p = args[args.indexOf("--provider") + 1];
    if (args.includes("--provider")) ensureProvider(p);
    const keyEnv = args.includes("--provider") && KEY_VARS[p] && devKeys.has(p) ? { [KEY_VARS[p]]: devKeys.get(p) } : {};
    const child = spawn(bin, [...args, "acp"], { cwd, env: { ...process.env, ...keyEnv, ...env, NO_COLOR: "1" } });
    agents.set(id, { child, gen });
    readline.createInterface({ input: child.stdout }).on("line", (line) => emit("agent://line", { id, line }));
    readline.createInterface({ input: child.stderr }).on("line", (line) => emit("agent://stderr", { id, line }));
    child.on("error", (e) => {
      // e.g. the program vanished: report it like an exit instead of crashing the bridge
      emit("agent://stderr", { id, line: String(e) });
      if (agents.get(id)?.gen === gen) agents.delete(id);
      emit("agent://exit", { id, code: null, generation: gen });
    });
    child.on("exit", (code) => {
      if (agents.get(id)?.gen === gen) agents.delete(id);
      emit("agent://exit", { id, code, generation: gen });
    });
    return gen;
  },
  agent_send: async ({ id, line, mcpHttp }) => {
    const a = agents.get(id);
    if (!a) throw "agent-not-running";
    // Your MCP servers go to Lumo Code when a session starts (mcp.rs with_acp_servers);
    // the lines stay in order while that is looked up.
    const fill = mcpHttp !== undefined && /"session\/(new|load)"/.test(line);
    a.queue = (a.queue ?? Promise.resolve()).then(async () => {
      const out = fill ? await vaultCall({ cmd: "mcp_acp_line", line, http: !!mcpHttp, pass: "-" }).catch(() => line) : line;
      a.child.stdin.write(out + "\n");
    });
    await a.queue;
    return null;
  },
  agent_stop: ({ id }) => (agents.get(id)?.child.kill(), null),
  // AIs (src-tauri/src/ai.rs). Keys live only in this process's memory here.
  ai_models: ({ provider, lumo }) => fetchModels(provider, null, lumo),
  ai_has_key: ({ provider }) => devKeys.has(provider),
  ai_set_url: ({ provider, url }) => {
    if (provider !== "magnitude") throw "no-url-for-provider";
    return setMagnitudeUrl(url);
  },
  ai_set_key: ({ provider, key, lumo }) => {
    if (!KEY_VARS[provider]) throw "no-key-for-provider";
    key = key.trim();
    if (!key) return devKeys.delete(provider), { models: [], note: null };
    return fetchModels(provider, key, lumo).then((r) => (devKeys.set(provider, key), r));
  },
  lumo_login: ({ lumo }) => {
    const bin = findLumo(lumo);
    if (!bin) throw "lumo-not-found";
    const r = spawnSync(bin, ["login"], { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] }); // the app uses --no-browser and opens the link itself
    if (r.status !== 0) throw (r.stderr ?? "").trim().replace(/^Error: /, "");
    return null;
  },
  lumo_cli: ({ args, cwd, lumo }) => {
    const bin = findLumo(lumo);
    if (!bin) throw "lumo-not-found";
    const r = spawnSync(bin, args, { cwd: cwd || undefined, encoding: "utf8", env: { ...process.env, NO_COLOR: "1" }, stdio: ["ignore", "pipe", "pipe"] });
    return { code: r.status, stdout: r.stdout ?? "", stderr: r.stderr ?? "" };
  },
  // Skills, prompt templates and your plugins: the real lib.rs and plugins.rs.
  list_skills: ({ cwd }) => vaultCall({ cmd: "list_skills", cwd, pass: "-" }),
  plugins_overview: () => vaultCall({ cmd: "plugins_overview", pass: "-" }),
  plugin_hooks: ({ event, cwd, input }) => vaultCall({ cmd: "plugin_hooks", event, cwd, input, pass: "-" }),
  lumo_config: () => {
    try {
      const c = JSON.parse(readFileSync(path.join(lumoHome, "config.json"), "utf8"));
      return { provider: c.provider ?? null, model: c.model ?? null };
    } catch {
      return { provider: null, model: null };
    }
  },
  usage_records: ({ sinceMs: since_ms }) => {
    const out = { records: [], limits: null, limits_ts: null };
    const root = path.join(lumoHome, "sessions");
    if (!existsSync(root)) return out;
    const find = (v, k) => {
      if (v && typeof v === "object") {
        if (k in v) return v[k];
        for (const x of Object.values(v)) {
          const r = find(x, k);
          if (r !== undefined) return r;
        }
      }
      return undefined;
    };
    for (const d of readdirSync(root)) {
      const dir = path.join(root, d);
      for (const f of readdirSync(dir).filter((n) => n.endsWith(".jsonl"))) {
        let provider = "?", model = "", sid = "";
        readFileSync(path.join(dir, f), "utf8").split("\n").forEach((line, i) => {
          if (!line.trim()) return;
          if (i > 0 && !line.includes('"usage"') && !line.includes("remaining_limits")) return;
          const v = JSON.parse(line);
          const body = v.body ?? {};
          if (i === 0) return void ((provider = body.provider ?? "?"), (model = body.model ?? ""), (sid = body.session_id ?? ""));
          const lim = find(body, "remaining_limits");
          if (lim !== undefined && (out.limits_ts === null || v.ts >= out.limits_ts)) {
            out.limits = lim;
            out.limits_ts = v.ts;
          }
          if (v.ts >= since_ms && body.usage && typeof body.usage === "object")
            out.records.push({ id: `${sid}:${v.seq ?? i}`, ts: v.ts, provider, model: body.served_by ?? model, input: body.usage.prompt_tokens ?? 0, output: body.usage.completion_tokens ?? 0 });
        });
      }
    }
    out.records.sort((a, b) => a.ts - b.ts);
    return out;
  },
  plan_check_dir: () => {
    const dir = path.join(home, ".cache", "mindbench-dev", "plan-check");
    mkdirSync(dir, { recursive: true });
    return dir;
  },
  remove_check_session: ({ cwd, sessionId: session_id }) => {
    if (cwd !== commands.plan_check_dir()) throw "not the plan-check folder";
    const root = path.join(lumoHome, "sessions");
    let removed = 0;
    for (const d of readdirSync(root)) {
      const dir = path.join(root, d);
      for (const f of readdirSync(dir).filter((n) => n.endsWith(`_${session_id.slice(0, 8)}.jsonl`))) {
        const head = JSON.parse(readFileSync(path.join(dir, f), "utf8").split("\n")[0]);
        if (head.body?.cwd === cwd) (rmSync(path.join(dir, f)), removed++);
      }
      if (removed && readdirSync(dir).length === 0) rmSync(dir, { recursive: true });
    }
    return removed;
  },
  chat_dir: () => {
    const dir = path.join(home, ".local", "share", "mindbench-dev", "chats");
    mkdirSync(dir, { recursive: true });
    return dir;
  },
  local_models: async () => {
    const tags = await getJson("http://127.0.0.1:11434/api/tags");
    const lms = await getJson("http://127.0.0.1:1234/v1/models");
    return [
      {
        provider: "ollama",
        running: !!tags,
        models: (tags?.models ?? []).map((m) => ({
          name: m.name,
          size: m.size ?? null,
          detail: [m.details?.parameter_size, m.details?.quantization_level].filter(Boolean).join(" · ") || null,
        })),
      },
      {
        provider: "lmstudio",
        running: !!lms,
        models: (lms?.data ?? []).filter((m) => !m.id.toLowerCase().includes("embed")).map((m) => ({ name: m.id, size: null, detail: null })),
      },
    ];
  },
  ollama_pull: async ({ model }) => {
    model = String(model ?? "").trim();
    if (!model || /\s/.test(model)) throw "bad-model-name";
    let res;
    try {
      res = await fetch("http://127.0.0.1:11434/api/pull", { method: "POST", body: JSON.stringify({ model, stream: true }) });
    } catch {
      throw "ollama-not-running";
    }
    if (!res.ok) throw `Ollama: HTTP ${res.status}`;
    let buf = "";
    let done = false;
    for await (const chunk of res.body) {
      buf += Buffer.from(chunk).toString("utf8");
      let i;
      while ((i = buf.indexOf("\n")) >= 0) {
        const line = buf.slice(0, i);
        buf = buf.slice(i + 1);
        let p;
        try {
          p = JSON.parse(line);
        } catch {
          continue;
        }
        if (p.error) throw p.error;
        done ||= p.status === "success";
        emit("local://pull", { model, status: p.status ?? "", completed: p.completed ?? null, total: p.total ?? null });
      }
    }
    if (!done) throw "download-stopped";
    return null;
  },
  claude_skills: () => claudeSkills(),
  link_claude_skills: ({ dirs }) => {
    const target = path.join(lumoHome, "skills");
    mkdirSync(target, { recursive: true });
    const known = claudeSkills();
    const done = [];
    for (const dir of dirs ?? []) {
      const s = known.find((k) => k.dir === dir);
      if (!s || s.linked || s.taken) continue;
      symlinkSync(s.dir, path.join(target, s.name), "dir");
      done.push(s.name);
    }
    return done;
  },
  unlink_claude_skill: ({ dir }) => {
    const s = claudeSkills().find((k) => k.dir === dir);
    if (!s) throw "unknown-skill";
    if (!s.linked) return null;
    const link = path.join(lumoHome, "skills", s.name);
    if (!lstatSync(link).isSymbolicLink()) throw "not-a-link";
    rmSync(link);
    return null;
  },
  project_files: ({ cwd }) => {
    const skip = new Set(["node_modules", "target", "dist", "build", "__pycache__", "venv", "vendor"]);
    const out = [];
    const stack = [cwd];
    while (stack.length && out.length < 20000) {
      const dir = stack.pop();
      let entries = [];
      try {
        entries = readdirSync(dir, { withFileTypes: true });
      } catch {}
      for (const e of entries) {
        const p = path.join(dir, e.name);
        if (e.isDirectory()) {
          if (!(e.name.startsWith(".") && e.name !== ".github") && !skip.has(e.name)) stack.push(p);
        } else if (e.isFile()) out.push(path.relative(cwd, p).split(path.sep).join("/"));
      }
    }
    return out.sort();
  },
  revert_file: ({ cwd, path: file, expected, original }) => {
    const root = realpathSync(cwd);
    const full = path.join(realpathSync(path.dirname(file)), path.basename(file));
    if (!(full + path.sep).startsWith(root + path.sep) && full !== root) throw "outside-project";
    let current;
    try {
      current = readFileSync(full, "utf8");
    } catch {
      throw "changed-since";
    }
    if (current !== expected) throw "changed-since";
    if (original == null) rmSync(full);
    else writeFileSync(full, original);
    return null;
  },
  open_path: () => null, // the browser page can't open local files
  save_text_file: () => null, // the page downloads the file itself
  device_name: () => cleanDevice(hostname().split(".")[0]),
  share_passphrase_set: async ({ passphrase, dir, device, newPerson }) => {
    if (passphrase && [...passphrase].length < 10) throw "sync-passphrase-short";
    // Whose space in the sync folder (people.rs), as the app does.
    if (dir && passphrase) {
      await vaultCall({ cmd: "choose", dir, device, newPass: passphrase, newPerson: !!newPerson });
      // The dev bridge's shared-settings file isn't the app's format, so Rust can't
      // tell whose it is: a vault first makes the space known by its passphrase.
      await vaultCall({ cmd: "tick", dir, device, pass: passphrase, args: {} });
    }
    devPass = passphrase || null;
    lastShared = null;
    return null;
  },
  share_passphrase_has: () => !!devPass,
  sync_people: ({ dir }) => vaultCall({ cmd: "people", dir }),
  // Asking before risky actions: the real guard.rs, with vault_cli as the hook.
  guard_check: ({ args, cwd }) => vaultCall({ cmd: "guard_check", args, cwd, pass: "-" }),
  guard_allow: ({ args }) => vaultCall({ cmd: "guard_allow", args, pass: "-" }),
  guard_install: ({ on }) => vaultCall({ cmd: "guard_install", on, pass: "-" }),
  // Commands run in the one vault_cli process, so keep them short here; no live
  // output and Stop doesn't reach them (the app does both).
  engine_tool: ({ cwd, name, args, preview, guard }) => vaultCall({ cmd: "engine_tool", cwd, name, args, preview, guard, pass: "-" }),
  engine_cancel: () => null,
  // MCP servers of the own engine: the real mcp.rs, list in $LUMO_HOME/mindbench-mcp.
  ...Object.fromEntries(
    ["mcp_list", "mcp_add", "mcp_remove", "mcp_enable", "mcp_set_secret", "mcp_import_lumo", "mcp_tools", "mcp_call", "mcp_app_call", "mcp_read"].map((cmd) => [
      cmd,
      (args) => vaultCall({ ...args, cmd, pass: "-" }),
    ]),
  ),
  // Signing in to GitHub: a made-up code; "typing it in" takes 3 s, then the real
  // github.rs stores a made-up token (cancel stops the wait).
  github_login_start: () => ({ userCode: "WDJB-MJHT", verificationUri: "https://github.com/login/device", deviceCode: "dev", interval: 1, expiresIn: 900 }),
  github_login_finish: async () => {
    const attempt = (githubAttempt += 0);
    await new Promise((r) => setTimeout(r, 3000));
    if (attempt !== githubAttempt) throw "github-cancelled";
    return vaultCall({ cmd: "github_save", token: "gho_not_real", pass: "-" });
  },
  github_login_cancel: () => void githubAttempt++,
  // Skills and the web for the own engine: the real lib.rs / web.rs (no keyring: no Brave key).
  ...Object.fromEntries(["skill_read", "web_fetch", "web_search"].map((cmd) => [cmd, (args) => vaultCall({ ...args, cmd, pass: "-" })])),
  web_search_key: () => false,
  // Memory in the sync folder (memory.rs), kept here: no passphrase in the dev tools.
  memory_sync: ({ facts, known }) => {
    devMemory.ts ||= 0;
    if (!facts && known === devMemory.ts) return { facts: null, ts: devMemory.ts };
    if (facts) {
      const by = new Map(devMemory.facts.map((f) => [f.id, f]));
      for (const f of facts) if (!by.has(f.id) || by.get(f.id).ts < f.ts) by.set(f.id, f);
      devMemory.facts = [...by.values()].sort((a, b) => a.ts - b.ts);
      devMemory.ts = Date.now();
    }
    return { facts: devMemory.facts, ts: devMemory.ts };
  },
  engine_context: ({ cwd }) => vaultCall({ cmd: "engine_context", cwd, pass: "-" }),
  engine_sessions: ({ cwd }) => vaultCall({ cmd: "engine_sessions", cwd, pass: "-" }),
  // The small local AI: the model at $MINDBENCH_MODEL (never downloaded or removed here).
  local_ai_status: () => vaultCall({ cmd: "local_ai_status", pass: "-" }),
  local_ai_sort: ({ question }) => vaultCall({ cmd: "local_ai_sort", question, pass: "-" }),
  local_ai_measure: () => vaultCall({ cmd: "local_ai_measure", pass: "-" }),
  local_ai_download: () => null,
  local_ai_cancel: () => null,
  local_ai_remove: () => null,
  engine_session_read: ({ cwd, id, sizeOnly }) => vaultCall({ cmd: "engine_session_read", cwd, id, sizeOnly, pass: "-" }),
  engine_session_append: ({ cwd, id, lines }) => vaultCall({ cmd: "engine_session_append", cwd, id, lines, pass: "-" }),
  // The sync folder on a WebDAV server (remote.rs); the password stays in this process.
  remote_dir: async ({ url }) => {
    const dir = await vaultCall({ cmd: "remote_dir", url, data: path.join(home, ".local", "share", "mindbench-dev"), pass: "-" });
    mkdirSync(dir, { recursive: true });
    return dir;
  },
  remote_password_set: ({ password }) => void (devRemotePass = password || ""),
  remote_password_has: () => !!devRemotePass,
  remote_check: ({ url, user, password }) => vaultCall({ cmd: "remote_check", url, user, password: password || devRemotePass, pass: "-" }),
  remote_mirror: async ({ url, user, pushOnly, seed }) => {
    const root = await vaultCall({ cmd: "remote_dir", url, data: path.join(home, ".local", "share", "mindbench-dev"), pass: "-" });
    mkdirSync(root, { recursive: true });
    return vaultCall({ cmd: "remote_mirror", url, user, password: devRemotePass, pushOnly, seed: seed || "", dir: root, pass: "-" });
  },
  session_delete: ({ cwd, id }) => vaultCall({ cmd: "engine_session_delete", cwd, id, pass: "-" }),
  share_sync: async ({ dir, device, settings, since, force }) => {
    // This person's space (people.rs), from the real Rust code.
    const root = await vaultCall({ cmd: "space", dir });
    if (!devPass) throw "sync-no-passphrase";
    const me = cleanDevice(device);
    const out = { settings: null, from: null, ts: 0, wrote: false };
    const canon = (v) => JSON.stringify(v, (_, x) => (x && typeof x === "object" && !Array.isArray(x) ? Object.fromEntries(Object.entries(x).sort()) : x));
    if (existsSync(shareFile(root))) {
      let env;
      try { env = JSON.parse(readFileSync(shareFile(root), "utf8")); } catch { throw "sync-bad-file"; }
      Object.assign(out, { from: env.from, ts: env.ts });
      if (!force && env.from !== me && env.ts > since) {
        const b = JSON.parse(devOpen(devPass, env).toString("utf8"));
        for (const [p, k] of Object.entries(b.keys ?? {})) if (KEY_VARS[p]) devKeys.set(p, k);
        lastShared = canon(b);
        out.settings = b.settings;
        return out;
      }
    }
    const keys = Object.fromEntries(Object.keys(KEY_VARS).filter((p) => devKeys.has(p)).map((p) => [p, devKeys.get(p)]));
    const b = { settings, keys };
    if (force || canon(b) !== lastShared) {
      const ts = Math.max(Date.now(), out.ts + 1);
      const tmp = path.join(root, ".syncthing.mindbench-settings.enc.tmp");
      writeFileSync(tmp, JSON.stringify(devSeal(devPass, Buffer.from(JSON.stringify(b)), me, ts)));
      renameSync(tmp, shareFile(root));
      lastShared = canon(b);
      Object.assign(out, { from: me, ts, wrote: true });
    }
    return out;
  },
  // Conversations: the real Rust code (src-tauri/src/vault.rs) through its dev CLI.
  vault_tick: ({ dir, device, args }) => vaultCall({ cmd: "tick", dir, device, args }),
  vault_busy: ({ dir, device, sessionId, on }) => vaultCall({ cmd: "busy", dir, device, sessionId, on }),
  vault_delete: ({ dir, device, sessionId }) => vaultCall({ cmd: "delete", dir, device, sessionId }),
  vault_browse: ({ dir, device }) => vaultCall({ cmd: "browse", dir, device }),
  vault_read: ({ dir, device, id }) => vaultCall({ cmd: "read", dir, device, id }),
  vault_open: ({ dir, device, id }) => vaultCall({ cmd: "open", dir, device, id }),
  vault_append: ({ dir, device, id, said }) => vaultCall({ cmd: "append", dir, device, id, said }),
  vault_start: ({ dir, device, sessionId, said }) => vaultCall({ cmd: "start", dir, device, sessionId, said }),
  vault_search: ({ dir, device, query }) => vaultCall({ cmd: "search", dir, device, query }),
  vault_usage: ({ dir, device, mine }) => vaultCall({ cmd: "usage", dir, device, mine }),
  // No network from the dev bridge: the tier is unknown.
  openrouter_free_tier: () => null,
  // OpenRouter's end dates (chat.rs model_endings): one passed, one in five days.
  model_endings: () => {
    const day = (n) => new Date(Date.now() + n * 86_400_000).toISOString().slice(0, 10);
    return { "deepseek/deepseek-r1:free": day(-9), "z-ai/glm-5.2:free": day(5) };
  },
  is_portable: () => false,
  // The phone's own chat (chat.rs), faked: no AI is called. A key starting with
  // "bad" is refused; a model with "limit" in its name answers with Groq's 429.
  chat_set_key: ({ provider, key }) => {
    if (!key?.trim() || key.startsWith("bad")) throw new Error("HTTP 401: Invalid API Key");
    devKeys.set(provider, key.trim());
    return devChatModels(provider);
  },
  chat_models: ({ provider }) => {
    if (!devKeys.has(provider)) throw new Error("no API key stored");
    return devChatModels(provider);
  },
  chat_cancel: ({ id }) => devCancelled.add(id),
  // Taking over from the computer (share.rs share_pull, phone.rs), faked: any folder
  // with a mindbench-settings.enc in it; "test passphrase 123" opens it.
  phone_files_access: () => devFilesAccess,
  phone_files_ask: () => { devFilesAccess = true; },
  phone_background: () => {},
  path_expand: ({ path: p }) => (p.trim() === "~" ? homedir() : p.trim().startsWith("~/") ? path.join(homedir(), p.trim().slice(2)) : p.trim()),
  phone_find_sync: () => [],
  share_pull: ({ dir, passphrase }) => {
    if (!existsSync(path.join(dir, "mindbench-settings.enc"))) throw new Error("sync-no-file");
    const pass = passphrase ?? devPhonePass;
    if (!pass) throw new Error("sync-no-passphrase");
    if (pass !== "test passphrase 123") throw new Error("sync-wrong-passphrase");
    devPhonePass = pass;
    devPass ??= pass; // the conversations (vault_cli) open with it too
    devKeys.set("groq", "gsk_test_not_a_real_key");
    devKeys.set("gemini", "AIza_test_not_a_real_key");
    return {
      settings: { provider: "groq", model: "openai/gpt-oss-120b", backups: [{ provider: "gemini", model: "gemini-2.5-flash" }, { provider: "lumo", model: "" }] },
      from: "test-laptop",
      ts: Date.now() - 60_000,
    };
  },
  // With `tools`: a user message "!tool <name> <json>" gets that tool call back, a
  // tool result gets a reply that quotes it; a model with "notools" refuses tools.
  chat_send: async ({ id, provider, model, messages, tools }) => {
    if (!devKeys.has(provider)) throw new Error("no API key stored");
    // A model the provider took away, as OpenRouter says it.
    if (model.includes("gone")) throw new Error(`HTTP 404: No endpoints found for ${model}.`);
    if (model.includes("limit"))
      throw new Error("HTTP 429: Rate limit reached for model `" + model + "` on requests per day (RPD): Limit 100, Used 100, Requested 1.");
    // A model that reads no images, as Groq says it.
    if (model.includes("textonly") && messages.some((m) => m.images?.length)) throw new Error("model-no-images: HTTP 400: messages[0].content must be a string");
    const lastMsg = messages[messages.length - 1] ?? {};
    if (tools?.length) {
      if (model.includes("notools")) throw new Error("model-no-tools: HTTP 400: `" + model + "` does not support tool use");
      // "!tool name {args}" lines: one call per step, in this order, within one turn.
      const lastUser = messages.findLastIndex((x) => x.role === "user");
      const steps = [...String(messages[lastUser]?.content ?? "").matchAll(/^!tool (\S+)[ \t]*(.*)$/gm)];
      const done = messages.slice(lastUser + 1).filter((x) => x.role === "assistant" && x.tool_calls?.length).length;
      const m = steps[done];
      // "!tool a {…} ;; b {…}": several calls in one reply.
      const calls = m && `${m[1]} ${m[2]}`.split(/\s*;;\s*/).map((c, i) => {
        const [, name, args] = /^(\S+)\s*(.*)$/.exec(c.trim());
        return { id: `call_${Date.now()}_${i}`, name, arguments: (args || "{}").replaceAll("{{DATA}}", "geheim") };
      });
      if (m) return { model, input: 20 * messages.length, output: 10, cancelled: false, finish: "tool_calls", tool_calls: calls };
      if (lastMsg.role === "tool") {
        const reply = `(nep) Tool-resultaat ontvangen: ${String(lastMsg.content).slice(0, 200)}`;
        emit("chat-delta", { id, text: reply });
        return { model, input: 20 * messages.length, output: reply.length / 4, cancelled: false, finish: "stop", tool_calls: [] };
      }
    }
    const last = lastMsg.content ?? "";
    const photos = messages.reduce((n, m) => n + (m.images?.length ?? 0), 0);
    const reply = `**${model}** (nep) heeft ${messages.length} bericht(en)${photos ? ` en ${photos} foto('s)` : ""} gezien. Je vroeg: "${last}"`;
    let cancelled = false;
    for (const word of reply.split(/(?<= )/)) {
      if (devCancelled.delete(id)) { cancelled = true; break; }
      emit("chat-delta", { id, text: word });
      await new Promise((r) => setTimeout(r, 40));
    }
    return { model, input: 20 * messages.length, output: reply.length / 4, cancelled, finish: "stop", tool_calls: [] };
  },
  vault_fork_read: ({ dir, device, file }) => vaultCall({ cmd: "forkRead", dir, device, file }),
  vault_fork_delete: ({ dir, device, file }) => vaultCall({ cmd: "forkDelete", dir, device, file }),
  search_sessions: ({ query, skipCwd, places }) => {
    const needle = String(query ?? "").trim().toLowerCase();
    if (needle.length < 2) return [];
    const root = path.join(lumoHome, "sessions");
    const flat = (t) => t.split(/\s+/).filter(Boolean).join(" ");
    const hits = [];
    for (const d of existsSync(root) ? readdirSync(root) : []) {
      for (const f of readdirSync(path.join(root, d)).filter((n) => n.endsWith(".jsonl"))) {
        const lines = readFileSync(path.join(root, d, f), "utf8").split("\n").filter(Boolean);
        let head;
        try {
          head = JSON.parse(lines[0]).body;
        } catch {
          continue;
        }
        if (!head?.cwd || !head.session_id || head.cwd === skipCwd) continue;
        // From another device: the project here is the one Lumo Code's folder name belongs to.
        const here = lumoDirName(head.cwd) === d ? head.cwd : (places ?? []).find((p) => lumoDirName(p) === d) ?? head.cwd;
        const hit = { cwd: here, sessionId: head.session_id, title: "", snippet: "", role: "", matches: 0, ts: 0 };
        for (const line of lines.slice(1)) {
          let v;
          try {
            v = JSON.parse(line);
          } catch {
            continue;
          }
          hit.ts = Math.max(hit.ts, v.ts ?? 0);
          if (v.kind !== "user" && v.kind !== "assistant") continue;
          const text = v.body?.text ?? "";
          if (v.kind === "user" && !hit.title && text.trim()) hit.title = flat(text).slice(0, 80);
          if (text.toLowerCase().includes(needle)) {
            hit.matches++;
            if (!hit.snippet) {
              const t = flat(text);
              const at = Math.max(0, t.toLowerCase().indexOf(needle));
              const start = Math.max(0, at - 53);
              hit.snippet = (start ? "…" : "") + t.slice(start, start + 160) + (start + 160 < t.length ? "…" : "");
              hit.role = v.kind;
            }
          }
        }
        if (hit.matches) hits.push(hit);
      }
    }
    return hits.sort((a, b) => b.ts - a.ts).slice(0, 100);
  },
  open_lumo_chat: () => null, // the browser page opens it itself
  create_skill: ({ name, description, cwd }) => {
    const slug = name.trim().toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");
    if (!slug) throw "empty-name";
    const dir = path.join(cwd ? path.join(cwd, ".lumo/skills") : path.join(lumoHome, "skills"), slug);
    if (existsSync(dir)) throw "exists";
    mkdirSync(dir, { recursive: true });
    const file = path.join(dir, "SKILL.md");
    writeFileSync(file, `---\nname: ${slug}\ndescription: ${description}\n---\n\n# ${name.trim()}\n`);
    return file;
  },
};

http
  .createServer(async (req, res) => {
    // An MCP tool's page, for its sandboxed frame (no Origin: it is a navigation).
    const page = req.method === "GET" && /^\/mcpapp\/([0-9a-f]+)$/.exec(req.url ?? "");
    if (page) {
      const p = await vaultCall({ cmd: "mcp_page", id: page[1], pass: "-" }).catch(() => null);
      if (!p) return res.writeHead(404).end();
      return res.writeHead(200, { "Content-Type": "text/html; charset=utf-8", "Content-Security-Policy": p.csp, "Cache-Control": "no-store" }).end(p.html);
    }
    res.setHeader("Access-Control-Allow-Origin", "http://localhost:1420");
    // Only the dev UI may call in: any other website could otherwise make the
    // browser POST here and run programs (CORS only hides the answer).
    if (req.headers.origin !== "http://localhost:1420") return res.writeHead(403).end();
    if (req.method === "OPTIONS") return res.writeHead(204, { "Access-Control-Allow-Headers": "*" }).end();
    if (req.url === "/events") {
      res.writeHead(200, { "Content-Type": "text/event-stream", "Cache-Control": "no-cache" });
      res.write(": hi\n\n");
      clients.add(res);
      return req.on("close", () => clients.delete(res));
    }
    if (req.url === "/invoke" && req.method === "POST") {
      let body = "";
      for await (const chunk of req) body += chunk;
      try {
        const { cmd, args } = JSON.parse(body);
        if (!commands[cmd]) throw `unknown command ${cmd}`;
        const result = await commands[cmd](args ?? {});
        res.writeHead(200, { "Content-Type": "application/json" }).end(JSON.stringify(result ?? null));
      } catch (e) {
        res.writeHead(500).end(String(e));
      }
      return;
    }
    res.writeHead(404).end();
  })
  .listen(PORT, "127.0.0.1", () => console.log(`dev bridge on http://127.0.0.1:${PORT}`));

process.on("SIGTERM", () => {
  for (const a of agents.values()) a.child.kill();
  process.exit(0);
});
