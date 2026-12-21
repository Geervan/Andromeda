import { spawn } from "node:child_process";
import fs from "node:fs";
import net from "node:net";
import path from "node:path";
import { fileURLToPath } from "node:url";

import type {
  AppInfoResult,
  AuditEntry,
  CurrentActivityResult,
  DaemonEvent,
  DeviceInfo,
  DeviceProfilePreset,
  DoctorReport,
  GetResourceUsageResult,
  GfxInfoResult,
  ManagedDeviceView,
  PingResult,
  RpcRequest,
  RpcResponse,
  StartDeviceResult,
  StartScreenRecordingResult,
  StopDeviceResult,
  StopScreenRecordingResult,
  StorageReport,
  TakeScreenshotResult,
} from "@andromeda/shared";

export * from "@andromeda/shared";

export interface AndromedaClientOptions {
  /** Named Pipe (`\\.\pipe\andromeda`) or Unix Domain Socket path. */
  endpoint?: string;
  /** Caller identifier recorded in `andromed`'s audit log (e.g. `"mcp"`, `"desktop"`). */
  caller?: string;
  /** Optional path to `andromed` / `andromed.exe` for auto-spawn. */
  daemonBin?: string;
  /** Max time (ms) to wait when auto-spawning `andromed`. Defaults to 5000. */
  spawnTimeoutMs?: number;
  /** Default RPC request timeout (ms). Defaults to 240000 (cold boot / auto-wake safe). */
  requestTimeoutMs?: number;
}

export interface CreateDeviceParams {
  name: string;
  profile?: string;
  model?: string;
  api_level?: number;
  flavor?: string;
  ram_mb?: number;
  cores?: number;
  disk_mb?: number;
}

export interface StartDeviceParams {
  name: string;
  headless?: boolean;
  snapshot?: boolean;
  ignore_guardrail?: boolean;
}

export interface StopDeviceParams {
  name: string;
  preserve_snapshot?: boolean;
}

export interface LaunchAppParams {
  name: string;
  package: string;
  activity?: string;
}

export interface TakeScreenshotParams {
  name: string;
  out_path?: string;
  inline_base64?: boolean;
}

export interface SwipeParams {
  name: string;
  x1: number;
  y1: number;
  x2: number;
  y2: number;
  duration_ms?: number;
}

export interface GetLogsParams {
  name: string;
  tail?: number;
  tag?: string;
  package?: string;
  level?: "V" | "D" | "I" | "W" | "E" | "F";
}

export interface StartScreenRecordingParams {
  name: string;
  max_seconds?: number;
  size?: string;
  bit_rate?: number;
}

export interface StopScreenRecordingParams {
  name: string;
  out_path?: string;
}

export interface EventSubscription {
  close: () => void;
}

export class AndromedaRpcError extends Error {
  readonly code: number;

  constructor(code: number, message: string) {
    super(`RPC error (${code}): ${message}`);
    this.name = "AndromedaRpcError";
    this.code = code;
  }
}

export function defaultEndpoint(): string {
  const custom = process.env.ANDROMEDA_IPC_ENDPOINT?.trim();
  if (custom) {
    return custom;
  }
  if (process.platform === "win32") {
    return "\\\\.\\pipe\\andromeda";
  }
  const runtimeDir = process.env.XDG_RUNTIME_DIR?.trim();
  if (runtimeDir) {
    return `${runtimeDir}/andromeda.sock`;
  }
  return "/tmp/andromeda.sock";
}

