// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// One `lumo acp` process per project folder. It can hold several sessions; each
// session's transcript lives in a reactive SessionView the chat screen renders.

import { call, on } from "./bridge";
import { guardAllow, guardCheck } from "./guard";
import { DIRECT_PROVIDERS, DirectPeer, engine } from "./direct";
import { CHAT_ARGS } from "./chat";
import { reactive } from "vue";
import type {
  ContentBlock,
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
  addNotice,
  addUserMessage,
  applyUpdate,
  emptyTranscript,
  stampAnswer,
  upsertTool,
  type ToolState,
  type TranscriptState,
  type UserAttachment,
} from "./transcript";
import { agentLaunch, aiChain, settings } from "./settings";
import { aiLabel, lumoTrips, retryNotice, switchOnRetry, switchReason, type AiEntry } from "./fallback";
import { daysLeft, isGone, noteGone } from "./modelWatch";
import { notePlanError, refreshUsageSoon, usage } from "./usage";
import { firstWithRoom, nextAi, noteLimitError } from "./limits";
import { costOf } from "./freeAis";
import { fits, routing, taskKinds, type TaskKind } from "./tasks";
import { guessTask } from "./localAi";
import { autoSkill, type SkillInfo } from "./builtins";
import { LONG_TASK_MS, notify } from "./notify";
import { t } from "./i18n";

/** How long an AI this process left after an error isn't picked again (see `parked`). */
const PARK_MS = 3_600_000;

export interface SessionView {
  id: string;
  cwd: string;
  state: TranscriptState;
  busy: boolean;
  loaded: boolean;
  /** The kind of work of the last turn (tasks.ts). */
  taskKind?: TaskKind | null;
  /** "Plan first" is on: messages go to a strong AI in plan mode (read-only). */
  planFirst?: boolean;
  /** A plan turn is running (also when it moves on to the next AI). */
  planning?: boolean;
  /** A plan is ready to be carried out: the mode to go back to for that. */
  planReady?: string;
  /** Being renamed: Lumo Code's "Renamed the session to …" isn't shown. */
  renaming?: boolean;
  /** Deleted on some device (sync): it's closed. */
  gone?: boolean;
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

/** Set by the conversation sync (sync.ts): `before` runs before each turn and
 *  may refuse it (another device works on the conversation); `after` when it ends. */
export const turnHooks = {
  before: async (_s: SessionView): Promise<string | null> => null,
  after: (_s: SessionView): void => {},
};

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
  peer: RpcPeer | DirectPeer | null = null;
  /** With Lumo Code: the own engine for its own conversations (from a device
   *  without Lumo Code, say), which Lumo Code can't load. */
  private own: DirectPeer | null = null;
  private ownIds = new Set<string>();
  generation = -1;
  info: InitializeResponse | null = null;
  status: Status = "idle";
  errorText = "";
  stderr: string[] = [];
  sessions = new Map<string, SessionView>();
  sessionList: SessionInfo[] = [];
  /** Which AI of the chain (main, then backups) this process runs. */
  aiIndex = 0;
  /** Sessions whose attempt was stopped to move on to the next AI, with why. */
  private switchWanted = new Map<string, string>();
  /** AIs this process moved away from after an error, and until when (ms) they
   *  aren't picked again: a broken key or an error limits.ts didn't recognise would
   *  otherwise send the next turn straight back. */
  private parked = new Map<string, number>();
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
    if (engine.direct) {
      // No Lumo Code here: chat with the AI directly (direct.ts), with the first AI
      // of the chain from here on that Mindbench can reach itself.
      const chain = aiChain(settings);
      const ok = (i: number) => DIRECT_PROVIDERS.includes(chain[i]?.provider ?? "");
      let i = Math.min(this.aiIndex, chain.length - 1);
      while (i < chain.length && !ok(i)) i++;
      if (i >= chain.length) i = chain.findIndex((_, j) => ok(j));
      if (i < 0) {
        this.status = "error";
        this.errorText = t("directNoAi");
        throw new RpcError(-32000, this.errorText);
      }
      this.aiIndex = i;
      // Chats only talk; a project gets the own engine's tools (engine.ts).
      const chatOnly = CHAT_ARGS.every((a) => this.extraArgs.includes(a));
      this.peer = new DirectPeer(
        this.ai,
        { onNotification: (m, p) => this.onNotification(m, p), onRequest: (m, p) => this.onRequest(m, p) },
        !chatOnly,
      );
      try {
        this.info = await this.peer.request<InitializeResponse>("initialize");
        this.status = "ready";
      } catch (e) {
        this.status = "error";
        this.errorText = errorMessage(e);
        throw e;
      }
      return;
    }
    this.peer = new RpcPeer(
      // mcpHttp: your MCP servers go along when a session starts (mcp.rs), web ones
      // when Lumo Code takes them.
      { send: (line) => call("agent_send", { id: this.key, line, mcpHttp: this.info?.agentCapabilities?.mcpCapabilities?.http ?? false }) },
      {
        onNotification: (m, p) => this.onNotification(m, p),
        onRequest: (m, p) => this.onRequest(m, p),
      },
    );
    connections.set(this.key, this);
    const launch = agentLaunch(settings, this.ai);
    const args = opts.args ?? [...launch.args, ...this.extraArgs];
    const env = { ...launch.env, ...opts.env };
    // The old process's exit can arrive while the new one starts: ignore it.
    this.generation = -1;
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

