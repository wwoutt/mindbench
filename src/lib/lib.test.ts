// Mindbench tests. Copyright (C) 2026 wwoutt. GPL-3.0-or-later.
import { describe, expect, it } from "vitest";
import { RpcError, RpcPeer } from "./rpc";
import { applyUpdate, emptyTranscript, findTool } from "./transcript";

function fakePeer(onRequest = async (_m: string, _p: unknown): Promise<unknown> => ({})) {
  const sent: any[] = [];
  const notes: [string, unknown][] = [];
  const peer = new RpcPeer(
    { send: async (l) => void sent.push(JSON.parse(l)) },
    { onRequest, onNotification: (m, p) => void notes.push([m, p]) },
  );
  return { peer, sent, notes };
}

describe("RpcPeer", () => {
  it("matches responses to requests", async () => {
    const { peer, sent } = fakePeer();
    const p = peer.request("initialize", { protocolVersion: 1 });
    await Promise.resolve();
    expect(sent[0]).toMatchObject({ id: 1, method: "initialize" });
    peer.receive(JSON.stringify({ jsonrpc: "2.0", id: 1, result: { ok: true } }));
    await expect(p).resolves.toEqual({ ok: true });
  });

  it("rejects on an error response and on close", async () => {
    const { peer } = fakePeer();
    const a = peer.request("x");
    const b = peer.request("y");
    peer.receive(JSON.stringify({ jsonrpc: "2.0", id: 1, error: { code: -32601, message: "nope" } }));
    await expect(a).rejects.toBeInstanceOf(RpcError);
    peer.close();
    await expect(b).rejects.toThrow("connection closed");
  });

  it("answers agent requests, including id 0", async () => {
    const { peer, sent } = fakePeer(async (m) => ({ got: m }));
    peer.receive(JSON.stringify({ jsonrpc: "2.0", id: 0, method: "session/request_permission", params: {} }));
    await new Promise((r) => setTimeout(r, 0));
    expect(sent[0]).toEqual({ jsonrpc: "2.0", id: 0, result: { got: "session/request_permission" } });
  });

  it("passes notifications on and ignores junk lines", () => {
    const { peer, notes } = fakePeer();
    peer.receive("not json");
    peer.receive("");
    peer.receive(JSON.stringify({ jsonrpc: "2.0", method: "session/update", params: { a: 1 } }));
    expect(notes).toEqual([["session/update", { a: 1 }]]);
  });
});

describe("transcript", () => {
  it("keeps two messages of the user's in a row apart", () => {
    const s = emptyTranscript();
    applyUpdate(s, { sessionUpdate: "user_message_chunk", content: { type: "text", text: "dit is een test" } });
    applyUpdate(s, { sessionUpdate: "user_message_chunk", content: { type: "text", text: "Ga verder." } });
    expect(s.items.map((i) => (i.type === "user" ? i.text : i.type))).toEqual(["dit is een test", "Ga verder."]);
  });

  it("joins message chunks of the same kind", () => {
    const s = emptyTranscript();
    applyUpdate(s, { sessionUpdate: "agent_message_chunk", content: { type: "text", text: "Hal" } });
    applyUpdate(s, { sessionUpdate: "agent_message_chunk", content: { type: "text", text: "lo" } });
    applyUpdate(s, { sessionUpdate: "agent_thought_chunk", content: { type: "text", text: "hmm" } });
    expect(s.items.map((i) => [i.type, (i as any).text])).toEqual([
      ["agent", "Hallo"],
      ["thought", "hmm"],
    ]);
  });

  it("merges tool call updates into one card", () => {
    const s = emptyTranscript();
    applyUpdate(s, { sessionUpdate: "tool_call", toolCallId: "t1", title: "fs_edit", kind: "edit", status: "pending" });
    applyUpdate(s, {
      sessionUpdate: "tool_call_update",
      toolCallId: "t1",
      title: "a.txt",
      status: "completed",
      content: [{ type: "diff", path: "/w/a.txt", oldText: "hello\n", newText: "hallo\n" }],
    });
    expect(s.items).toHaveLength(1);
    const t = findTool(s, "t1")!;
    expect(t.title).toBe("a.txt");
    expect(t.kind).toBe("edit");
    expect(t.status).toBe("completed");
    expect(t.content[0].type).toBe("diff");
  });

  it("tracks plan, commands, mode and usage", () => {
    const s = emptyTranscript();
    s.configOptions = [
      { id: "mode", name: "Mode", category: "mode", type: "select", currentValue: "ask", options: [] },
    ] as any;
    applyUpdate(s, { sessionUpdate: "plan", entries: [{ content: "a", priority: "high", status: "pending" }] });
    applyUpdate(s, { sessionUpdate: "available_commands_update", availableCommands: [{ name: "compact", description: "c" }] });
    applyUpdate(s, { sessionUpdate: "current_mode_update", currentModeId: "plan" });
    applyUpdate(s, { sessionUpdate: "usage_update", used: 10, size: 100 });
    expect(s.plan).toHaveLength(1);
    expect(s.commands[0].name).toBe("compact");
    expect(s.currentModeId).toBe("plan");
    expect((s.configOptions[0] as any).currentValue).toBe("plan");
    expect(s.usage).toEqual({ used: 10, size: 100, cost: null });
  });
});
