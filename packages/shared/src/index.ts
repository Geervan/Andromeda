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
}

export interface HostMemoryInfo {
  total_mb: number;
  available_mb: number;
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

