import type {
  AuditEntry,
  DaemonEvent,
  DeviceInfo,
  DeviceProfilePreset,
  DoctorReport,
  GetResourceUsageResult,
  ManagedDeviceView,
  PingResult,
  StartDeviceResult,
  StopDeviceResult,
  StorageReport,
} from "@andromeda/shared";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export interface WorkspacePathsInfo {
  mcp_cli_path: string;
  daemon_bin_path: string;
  repo_root: string;
  is_dev_repo: boolean;
  is_bundled_mcp?: boolean;
}

export interface StorageLocationView {
  id: string;
  label: string;
  root_path: string;
  sdk_dir: string;
  data_dir: string;
  free_bytes: number;
  total_bytes: number;
  is_system_drive: boolean;
}

export interface UpdateCheckInfo {
  current_version: string;
  latest_version: string;
  update_available: boolean;
  release_url: string;
  asset_name: string;
  asset_url: string;
}

export interface UpdateApplyReport {
  updated: boolean;
  previous_version: string;
  new_version: string;
  install_dir: string;
  files_updated: string[];
}

export interface DownloadProgressInfo {
  label: string;
  stage: string;
  downloaded_bytes: number;
  total_bytes: number | null;
  percent: number | null;
}

export function formatDownloadProgress(p: DownloadProgressInfo): string {
  const dlMb = (p.downloaded_bytes / (1024 * 1024)).toFixed(0);
  if (p.stage === "extracting") {
    return `Extracting ${p.label}...`;
  }
  if (p.total_bytes && p.total_bytes > 0) {
    const totalMb = (p.total_bytes / (1024 * 1024)).toFixed(0);
    const pct = p.percent ?? Math.min(100, Math.round((p.downloaded_bytes * 100) / p.total_bytes));
    return `${p.label}: ${dlMb} / ${totalMb} MB (${pct}%)`;
  }
  return `${p.label}: ${dlMb} MB...`;
}

export interface AndromedaConfigView {
  paths: {
    data_dir: string;
    sdk_dir: string;
    adb_path: string;
    avd_dir: string | null;
    extra_avd_dirs?: string[];
    tmp_dir: string | null;
    logs_dir: string | null;
  };
  host_guardrails: {
    min_host_free_ram_mb: number;
    max_device_ram_mb: number;
    max_device_cores: number;
    idle_freeze_seconds: number;
  };
  defaults: {
    profile: string;
    device_model: string;
    api_level: number;
    flavor: string;
    gpu_mode: string;
    headless: boolean;
    no_boot_anim: boolean;
    disable_audio: boolean;
  };
  mcp_security: {
    enabled_tiers: string[];
    allow_raw_adb: boolean;
    raw_adb_allowlist: string[];
    audit_log_path: string;
  };
}

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

export async function rpc<T = unknown>(
  method: string,
  params: Record<string, unknown> = {},
): Promise<T> {
  if (!isTauriRuntime()) {
    throw new Error("Tauri runtime unavailable in browser preview");
  }
  return invoke<T>("daemon_rpc", { method, params });
}

export async function getWorkspacePaths(): Promise<WorkspacePathsInfo> {
  if (!isTauriRuntime()) {
    return {
      mcp_cli_path: "d:\\Andromeda\\packages\\mcp\\dist\\src\\cli.js",
      daemon_bin_path: "d:\\Andromeda\\target\\debug\\andromed.exe",
      repo_root: "d:\\Andromeda",
      is_dev_repo: true,
    };
  }
  return invoke<WorkspacePathsInfo>("get_workspace_paths");
}

export async function installCliToPath(): Promise<{
  dir: string;
  added: boolean;
  already_present: boolean;
}> {
  if (!isTauriRuntime()) {
    return { dir: "d:\\Andromeda\\release-bundle", added: true, already_present: false };
  }
  return invoke("install_cli_to_path");
}

export async function getAppVersion(): Promise<string> {
  if (!isTauriRuntime()) {
    return "0.1.0";
  }
  return invoke<string>("get_app_version");
}

