export const IPC_PROTOCOL_VERSION = "1.0" as const;

export type DeviceLifecycleState =
  | "stopped"
  | "booting"
  | "running"
  | "freezing"
  | "frozen";

export type CapabilityTier = "observe" | "interact" | "admin";

export interface ManagedDeviceView {
  name: string;
  state: DeviceLifecycleState;
  model: string | null;
  api_level: number | null;
  ram_mb: number | null;
  disk_bytes: number;
  serial: string | null;
  pid: number | null;
  idle_seconds: number | null;
  has_snapshot: boolean;
  is_external?: boolean;
  optimized?: boolean;
}

export interface DeviceProfilePreset {
  id: string;
  label: string;
  description: string;
  device_model: string;
  api_level: number;
  flavor: string;
  ram_mb: number;
  cores: number;
  disk_mb: number;
  lean_peripherals: boolean;
}

export interface DeviceInfo {
  name: string;
  path: string;
  api_level: number | null;
  device_model: string | null;
  ram_mb: number | null;
  disk_bytes: number;
}

export interface HostMemoryInfo {
  total_mb: number;
  available_mb: number;
}

export interface SdkStatus {
  sdk_ready: boolean;
  emulator_found: boolean;
  adb_found: boolean;
  avdmanager_found: boolean;
  sdkmanager_found: boolean;
  missing_reason: string | null;
}

export interface DoctorReport {
  sdk_dir: string;
  adb_path: string;
  emulator_version: string;
  accel_status: string;
  host_memory: HostMemoryInfo;
  available_avds: string[];
  sdk_status?: SdkStatus;
  host_abi?: string;
  installed_images?: string[];
}

export interface ProcessMetrics {
  pid: number;
  name: string;
  private_bytes: number;
  working_set_bytes: number;
  cpu_time_ms: number;
}

export interface RuntimeMetrics {
  processes: ProcessMetrics[];
  total_private_mb: number;
  total_working_set_mb: number;
  total_cpu_time_ms: number;
  disk_bytes: number;
}

export interface StopReport {
  shutdown_duration_ms: number;
  orphan_processes: number;
  disk_bytes_after: number;
}

export interface StorageReport {
  data_dir: string;
  avd_total_bytes: number;
  snapshots_total_bytes: number;
  logs_bytes: number;
  tmp_bytes: number;
  devices: Array<{
    name: string;
    total_bytes: number;
    snapshots_bytes: number;
    has_quickboot: boolean;
  }>;
}

export interface AuditEntry {
  timestamp_ms: number;
  caller: string;
  tier: string;
  method: string;
  device: string | null;
  allowed: boolean;
  detail: string;
}

export interface DaemonEvent {
  timestamp_ms: number;
  kind: "device_state_changed" | "metrics" | string;
  device: string | null;
  payload: Record<string, unknown>;
}

export interface PingResult {
  service: string;
  version: string;
  protocol_version: string;
  pid: number;
  endpoint: string;
}

export interface StartDeviceResult {
  name: string;
  state: DeviceLifecycleState;
  serial: string | null;
  pid?: number | null;
  boot_seconds?: number;
  resumed_from_snapshot?: boolean;
  already_running?: boolean;
}

export interface StopDeviceResult {
  name: string;
  state?: DeviceLifecycleState;
  already_stopped?: boolean;
  report?: StopReport;
}

export interface TakeScreenshotResult {
  path: string;
  bytes: number;
  base64_png: string | null;
}

export interface CurrentActivityResult {
  focused_window: string | null;
  resumed_activity: string | null;
  anr_or_crash_visible: boolean;
}

export interface AppInfoResult {
  package: string;
  running: boolean;
  pids: number[];
  version_name: string | null;
  version_code: string | null;
  target_sdk: string | null;
  min_sdk: string | null;
}

export interface GfxInfoResult {
  package: string;
  summary: string[];
  raw_excerpt: string;
}

export interface StartScreenRecordingResult {
  name: string;
  recording: boolean;
  max_seconds: number;
  remote_path: string;
}

export interface StopScreenRecordingResult {
  name: string;
  path: string;
  bytes: number;
  duration_ms: number;
}

export interface GetResourceUsageResult {
  host: HostMemoryInfo;
  device: RuntimeMetrics | null;
}

export interface RpcRequest<P = Record<string, unknown>> {
  jsonrpc: "2.0";
  id: number | string | null;
  method: string;
  params: P;
  caller?: string;
}

export interface RpcResponse<R = unknown> {
  jsonrpc: "2.0";
  id: number | string | null;
  result?: R;
  error?: {
    code: number;
    message: string;
  };
}