export function resolveDaemonBin(explicitPath?: string): string {
  if (explicitPath?.trim()) {
    return explicitPath;
  }
  const envBin = process.env.ANDROMEDA_DAEMON_BIN?.trim();
  if (envBin) {
    return envBin;
  }

  const exeName = process.platform === "win32" ? "andromed.exe" : "andromed";
  const here =
    typeof __filename !== "undefined"
      ? path.dirname(__filename)
      : path.dirname(fileURLToPath(import.meta.url));
  const siblingBin = path.join(here, exeName);
  try {
    if (fs.statSync(siblingBin).isFile()) {
      return siblingBin;
    }
  } catch {
    // Not a side-by-side bundled binary.
  }

  const searchRoots = [process.cwd(), path.resolve(here, "../../..")];
  const candidates: Array<{ file: string; mtimeMs: number }> = [];

  for (const root of searchRoots) {
    for (const profile of ["debug", "release"]) {
      const candidate = path.join(root, "target", profile, exeName);
      try {
        const stat = fs.statSync(candidate);
        if (stat.isFile()) {
          candidates.push({ file: candidate, mtimeMs: stat.mtimeMs });
        }
      } catch {
        // Ignore missing build targets.
      }
    }
  }

  if (candidates.length > 0) {
    candidates.sort((a, b) => b.mtimeMs - a.mtimeMs);
    return candidates[0].file;
  }

  return exeName;
}

interface PendingCall {
  resolve: (value: unknown) => void;
  reject: (reason: Error) => void;
  timer?: NodeJS.Timeout;
}

export class AndromedaClient {
  private readonly socket: net.Socket;
  readonly endpoint: string;
  readonly caller: string;
  private readonly defaultTimeoutMs: number;
  private nextId = 0;
  private buffer = "";
  private closed = false;
  private readonly pending = new Map<number | string, PendingCall>();

  private constructor(
    socket: net.Socket,
    endpoint: string,
    caller: string,
    defaultTimeoutMs: number,
  ) {
    this.socket = socket;
    this.endpoint = endpoint;
    this.caller = caller;
    this.defaultTimeoutMs = defaultTimeoutMs;
    this.socket.setNoDelay(true);
    this.socket.setEncoding("utf8");

    this.socket.on("data", (chunk: string) => {
      this.handleData(chunk);
    });

    this.socket.on("error", (err) => {
      this.rejectAllPending(err);
    });

    this.socket.on("close", () => {
      this.closed = true;
      this.rejectAllPending(new Error("IPC connection closed by daemon"));
    });
  }

  static connect(options: AndromedaClientOptions = {}): Promise<AndromedaClient> {
    const endpoint = options.endpoint ?? defaultEndpoint();
    const caller = options.caller ?? "client";
    const requestTimeoutMs = options.requestTimeoutMs ?? 240_000;

    return new Promise((resolve, reject) => {
      const socket = net.createConnection(endpoint);
      let settled = false;

      const onError = (err: Error) => {
        if (settled) return;
        settled = true;
        socket.destroy();
        reject(err);
      };

      socket.once("error", onError);
      socket.once("connect", () => {
        if (settled) return;
        settled = true;
        socket.removeListener("error", onError);
        resolve(new AndromedaClient(socket, endpoint, caller, requestTimeoutMs));
      });
    });
  }

  static async connectOrSpawn(options: AndromedaClientOptions = {}): Promise<AndromedaClient> {
    const endpoint = options.endpoint ?? defaultEndpoint();
    try {
      return await AndromedaClient.connect({ ...options, endpoint });
    } catch {
      // Fall through to spawn andromed.
    }

    const bin = resolveDaemonBin(options.daemonBin);
    const isExplicitPath = path.isAbsolute(bin) || bin.includes(path.sep) || bin.includes("/");
    if (isExplicitPath && !fs.existsSync(bin)) {
      throw new Error(`Daemon binary not found at ${bin} and endpoint ${endpoint} is unreachable`);
    }

    const child = spawn(bin, [], {
      detached: true,
      stdio: "ignore",
      windowsHide: true,
      env: {
        ...process.env,
        ANDROMEDA_IPC_ENDPOINT: endpoint,
      },
    });
    child.unref();

    const spawnTimeoutMs = options.spawnTimeoutMs ?? 5_000;
    const deadline = Date.now() + spawnTimeoutMs;
    let lastErr: unknown;

    while (Date.now() < deadline) {
      try {
        return await AndromedaClient.connect({ ...options, endpoint });
      } catch (err) {
        lastErr = err;
        await sleep(100);
      }
    }

    throw new Error(
      `Timed out waiting for andromed on ${endpoint}: ${lastErr instanceof Error ? lastErr.message : String(lastErr)}`,
    );
  }