  /** The own engine next to Lumo Code, with the first AI of the chain from here
   *  on that Mindbench can reach itself. */
  private ownPeer(): DirectPeer {
    const chain = aiChain(settings);
    const from = Math.min(this.aiIndex, chain.length - 1);
    const ai = [...chain.slice(from), ...chain.slice(0, from)].find((e) => DIRECT_PROVIDERS.includes(e.provider));
    if (!ai) throw new RpcError(-32000, t("directNoAi"));
    if (this.own) this.own.ai = ai;
    else {
      const chatOnly = CHAT_ARGS.every((a) => this.extraArgs.includes(a));
      this.own = new DirectPeer(ai, { onNotification: (m, p) => this.onNotification(m, p), onRequest: (m, p) => this.onRequest(m, p) }, !chatOnly);
    }
    return this.own;
  }

  /** Who runs a conversation: Lumo Code, or the own engine for its own. */
  private peerOf(id: string): RpcPeer | DirectPeer {
    return this.ownIds.has(id) ? this.ownPeer() : this.peer!;
  }

  private cancelPeer(id: string): RpcPeer | DirectPeer | null {
    return this.ownIds.has(id) ? this.own : this.peer;
  }

  stop() {
    if (engine.direct) return;
    void call("agent_stop", { id: this.key });
  }

  /** The AI this process runs. */
  get ai() {
    const chain = aiChain(settings);
    return chain[Math.min(this.aiIndex, chain.length - 1)];
  }

  /** Remembers a limit error of the AI this process runs (see limits.ts). */
  noteLimit(text: string) {
    noteLimitError(this.ai.provider || usage.provider, this.ai.model.trim() || usage.model, text);
    // A model that is gone is skipped from now on (modelWatch.ts).
    noteGone(this.ai, text);
  }

  get hasNextAi(): boolean {
    return aiChain(settings).some((e, i) => i > this.aiIndex && !this.unfit(e));
  }

  /** An AI this process doesn't move on to by itself: Lumo Code can't work with it
   *  (see `lumoTrips`; the own engine can). */
  unfit(e: AiEntry): boolean {
    return (!engine.direct && lumoTrips(e)) || (settings.paidUse === "no" && this.paid(e)) || isGone(e);
  }

  /** Whether this AI costs money per use (Lumo Code's own setting counts as the
   *  provider set there). */
  paid(e: AiEntry): boolean {
    return costOf(e.provider || usage.lumoDefault, e.model) === "paid";
  }

  /** "free", "paid" or "own server" for this AI; "" when not known. */
  costWord(e: AiEntry): string {
    const c = costOf(e.provider || usage.lumoDefault, e.model);
    return c === "free" ? t("costFree") : c === "paid" ? t("costPaid") : c === "own" ? t("costOwn") : "";
  }

  /** Paid AIs said yes to, per conversation: "<session>/<provider>/<model>". */
  private paidOk = new Set<string>();
  /** AIs whose end date was mentioned, per day (modelWatch.ts). */
  private endWarned = new Set<string>();

