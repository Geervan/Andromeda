import type { AuditEntry, DoctorReport, StorageReport } from "@andromeda/shared";
import {
  Check,
  Copy,
  Cpu,
  FolderOpen,
  RefreshCw,
  Save,
  Shield,
  Sparkles,
  Terminal,
  Trash2,
} from "lucide-react";
import { useEffect, useState } from "react";

import {
  type AndromedaConfigView,
  type DownloadProgressInfo,
  formatDownloadProgress,
  type WorkspacePathsInfo,
} from "../api";
import { formatRamMb, formatStorageBytes } from "../utils/format";

function CopyButton({ text, label = "Copy" }: { text: string; label?: string }) {
  const [copied, setCopied] = useState(false);
  return (
    <button
      type="button"
      className="btn-copy mono"
      onClick={() => {
        void navigator.clipboard.writeText(text);
        setCopied(true);
        setTimeout(() => setCopied(false), 1600);
      }}
    >
      {copied ? <Check size={13} /> : <Copy size={13} />}
      {copied ? "Copied" : label}
    </button>
  );
}

export function McpSetupView({
  paths,
  config,
  audit,
  busy,
  onToggleRawAdb,
  onRefreshAudit,
}: {
  paths: WorkspacePathsInfo;
  config: AndromedaConfigView | null;
  audit: AuditEntry[];
  busy: string | null;
  onToggleRawAdb: (enabled: boolean) => void;
  onRefreshAudit: () => void;
}) {
  const [clientTab, setClientTab] = useState<"claude" | "gemini" | "codex" | "cursor" | "other">(
    "claude",
  );

  const mcpSnippet = JSON.stringify(
    {
      mcpServers: {
        andromeda: paths.is_bundled_mcp
          ? {
              command: "node",
              args: [paths.mcp_cli_path],
            }
          : paths.is_dev_repo
            ? {
                command: "node",
                args: [paths.mcp_cli_path],
                env: {
                  ANDROMEDA_DAEMON_BIN: paths.daemon_bin_path,
                },
              }
            : {
                command: "andromeda-mcp",
              },
      },
    },
    null,
    2,
  );

  const agentPrompt = [
    `Add the "andromeda" stdio MCP server to my MCP configuration so you can launch Android emulators, install APKs, tap UI elements, capture screenshots, and read logs.`,
    ``,
    `Server config:`,
    mcpSnippet,
    ``,
    `Once added, verify the connection by calling \`list_devices\` and \`list_profiles\`.`,
  ].join("\n");

  const isPromptTab = clientTab === "other";

  const clientTabs: Array<{ id: typeof clientTab; label: string }> = [
    { id: "claude", label: "Claude" },
    { id: "gemini", label: "Gemini" },
    { id: "codex", label: "Codex" },
    { id: "cursor", label: "Cursor" },
    { id: "other", label: "Any Other Agent" },
  ];

  const clientHints: Record<typeof clientTab, string> = {
    claude: "Paste into ~/.claude.json or project .mcp.json (Claude Code)",
    gemini: "Paste into ~/.gemini/settings.json (Gemini CLI)",
    codex: "Register stdio command in ~/.codex/config.toml or MCP settings",
    cursor: "Paste into .cursor/mcp.json (Cursor)",
    other:
      "Copy & paste this prompt into Antigravity, Windsurf, Cline, Copilot, Zed, or any coding agent",
  };

  return (
    <div className="panel-grid mcp-grid">
      <div className="panel-card mcp-card">
        <div className="panel-head">
          <div>
            <h3>Connect Your AI Coding Agent</h3>
            <p className="muted">
              Let Claude Code, Gemini CLI, Codex, Cursor, or any MCP agent install APKs, tap UI,
              record clips, and read logs on your live device.
            </p>
          </div>
          <CopyButton
            text={isPromptTab ? agentPrompt : mcpSnippet}
            label={isPromptTab ? "Copy Prompt" : "Copy JSON"}
          />
        </div>

        <div className="pill-tabs">
          {clientTabs.map((t) => (
            <button
              key={t.id}
              type="button"
              className={`pill-tab ${clientTab === t.id ? "active" : ""}`}
              onClick={() => setClientTab(t.id)}
            >
              {t.label}
            </button>
          ))}
        </div>

        <p className="hint-line mono">{clientHints[clientTab]}</p>
        <pre className="code-block mono">{isPromptTab ? agentPrompt : mcpSnippet}</pre>

        <div className="tier-row">
          <span className="tier-pill">
            <Shield size={13} /> Permissions:{" "}
            <strong>{config?.mcp_security.enabled_tiers.join(", ") ?? "observe, interact"}</strong>
          </span>
          <label className="tier-pill toggle-pill">
            <input
              type="checkbox"
              disabled={busy !== null || !config}
              checked={Boolean(config?.mcp_security.allow_raw_adb)}
              onChange={(e) => onToggleRawAdb(e.target.checked)}
            />
            <span>
              Raw ADB Shell:{" "}
              <strong>{config?.mcp_security.allow_raw_adb ? "Enabled" : "Blocked (Safe)"}</strong>
            </span>
          </label>
        </div>
      </div>

      <div className="panel-card mcp-card">
        <div className="panel-head">
          <div>
            <h3>Recent Agent Activity</h3>
            <p className="muted">Every app action or blocked command run by an AI agent</p>
          </div>
          <button type="button" className="btn-copy mono" onClick={onRefreshAudit}>
            <RefreshCw size={13} /> Refresh
          </button>
        </div>

        {audit.length === 0 ? (
          <p className="empty-note">No AI agent actions recorded yet.</p>
        ) : (
          <div className="audit-list mono">
            {[...audit].reverse().map((entry, idx) => (
              <div key={`${entry.timestamp_ms}-${idx}`} className="audit-row">
                <div className="audit-row-top">
                  <span className={`audit-badge ${entry.allowed ? "ok" : "blocked"}`}>
                    {entry.allowed ? "ALLOW" : "BLOCK"}
                  </span>
                  <span className="audit-method">{entry.method}</span>
                  <span className="audit-caller">({entry.caller})</span>
                  <span className="audit-dev">{entry.device ?? "global"}</span>
                </div>
                {entry.detail !== "ok" && (
                  <div className="audit-detail" title={entry.detail}>
                    {entry.detail}
                  </div>
                )}
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}

export function CliGuideView({
  busy,
  onInstallCliPath,
}: {
  busy: string | null;
  onInstallCliPath: () => void;
}) {
  const sections = [
    {
      title: "Setup & Devices",
      items: [
        {
          cmd: "andromeda doctor",
          desc: "Verify Android SDK, ADB, hardware acceleration, and free host RAM",
        },
        {
          cmd: "andromeda profiles",
          desc: "List built-in device models (lean-a16, lean-a15, pixel-a15)",
        },
        {
          cmd: "andromeda create my_phone --profile lean-a15",
          desc: "Create a new virtual device from a tuned profile",
        },
        {
          cmd: "andromeda list",
          desc: "Show your saved virtual devices and disk usage",
        },
      ],
    },
    {
      title: "Start, Freeze & Play Store",
      items: [
        {
          cmd: "andromeda daemon up my_phone",
          desc: "Start device in the background (add --windowed to open its window)",
        },
        {
          cmd: "andromeda daemon freeze my_phone",
          desc: "Save instant Quickboot state and free 100% of host RAM",
        },
        {
          cmd: "andromeda daemon down my_phone",
          desc: "Shut down the device cleanly",
        },
        {
          cmd: "andromeda daemon playstore off my_phone",
          desc: "Pause Google Play Store background tasks (use 'on' to re-enable)",
        },
        {
          cmd: "andromeda daemon status",
          desc: "Check which devices are running or frozen",
        },
      ],
    },
  ];

  return (
    <div className="panel-card">
      <div className="panel-head">
        <div>
          <h3>CLI & Terminal Guide</h3>
          <p className="muted">
            Prefer the terminal? These commands control the exact same live devices as Desktop and
            MCP.
          </p>
        </div>
        <div className="dock-buttons">
          <button
            type="button"
            className="btn-accent"
            disabled={busy !== null}
            onClick={onInstallCliPath}
          >
            <Terminal size={13} />
            {busy === "install-cli" ? "Adding to PATH..." : "Add CLI to PATH"}
          </button>
        </div>
      </div>

      <div className="cli-sections">
        {sections.map((sec) => (
          <div key={sec.title} className="cli-section">
            <h4>{sec.title}</h4>
            {sec.items.map((item) => (
              <div key={item.cmd} className="cli-row">
                <div className="cli-text">
                  <code className="mono">{item.cmd}</code>
                  <span>{item.desc}</span>
                </div>
                <CopyButton text={item.cmd} />
              </div>
            ))}
          </div>
        ))}
      </div>
    </div>
  );
}

export function DoctorPathsView({
  doctor,
  config,
  storage,
  busy,
  downloadProgress,
  onSaveConfig,
  onBootstrapSdk,
  onPruneSnapshots,
  onCleanTmp,
  onRefresh,
}: {
  doctor: DoctorReport | null;
  config: AndromedaConfigView | null;
  storage: StorageReport | null;
  busy: string | null;
  downloadProgress: DownloadProgressInfo | null;
  onSaveConfig: (params: {
    data_dir: string;
    sdk_dir: string;
    adb_path: string;
    extra_avd_dirs: string[];
    min_host_free_ram_mb: number;
    idle_freeze_seconds: number;
  }) => void;
  onBootstrapSdk: () => void;
  onPruneSnapshots: () => void;
  onCleanTmp: () => void;
  onRefresh: () => void;
}) {
  const [dataDir, setDataDir] = useState(config?.paths.data_dir ?? "");
  const [sdkDir, setSdkDir] = useState(config?.paths.sdk_dir ?? "");
  const [adbPath, setAdbPath] = useState(config?.paths.adb_path ?? "");
  const [extraAvdDirs, setExtraAvdDirs] = useState((config?.paths.extra_avd_dirs ?? []).join("; "));
  const [minFreeMb, setMinFreeMb] = useState(config?.host_guardrails.min_host_free_ram_mb ?? 1200);
  const [idleSec, setIdleSec] = useState(config?.host_guardrails.idle_freeze_seconds ?? 0);

  useEffect(() => {
    if (!config) return;
    setDataDir(config.paths.data_dir);
    setSdkDir(config.paths.sdk_dir);
    setAdbPath(config.paths.adb_path);
    setExtraAvdDirs((config.paths.extra_avd_dirs ?? []).join("; "));
    setMinFreeMb(config.host_guardrails.min_host_free_ram_mb);
    setIdleSec(config.host_guardrails.idle_freeze_seconds);
  }, [config]);

  return (
    <div className="panel-grid">
      <div className="panel-card">
        <div className="panel-head">
          <div>
            <h3>Environment & Paths Setup</h3>
            <p className="muted">
              {doctor?.sdk_status?.sdk_ready === false
                ? "Android SDK not detected yet. Point to your SDK folder and save."
                : "Hardware acceleration, portable SDK paths, and 8 GB guardrails"}
            </p>
          </div>
          <button type="button" className="btn-copy mono" onClick={onRefresh}>
            <RefreshCw size={13} /> Re-check
          </button>
        </div>

        <div className="kv-list mono">
          <div>
            <span>Emulator</span>
            <strong>{doctor?.emulator_version ?? "loading..."}</strong>
          </div>
          <div>
            <span>Hypervisor</span>
            <strong>{doctor?.accel_status ?? "checking..."}</strong>
          </div>
          <div>
            <span>Host RAM</span>
            <strong>
              {doctor
                ? `${formatRamMb(doctor.host_memory.available_mb)} free / ${formatRamMb(doctor.host_memory.total_mb)} total`
                : "..."}
            </strong>
          </div>
          <div>
            <span>Images ({doctor?.host_abi ?? "x86_64"})</span>
            <strong className="image-chip-list">
              {doctor?.installed_images && doctor.installed_images.length > 0
                ? doctor.installed_images.map((s) => {
                    const parts = s.replace("system-images;", "").split(";");
                    const api = (parts[0] ?? "").replace("android-", "API ");
                    const flv =
                      parts[1] === "google_apis_playstore"
                        ? "Play"
                        : parts[1] === "google_apis"
                          ? "Google"
                          : "AOSP";
                    return (
                      <span key={s} className="image-chip" title={s}>
                        {api} {flv}
                      </span>
                    );
                  })
                : "None detected"}
            </strong>
          </div>
        </div>

        <form
          className="settings-form"
          onSubmit={(e) => {
            e.preventDefault();
            onSaveConfig({
              data_dir: dataDir,
              sdk_dir: sdkDir,
              adb_path: adbPath,
              extra_avd_dirs: extraAvdDirs
                .split(/[;,]/)
                .map((s) => s.trim())
                .filter(Boolean),
              min_host_free_ram_mb: Number(minFreeMb),
              idle_freeze_seconds: Number(idleSec),
            });
          }}
        >
          <div className="settings-row-2">
            <label>
              <span>
                <FolderOpen size={12} /> Data &amp; AVDs Folder
              </span>
              <input value={dataDir} onChange={(e) => setDataDir(e.target.value)} required />
            </label>
            <label>
              <span>Android SDK Dir</span>
              <input value={sdkDir} onChange={(e) => setSdkDir(e.target.value)} required />
            </label>
          </div>
          <label>
            <span>ADB Binary Path</span>
            <input value={adbPath} onChange={(e) => setAdbPath(e.target.value)} required />
          </label>
          <label>
            <span>Extra AVD Folders (Other Drives / Studio)</span>
            <input
              value={extraAvdDirs}
              onChange={(e) => setExtraAvdDirs(e.target.value)}
              placeholder="Optional: D:\Android\avd; E:\.android\avd"
            />
          </label>
          <div className="settings-row-2">
            <label>
              <span>Min Free Host RAM (MB)</span>
              <input
                type="number"
                min={256}
                step={1}
                value={minFreeMb}
                onChange={(e) => setMinFreeMb(Number(e.target.value))}
              />
            </label>
            <label>
              <span>Auto-Freeze Idle (sec)</span>
              <input
                type="number"
                min={0}
                step={1}
                value={idleSec}
                onChange={(e) => setIdleSec(Number(e.target.value))}
              />
            </label>
          </div>
          <div className="settings-actions">
            {doctor?.sdk_status?.sdk_ready === false && (
              <button
                type="button"
                className="btn-copy"
                disabled={busy !== null}
                onClick={onBootstrapSdk}
              >
                {busy === "bootstrap-sdk"
                  ? downloadProgress
                    ? formatDownloadProgress(downloadProgress)
                    : "Installing SDK..."
                  : "Install Android SDK (~350 MB)"}
              </button>
            )}
            <button type="submit" className="btn-accent" disabled={busy !== null || !config}>
              <Save size={14} />
              {busy === "save-config" ? "Saving..." : "Save to andromeda.toml"}
            </button>
          </div>
          {busy === "bootstrap-sdk" && downloadProgress && (
            <div className="dl-progress-track">
              <div
                className="dl-progress-fill"
                style={{
                  width: `${downloadProgress.stage === "extracting" ? 100 : (downloadProgress.percent ?? 8)}%`,
                }}
              />
            </div>
          )}
        </form>
      </div>

      <div className="panel-card">
        <div className="panel-head">
          <div>
            <h3>Storage & Snapshot Hygiene</h3>
            <p className="muted">Reclaim Quickboot snapshots or temp crashpad caches</p>
          </div>
          <div className="dock-buttons">
            <button
              type="button"
              className="btn-copy mono"
              disabled={busy !== null}
              onClick={onCleanTmp}
            >
              <Sparkles size={13} /> Clean Tmp
            </button>
            <button
              type="button"
              className="btn-copy mono"
              disabled={busy !== null}
              onClick={onPruneSnapshots}
            >
              <Trash2 size={13} /> Prune Snapshots
            </button>
          </div>
        </div>

        {storage ? (
          <>
            <div className="kv-list mono">
              <div>
                <span>AVDs Total</span>
                <strong>{formatStorageBytes(storage.avd_total_bytes)}</strong>
              </div>
              <div>
                <span>Snapshots</span>
                <strong>{formatStorageBytes(storage.snapshots_total_bytes)}</strong>
              </div>
              <div>
                <span>Logs / Tmp</span>
                <strong>
                  {formatStorageBytes(storage.logs_bytes)} / {formatStorageBytes(storage.tmp_bytes)}
                </strong>
              </div>
            </div>
            <div className="storage-devs mono">
              {storage.devices.map((d) => (
                <div key={d.name} className="storage-dev-row">
                  <span>
                    <Cpu size={12} /> {d.name}
                  </span>
                  <span>
                    {formatStorageBytes(d.total_bytes)}{" "}
                    {d.has_quickboot
                      ? `(snap ${formatStorageBytes(d.snapshots_bytes)})`
                      : "(no snap)"}
                  </span>
                </div>
              ))}
            </div>
          </>
        ) : (
          <p className="empty-note">Loading storage metrics...</p>
        )}
      </div>
    </div>
  );
}

