// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// A small JSON-RPC 2.0 peer over newline-delimited JSON, which is how the Agent
// Client Protocol talks over a process's stdin and stdout. It doesn't know about
// Tauri, so it can be tested with a fake transport.

export interface LineTransport {
  send(line: string): Promise<void>;
}

export interface RpcHandlers {
  /** A request from the agent (e.g. session/request_permission). Throw to answer with an error. */
  onRequest(method: string, params: unknown): Promise<unknown>;
  /** A notification from the agent (e.g. session/update). */
  onNotification(method: string, params: unknown): void;
}

export class RpcError extends Error {
  constructor(
    public code: number,
    message: string,
    public data?: unknown,
  ) {
    super(message);
  }
}

type Pending = { resolve: (v: unknown) => void; reject: (e: unknown) => void };

export class RpcPeer {
  private nextId = 1;
  private pending = new Map<number | string, Pending>();
  private closed = false;

  constructor(
    private transport: LineTransport,
    private handlers: RpcHandlers,
  ) {}

  request<T = unknown>(method: string, params?: unknown): Promise<T> {
    if (this.closed) return Promise.reject(new RpcError(-32000, "connection closed"));
    const id = this.nextId++;
    return new Promise<T>((resolve, reject) => {
      this.pending.set(id, { resolve: resolve as (v: unknown) => void, reject });
      this.write({ jsonrpc: "2.0", id, method, params }).catch((e) => {
        this.pending.delete(id);
        reject(e);
      });
    });
  }

  notify(method: string, params?: unknown): Promise<void> {
    return this.write({ jsonrpc: "2.0", method, params });
  }

  /** Feed one line the agent wrote. */
  receive(line: string): void {
    const trimmed = line.trim();
    if (!trimmed) return;
    let msg: any;
    try {
      msg = JSON.parse(trimmed);
    } catch {
      return; // not JSON (a stray log line): ignore
    }
    if (typeof msg !== "object" || msg === null) return;
    const hasId = msg.id !== undefined && msg.id !== null;
    if (typeof msg.method === "string") {
      if (hasId) void this.answer(msg.id, msg.method, msg.params);
      else this.handlers.onNotification(msg.method, msg.params);
      return;
    }
    if (hasId && this.pending.has(msg.id)) {
      const p = this.pending.get(msg.id)!;
      this.pending.delete(msg.id);
      if (msg.error) p.reject(new RpcError(msg.error.code, msg.error.message, msg.error.data));
      else p.resolve(msg.result);
    }
  }

  /** The agent went away: fail everything still waiting. */
  close(reason = "connection closed"): void {
    this.closed = true;
    for (const p of this.pending.values()) p.reject(new RpcError(-32000, reason));
    this.pending.clear();
  }

  private async answer(id: number | string, method: string, params: unknown) {
    try {
      const result = await this.handlers.onRequest(method, params);
      await this.write({ jsonrpc: "2.0", id, result: result ?? null });
    } catch (e) {
      const err =
        e instanceof RpcError
          ? { code: e.code, message: e.message, data: e.data }
          : { code: -32603, message: String((e as Error)?.message ?? e) };
      await this.write({ jsonrpc: "2.0", id, error: err }).catch(() => {});
    }
  }

  private write(msg: unknown): Promise<void> {
    return this.transport.send(JSON.stringify(msg));
  }
}