export async function checkAppUpdate(): Promise<UpdateCheckInfo> {
  if (!isTauriRuntime()) {
    return {
      current_version: "0.1.0",
      latest_version: "0.1.0",
      update_available: false,
      release_url: "",
      asset_name: "",
      asset_url: "",
    };
  }
  return invoke<UpdateCheckInfo>("check_app_update");
}

export async function installAppUpdate(): Promise<UpdateApplyReport> {
  if (!isTauriRuntime()) {
    throw new Error("Tauri runtime unavailable in browser preview");
  }
  return invoke<UpdateApplyReport>("install_app_update");
}

export async function subscribeDaemonEvents(
  handler: (event: DaemonEvent) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  return listen<DaemonEvent>("andromeda://daemon-event", (ev) => {
    handler(ev.payload);
  });
}

export const desktopApi = {
  ping: () => rpc<PingResult>("ping"),
  getDoctor: () => rpc<DoctorReport>("get_doctor"),
  listStorageLocations: () => rpc<StorageLocationView[]>("list_storage_locations"),
  getConfig: () => rpc<AndromedaConfigView>("get_config"),
  updateConfig: (params: {
    data_dir?: string;
    sdk_dir?: string;
    adb_path?: string;
    extra_avd_dirs?: string[];
    min_host_free_ram_mb?: number;
    idle_freeze_seconds?: number;
    allow_raw_adb?: boolean;
  }) => rpc<{ config: AndromedaConfigView; saved_path: string }>("update_config", params),
  installProfileImage: (apiLevel: number, flavor: string) =>
    rpc<{ installed: string }>("install_profile_image", { api_level: apiLevel, flavor }),
  bootstrapSdk: () =>
    rpc<{
      platform_tools_downloaded: boolean;
      emulator_downloaded: boolean;
      adb_path: string;
      emulator_path: string;
    }>("bootstrap_sdk"),
  listProfiles: () => rpc<DeviceProfilePreset[]>("list_profiles"),
  listDevices: () => rpc<ManagedDeviceView[]>("list_devices"),
  createDevice: (params: {
    name: string;
    profile?: string;
    model?: string;
    api_level?: number;
    flavor?: string;
    ram_mb?: number;
    cores?: number;
    disk_mb?: number;
  }) => rpc<DeviceInfo>("create_device", params),
  deleteDevice: (name: string) => rpc<{ deleted: string }>("delete_device", { name }),
  startDevice: (params: {
    name: string;
    headless?: boolean;
    snapshot?: boolean;
    ignore_guardrail?: boolean;
    playstore_enabled?: boolean;
  }) => rpc<StartDeviceResult>("start_device", params),
  stopDevice: (name: string, preserveSnapshot = false) =>
    rpc<StopDeviceResult>("stop_device", { name, preserve_snapshot: preserveSnapshot }),
  freezeDevice: (name: string) => rpc<StopDeviceResult>("freeze_device", { name }),
  setPlaystoreEnabled: (name: string, enabled: boolean) =>
    rpc<{ name: string; playstore_enabled: boolean }>("set_playstore_enabled", {
      name,
      enabled,
    }),
  optimizeDevice: (name: string, keepPlaystore = true, ignoreGuardrail = false) =>
    rpc<{ name: string; optimized: boolean; changed: number; booted_headless: boolean }>(
      "optimize_device",
      {
        name,
        keep_playstore: keepPlaystore,
        ignore_guardrail: ignoreGuardrail,
      },
    ),
  unoptimizeDevice: (name: string, ignoreGuardrail = false) =>
    rpc<{ name: string; optimized: boolean; changed: number; booted_headless: boolean }>(
      "unoptimize_device",
      {
        name,
        ignore_guardrail: ignoreGuardrail,
      },
    ),
  getResourceUsage: (name?: string) =>
    rpc<GetResourceUsageResult>("get_resource_usage", name ? { name } : {}),
  inspectStorage: () => rpc<StorageReport>("inspect_storage"),
  pruneSnapshots: (name?: string) =>
    rpc<{ pruned_bytes: number }>("prune_snapshots", name ? { name } : {}),
  cleanTmp: () => rpc<{ freed_bytes: number }>("clean_tmp"),
  getAuditLog: (limit = 40) => rpc<AuditEntry[]>("get_audit_log", { limit }),
};

