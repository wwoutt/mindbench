// Mindbench development bridge. Copyright (C) 2026 wwoutt. GPL-3.0-or-later.
//
// Offers the Rust side's commands over HTTP on 127.0.0.1:1421, so the UI can run in
// an ordinary browser during development (`npm run dev:browser`). Mirrors
// src-tauri/src/lib.rs; it is never part of the app itself.
//
//   POST /invoke {cmd, args}  -> JSON result
//   GET  /events              -> server-sent events agent://line, agent://stderr, agent://exit

import { spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import http from "node:http";
import { homedir } from "node:os";
import path from "node:path";
import readline from "node:readline";

const PORT = 1421;
const home = homedir();
const lumoHome = process.env.LUMO_HOME ?? path.join(home, ".lumo");
const agents = new Map();
const clients = new Set();
let generation = 0;

function emit(event, payload) {
  const data = `event: ${event}\ndata: ${JSON.stringify(payload)}\n\n`;
  for (const res of clients) res.write(data);
}

function findLumo(override) {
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
  for (const line of lines.slice(1)) {
    if (line.trim() === "---") break;
    const i = line.indexOf(":");
    if (i > 0) out[line.slice(0, i).trim()] = line.slice(i + 1).trim().replace(/^["']|["']$/g, "");
  }
  return out;
}

function skillsIn(dir, scope, out) {
  if (!existsSync(dir)) return;
  for (const name of readdirSync(dir)) {
    const file = path.join(dir, name, "SKILL.md");
    if (!existsSync(file)) continue;
    const fm = frontMatter(readFileSync(file, "utf8"));
    out.push({ name: fm.name ?? name, description: fm.description ?? "", path: file, scope });
  }
}

const commands = {
  lumo_path: ({ lumo }) => findLumo(lumo),
  agent_start: ({ id, cwd, args, env, lumo }) => {
    agents.get(id)?.child.kill();
    const bin = findLumo(lumo);
    if (!bin) throw "lumo-not-found";
    if (!existsSync(cwd)) throw `folder not found: ${cwd}`;
    const gen = generation++;
    const child = spawn(bin, [...args, "acp"], { cwd, env: { ...process.env, ...env, NO_COLOR: "1" } });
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
  agent_send: ({ id, line }) => {
    const a = agents.get(id);
    if (!a) throw "agent-not-running";
    a.child.stdin.write(line + "\n");
    return null;
  },
  agent_stop: ({ id }) => (agents.get(id)?.child.kill(), null),
  lumo_cli: ({ args, cwd, lumo }) => {
    const bin = findLumo(lumo);
    if (!bin) throw "lumo-not-found";
    const r = spawnSync(bin, args, { cwd: cwd || undefined, encoding: "utf8", env: { ...process.env, NO_COLOR: "1" }, stdio: ["ignore", "pipe", "pipe"] });
    return { code: r.status, stdout: r.stdout ?? "", stderr: r.stderr ?? "" };
  },
  list_skills: ({ cwd }) => {
    const out = [];
    skillsIn(path.join(lumoHome, "skills"), "global", out);
    if (cwd) for (const sub of [".lumo/skills", ".agents/skills", ".claude/skills"]) skillsIn(path.join(cwd, sub), "project", out);
    return out.sort((a, b) => a.name.localeCompare(b.name));
  },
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
        let provider = "?";
        readFileSync(path.join(dir, f), "utf8").split("\n").forEach((line, i) => {
          if (!line.trim()) return;
          if (i > 0 && !line.includes('"usage"') && !line.includes("remaining_limits")) return;
          const v = JSON.parse(line);
          const body = v.body ?? {};
          if (i === 0) return void (provider = body.provider ?? "?");
          const lim = find(body, "remaining_limits");
          if (lim !== undefined && (out.limits_ts === null || v.ts >= out.limits_ts)) {
            out.limits = lim;
            out.limits_ts = v.ts;
          }
          if (v.ts >= since_ms && body.usage && typeof body.usage === "object")
            out.records.push({ ts: v.ts, provider, input: body.usage.prompt_tokens ?? 0, output: body.usage.completion_tokens ?? 0 });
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
    res.setHeader("Access-Control-Allow-Origin", "http://localhost:1420");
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
