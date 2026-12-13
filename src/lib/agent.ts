// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// One `lumo acp` process per project folder. It can hold several sessions; each
// session's transcript lives in a reactive SessionView the chat screen renders.

import { call, on } from "./bridge";
import { reactive } from "vue";
import type {
  InitializeResponse,
  ListSessionsResponse,
  LoadSessionResponse,
  NewSessionResponse,
  PromptResponse,
  RequestPermissionRequest,
  RequestPermissionResponse,
  SessionInfo,
  SessionNotification,
} from "@agentclientprotocol/sdk";
import { RpcError, RpcPeer } from "./rpc";
import {
  addError,
  addUserMessage,
  applyUpdate,
  emptyTranscript,
  upsertTool,
  type TranscriptState,
} from "./transcript";
import { agentLaunch, settings } from "./settings";
import { notePlanError, refreshUsageSoon } from "./usage";

export interface SessionView {
  id: string;
  cwd: string;
  state: TranscriptState;
  busy: boolean;
  loaded: boolean;
}

type Status = "idle" | "starting" | "ready" | "error" | "stopped";

interface LinePayload {
  id: string;
  line: string;
}
interface ExitPayload {
  id: string;
  code: number | null;
  generation: number;
}

const connections = new Map<string, AgentConnection>();
let listening: Promise<void> | null = null;

function listenOnce(): Promise<void> {
  listening ??= (async () => {
    await on<LinePayload>("agent://line", (p) => connections.get(p.id)?.peer?.receive(p.line));
    await on<LinePayload>("agent://stderr", (p) => connections.get(p.id)?.onStderr(p.line));
    await on<ExitPayload>("agent://exit", (p) => connections.get(p.id)?.onExit(p));
  })();
  return listening;
}

export class AgentConnection {
  readonly key = `agent-${Math.random().toString(36).slice(2)}`;
  peer: RpcPeer | null = null;
  generation = -1;
  info: InitializeResponse | null = null;
  status: Status = "idle";
  errorText = "";
  stderr: string[] = [];
  sessions = new Map<string, SessionView>();
  sessionList: SessionInfo[] = [];
  private permissionWaiters = new Map<string, (optionId: string | null) => void>();

  /** `extraArgs` go after the options from Settings, e.g. a harness for chats. */
  constructor(
    public cwd: string,
    public extraArgs: string[] = [],
  ) {}

  /** Starts `lumo acp`. `opts.args` replaces the options from Settings; `opts.env` adds to them. */
  async start(opts: { args?: string[]; env?: Record<string, string> } = {}): Promise<void> {
    await listenOnce();
    this.status = "starting";
    this.errorText = "";
    // A new process doesn't know the old one's sessions: load them again when used.
    for (const s of this.sessions.values()) s.loaded = false;
    this.peer?.close("restarted");
    this.peer = new RpcPeer(
      { send: (line) => call("agent_send", { id: this.key, line }) },
      {
        onNotification: (m, p) => this.onNotification(m, p),
        onRequest: (m, p) => this.onRequest(m, p),
      },
    );
    connections.set(this.key, this);
    const launch = agentLaunch(settings);
    const args = opts.args ?? [...launch.args, ...this.extraArgs];
    const env = { ...launch.env, ...opts.env };
    try {
      this.generation = await call<number>("agent_start", {
        id: this.key,
        cwd: this.cwd,
        args,
        env,
        lumo: settings.lumoPath || null,
      });
      this.info = await this.peer.request<InitializeResponse>("initialize", {
        protocolVersion: 1,
        clientCapabilities: { fs: { readTextFile: false, writeTextFile: false }, terminal: false },
        clientInfo: { name: "mindbench", title: "Mindbench", version: "0.1.0" },
      });
      this.status = "ready";
    } catch (e) {
      this.status = "error";
      this.errorText = errorMessage(e) + (this.stderr.length ? "\n" + this.stderr.slice(-5).join("\n") : "");
      notePlanError(this.errorText);
      throw e;
    }
  }

  stop() {
    void call("agent_stop", { id: this.key });
  }

  onStderr(line: string) {
    this.stderr.push(line);
    if (this.stderr.length > 200) this.stderr.shift();
  }

  onExit(p: ExitPayload) {
    if (p.generation !== this.generation) return;
    this.peer?.close("Lumo Code stopped");
    this.status = this.status === "error" ? "error" : "stopped";
    if (!this.errorText && this.stderr.length) this.errorText = this.stderr.slice(-5).join("\n");
    for (const s of this.sessions.values()) s.busy = false;
    for (const w of this.permissionWaiters.values()) w(null);
    this.permissionWaiters.clear();
  }

  private session(id: string): SessionView {
    let s = this.sessions.get(id);
    if (!s) {
      s = reactive({ id, cwd: this.cwd, state: emptyTranscript(), busy: false, loaded: false }) as SessionView;
      this.sessions.set(id, s);
    }
    return s;
  }

  private onNotification(method: string, params: unknown) {
    if (method !== "session/update") return;
    const n = params as SessionNotification;
    const s = this.session(n.sessionId);
    applyUpdate(s.state, n.update);
    if (n.update.sessionUpdate === "session_info_update" && n.update.title) {
      const entry = this.sessionList.find((x) => x.sessionId === n.sessionId);
      if (entry) entry.title = n.update.title;
    }
  }