  /** Why this turn isn't sent to the AI in use, or null: it is paid and the
   *  settings say never, or ask and the answer is no. */
  private paidRefused(s: SessionView): string | null {
    const ai = this.ai;
    if (settings.paidUse === "yes" || !this.paid(ai)) return null;
    const name = aiLabel(ai, t("lumoSetting"));
    if (settings.paidUse === "no") return t("paidNever", { ai: name });
    const key = `${s.id}/${ai.provider}/${ai.model.trim()}`;
    if (this.paidOk.has(key)) return null;
    if (!confirm(t("paidAsk", { ai: name }))) return t("paidDeclined", { ai: name });
    this.paidOk.add(key);
    return null;
  }

  /** The AI to move on to after this one. */
  private nextAi(): number {
    const chain = aiChain(settings);
    return nextAi(chain, this.aiIndex + 1, (i) => this.unfit(chain[i]));
  }

  /** Restarts Lumo Code with AI number `index` of the chain. Sessions are loaded
   *  again when next used. */
  async useAi(index: number): Promise<void> {
    this.aiIndex = Math.max(0, Math.min(index, aiChain(settings).length - 1));
    this.stop();
    await this.start();
  }

  /** Before a turn: the first AI of the chain with room for it (limits.ts). That moves
   *  on before a free limit runs out, and back to an earlier AI once its limit starts
   *  over. Not while another conversation in this process is busy: restarting Lumo
   *  Code would stop it. */
  /** Returns the note for the conversation when it moved (added after it's loaded
   *  again, which clears the transcript). */
  private async pickAiWithRoom(kind: TaskKind | null): Promise<string | null> {
    const chain = aiChain(settings);
    const route = kind !== null && routing(chain);
    if ((!settings.autoSwitch && !route) || [...this.sessions.values()].some((x) => x.busy)) return null;
    const now = new Date();
    const parked = (i: number) => this.isParked(chain[i]) || this.unfit(chain[i]);
    const notForTask = (i: number) => parked(i) || !fits(chain[i], kind);
    // Without routing: the first with room. With it: the first with room meant for
    // this kind of work, else (all of those out) the first with room at all.
    const anyRoom = settings.autoSwitch ? firstWithRoom(chain, 0, now, parked) : Math.min(this.aiIndex, chain.length - 1);
    const forTask = !route ? null : settings.autoSwitch ? firstWithRoom(chain, 0, now, notForTask) : chain.findIndex((_, i) => !notForTask(i));
    const best = forTask !== null && forTask >= 0 ? forTask : anyRoom;
    if (best === null || best === Math.min(this.aiIndex, chain.length - 1)) return null;
    const from = aiLabel(this.ai, t("lumoSetting"));
    const back = best < this.aiIndex;
    const was = this.aiIndex;
    // Moved for the kind of work: the AI in use isn't meant for it, or the one
    // picked is the first meant for it while another had room too.
    const forWork = route && (!fits(this.ai, kind) || (best === forTask && best !== anyRoom));
    try {
      await this.useAi(best);
    } catch {
      // It doesn't even start (its key was removed, say): stay where we were.
      this.park(chain[best]);
      await this.useAi(was);
      return null;
    }
    const to = aiLabel(this.ai, t("lumoSetting"));
    const why = forWork ? (kind === "light" ? "aiForLight" : "aiForHeavy") : back ? "aiBackTo" : "aiNearLimit";
    return t(why, { from, to });
  }


  /** Don't pick this AI again for a while (see `parked`). */
  park(e: AiEntry) {
    this.parked.set(`${e.provider}/${e.model.trim()}`, Date.now() + PARK_MS);
  }

  isParked(e: AiEntry): boolean {
    return (this.parked.get(`${e.provider}/${e.model.trim()}`) ?? 0) > Date.now();
  }

  /** The "Continue with the next AI" button (when switching by itself is off). */
  async moveToNextAi(s: SessionView): Promise<void> {
    s.state.canSwitchAi = false;
    if (this.hasNextAi) await this.continueOnNextAi(s, "");
  }