  isClosed(): boolean {
    return this.closed || this.socket.destroyed;
  }

  close(): void {
    if (!this.closed) {
      this.closed = true;
      this.socket.destroy();
    }
  }

  call<T = unknown>(
    method: string,
    params: Record<string, unknown> = {},
    timeoutMs = this.defaultTimeoutMs,
  ): Promise<T> {
    if (this.closed || this.socket.destroyed) {
      return Promise.reject(new Error("IPC connection is closed"));
    }

    const id = ++this.nextId;
    const req: RpcRequest<Record<string, unknown>> = {
      jsonrpc: "2.0",
      id,
      method,
      params,
      caller: this.caller,
    };

    return new Promise<T>((resolve, reject) => {
      let timer: NodeJS.Timeout | undefined;
      if (timeoutMs > 0) {
        timer = setTimeout(() => {
          this.pending.delete(id);
          reject(new Error(`RPC call '${method}' timed out after ${timeoutMs}ms`));
        }, timeoutMs);
        timer.unref?.();
      }

      this.pending.set(id, {
        resolve: (val) => resolve(val as T),
        reject,
        timer,
      });

      try {
        this.socket.write(`${JSON.stringify(req)}\n`, "utf8", (err) => {
          if (err) {
            const entry = this.pending.get(id);
            if (entry) {
              this.pending.delete(id);
              if (entry.timer) clearTimeout(entry.timer);
              entry.reject(err);
            }
          }
        });
      } catch (err) {
        const entry = this.pending.get(id);
        if (entry) {
          this.pending.delete(id);
          if (entry.timer) clearTimeout(entry.timer);
        }
        reject(err instanceof Error ? err : new Error(String(err)));
      }
    });
  }

  static async subscribeEvents(
    onEvent: (event: DaemonEvent) => void,
    options: AndromedaClientOptions & { onError?: (err: Error) => void } = {},
  ): Promise<EventSubscription> {
    const endpoint = options.endpoint ?? defaultEndpoint();
    const caller = options.caller ?? "client";

    return new Promise((resolve, reject) => {
      const socket = net.createConnection(endpoint);
      socket.setEncoding("utf8");
      let subscribed = false;
      let buffer = "";

      const fail = (err: Error) => {
        if (!subscribed) {
          socket.destroy();
          reject(err);
        } else {
          options.onError?.(err);
        }
      };

      socket.on("error", fail);
      socket.on("connect", () => {
        const req: RpcRequest<Record<string, unknown>> = {
          jsonrpc: "2.0",
          id: 1,
          method: "subscribe_events",
          params: {},
          caller,
        };
        socket.write(`${JSON.stringify(req)}\n`, "utf8");
      });

      socket.on("data", (chunk: string) => {
        buffer += chunk;
        let idx = buffer.indexOf("\n");
        while (idx !== -1) {
          const line = buffer.slice(0, idx).trim();
          buffer = buffer.slice(idx + 1);
          if (line.length > 0) {
            try {
              const parsed = JSON.parse(line) as RpcResponse & {
                method?: string;
                params?: DaemonEvent;
              };
              if (!subscribed && parsed.id === 1) {
                if (parsed.error) {
                  fail(new AndromedaRpcError(parsed.error.code, parsed.error.message));
                  return;
                }
                subscribed = true;
                resolve({
                  close: () => socket.destroy(),
                });
              } else if (parsed.method === "event" && parsed.params) {
                onEvent(parsed.params);
              }
            } catch (err) {
              options.onError?.(err instanceof Error ? err : new Error(String(err)));
            }
          }
          idx = buffer.indexOf("\n");
        }
      });
    });
  }