  private async onRequest(method: string, params: unknown): Promise<unknown> {
    if (method === "session/request_permission") {
      const req = params as RequestPermissionRequest;
      const s = this.session(req.sessionId);
      const tc = req.toolCall;
      const tool = upsertTool(s.state, {
        id: tc.toolCallId,
        title: tc.title ?? undefined,
        kind: tc.kind,
        status: tc.status,
        content: tc.content ?? undefined,
        locations: tc.locations ?? undefined,
        rawInput: tc.rawInput,
      });
      tool.permission = { options: req.options };
      const optionId = await new Promise<string | null>((resolve) =>
        this.permissionWaiters.set(`${req.sessionId}/${tc.toolCallId}`, resolve),
      );
      tool.permission.answer = optionId ?? "cancelled";
      const res: RequestPermissionResponse = optionId
        ? { outcome: { outcome: "selected", optionId } }
        : { outcome: { outcome: "cancelled" } };
      return res;
    }
    // We tell the agent we have no file system or terminal of our own, so it
    // shouldn't ask for those.
    throw new RpcError(-32601, `method not supported: ${method}`);
  }

  answerPermission(sessionId: string, toolCallId: string, optionId: string | null) {
    const key = `${sessionId}/${toolCallId}`;
    this.permissionWaiters.get(key)?.(optionId);
    this.permissionWaiters.delete(key);
  }

  async listSessions(): Promise<SessionInfo[]> {
    if (!this.peer || !this.info?.agentCapabilities?.sessionCapabilities?.list) return [];
    const res = await this.peer.request<ListSessionsResponse>("session/list", { cwd: this.cwd });
    this.sessionList = res.sessions;
    return res.sessions;
  }

  async newSession(): Promise<SessionView> {
    const res = await this.peer!.request<NewSessionResponse>("session/new", { cwd: this.cwd, mcpServers: [] }).catch((e) => {
      notePlanError(errorMessage(e));
      throw e;
    });
    const s = this.session(res.sessionId);
    s.loaded = true;
    s.state.configOptions = res.configOptions ?? [];
    s.state.modes = res.modes?.availableModes ?? [];
    s.state.currentModeId = res.modes?.currentModeId ?? null;
    this.sessionList.unshift({ sessionId: res.sessionId, cwd: this.cwd, title: null, updatedAt: new Date().toISOString() });
    return s;
  }

  async loadSession(id: string): Promise<SessionView> {
    const s = this.session(id);
    if (s.loaded) return s;
    s.state = emptyTranscript();
    s.busy = true;
    try {
      const res = await this.peer!.request<LoadSessionResponse>("session/load", {
        sessionId: id,
        cwd: this.cwd,
        mcpServers: [],
      });
      s.state.configOptions = res?.configOptions ?? s.state.configOptions;
      s.state.modes = res?.modes?.availableModes ?? s.state.modes;
      s.state.currentModeId = res?.modes?.currentModeId ?? s.state.currentModeId;
      s.loaded = true;
    } catch (e) {
      addError(s.state, errorMessage(e));
    } finally {
      s.busy = false;
    }
    return s;
  }

  async prompt(s: SessionView, text: string): Promise<void> {
    if (!s.loaded) await this.loadSession(s.id);
    addUserMessage(s.state, text);
    s.busy = true;
    try {
      const res = await this.peer!.request<PromptResponse>("session/prompt", {
        sessionId: s.id,
        prompt: [{ type: "text", text }],
      });
      if (res.stopReason !== "end_turn") addError(s.state, `stopReason_${res.stopReason}`);
      const entry = this.sessionList.find((x) => x.sessionId === s.id);
      if (entry) {
        entry.updatedAt = new Date().toISOString();
        entry.title ??= text.slice(0, 80);
      }
    } catch (e) {
      addError(s.state, errorMessage(e));
      notePlanError(errorMessage(e));
    } finally {
      s.busy = false;
      refreshUsageSoon();
    }
  }

  async cancel(s: SessionView): Promise<void> {
    for (const [key, w] of this.permissionWaiters) {
      if (key.startsWith(s.id + "/")) {
        w(null);
        this.permissionWaiters.delete(key);
      }
    }
    await this.peer?.notify("session/cancel", { sessionId: s.id });
  }

  async setOption(s: SessionView, configId: string, value: string): Promise<void> {
    try {
      const res = await this.peer!.request<{ configOptions?: TranscriptState["configOptions"] }>(
        "session/set_config_option",
        { sessionId: s.id, configId, value },
      );
      if (res?.configOptions) s.state.configOptions = res.configOptions;
      if (configId === "mode") s.state.currentModeId = value;
    } catch (e) {
      if (configId === "mode") {
        // Older agents only know session/set_mode.
        await this.peer!.request("session/set_mode", { sessionId: s.id, modeId: value });
        s.state.currentModeId = value;
      } else addError(s.state, errorMessage(e));
    }
  }
}

export function errorMessage(e: unknown): string {
  if (e instanceof RpcError) return e.data ? `${e.message}: ${JSON.stringify(e.data)}` : e.message;
  if (typeof e === "string") return e;
  return String((e as Error)?.message ?? e);
}

/** All connections by project folder, reactive so the UI follows their status. */
export const agents = reactive(new Map<string, AgentConnection>()) as Map<string, AgentConnection>;

export async function agentFor(cwd: string, extraArgs: string[] = []): Promise<AgentConnection> {
  let a = agents.get(cwd);
  if (!a) {
    agents.set(cwd, new AgentConnection(cwd, extraArgs));
    a = agents.get(cwd)!; // the reactive proxy
  }
  if (a.status === "idle" || a.status === "stopped" || a.status === "error") await a.start();
  return a;
}

/** Stops every agent; the next use starts it again with the current settings. */
export function restartAll() {
  for (const a of agents.values()) {
    a.stop();
    a.status = "stopped";
  }
}
