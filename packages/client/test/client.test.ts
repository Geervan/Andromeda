import assert from "node:assert/strict";
import net from "node:net";
import test from "node:test";

import {
  AndromedaClient,
  AndromedaRpcError,
  defaultEndpoint,
  type DaemonEvent,
  type RpcRequest,
} from "../src/index.js";

function testEndpoint(suffix: string): string {
  if (process.platform === "win32") {
    return `\\\\.\\pipe\\andromeda-client-test-${process.pid}-${suffix}`;
  }
  return `/tmp/andromeda-client-test-${process.pid}-${suffix}.sock`;
}

test("defaultEndpoint respects ANDROMEDA_IPC_ENDPOINT override", () => {
  const prev = process.env.ANDROMEDA_IPC_ENDPOINT;
  try {
    process.env.ANDROMEDA_IPC_ENDPOINT = "\\\\.\\pipe\\custom-andromeda";
    assert.equal(defaultEndpoint(), "\\\\.\\pipe\\custom-andromeda");
    delete process.env.ANDROMEDA_IPC_ENDPOINT;
    const ep = defaultEndpoint();
    assert.ok(ep.includes("andromeda"));
  } finally {
    if (prev === undefined) {
      delete process.env.ANDROMEDA_IPC_ENDPOINT;
    } else {
      process.env.ANDROMEDA_IPC_ENDPOINT = prev;
    }
  }
});

test("AndromedaClient handles pipelined calls, caller tag, RPC errors, and event subscriptions", async () => {
  const endpoint = testEndpoint("ipc");
  const seenCallers: string[] = [];

  const server = net.createServer((socket) => {
    socket.setEncoding("utf8");
    let buf = "";
    socket.on("data", (chunk: string) => {
      buf += chunk;
      let idx = buf.indexOf("\n");
      while (idx !== -1) {
        const line = buf.slice(0, idx).trim();
        buf = buf.slice(idx + 1);
        if (line) {
          const req = JSON.parse(line) as RpcRequest<Record<string, unknown>>;
          if (req.caller) seenCallers.push(req.caller);

          if (req.method === "ping") {
            socket.write(
              `${JSON.stringify({
                jsonrpc: "2.0",
                id: req.id,
                result: {
                  service: "andromed",
                  version: "0.1.0",
                  protocol_version: "1.0",
                  pid: 1234,
                  endpoint,
                },
              })}\n`,
            );
          } else if (req.method === "list_devices") {
            socket.write(
              `${JSON.stringify({
                jsonrpc: "2.0",
                id: req.id,
                result: [{ name: "andromeda_lean_a15", state: "frozen" }],
              })}\n`,
            );
          } else if (req.method === "execute_adb_command") {
            socket.write(
              `${JSON.stringify({
                jsonrpc: "2.0",
                id: req.id,
                error: { code: -32001, message: "Tier 'admin' is disabled for caller 'mcp'" },
              })}\n`,
            );
          } else if (req.method === "subscribe_events") {
            socket.write(
              `${JSON.stringify({ jsonrpc: "2.0", id: req.id, result: { subscribed: true } })}\n`,
            );
            setTimeout(() => {
              socket.write(
                `${JSON.stringify({
                  jsonrpc: "2.0",
                  method: "event",
                  params: {
                    timestamp_ms: Date.now(),
                    kind: "device_state_changed",
                    device: "andromeda_lean_a15",
                    payload: { state: "running" },
                  },
                })}\n`,
              );
            }, 25);
          }
        }
        idx = buf.indexOf("\n");
      }
    });
  });

  await new Promise<void>((resolve) => server.listen(endpoint, resolve));

  try {
    const client = await AndromedaClient.connect({ endpoint, caller: "mcp" });
    const [pingRes, devices] = await Promise.all([client.ping(), client.listDevices()]);
    assert.equal(pingRes.service, "andromed");
    assert.equal(devices.length, 1);
    assert.equal(devices[0].name, "andromeda_lean_a15");
    assert.deepEqual(seenCallers, ["mcp", "mcp"]);

    await assert.rejects(
      () => client.executeAdbCommand("andromeda_lean_a15", ["shell", "ls"]),
      (err: unknown) => err instanceof AndromedaRpcError && err.code === -32001,
    );

    const events: DaemonEvent[] = [];
    const sub = await AndromedaClient.subscribeEvents(
      (ev) => {
        events.push(ev);
      },
      { endpoint, caller: "mcp" },
    );

    await new Promise((r) => setTimeout(r, 80));
    assert.equal(events.length, 1);
    assert.equal(events[0].kind, "device_state_changed");
    assert.equal(events[0].device, "andromeda_lean_a15");

    sub.close();
    client.close();
  } finally {
    await new Promise<void>((resolve) => server.close(() => resolve()));
  }
});

