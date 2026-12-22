import assert from "node:assert/strict";
import net from "node:net";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import { AndromedaClient, type RpcRequest } from "@andromeda/client";
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StdioClientTransport } from "@modelcontextprotocol/sdk/client/stdio.js";
import { InMemoryTransport } from "@modelcontextprotocol/sdk/inMemory.js";

import { compactUiHierarchyXml, createAndromedaMcpServer, downscalePngBase64 } from "../src/index.js";

function testEndpoint(suffix: string): string {
  if (process.platform === "win32") {
    return `\\\\.\\pipe\\andromeda-mcp-test-${process.pid}-${suffix}`;
  }
  return `/tmp/andromeda-mcp-test-${process.pid}-${suffix}.sock`;
}

function startMockDaemon(endpoint: string) {
  const calls: RpcRequest<Record<string, unknown>>[] = [];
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
          calls.push(req);
          if (req.method === "list_devices") {
            socket.write(
              `${JSON.stringify({
                jsonrpc: "2.0",
                id: req.id,
                result: [{ name: "andromeda_lean_a15", state: "running", serial: "emulator-5554" }],
              })}\n`,
            );
          } else if (req.method === "take_screenshot") {
            socket.write(
              `${JSON.stringify({
                jsonrpc: "2.0",
                id: req.id,
                result: {
                  path: "D:\\andromeda-data\\logs\\shot.png",
                  bytes: 4,
                  base64_png: "iVBORw==",
                },
              })}\n`,
            );
          } else if (req.method === "tap") {
            socket.write(
              `${JSON.stringify({
                jsonrpc: "2.0",
                id: req.id,
                result: { tapped: [req.params.x, req.params.y] },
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
          } else {
            socket.write(
              `${JSON.stringify({
                jsonrpc: "2.0",
                id: req.id,
                result: { ok: true, method: req.method },
              })}\n`,
            );
          }
        }
        idx = buf.indexOf("\n");
      }
    });
  });

  return {
    calls,
    listen: () => new Promise<void>((resolve) => server.listen(endpoint, resolve)),
    close: () => new Promise<void>((resolve) => server.close(() => resolve())),
  };
}

test("MCP server exposes expected tools and bridges calls to AndromedaClient", async () => {
  const endpoint = testEndpoint("mem");
  const daemon = startMockDaemon(endpoint);
  await daemon.listen();

  const ipcClient = await AndromedaClient.connect({ endpoint, caller: "mcp" });
  const mcpServer = createAndromedaMcpServer(async () => ipcClient);
  const mcpClient = new Client({ name: "test-client", version: "0.1.0" });

  const [clientTransport, serverTransport] = InMemoryTransport.createLinkedPair();
  await Promise.all([mcpServer.connect(serverTransport), mcpClient.connect(clientTransport)]);

  try {
    const listed = await mcpClient.listTools();
    const names = listed.tools.map((t) => t.name);
    for (const required of [
      "list_devices",
      "start_device",
      "stop_device",
      "freeze_device",
      "install_apk",
      "launch_app",
      "take_screenshot",
      "get_ui_hierarchy",
      "tap",
      "long_press",
      "swipe",
      "type_text",
      "press_key",
      "get_logs",
      "clear_logs",
      "get_crash_logs",
      "get_current_activity",
      "get_app_info",
      "get_gfx_info",
      "clear_app_data",
      "open_url",
      "set_app_permission",
      "set_orientation",
      "set_dark_mode",
      "set_animation_scale",
      "start_screen_recording",
      "stop_screen_recording",
      "get_resource_usage",
      "execute_adb_command",
    ]) {
      assert.ok(names.includes(required), `missing tool ${required}`);
    }

    const devicesRes = await mcpClient.callTool({ name: "list_devices", arguments: {} });
    assert.ok(!devicesRes.isError);
    assert.match(JSON.stringify(devicesRes.content), /andromeda_lean_a15/);

    const shotRes = await mcpClient.callTool({
      name: "take_screenshot",
      arguments: { name: "andromeda_lean_a15" },
    });
    assert.ok(!shotRes.isError);
    const imgBlock = (shotRes.content as Array<{ type: string; mimeType?: string; data?: string }>).find(
      (c) => c.type === "image",
    );
    assert.equal(imgBlock?.mimeType, "image/png");
    assert.equal(imgBlock?.data, "iVBORw==");

    const tapRes = await mcpClient.callTool({
      name: "tap",
      arguments: { name: "andromeda_lean_a15", x: 540, y: 1322 },
    });
    assert.ok(!tapRes.isError);

    const blockedRes = await mcpClient.callTool({
      name: "execute_adb_command",
      arguments: { name: "andromeda_lean_a15", args: ["shell", "ls"] },
    });
    assert.equal(blockedRes.isError, true);
    assert.match(JSON.stringify(blockedRes.content), /-32001/);

    assert.ok(daemon.calls.every((c) => c.caller === "mcp"));
  } finally {
    await mcpClient.close();
    await mcpServer.close();
    ipcClient.close();
    await daemon.close();
  }
});

test("compactUiHierarchyXml strips wrapper containers and keeps tap centers", () => {
  const rawXml = `<?xml version='1.0' encoding='UTF-8' standalone='yes' ?>
<hierarchy rotation="0">
  <node index="0" text="" resource-id="" class="android.widget.FrameLayout" package="com.example.app" content-desc="" checkable="false" checked="false" clickable="false" enabled="true" focusable="false" focused="false" scrollable="false" long-clickable="false" password="false" selected="false" bounds="[0,0][1080,2424]">
    <node index="0" text="" resource-id="" class="android.widget.LinearLayout" package="com.example.app" content-desc="" checkable="false" checked="false" clickable="false" enabled="true" focusable="false" focused="false" scrollable="false" long-clickable="false" password="false" selected="false" bounds="[0,0][1080,2424]">
      <node index="0" text="Sign In" resource-id="com.example.app:id/login_btn" class="android.widget.Button" package="com.example.app" content-desc="" checkable="false" checked="false" clickable="true" enabled="true" focusable="true" focused="false" scrollable="false" long-clickable="false" password="false" selected="false" bounds="[100,1800][980,1940]" />
    </node>
  </node>
</hierarchy>`;

  const compact = compactUiHierarchyXml(rawXml);
  assert.ok(compact.length < rawXml.length * 0.25, `expected huge shrink, got ${compact.length}/${rawXml.length}`);
  assert.match(compact, /Button "Sign In" id=login_btn @\(540,1870\) \[clickable\]/);
});

test("downscalePngBase64 leaves non-PNG mocks unchanged", () => {
  assert.equal(downscalePngBase64("iVBORw=="), "iVBORw==");
});

test("andromeda-mcp CLI works over real stdio transport", async () => {
  const endpoint = testEndpoint("stdio");
  const daemon = startMockDaemon(endpoint);
  await daemon.listen();

  const here = path.dirname(fileURLToPath(import.meta.url));
  const cliPath = path.resolve(here, "../src/cli.js");

  const transport = new StdioClientTransport({
    command: process.execPath,
    args: [cliPath],
    env: {
      ...process.env,
      ANDROMEDA_IPC_ENDPOINT: endpoint,
      ANDROMEDA_CALLER: "mcp",
    },
  });
  const mcpClient = new Client({ name: "stdio-test-client", version: "0.1.0" });

  try {
    await mcpClient.connect(transport);
    const res = await mcpClient.callTool({ name: "list_devices", arguments: {} });
    assert.ok(!res.isError);
    assert.match(JSON.stringify(res.content), /andromeda_lean_a15/);
  } finally {
    await transport.close();
    await daemon.close();
  }
});