  ping(): Promise<PingResult> {
    return this.call("ping", {}, 10_000);
  }

  getDoctor(): Promise<DoctorReport> {
    return this.call("get_doctor");
  }

  listProfiles(): Promise<DeviceProfilePreset[]> {
    return this.call("list_profiles");
  }

  listDevices(): Promise<ManagedDeviceView[]> {
    return this.call("list_devices");
  }

  getDeviceStatus(name: string): Promise<ManagedDeviceView> {
    return this.call("get_device_status", { name });
  }

  createDevice(params: CreateDeviceParams): Promise<DeviceInfo> {
    return this.call("create_device", { ...params });
  }

  deleteDevice(name: string): Promise<{ deleted: string }> {
    return this.call("delete_device", { name });
  }

  startDevice(params: StartDeviceParams): Promise<StartDeviceResult> {
    return this.call("start_device", { ...params });
  }

  stopDevice(params: StopDeviceParams): Promise<StopDeviceResult> {
    return this.call("stop_device", { ...params });
  }

  freezeDevice(name: string): Promise<StopDeviceResult> {
    return this.call("freeze_device", { name });
  }

  setPlaystoreEnabled(
    name: string,
    enabled: boolean,
  ): Promise<{ name: string; playstore_enabled: boolean }> {
    return this.call("set_playstore_enabled", { name, enabled });
  }

  installApk(name: string, apkPath: string): Promise<{ output: string }> {
    return this.call("install_apk", { name, apk_path: apkPath });
  }

  uninstallApp(name: string, pkg: string): Promise<{ output: string }> {
    return this.call("uninstall_app", { name, package: pkg });
  }

  launchApp(params: LaunchAppParams): Promise<{ output: string }> {
    return this.call("launch_app", { ...params });
  }

  stopApp(name: string, pkg: string): Promise<{ stopped: string }> {
    return this.call("stop_app", { name, package: pkg });
  }

  listInstalledApps(name: string, thirdPartyOnly = true): Promise<{ packages: string[] }> {
    return this.call("list_installed_apps", { name, third_party_only: thirdPartyOnly });
  }

  takeScreenshot(params: TakeScreenshotParams): Promise<TakeScreenshotResult> {
    return this.call("take_screenshot", { ...params });
  }

  getUiHierarchy(name: string): Promise<{ xml: string }> {
    return this.call("get_ui_hierarchy", { name });
  }

  tap(name: string, x: number, y: number): Promise<{ tapped: [number, number] }> {
    return this.call("tap", { name, x, y });
  }

  longPress(
    name: string,
    x: number,
    y: number,
    durationMs = 800,
  ): Promise<{ long_pressed: [number, number]; duration_ms: number }> {
    return this.call("long_press", { name, x, y, duration_ms: durationMs });
  }

  swipe(params: SwipeParams): Promise<{ swiped: boolean }> {
    return this.call("swipe", { ...params });
  }

  typeText(name: string, text: string): Promise<{ typed: boolean }> {
    return this.call("type_text", { name, text });
  }

  pressKey(name: string, keycode: string): Promise<{ pressed: string }> {
    return this.call("press_key", { name, keycode });
  }

  getLogs(params: GetLogsParams): Promise<{ logs: string }> {
    return this.call("get_logs", { ...params });
  }

  clearLogs(name: string): Promise<{ cleared: boolean }> {
    return this.call("clear_logs", { name });
  }

  getCrashLogs(name: string, tail = 100): Promise<{ logs: string }> {
    return this.call("get_crash_logs", { name, tail });
  }

  getCurrentActivity(name: string): Promise<CurrentActivityResult> {
    return this.call("get_current_activity", { name });
  }

