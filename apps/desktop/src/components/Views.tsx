import type { AuditEntry, DoctorReport, StorageReport } from "@andromeda/shared";
import { Check, Copy, Cpu, FolderOpen, RefreshCw, Shield, Sparkles, Terminal, Trash2 } from "lucide-react";
import { useState } from "react";

import type { AndromedaConfigView, WorkspacePathsInfo } from "../api";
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
  onRefreshAudit,
}: {
  paths: WorkspacePathsInfo;
  config: AndromedaConfigView | null;
  audit: AuditEntry[];
  onRefreshAudit: () => void;
}) {
  const [clientTab, setClientTab] = useState<"claude" | "gemini" | "codex" | "cursor">("claude");

  const mcpSnippet = JSON.stringify(
    {
      mcpServers: {
        andromeda: {
          command: "node",
          args: [paths.mcp_cli_path],
          env: {
            ANDROMEDA_DAEMON_BIN: paths.daemon_bin_path,
          },
        },
      },
    },
    null,
    2,
  );

  const clientHints: Record<typeof clientTab, string> = {
    claude: "Paste into ~/.claude.json or project .mcp.json (Claude Code)",
    gemini: "Paste into ~/.gemini/settings.json (Gemini CLI)",
    codex: "Register stdio command in ~/.codex/config.toml or MCP settings",
    cursor: "Paste into .cursor/mcp.json (Cursor)",
  };

  return (
    <div className="panel-grid">
      <div className="panel-card">
        <div className="panel-head">
          <div>
            <h3>Connect Your AI Coding Agent</h3>
            <p className="muted">
              Let Claude Code, Gemini CLI, Codex, or Cursor install APKs, tap UI, record clips, and
              read logs on your exact running device.
            </p>
          </div>
          <CopyButton text={mcpSnippet} label="Copy JSON" />
        </div>

        <div className="pill-tabs">
          {(["claude", "gemini", "codex", "cursor"] as const).map((t) => (
            <button
              key={t}
              type="button"
              className={`pill-tab ${clientTab === t ? "active" : ""}`}
              onClick={() => setClientTab(t)}
            >
              {t}
            </button>
          ))}
        </div>

        <p className="hint-line mono">{clientHints[clientTab]}</p>
        <pre className="code-block mono">{mcpSnippet}</pre>

        <div className="tier-row">
          <span className="tier-pill">
            <Shield size={13} /> Permissions:{" "}
            <strong>{config?.mcp_security.enabled_tiers.join(", ") ?? "observe, interact"}</strong>
          </span>
          <span className="tier-pill">
            Raw ADB Shell:{" "}
            <strong>{config?.mcp_security.allow_raw_adb ? "Enabled" : "Blocked (Safe Default)"}</strong>
          </span>
        </div>
      </div>

      <div className="panel-card">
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

export function CliGuideView() {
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
          desc: "List built-in device models (lean-a14, lean-a15, pixel-a15)",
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
        <span className="tier-pill mono">
          <Terminal size={13} /> Run `andromeda --help` for all flags
        </span>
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
  onPruneSnapshots,
  onCleanTmp,
  onRefresh,
}: {
  doctor: DoctorReport | null;
  config: AndromedaConfigView | null;
  storage: StorageReport | null;
  busy: string | null;
  onPruneSnapshots: () => void;
  onCleanTmp: () => void;
  onRefresh: () => void;
}) {
  return (
    <div className="panel-grid">
      <div className="panel-card">
        <div className="panel-head">
          <div>
            <h3>Environment Doctor</h3>
            <p className="muted">Hardware acceleration, SDK isolation, and 8 GB host guardrails</p>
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
                ? `${formatRamMb(doctor.host_memory.available_mb)} free / ${formatRamMb(doctor.host_memory.total_mb)} total (floor: ${formatRamMb(config?.host_guardrails.min_host_free_ram_mb ?? 1200)})`
                : "..."}
            </strong>
          </div>
          <div>
            <span>Auto-Freeze</span>
            <strong>{config ? `${config.host_guardrails.idle_freeze_seconds}s idle` : "..."}</strong>
          </div>
          <div>
            <span>
              <FolderOpen size={13} /> Data Root
            </span>
            <strong>{config?.paths.data_dir ?? "..."}</strong>
          </div>
          <div>
            <span>SDK Dir</span>
            <strong>{doctor?.sdk_dir ?? "..."}</strong>
          </div>
          <div>
            <span>ADB Binary</span>
            <strong>{doctor?.adb_path ?? "..."}</strong>
          </div>
        </div>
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

