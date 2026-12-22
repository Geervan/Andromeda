import { AndromedaClient, type AndromedaClientOptions } from "@andromeda/client";
import { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";
import type { CallToolResult } from "@modelcontextprotocol/sdk/types.js";
import { z } from "zod";

import { compactUiHierarchyXml, downscalePngBase64 } from "./compact.js";

export type ClientProvider = () => Promise<AndromedaClient>;

export interface LazyClientManager {
  getClient: ClientProvider;
  close: () => void;
}

/**
 * Maintains a single lazy-connected (and auto-spawned) `AndromedaClient`
 * that transparently reconnects if the daemon restarts between tool calls.
 */
export function createLazyClientManager(
  options: AndromedaClientOptions = {},
): LazyClientManager {
  let active: AndromedaClient | null = null;
  let connecting: Promise<AndromedaClient> | null = null;

  const getClient = async (): Promise<AndromedaClient> => {
    if (active && !active.isClosed()) {
      return active;
    }
    active = null;
    if (connecting) {
      return connecting;
    }

    connecting = AndromedaClient.connectOrSpawn({
      caller: "mcp",
      ...options,
    })
      .then((client) => {
        active = client;
        return client;
      })
      .finally(() => {
        connecting = null;
      });

    return connecting;
  };

  const close = () => {
    active?.close();
    active = null;
  };

  return { getClient, close };
}

function jsonTextResult(value: unknown): CallToolResult {
  return {
    content: [{ type: "text", text: JSON.stringify(value) }],
  };
}

function errorResult(err: unknown): CallToolResult {
  const message = err instanceof Error ? err.message : String(err);
  return {
    isError: true,
    content: [{ type: "text", text: message }],
  };
}

async function runTool(
  getClient: ClientProvider,
  fn: (client: AndromedaClient) => Promise<CallToolResult>,
): Promise<CallToolResult> {
  try {
    const client = await getClient();
    return await fn(client);
  } catch (err) {
    return errorResult(err);
  }
}

const avdName = z.string().min(1);
const appPkg = z.string().min(1);

export function createAndromedaMcpServer(getClient: ClientProvider): McpServer {
  const server = new McpServer({
    name: "andromeda-mcp",
    version: "0.1.0",
  });

  // --- Observe tier ---

  server.registerTool(
    "list_devices",
    {
      description: "List Andromeda AVDs with state, specs, disk size, and ADB serial.",
      inputSchema: {},
      annotations: { readOnlyHint: true },
    },
    async () => runTool(getClient, async (c) => jsonTextResult(await c.listDevices())),
  );

  server.registerTool(
    "get_device_status",
    {
      description: "Get status and metadata for one AVD.",
      inputSchema: { name: avdName },
      annotations: { readOnlyHint: true },
    },
    async ({ name }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.getDeviceStatus(name))),
  );

  server.registerTool(
    "list_profiles",
    {
      description: "List built-in presets (lean-a16, lean-a15, pixel-a15).",
      inputSchema: {},
      annotations: { readOnlyHint: true },
    },
    async () => runTool(getClient, async (c) => jsonTextResult(await c.listProfiles())),
  );

  server.registerTool(
    "list_installed_apps",
    {
      description: "List installed packages on an AVD (auto-wakes frozen).",
      inputSchema: {
        name: avdName,
        third_party_only: z.boolean().optional().default(true),
      },
      annotations: { readOnlyHint: true },
    },
    async ({ name, third_party_only }) =>
      runTool(getClient, async (c) =>
        jsonTextResult(await c.listInstalledApps(name, third_party_only)),
      ),
  );

  server.registerTool(
    "take_screenshot",
    {
      description:
        "Capture PNG screenshot of AVD (auto-wakes frozen); downscaled to 540px wide inline by default.",
      inputSchema: {
        name: avdName,
        out_path: z.string().optional(),
        inline_base64: z.boolean().optional().default(true),
        full_res: z.boolean().optional().default(false),
      },
      annotations: { readOnlyHint: true },
    },
    async ({ name, out_path, inline_base64, full_res }) =>
      runTool(getClient, async (c) => {
        const res = await c.takeScreenshot({ name, out_path, inline_base64 });
        const content: CallToolResult["content"] = [];
        if (res.base64_png) {
          const data = full_res ? res.base64_png : downscalePngBase64(res.base64_png, 540);
          content.push({
            type: "image",
            data,
            mimeType: "image/png",
          });
        }
        content.push({
          type: "text",
          text: JSON.stringify({ path: res.path, bytes: res.bytes }),
        });
        return { content };
      }),
  );

  server.registerTool(
    "get_ui_hierarchy",
    {
      description:
        "Dump compact Android UI nodes with tap centers (auto-wakes frozen). Pass raw=true for full XML.",
      inputSchema: {
        name: avdName,
        raw: z.boolean().optional().default(false),
      },
      annotations: { readOnlyHint: true },
    },
    async ({ name, raw }) =>
      runTool(getClient, async (c) => {
        const res = await c.getUiHierarchy(name);
        return {
          content: [{ type: "text", text: raw ? res.xml : compactUiHierarchyXml(res.xml) }],
        };
      }),
  );

  server.registerTool(
    "get_logs",
    {
      description: "Read bounded logcat lines (default 100, max 1000) with optional filters.",
      inputSchema: {
        name: avdName,
        tail: z.number().int().min(1).max(1000).optional().default(100),
        tag: z.string().optional(),
        package: z.string().optional(),
        level: z.enum(["V", "D", "I", "W", "E", "F"]).optional(),
      },
      annotations: { readOnlyHint: true },
    },
    async ({ name, tail, tag, package: pkg, level }) =>
      runTool(getClient, async (c) => {
        const res = await c.getLogs({ name, tail, tag, package: pkg, level });
        return { content: [{ type: "text", text: res.logs }] };
      }),
  );

  server.registerTool(
    "get_crash_logs",
    {
      description: "Read bounded Android crash buffer (`logcat -b crash`).",
      inputSchema: {
        name: avdName,
        tail: z.number().int().min(1).max(1000).optional().default(100),
      },
      annotations: { readOnlyHint: true },
    },
    async ({ name, tail }) =>
      runTool(getClient, async (c) => {
        const res = await c.getCrashLogs(name, tail);
        return { content: [{ type: "text", text: res.logs }] };
      }),
  );

  server.registerTool(
    "get_current_activity",
    {
      description: "Get focused window, top activity, and ANR/crash dialog state.",
      inputSchema: { name: avdName },
      annotations: { readOnlyHint: true },
    },
    async ({ name }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.getCurrentActivity(name))),
  );

  server.registerTool(
    "get_app_info",
    {
      description: "Get app versionName, versionCode, targetSdk/minSdk, and live PIDs.",
      inputSchema: { name: avdName, package: appPkg },
      annotations: { readOnlyHint: true },
    },
    async ({ name, package: pkg }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.getAppInfo(name, pkg))),
  );

  server.registerTool(
    "get_gfx_info",
    {
      description: "Read `dumpsys gfxinfo` frame count, jank %, and percentiles.",
      inputSchema: { name: avdName, package: appPkg },
      annotations: { readOnlyHint: true },
    },
    async ({ name, package: pkg }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.getGfxInfo(name, pkg))),
  );

  server.registerTool(
    "get_resource_usage",
    {
      description: "Get host free RAM and optional per-AVD RAM, CPU, and disk metrics.",
      inputSchema: { name: z.string().optional() },
      annotations: { readOnlyHint: true },
    },
    async ({ name }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.getResourceUsage(name))),
  );

  server.registerTool(
    "inspect_storage",
    {
      description: "Inspect disk usage across AVDs, snapshots, logs, and temp dirs.",
      inputSchema: {},
      annotations: { readOnlyHint: true },
    },
    async () => runTool(getClient, async (c) => jsonTextResult(await c.inspectStorage())),
  );

  server.registerTool(
    "get_audit_log",
    {
      description: "Read recent MCP security audit entries.",
      inputSchema: {
        limit: z.number().int().min(1).max(500).optional().default(50),
      },
      annotations: { readOnlyHint: true },
    },
    async ({ limit }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.getAuditLog(limit))),
  );

  // --- Interact tier ---

  server.registerTool(
    "create_device",
    {
      description: "Create an AVD from a preset (lean-a16, lean-a15, pixel-a15) or custom specs.",
      inputSchema: {
        name: avdName,
        profile: z.enum(["lean-a16", "lean-a15", "pixel-a15"]).optional(),
        model: z.string().optional(),
        api_level: z.number().int().optional(),
        flavor: z.enum(["default", "google_apis", "google_apis_playstore"]).optional(),
        ram_mb: z.number().int().min(512).optional(),
        cores: z.number().int().min(1).optional(),
        disk_mb: z.number().int().min(512).optional(),
      },
    },
    async (params) =>
      runTool(getClient, async (c) => jsonTextResult(await c.createDevice(params))),
  );

  server.registerTool(
    "start_device",
    {
      description: "Start or Quickboot-resume an AVD under daemon supervision.",
      inputSchema: {
        name: avdName,
        headless: z.boolean().optional(),
        snapshot: z.boolean().optional().default(true),
        ignore_guardrail: z.boolean().optional().default(false),
      },
    },
    async (params) =>
      runTool(getClient, async (c) => jsonTextResult(await c.startDevice(params))),
  );

  server.registerTool(
    "stop_device",
    {
      description: "Stop a running AVD and terminate child emulator processes.",
      inputSchema: {
        name: avdName,
        preserve_snapshot: z.boolean().optional().default(false),
      },
    },
    async (params) =>
      runTool(getClient, async (c) => jsonTextResult(await c.stopDevice(params))),
  );

  server.registerTool(
    "freeze_device",
    {
      description: "Save Quickboot snapshot and stop AVD so it uses 0 MB RAM and 0 CPU.",
      inputSchema: { name: avdName },
    },
    async ({ name }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.freezeDevice(name))),
  );

  server.registerTool(
    "set_playstore_enabled",
    {
      description: "Enable or pause Play Store (`com.android.vending`) on an AVD.",
      inputSchema: { name: avdName, enabled: z.boolean() },
    },
    async ({ name, enabled }) =>
      runTool(getClient, async (c) =>
        jsonTextResult(await c.setPlaystoreEnabled(name, enabled)),
      ),
  );

  server.registerTool(
    "install_apk",
    {
      description: "Install an .apk onto an AVD (auto-wakes frozen).",
      inputSchema: { name: avdName, apk_path: z.string().min(1) },
    },
    async ({ name, apk_path }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.installApk(name, apk_path))),
  );

  server.registerTool(
    "uninstall_app",
    {
      description: "Uninstall an Android package (auto-wakes frozen).",
      inputSchema: { name: avdName, package: appPkg },
    },
    async ({ name, package: pkg }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.uninstallApp(name, pkg))),
  );

  server.registerTool(
    "launch_app",
    {
      description: "Launch an installed app by package or explicit activity.",
      inputSchema: {
        name: avdName,
        package: appPkg,
        activity: z.string().optional(),
      },
    },
    async (params) =>
      runTool(getClient, async (c) => jsonTextResult(await c.launchApp(params))),
  );

  server.registerTool(
    "stop_app",
    {
      description: "Force-stop a running app on an AVD.",
      inputSchema: { name: avdName, package: appPkg },
    },
    async ({ name, package: pkg }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.stopApp(name, pkg))),
  );

  server.registerTool(
    "tap",
    {
      description: "Tap pixel coordinates (x, y) on an AVD.",
      inputSchema: {
        name: avdName,
        x: z.number().int().min(0),
        y: z.number().int().min(0),
      },
    },
    async ({ name, x, y }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.tap(name, x, y))),
  );

  server.registerTool(
    "long_press",
    {
      description: "Long-press (x, y) for duration_ms (default 800ms).",
      inputSchema: {
        name: avdName,
        x: z.number().int().min(0),
        y: z.number().int().min(0),
        duration_ms: z.number().int().min(200).max(10000).optional().default(800),
      },
    },
    async ({ name, x, y, duration_ms }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.longPress(name, x, y, duration_ms))),
  );

  server.registerTool(
    "swipe",
    {
      description: "Swipe from (x1, y1) to (x2, y2) over duration_ms (default 300ms).",
      inputSchema: {
        name: avdName,
        x1: z.number().int().min(0),
        y1: z.number().int().min(0),
        x2: z.number().int().min(0),
        y2: z.number().int().min(0),
        duration_ms: z.number().int().min(1).optional().default(300),
      },
    },
    async (params) => runTool(getClient, async (c) => jsonTextResult(await c.swipe(params))),
  );

  server.registerTool(
    "type_text",
    {
      description: "Type text into the focused field on an AVD.",
      inputSchema: { name: avdName, text: z.string() },
    },
    async ({ name, text }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.typeText(name, text))),
  );

  server.registerTool(
    "press_key",
    {
      description: "Send Android keyevent (e.g. KEYCODE_BACK, KEYCODE_HOME, KEYCODE_ENTER).",
      inputSchema: { name: avdName, keycode: z.string().min(1) },
    },
    async ({ name, keycode }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.pressKey(name, keycode))),
  );

  server.registerTool(
    "clear_logs",
    {
      description: "Clear logcat buffer (`logcat -c`).",
      inputSchema: { name: avdName },
    },
    async ({ name }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.clearLogs(name))),
  );

  server.registerTool(
    "clear_app_data",
    {
      description: "Clear app storage, cache, and permissions (`pm clear`).",
      inputSchema: { name: avdName, package: appPkg },
    },
    async ({ name, package: pkg }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.clearAppData(name, pkg))),
  );

  server.registerTool(
    "open_url",
    {
      description: "Open a deep link, custom URI, or HTTP/HTTPS URL on an AVD.",
      inputSchema: {
        name: avdName,
        url: z.string().min(1),
        package: z.string().optional(),
      },
    },
    async ({ name, url, package: pkg }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.openUrl(name, url, pkg))),
  );

  server.registerTool(
    "set_app_permission",
    {
      description: "Grant or revoke a runtime Android permission (e.g. android.permission.CAMERA).",
      inputSchema: {
        name: avdName,
        package: appPkg,
        permission: z.string().min(1),
        granted: z.boolean(),
      },
    },
    async ({ name, package: pkg, permission, granted }) =>
      runTool(getClient, async (c) =>
        jsonTextResult(await c.setAppPermission(name, pkg, permission, granted)),
      ),
  );

  server.registerTool(
    "set_orientation",
    {
      description: "Set screen orientation (auto, portrait, landscape, reverse_*).",
      inputSchema: {
        name: avdName,
        mode: z.enum([
          "auto",
          "portrait",
          "landscape",
          "reverse_portrait",
          "reverse_landscape",
        ]),
      },
    },
    async ({ name, mode }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.setOrientation(name, mode))),
  );

  server.registerTool(
    "set_dark_mode",
    {
      description: "Set Android night/dark mode (yes, no, or auto).",
      inputSchema: { name: avdName, mode: z.enum(["yes", "no", "auto"]) },
    },
    async ({ name, mode }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.setDarkMode(name, mode))),
  );

  server.registerTool(
    "set_animation_scale",
    {
      description: "Set animation scale (0.0-10.0; use 5.0+ for slow-mo, 1.0 to restore).",
      inputSchema: { name: avdName, scale: z.number().min(0).max(10) },
    },
    async ({ name, scale }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.setAnimationScale(name, scale))),
  );

  server.registerTool(
    "start_screen_recording",
    {
      description: "Start MP4 screen recording on AVD (default max 15s, max 60s).",
      inputSchema: {
        name: avdName,
        max_seconds: z.number().int().min(1).max(60).optional().default(15),
        size: z.string().optional(),
        bit_rate: z.number().int().min(100000).optional(),
      },
    },
    async (params) =>
      runTool(getClient, async (c) => jsonTextResult(await c.startScreenRecording(params))),
  );

  server.registerTool(
    "stop_screen_recording",
    {
      description: "Stop active MP4 screen recording and pull file to host logs dir.",
      inputSchema: { name: avdName, out_path: z.string().optional() },
    },
    async (params) =>
      runTool(getClient, async (c) => jsonTextResult(await c.stopScreenRecording(params))),
  );

  // --- Admin tier (enforced and blocked by default in andromed per ADR-0005) ---

  server.registerTool(
    "execute_adb_command",
    {
      description: "Execute raw ADB args (blocked unless allow_raw_adb=true and admin enabled).",
      inputSchema: { name: avdName, args: z.array(z.string()).min(1) },
    },
    async ({ name, args }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.executeAdbCommand(name, args))),
  );

  return server;
}