  getAppInfo(name: string, pkg: string): Promise<AppInfoResult> {
    return this.call("get_app_info", { name, package: pkg });
  }

  getGfxInfo(name: string, pkg: string): Promise<GfxInfoResult> {
    return this.call("get_gfx_info", { name, package: pkg });
  }

  clearAppData(name: string, pkg: string): Promise<{ package: string; output: string }> {
    return this.call("clear_app_data", { name, package: pkg });
  }

  openUrl(name: string, url: string, pkg?: string): Promise<{ url: string; output: string }> {
    return this.call("open_url", pkg ? { name, url, package: pkg } : { name, url });
  }

  setAppPermission(
    name: string,
    pkg: string,
    permission: string,
    granted: boolean,
  ): Promise<{ package: string; permission: string; granted: boolean }> {
    return this.call("set_app_permission", { name, package: pkg, permission, granted });
  }

  setOrientation(
    name: string,
    mode: "auto" | "portrait" | "landscape" | "reverse_portrait" | "reverse_landscape",
  ): Promise<{ name: string; orientation: string }> {
    return this.call("set_orientation", { name, mode });
  }

  setDarkMode(
    name: string,
    mode: "yes" | "no" | "auto",
  ): Promise<{ name: string; dark_mode: string; output: string }> {
    return this.call("set_dark_mode", { name, mode });
  }

  setAnimationScale(
    name: string,
    scale: number,
  ): Promise<{ name: string; animation_scale: number }> {
    return this.call("set_animation_scale", { name, scale });
  }

  startScreenRecording(
    params: StartScreenRecordingParams,
  ): Promise<StartScreenRecordingResult> {
    return this.call("start_screen_recording", { ...params });
  }

  stopScreenRecording(
    params: StopScreenRecordingParams,
  ): Promise<StopScreenRecordingResult> {
    return this.call("stop_screen_recording", { ...params });
  }

  getResourceUsage(name?: string): Promise<GetResourceUsageResult> {
    return this.call("get_resource_usage", name ? { name } : {});
  }

  inspectStorage(): Promise<StorageReport> {
    return this.call("inspect_storage");
  }

  pruneSnapshots(name?: string): Promise<unknown> {
    return this.call("prune_snapshots", name ? { name } : {});
  }

  cleanTmp(): Promise<{ freed_bytes: number }> {
    return this.call("clean_tmp");
  }

  getAuditLog(limit = 50): Promise<AuditEntry[]> {
    return this.call("get_audit_log", { limit });
  }

  executeAdbCommand(name: string, args: string[]): Promise<{ output: string }> {
    return this.call("execute_adb_command", { name, args });
  }

  private handleData(chunk: string): void {
    this.buffer += chunk;
    let idx = this.buffer.indexOf("\n");
    while (idx !== -1) {
      const line = this.buffer.slice(0, idx).trim();
      this.buffer = this.buffer.slice(idx + 1);
      if (line.length > 0) {
        this.handleLine(line);
      }
      idx = this.buffer.indexOf("\n");
    }
  }

  private handleLine(line: string): void {
    let resp: RpcResponse;
    try {
      resp = JSON.parse(line) as RpcResponse;
    } catch {
      return;
    }

    if (resp.id === null || resp.id === undefined) {
      return;
    }

    const entry = this.pending.get(resp.id);
    if (!entry) {
      return;
    }

    this.pending.delete(resp.id);
    if (entry.timer) {
      clearTimeout(entry.timer);
    }

    if (resp.error) {
      entry.reject(new AndromedaRpcError(resp.error.code, resp.error.message));
    } else {
      entry.resolve(resp.result);
    }
  }

  private rejectAllPending(err: Error): void {
    for (const [id, entry] of this.pending.entries()) {
      this.pending.delete(id);
      if (entry.timer) {
        clearTimeout(entry.timer);
      }
      entry.reject(err);
    }
  }
}

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}