  /** Moves this session on to the next AI and asks it to carry on. */
  private async continueOnNextAi(s: SessionView, why: string): Promise<void> {
    const from = aiLabel(this.ai, t("lumoSetting"));
    this.park(this.ai);
    // The next one with room left; if none has, simply the next one (not one Lumo Code can't use).
    await this.useAi(this.nextAi());
    const to = aiLabel(this.ai, t("lumoSetting"));
    await this.loadSession(s.id);
    const gone = switchReason(why) === "gone";
    addNotice(s.state, "warning", t(gone ? "aiGoneSwitched" : "aiSwitched", { from, to }), gone ? `${why}\n${t("aiGoneHint")}` : why);
    await this.prompt(s, t("aiContinue"));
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
    if (s.renaming && n.update.sessionUpdate === "agent_message_chunk") return;
    applyUpdate(s.state, n.update);
    if (n.update.sessionUpdate === "agent_message_chunk" && n.update.content.type === "text" && s.busy) {
      const retry = retryNotice(n.update.content.text);
      if (retry) this.noteLimit(retry.reason);
      if (retry && settings.autoSwitch && this.hasNextAi && switchOnRetry(retry) && !this.switchWanted.has(s.id)) {
        // Lumo Code would wait and try again; stop and go on with the next AI instead.
        this.switchWanted.set(s.id, retry.reason);
        void this.cancelPeer(s.id)?.notify("session/cancel", { sessionId: s.id });
      }
    }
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
      // A risky call (guard.ts): only "allow once", and allowing it leaves the
      // one-time approval the hook checks right after.
      const hit = await guardCheck(tc.rawInput, this.cwd);
      if (hit) tool.guard = hit;
      tool.permission = { options: hit ? req.options.filter((o) => o.kind !== "allow_always") : req.options };
      void notify(t("notifyPermission"), tc.title ?? "");
      const optionId = await new Promise<string | null>((resolve) =>
        this.permissionWaiters.set(`${req.sessionId}/${tc.toolCallId}`, resolve),
      );
      tool.permission.answer = optionId ?? "cancelled";
      if (hit && req.options.find((o) => o.optionId === optionId)?.kind.startsWith("allow")) {
        await guardAllow(tc.rawInput).catch((e) => addError(s.state, errorMessage(e)));
      }
      const res: RequestPermissionResponse = optionId
        ? { outcome: { outcome: "selected", optionId } }
        : { outcome: { outcome: "cancelled" } };
      return res;
    }
    // We tell the agent we have no file system or terminal of our own, so it
    // shouldn't ask for those.
    throw new RpcError(-32601, `method not supported: ${method}`);
  }

  /** You allow a call the guard held back (guard.ts): once, exactly that call, and
   *  the AI is asked to make it again. */
  async allowHeldBack(s: SessionView, tool: ToolState): Promise<void> {
    if (s.busy || tool.guardAllowed) return;
    await guardAllow(tool.rawInput);
    tool.guardAllowed = true;
    await this.prompt(s, t("guardGoAhead", { what: tool.title }));
  }

  answerPermission(sessionId: string, toolCallId: string, optionId: string | null) {
    const key = `${sessionId}/${toolCallId}`;
    this.permissionWaiters.get(key)?.(optionId);
    this.permissionWaiters.delete(key);
  }

  async listSessions(): Promise<SessionInfo[]> {
    if (!this.peer || !this.info?.agentCapabilities?.sessionCapabilities?.list) return [];
    const res = await this.peer.request<ListSessionsResponse>("session/list", { cwd: this.cwd });
    let sessions = res.sessions;
    if (!engine.direct) {
      // The own engine's conversations in this project, which Lumo Code can't continue.
      const own = (await call<{ sessionId: string; title: string | null; updatedAt: number; own: boolean }[]>("engine_sessions", { cwd: this.cwd }).catch(() => [])).filter((f) => f.own);
      for (const f of own) this.ownIds.add(f.sessionId);
      sessions = [
        ...sessions.filter((x) => !this.ownIds.has(x.sessionId)),
        ...own.map((f) => ({ sessionId: f.sessionId, cwd: this.cwd, title: f.title, updatedAt: new Date(f.updatedAt).toISOString() })),
      ].sort((a, b) => String(b.updatedAt ?? "").localeCompare(String(a.updatedAt ?? "")));
    }
    this.sessionList = sessions;
    return sessions;
  }

  /** Gives a conversation a name ("" goes back to its first question). Lumo Code's
   *  own `/rename` writes it into the session (no AI is asked), so it goes to the
   *  other devices with the conversation; the own engine's conversations get the
   *  same `name` line. Lumo Code's conversations need Lumo Code for it: without it
   *  their hash chain can't be kept. */
  async renameSession(id: string, name: string): Promise<void> {
    const clean = name.replace(/\s+/g, " ").trim().slice(0, 120);
    if (this.sessions.get(id)?.busy) throw new Error(t("sessionBusyNow"));
    const own = this.ownIds.has(id) || (engine.direct && (await this.isOwn(id)));
    if (own) {
      await call("engine_session_append", { cwd: this.cwd, id, lines: [{ kind: "name", body: { name: clean } }] });
      const s = this.sessions.get(id);
      if (s) s.loaded = false; // the own engine reads the file again
    } else if (engine.direct) {
      throw new Error(t("renameNeedsLumo"));
    } else {
      const s = this.session(id);
      if (!s.loaded) await this.loadSession(id);
      s.renaming = true;
      try {
        await this.peer!.request("session/prompt", { sessionId: id, prompt: [{ type: "text", text: `/rename ${clean || "-"}` }] });
      } finally {
        s.renaming = false;
      }
    }
    await this.listSessions().catch(() => {});
  }

  private async isOwn(id: string): Promise<boolean> {
    const files = await call<{ sessionId: string; own: boolean }[]>("engine_sessions", { cwd: this.cwd }).catch(() => []);
    return files.some((f) => f.sessionId === id && f.own);
  }

  /** Takes a conversation off this device: Lumo Code lets go of it, its file goes.
   *  (With sync on, `deleteEverywhere` in sync.ts first marks it deleted for the
   *  other devices.) */
  async deleteSession(id: string): Promise<void> {
    const s = this.sessions.get(id);
    if (s?.busy) throw new Error(t("sessionBusyNow"));
    if (s?.loaded && !this.ownIds.has(id) && !engine.direct) await this.peer?.request("session/close", { sessionId: id }).catch(() => {});
    await call("session_delete", { cwd: this.cwd, id });
    this.forget(id);
  }

  /** Drops a conversation from the lists here (deleted here or on another device). */
  forget(id: string): void {
    const s = this.sessions.get(id);
    if (s) s.gone = true;
    this.sessions.delete(id);
    this.ownIds.delete(id);
    this.sessionList = this.sessionList.filter((x) => x.sessionId !== id);
  }

  async newSession(): Promise<SessionView> {
    let res: NewSessionResponse;
    const skipped: string[] = [];
    for (;;) {
      try {
        res = await this.peer!.request<NewSessionResponse>("session/new", { cwd: this.cwd, mcpServers: [] });
        break;
      } catch (e) {
        const msg = errorMessage(e);
        notePlanError(msg);
        this.noteLimit(msg);
        // e.g. a Lumo plan without the API fails here, before any message.
        if (!(settings.autoSwitch && this.hasNextAi && switchReason(msg))) throw e;
        skipped.push(`${aiLabel(this.ai, t("lumoSetting"))}: ${msg}`);
        await this.useAi(this.aiIndex + 1);
      }
    }
    const s = this.session(res.sessionId);
    s.loaded = true;
    s.state.configOptions = res.configOptions ?? [];
    s.state.modes = res.modes?.availableModes ?? [];
    s.state.currentModeId = res.modes?.currentModeId ?? null;
    this.sessionList.unshift({ sessionId: res.sessionId, cwd: this.cwd, title: null, updatedAt: new Date().toISOString() });
    if (skipped.length) addNotice(s.state, "warning", t("aiStartedWith", { ai: aiLabel(this.ai, t("lumoSetting")) }), skipped.join("\n"));
    return s;
  }

  async loadSession(id: string): Promise<SessionView> {
    const s = this.session(id);
    if (s.loaded) return s;
    s.state = emptyTranscript();
    s.busy = true;
    try {
      let res: LoadSessionResponse;
      for (;;) {
        try {
          res = await this.peerOf(id).request<LoadSessionResponse>("session/load", { sessionId: id, cwd: this.cwd, mcpServers: [] });
          break;
        } catch (e) {
          // e.g. no key for this AI: open the conversation with the next one.
          const msg = errorMessage(e);
          if (!(settings.autoSwitch && this.hasNextAi && switchReason(msg))) throw e;
          const from = aiLabel(this.ai, t("lumoSetting"));
          this.park(this.ai);
          await this.useAi(this.nextAi());
          addNotice(s.state, "warning", t("aiSwitched", { from, to: aiLabel(this.ai, t("lumoSetting")) }), msg);
        }
      }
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

  /** Sends a message; `extra` are attachments and file links (see attachments.ts),
   *  `shown` how the attachments appear in the transcript. */
  async prompt(
    s: SessionView,
    text: string,
    extra: ContentBlock[] = [],
    shown: UserAttachment[] = [],
    opts: { kind?: TaskKind } = {},
  ): Promise<void> {
    const refused = await turnHooks.before(s);
    if (refused) return void addNotice(s.state, "warning", refused);
    try {
      await this.promptNow(s, text, extra, shown, opts);
    } finally {
      turnHooks.after(s);
    }
  }

  /** Plan first, carry out after (step 9): the strong AI (marked for heavy work)
   *  makes a plan in plan mode, which can't change files. The conversation then
   *  offers to carry it out (`runPlan`); typing again asks for a better plan. */
  async planFirst(s: SessionView, text: string, extra: ContentBlock[] = [], shown: UserAttachment[] = []): Promise<void> {
    const now = s.state.currentModeId;
    const back = s.planReady ?? (now && now !== "plan" ? now : "ask");
    s.planReady = undefined;
    s.planning = true;
    try {
      await this.prompt(s, text, [{ type: "text", text: `\n\n${t("planInstruction")}` }, ...extra], shown, { kind: "heavy" });
    } finally {
      s.planning = false;
    }
    // Only when this turn ran and ended in an answer (not refused, not an error).
    const items = s.state.items;
    const asked = [...items].reverse().find((i) => i.type === "user");
    if (items[items.length - 1]?.type === "agent" && asked?.type === "user" && asked.text === text) s.planReady = back;
  }

  /** Carries out the plan of `planFirst` with the AI for light work, in the mode
   *  the conversation had before. */
  async runPlan(s: SessionView): Promise<void> {
    if (s.planReady === undefined) return;
    await this.prompt(s, t("planRun"), [], [], { kind: "light" });
  }

  private async promptNow(
    s: SessionView,
    text: string,
    extra: ContentBlock[],
    shown: UserAttachment[],
    opts: { kind?: TaskKind },
  ): Promise<void> {
    // Light or heavy work (tasks.ts): given (plan first), set by hand for this
    // conversation, else guessed; "carry on" after a switch keeps the kind of the
    // turn it carries on.
    const kind =
      opts.kind ?? taskKinds[s.id] ?? (text === t("aiContinue") ? (s.taskKind ?? null) : await guessTask(text, extra.length));
    s.taskKind = kind;
    // A plan turn runs in plan mode; the first turn after a plan goes back to the
    // mode from before it.
    const mode = s.planning ? "plan" : s.planReady;
    if (!s.planning) s.planReady = undefined;
    const moved = await this.pickAiWithRoom(kind);
    // After a turn on another device the file has grown (or Lumo Code was restarted
    // with another AI): Lumo Code must read it again first, or it appends to its old
    // copy and breaks the session's chain.
    if (!s.loaded) await this.loadSession(s.id);
    if (mode && s.state.currentModeId !== mode) await this.setOption(s, "mode", mode);
    if (moved) addNotice(s.state, "info", moved);
    // A skill the question clearly asks for goes along (builtins.ts pickSkill); the
    // own engine does this itself, Lumo Code reads "/name" itself.
    const skill = this.ownIds.has(s.id) ? null : await autoSkill(this.cwd, text, await call<SkillInfo[]>("list_skills", { cwd: this.cwd }).catch(() => []));
    if (skill) extra = [...extra, { type: "text", text: `\n\n${skill.text}` }];
    const refused = this.paidRefused(s);
    addUserMessage(s.state, text, shown);
    if (skill) addNotice(s.state, "info", t("skillUsed", { name: skill.name }));
    if (refused) {
      addNotice(s.state, "warning", refused, t("paidNotSent"));
      return;
    }
    s.busy = true;
    const started = Date.now();
    s.state.canSwitchAi = false;
    let moveOn: string | null = null;
    try {
      const res = await this.peerOf(s.id).request<PromptResponse>("session/prompt", {
        sessionId: s.id,
        prompt: [{ type: "text", text }, ...extra],
      });
      moveOn = this.switchWanted.get(s.id) ?? null;
      this.switchWanted.delete(s.id);
      if (res.stopReason !== "end_turn" && !moveOn) addError(s.state, `stopReason_${res.stopReason}`);
      const entry = this.sessionList.find((x) => x.sessionId === s.id);
      if (entry) {
        entry.updatedAt = new Date().toISOString();
        entry.title ??= text.slice(0, 80);
      }
    } catch (e) {
      const msg = errorMessage(e);
      notePlanError(msg);
      this.noteLimit(msg);
      if (settings.autoSwitch && this.hasNextAi && switchReason(msg)) moveOn = msg;
      else {
        addError(s.state, msg);
        if (this.hasNextAi && switchReason(msg)) s.state.canSwitchAi = true;
      }
    } finally {
      s.busy = false;
      // Who answered: the own engine's AI for its conversations, else the one in use.
      const by = (this.ownIds.has(s.id) ? this.own?.ai : null) ?? this.ai;
      stampAnswer(s.state, t("answeredBy", { ai: aiLabel(by, t("lumoSetting")), cost: this.costWord(by) || "?" }));
      // Its model stops soon (OpenRouter's end date): say so once a day.
      const left = daysLeft(by);
      const warned = `${by.provider}/${by.model.trim()}/${new Date().toDateString()}`;
      if (left !== null && left <= 14 && !this.endWarned.has(warned)) {
        this.endWarned.add(warned);
        addNotice(s.state, "info", t("aiEnding", { ai: aiLabel(by, t("lumoSetting")), days: left }), t("aiEndingHint"));
      }
      refreshUsageSoon();
      if (Date.now() - started >= LONG_TASK_MS) {
        const title = this.sessionList.find((x) => x.sessionId === s.id)?.title ?? text;
        void notify(t("notifyDone"), title.slice(0, 120));
      }
    }
    if (moveOn) await this.continueOnNextAi(s, moveOn);
  }

  async cancel(s: SessionView): Promise<void> {
    for (const [key, w] of this.permissionWaiters) {
      if (key.startsWith(s.id + "/")) {
        w(null);
        this.permissionWaiters.delete(key);
      }
    }
    await this.cancelPeer(s.id)?.notify("session/cancel", { sessionId: s.id });
  }

  async setOption(s: SessionView, configId: string, value: string): Promise<void> {
    try {
      const res = await this.peerOf(s.id).request<{ configOptions?: TranscriptState["configOptions"] }>(
        "session/set_config_option",
        { sessionId: s.id, configId, value },
      );
      if (res?.configOptions) s.state.configOptions = res.configOptions;
      if (configId === "mode") s.state.currentModeId = value;
    } catch (e) {
      if (configId === "mode") {
        // Older agents only know session/set_mode.
        await this.peerOf(s.id).request("session/set_mode", { sessionId: s.id, modeId: value });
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
  if (a.status === "idle" || a.status === "stopped" || a.status === "error") await startWithRoom(a);
  return a;
}

/** Starts Lumo Code with the first AI of the chain that has room (limits.ts), and
 *  when that AI can't even start (no key set up, say), with the next one. */
async function startWithRoom(a: AgentConnection): Promise<void> {
  const chain = aiChain(settings);
  if (settings.autoSwitch) a.aiIndex = firstWithRoom(chain, 0, new Date(), (i) => a.isParked(chain[i]) || a.unfit(chain[i])) ?? a.aiIndex;
  for (;;) {
    try {
      return await a.start();
    } catch (e) {
      if (!(settings.autoSwitch && a.hasNextAi && switchReason(a.errorText || errorMessage(e)))) throw e;
      a.park(a.ai);
      a.aiIndex = nextAi(chain, a.aiIndex + 1, (i) => a.unfit(chain[i]));
    }
  }
}

/** Stops every agent; the next use starts it again with the current settings. */
export function restartAll() {
  for (const a of agents.values()) {
    a.aiIndex = 0; // settings changed: start with the main AI again
    a.stop();
    a.status = "stopped";
  }
}
