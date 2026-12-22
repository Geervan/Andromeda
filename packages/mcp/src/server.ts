import { AndromedaClient, type AndromedaClientOptions } from "@andromeda/client";
import { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";
import type { CallToolResult } from "@modelcontextprotocol/sdk/types.js";
import { z } from "zod";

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
    content: [{ type: "text", text: JSON.stringify(value, null, 2) }],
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

export function createAndromedaMcpServer(getClient: ClientProvider): McpServer {
  const server = new McpServer({
    name: "andromeda-mcp",
    version: "0.1.0",
  });

  // --- Observe tier ---

  server.registerTool(
    "list_devices",
    {
      description:
        "List all Andromeda virtual devices, their lifecycle state (stopped, booting, running, freezing, frozen), profile specs, disk footprint, and ADB serial.",
      inputSchema: {},
      annotations: { readOnlyHint: true },
    },
    async () => runTool(getClient, async (c) => jsonTextResult(await c.listDevices())),
  );

  server.registerTool(
    "get_device_status",
    {
      description: "Get live status and metadata for a single Andromeda virtual device.",
      inputSchema: {
        name: z.string().min(1).describe("AVD device name"),
      },
      annotations: { readOnlyHint: true },
    },
    async ({ name }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.getDeviceStatus(name))),
  );

  server.registerTool(
    "list_profiles",
    {
      description:
        "List built-in Andromeda device profiles (lean-a16, lean-a15, pixel-a15) with API level, flavor, RAM, and CPU defaults.",
      inputSchema: {},
      annotations: { readOnlyHint: true },
    },
    async () => runTool(getClient, async (c) => jsonTextResult(await c.listProfiles())),
  );

  server.registerTool(
    "list_installed_apps",
    {
      description:
        "List installed Android package names on a device (auto-wakes frozen devices).",
      inputSchema: {
        name: z.string().min(1).describe("AVD device name"),
        third_party_only: z
          .boolean()
          .optional()
          .default(true)
          .describe("When true (default), lists only third-party/dev packages"),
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
        "Capture a PNG screenshot of the device screen (auto-wakes frozen devices). Returns the PNG image plus file path and byte size.",
      inputSchema: {
        name: z.string().min(1).describe("AVD device name"),
        out_path: z
          .string()
          .optional()
          .describe("Optional destination PNG path (defaults to Andromeda logs dir)"),
        inline_base64: z
          .boolean()
          .optional()
          .default(true)
          .describe("Include inline base64 PNG image in the MCP tool response (default: true)"),
      },
      annotations: { readOnlyHint: true },
    },
    async ({ name, out_path, inline_base64 }) =>
      runTool(getClient, async (c) => {
        const res = await c.takeScreenshot({ name, out_path, inline_base64 });
        const content: CallToolResult["content"] = [];
        if (res.base64_png) {
          content.push({
            type: "image",
            data: res.base64_png,
            mimeType: "image/png",
          });
        }
        content.push({
          type: "text",
          text: JSON.stringify({ path: res.path, bytes: res.bytes }, null, 2),
        });
        return { content };
      }),
  );

  server.registerTool(
    "get_ui_hierarchy",
    {
      description:
        "Dump the current Android UI view hierarchy XML via uiautomator (auto-wakes frozen devices).",
      inputSchema: {
        name: z.string().min(1).describe("AVD device name"),
      },
      annotations: { readOnlyHint: true },
    },
    async ({ name }) =>
      runTool(getClient, async (c) => {
        const res = await c.getUiHierarchy(name);
        return { content: [{ type: "text", text: res.xml }] };
      }),
  );

  server.registerTool(
    "get_logs",
    {
      description:
        "Read bounded logcat output from a device (default 100 lines, max 1000 lines, optional logcat tag, package PID filter, and min severity level).",
      inputSchema: {
        name: z.string().min(1).describe("AVD device name"),
        tail: z
          .number()
          .int()
          .min(1)
          .max(1000)
          .optional()
          .default(100)
          .describe("Number of trailing lines (1-1000, default 100)"),
        tag: z.string().optional().describe("Optional logcat tag filter"),
        package: z
          .string()
          .optional()
          .describe("Optional Android package name to filter logcat by its live PID"),
        level: z
          .enum(["V", "D", "I", "W", "E", "F"])
          .optional()
          .describe("Minimum logcat level (V, D, I, W, E, F)"),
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
      description:
        "Read bounded Android crash buffer logcat output (`logcat -b crash`) from a device.",
      inputSchema: {
        name: z.string().min(1).describe("AVD device name"),
        tail: z
          .number()
          .int()
          .min(1)
          .max(1000)
          .optional()
          .default(100)
          .describe("Number of trailing lines (1-1000, default 100)"),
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
      description:
        "Inspect the currently focused window, top resumed activity, and whether an ANR or crash dialog is visible.",
      inputSchema: {
        name: z.string().min(1).describe("AVD device name"),
      },
      annotations: { readOnlyHint: true },
    },
    async ({ name }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.getCurrentActivity(name))),
  );

  server.registerTool(
    "get_app_info",
    {
      description:
        "Get installed app versionName/versionCode, targetSdk/minSdk, and live running PIDs.",
      inputSchema: {
        name: z.string().min(1).describe("AVD device name"),
        package: z.string().min(1).describe("Android application package ID"),
      },
      annotations: { readOnlyHint: true },
    },
    async ({ name, package: pkg }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.getAppInfo(name, pkg))),
  );

  server.registerTool(
    "get_gfx_info",
    {
      description:
        "Read `dumpsys gfxinfo` frame timing summary (total frames, janky frames %, 50th/90th/95th/99th percentiles) to diagnose UI stutter or jank.",
      inputSchema: {
        name: z.string().min(1).describe("AVD device name"),
        package: z.string().min(1).describe("Android application package ID"),
      },
      annotations: { readOnlyHint: true },
    },
    async ({ name, package: pkg }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.getGfxInfo(name, pkg))),
  );

  server.registerTool(
    "get_resource_usage",
    {
      description:
        "Get host RAM availability and optional live per-process RAM, CPU, and disk metrics for a device.",
      inputSchema: {
        name: z.string().optional().describe("Optional AVD device name"),
      },
      annotations: { readOnlyHint: true },
    },
    async ({ name }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.getResourceUsage(name))),
  );

  server.registerTool(
    "inspect_storage",
    {
      description:
        "Inspect disk usage across Andromeda AVDs, Quickboot snapshots, logs, and temp directories.",
      inputSchema: {},
      annotations: { readOnlyHint: true },
    },
    async () => runTool(getClient, async (c) => jsonTextResult(await c.inspectStorage())),
  );

  server.registerTool(
    "get_audit_log",
    {
      description:
        "Read recent entries from the Andromeda MCP security audit trail (mcp-audit.jsonl).",
      inputSchema: {
        limit: z
          .number()
          .int()
          .min(1)
          .max(500)
          .optional()
          .default(50)
          .describe("Max entries to return (1-500, default 50)"),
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
      description:
        "Create a new Andromeda AVD using a built-in profile (lean-a16, lean-a15, pixel-a15) or custom overrides.",
      inputSchema: {
        name: z.string().min(1).describe("New AVD name"),
        profile: z
          .enum(["lean-a16", "lean-a15", "pixel-a15"])
          .optional()
          .describe("Built-in profile preset"),
        model: z.string().optional().describe("Device hardware model (e.g. pixel_9)"),
        api_level: z.number().int().optional().describe("Android API level (e.g. 34, 35, or 36)"),
        flavor: z
          .enum(["default", "google_apis", "google_apis_playstore"])
          .optional()
          .describe("System image flavor"),
        ram_mb: z.number().int().min(512).optional().describe("Guest RAM in MB"),
        cores: z.number().int().min(1).optional().describe("Virtual CPU cores"),
        disk_mb: z.number().int().min(512).optional().describe("Data partition size in MB"),
      },
    },
    async (params) =>
      runTool(getClient, async (c) => jsonTextResult(await c.createDevice(params))),
  );

  server.registerTool(
    "start_device",
    {
      description:
        "Start (or Quickboot-resume) an Andromeda virtual device under daemon supervision.",
      inputSchema: {
        name: z.string().min(1).describe("AVD device name"),
        headless: z
          .boolean()
          .optional()
          .describe("Run without a window (defaults to daemon config, usually true)"),
        snapshot: z
          .boolean()
          .optional()
          .default(true)
          .describe("Load/save Quickboot snapshot (default: true)"),
        ignore_guardrail: z
          .boolean()
          .optional()
          .default(false)
          .describe("Bypass host free-RAM floor check"),
      },
    },
    async (params) =>
      runTool(getClient, async (c) => jsonTextResult(await c.startDevice(params))),
  );

  server.registerTool(
    "stop_device",
    {
      description:
        "Stop a running device cleanly and terminate all child emulator processes.",
      inputSchema: {
        name: z.string().min(1).describe("AVD device name"),
        preserve_snapshot: z
          .boolean()
          .optional()
          .default(false)
          .describe("Preserve Quickboot snapshot on stop (default: false)"),
      },
    },
    async (params) =>
      runTool(getClient, async (c) => jsonTextResult(await c.stopDevice(params))),
  );

  server.registerTool(
    "freeze_device",
    {
      description:
        "Hibernate a running device into a Quickboot snapshot and exit the emulator so it uses 0 RAM and 0 CPU.",
      inputSchema: {
        name: z.string().min(1).describe("AVD device name"),
      },
    },
    async ({ name }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.freezeDevice(name))),
  );

  server.registerTool(
    "set_playstore_enabled",
    {
      description:
        "Enable or disable Google Play Store (`com.android.vending`) on a device.",
      inputSchema: {
        name: z.string().min(1).describe("AVD device name"),
        enabled: z.boolean().describe("True to enable Play Store, false to pause/disable it"),
      },
    },
    async ({ name, enabled }) =>
      runTool(getClient, async (c) =>
        jsonTextResult(await c.setPlaystoreEnabled(name, enabled)),
      ),
  );

  server.registerTool(
    "install_apk",
    {
      description: "Install an APK onto a device (auto-wakes frozen devices).",
      inputSchema: {
        name: z.string().min(1).describe("AVD device name"),
        apk_path: z.string().min(1).describe("Absolute path to the .apk file"),
      },
    },
    async ({ name, apk_path }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.installApk(name, apk_path))),
  );

  server.registerTool(
    "uninstall_app",
    {
      description: "Uninstall an Android package from a device (auto-wakes frozen devices).",
      inputSchema: {
        name: z.string().min(1).describe("AVD device name"),
        package: z.string().min(1).describe("Android application package ID"),
      },
    },
    async ({ name, package: pkg }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.uninstallApp(name, pkg))),
  );

  server.registerTool(
    "launch_app",
    {
      description:
        "Launch an installed Android app by package name or explicit component activity.",
      inputSchema: {
        name: z.string().min(1).describe("AVD device name"),
        package: z.string().min(1).describe("Android application package ID"),
        activity: z
          .string()
          .optional()
          .describe("Optional component activity (e.g. dev.andromeda.smoke/.MainActivity)"),
      },
    },
    async (params) =>
      runTool(getClient, async (c) => jsonTextResult(await c.launchApp(params))),
  );

  server.registerTool(
    "stop_app",
    {
      description: "Force-stop a running Android app on a device.",
      inputSchema: {
        name: z.string().min(1).describe("AVD device name"),
        package: z.string().min(1).describe("Android application package ID"),
      },
    },
    async ({ name, package: pkg }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.stopApp(name, pkg))),
  );

  server.registerTool(
    "tap",
    {
      description: "Send a touch tap at pixel coordinates (x, y) on a device.",
      inputSchema: {
        name: z.string().min(1).describe("AVD device name"),
        x: z.number().int().min(0).describe("X coordinate in pixels"),
        y: z.number().int().min(0).describe("Y coordinate in pixels"),
      },
    },
    async ({ name, x, y }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.tap(name, x, y))),
  );

  server.registerTool(
    "long_press",
    {
      description:
        "Send a touch long-press at pixel coordinates (x, y) held for duration_ms (default: 800ms).",
      inputSchema: {
        name: z.string().min(1).describe("AVD device name"),
        x: z.number().int().min(0).describe("X coordinate in pixels"),
        y: z.number().int().min(0).describe("Y coordinate in pixels"),
        duration_ms: z
          .number()
          .int()
          .min(200)
          .max(10000)
          .optional()
          .default(800)
          .describe("Hold duration in milliseconds (default: 800)"),
      },
    },
    async ({ name, x, y, duration_ms }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.longPress(name, x, y, duration_ms))),
  );

  server.registerTool(
    "swipe",
    {
      description: "Send a touch swipe gesture from (x1, y1) to (x2, y2) on a device.",
      inputSchema: {
        name: z.string().min(1).describe("AVD device name"),
        x1: z.number().int().min(0).describe("Start X coordinate in pixels"),
        y1: z.number().int().min(0).describe("Start Y coordinate in pixels"),
        x2: z.number().int().min(0).describe("End X coordinate in pixels"),
        y2: z.number().int().min(0).describe("End Y coordinate in pixels"),
        duration_ms: z
          .number()
          .int()
          .min(1)
          .optional()
          .default(300)
          .describe("Swipe duration in milliseconds (default: 300)"),
      },
    },
    async (params) => runTool(getClient, async (c) => jsonTextResult(await c.swipe(params))),
  );

  server.registerTool(
    "type_text",
    {
      description: "Type text into the currently focused field on a device.",
      inputSchema: {
        name: z.string().min(1).describe("AVD device name"),
        text: z.string().describe("Text string to type"),
      },
    },
    async ({ name, text }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.typeText(name, text))),
  );

  server.registerTool(
    "press_key",
    {
      description:
        "Send an Android keyevent (e.g. KEYCODE_BACK, KEYCODE_HOME, KEYCODE_ENTER, KEYCODE_POWER).",
      inputSchema: {
        name: z.string().min(1).describe("AVD device name"),
        keycode: z.string().min(1).describe("Android keycode name or numeric code"),
      },
    },
    async ({ name, keycode }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.pressKey(name, keycode))),
  );

  server.registerTool(
    "clear_logs",
    {
      description:
        "Clear the device logcat ring buffer (`logcat -c`) right before reproducing a bug so captured logs contain only the reproduction steps.",
      inputSchema: {
        name: z.string().min(1).describe("AVD device name"),
      },
    },
    async ({ name }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.clearLogs(name))),
  );

  server.registerTool(
    "clear_app_data",
    {
      description:
        "Clear an app's local storage, cache, and permissions (`pm clear`) to reproduce fresh-install or cold-onboarding bugs.",
      inputSchema: {
        name: z.string().min(1).describe("AVD device name"),
        package: z.string().min(1).describe("Android application package ID"),
      },
    },
    async ({ name, package: pkg }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.clearAppData(name, pkg))),
  );

  server.registerTool(
    "open_url",
    {
      description:
        "Open a deep link, custom URI scheme, or HTTP/HTTPS URL via `am start -a android.intent.action.VIEW`.",
      inputSchema: {
        name: z.string().min(1).describe("AVD device name"),
        url: z.string().min(1).describe("Deep link or URL to open"),
        package: z.string().optional().describe("Optional target package name"),
      },
    },
    async ({ name, url, package: pkg }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.openUrl(name, url, pkg))),
  );

  server.registerTool(
    "set_app_permission",
    {
      description:
        "Grant or revoke a runtime Android permission (e.g. `android.permission.CAMERA`) to test permission edge cases.",
      inputSchema: {
        name: z.string().min(1).describe("AVD device name"),
        package: z.string().min(1).describe("Android application package ID"),
        permission: z.string().min(1).describe("Android permission name"),
        granted: z.boolean().describe("True to grant, false to revoke"),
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
      description:
        "Lock screen orientation (`portrait`, `landscape`, `reverse_portrait`, `reverse_landscape`) or restore `auto` rotation to test layout/state-loss bugs.",
      inputSchema: {
        name: z.string().min(1).describe("AVD device name"),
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
      description: "Toggle Android night/dark mode (`yes`, `no`, or `auto`) for theme/contrast bug checks.",
      inputSchema: {
        name: z.string().min(1).describe("AVD device name"),
        mode: z.enum(["yes", "no", "auto"]),
      },
    },
    async ({ name, mode }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.setDarkMode(name, mode))),
  );

  server.registerTool(
    "set_animation_scale",
    {
      description:
        "Set Android window/transition/animator scales (`0.0` to `10.0`). Use `5.0` or `10.0` to slow down transient 200ms back/transition ghosting bugs so screenshots catch them; use `0.5` or `1.0` to restore.",
      inputSchema: {
        name: z.string().min(1).describe("AVD device name"),
        scale: z.number().min(0).max(10).describe("Animation scale factor (0.0 - 10.0)"),
      },
    },
    async ({ name, scale }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.setAnimationScale(name, scale))),
  );

  server.registerTool(
    "start_screen_recording",
    {
      description:
        "Start an MP4 screen recording (30-60 FPS) on the device before performing actions to capture transient visual/transition bugs (like 200ms ghosting). Pair with `stop_screen_recording`.",
      inputSchema: {
        name: z.string().min(1).describe("AVD device name"),
        max_seconds: z
          .number()
          .int()
          .min(1)
          .max(60)
          .optional()
          .default(15)
          .describe("Auto-stop safety cap in seconds (1-60, default 15)"),
        size: z
          .string()
          .optional()
          .describe("Optional resolution e.g. 540x1212"),
        bit_rate: z
          .number()
          .int()
          .min(100000)
          .optional()
          .describe("Optional bit rate in bps (e.g. 2000000)"),
      },
    },
    async (params) =>
      runTool(getClient, async (c) => jsonTextResult(await c.startScreenRecording(params))),
  );

  server.registerTool(
    "stop_screen_recording",
    {
      description:
        "Stop the active screen recording, finalize the MP4, and pull it to the host (`D:\\andromeda-data\\logs\\...`).",
      inputSchema: {
        name: z.string().min(1).describe("AVD device name"),
        out_path: z
          .string()
          .optional()
          .describe("Optional destination .mp4 path on host"),
      },
    },
    async (params) =>
      runTool(getClient, async (c) => jsonTextResult(await c.stopScreenRecording(params))),
  );

  // --- Admin tier (enforced and blocked by default in andromed per ADR-0005) ---

  server.registerTool(
    "execute_adb_command",
    {
      description:
        "Execute a raw ADB command against a device. Blocked by default by `andromed` unless `mcp_security.allow_raw_adb = true` and `admin` tier are enabled in config.",
      inputSchema: {
        name: z.string().min(1).describe("AVD device name"),
        args: z.array(z.string()).min(1).describe("ADB arguments after `-s <serial>`"),
      },
    },
    async ({ name, args }) =>
      runTool(getClient, async (c) => jsonTextResult(await c.executeAdbCommand(name, args))),
  );

  return server;
}
