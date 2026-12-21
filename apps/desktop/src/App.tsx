import type {
  AuditEntry,
  DoctorReport,
  GetResourceUsageResult,
  ManagedDeviceView,
  StorageReport,
} from "@andromeda/shared";
import { Blocks, HardDrive, Smartphone, Terminal } from "lucide-react";
import { useCallback, useEffect, useState } from "react";

import {
  type AndromedaConfigView,
  desktopApi,
  getWorkspacePaths,
  isTauriRuntime,
  subscribeDaemonEvents,
  type WorkspacePathsInfo,
} from "./api";
import { ActionDock } from "./components/ActionDock";
import { PhoneModelCard, SHELF_MODELS, type ShelfModelSpec } from "./components/PhoneModelCard";
import { CliGuideView, DoctorPathsView, McpSetupView } from "./components/Views";
import { formatRamMb } from "./utils/format";

type NavTab = "shelf" | "mcp" | "cli" | "doctor";

export function App() {
  const [tab, setTab] = useState<NavTab>("shelf");
  const [selectedModelId, setSelectedModelId] = useState<string>("lean-a15");
  const [selectedCustomName, setSelectedCustomName] = useState<string>("");
  const [devices, setDevices] = useState<ManagedDeviceView[]>([]);
  const [hostFreeMb, setHostFreeMb] = useState<number | null>(null);
  const [hostTotalMb, setHostTotalMb] = useState<number | null>(null);
  const [usage, setUsage] = useState<GetResourceUsageResult | null>(null);
  const [doctor, setDoctor] = useState<DoctorReport | null>(null);
  const [config, setConfig] = useState<AndromedaConfigView | null>(null);
  const [storage, setStorage] = useState<StorageReport | null>(null);
  const [audit, setAudit] = useState<AuditEntry[]>([]);
  const [paths, setPaths] = useState<WorkspacePathsInfo>({
    mcp_cli_path: "d:\\Andromeda\\packages\\mcp\\dist\\src\\cli.js",
    daemon_bin_path: "d:\\Andromeda\\target\\debug\\andromed.exe",
    repo_root: "d:\\Andromeda",
  });
  const [headlessMode, setHeadlessMode] = useState(false);
  const [ignoreGuardrail, setIgnoreGuardrail] = useState(false);
  const [playstoreEnabled, setPlaystoreEnabled] = useState(true);
  const [busy, setBusy] = useState<string | null>(null);
  const [banner, setBanner] = useState<{ kind: "info" | "error"; text: string } | null>(null);

  const activeSpec = SHELF_MODELS.find((m) => m.id === selectedModelId) ?? SHELF_MODELS[0];
  const activeDeviceName =
    activeSpec.id === "custom"
      ? selectedCustomName || devices[0]?.name || ""
      : activeSpec.targetAvdName;

  const refreshCore = useCallback(async () => {
    const p = await getWorkspacePaths();
    setPaths(p);

    if (!isTauriRuntime()) {
      setDevices([
        {
          name: "andromeda_lean_a15",
          state: "frozen",
          model: "pixel_9",
          api_level: 35,
          ram_mb: 1536,
          disk_bytes: 625 * 1024 * 1024,
          serial: null,
          pid: null,
          idle_seconds: null,
          has_snapshot: true,
        },
        {
          name: "andromeda_pixel_a15",
          state: "stopped",
          model: "pixel_9",
          api_level: 35,
          ram_mb: 2048,
          disk_bytes: 1807 * 1024 * 1024,
          serial: null,
          pid: null,
          idle_seconds: null,
          has_snapshot: false,
        },
      ]);
      setHostFreeMb(2400);
      setHostTotalMb(7488);
      return;
    }

    try {
      const [devs, res, cfg] = await Promise.all([
        desktopApi.listDevices(),
        desktopApi.getResourceUsage(activeDeviceName || undefined),
        desktopApi.getConfig(),
      ]);
      setDevices(devs);
      setHostFreeMb(res.host.available_mb);
      setHostTotalMb(res.host.total_mb);
      setUsage(res);
      setConfig(cfg);
      if (!selectedCustomName && devs.length > 0) {
        setSelectedCustomName(devs[0].name);
      }
    } catch (err) {
      setBanner({
        kind: "error",
        text: err instanceof Error ? err.message : String(err),
      });
    }
  }, [activeDeviceName, selectedCustomName]);

  const refreshAux = useCallback(async () => {
    if (!isTauriRuntime()) return;
    try {
      if (tab === "mcp") {
        setAudit(await desktopApi.getAuditLog(40));
      } else if (tab === "doctor") {
        const [doc, st] = await Promise.all([
          desktopApi.getDoctor(),
          desktopApi.inspectStorage(),
        ]);
        setDoctor(doc);
        setStorage(st);
      }
    } catch (err) {
      setBanner({
        kind: "error",
        text: err instanceof Error ? err.message : String(err),
      });
    }
  }, [tab]);

  useEffect(() => {
    void refreshCore();
    const timer = setInterval(() => {
      void refreshCore();
    }, 6000);
    return () => clearInterval(timer);
  }, [refreshCore]);

  useEffect(() => {
    void refreshAux();
  }, [refreshAux]);

  useEffect(() => {
    if (!banner || banner.kind !== "info") return;
    const t = setTimeout(() => setBanner(null), 4000);
    return () => clearTimeout(t);
  }, [banner]);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    void subscribeDaemonEvents(() => {
      void refreshCore();
    }).then((fn) => {
      unlisten = fn;
    });
    return () => unlisten?.();
  }, [refreshCore]);

  const runAction = async (tag: string, okMsg: string, fn: () => Promise<unknown>) => {
    setBusy(tag);
    setBanner(null);
    try {
      await fn();
      setBanner({ kind: "info", text: okMsg });
      await refreshCore();
      await refreshAux();
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      if (msg.includes("Emulator window was closed before boot completed")) {
        setBanner({ kind: "info", text: "Emulator window closed." });
        await refreshCore();
        await refreshAux();
      } else {
        setBanner({ kind: "error", text: msg });
      }
    } finally {
      setBusy(null);
    }
  };

  const runningCount = devices.filter((d) => d.state === "running" || d.state === "booting").length;
  const hostUsedPct =
    hostFreeMb !== null && hostTotalMb !== null && hostTotalMb > 0
      ? Math.round(((hostTotalMb - hostFreeMb) / hostTotalMb) * 100)
      : null;

  const pageMeta: Record<NavTab, { title: string; subtitle: string }> = {
    shelf: {
      title: "Device Models",
      subtitle: "Select a tuned Android profile to launch as a separate window or run headlessly.",
    },
    mcp: {
      title: "MCP Setup & Activity",
      subtitle: "Connect AI coding agents to your live virtual devices and inspect their actions.",
    },
    cli: {
      title: "CLI Guide",
      subtitle: "User commands for controlling the same shared devices from any terminal.",
    },
    doctor: {
      title: "Storage & Setup",
      subtitle: "Check hardware acceleration, SDK paths, and reclaim snapshot disk space.",
    },
  };

  return (
    <div className="app-layout">
      <div className="noise-layer" aria-hidden="true" />

      <aside className="sidebar" aria-label="Primary navigation">
        <div className="sidebar-brand">
          <div className="brand-mark" aria-hidden="true">
            <svg viewBox="0 0 28 28">
              <circle cx="14" cy="14" r="9" fill="none" stroke="#f1efe9" strokeWidth="2" />
              <circle cx="20" cy="8" r="2.5" fill="#a3e635" />
            </svg>
          </div>
          <div>
            <div className="brand-name">ANDROMEDA</div>
            <div className="brand-tag">A little lighter.</div>
          </div>
        </div>

        <nav className="sidebar-nav">
          {(
            [
              ["shelf", "Models", Smartphone],
              ["mcp", "MCP Setup", Blocks],
              ["cli", "CLI Guide", Terminal],
              ["doctor", "Storage & Setup", HardDrive],
            ] as const
          ).map(([id, label, Icon]) => (
            <button
              key={id}
              type="button"
              className={`side-link ${tab === id ? "is-active" : ""}`}
              onClick={() => setTab(id)}
            >
              <Icon size={16} />
              <span>{label}</span>
            </button>
          ))}
        </nav>

        <div className="sidebar-footer">
          <div className="side-stat">
            <div className="side-stat-head mono">
              <span>HOST FREE RAM</span>
              <strong>{hostFreeMb !== null ? formatRamMb(hostFreeMb) : "—"}</strong>
            </div>
            <div className="ram-track">
              <div
                className="ram-fill"
                style={{ width: `${hostUsedPct !== null ? Math.min(100, hostUsedPct) : 0}%` }}
              />
            </div>
          </div>

          <div className="side-daemon mono">
            <span className={`daemon-dot ${runningCount > 0 ? "live" : ""}`} />
            <span>
              {isTauriRuntime() ? "daemon" : "preview"} · {runningCount} running
            </span>
          </div>
        </div>
      </aside>

      <div className="content-pane">
        <header className="page-header">
          <div>
            <div className="eyebrow mono">/ ANDROID VIRTUALIZATION · 2026</div>
            <h1 className="page-title">{pageMeta[tab].title}</h1>
            <p className="page-sub">{pageMeta[tab].subtitle}</p>
          </div>
          {tab === "shelf" && (
            <div className="header-badge mono">
              <span>{devices.length} AVDs</span>
              <span>·</span>
              <span>{runningCount} LIVE</span>
            </div>
          )}
        </header>

        {banner && (
          <div className={`toast-bar ${banner.kind}`} role="status">
            <span>{banner.text}</span>
            <button type="button" onClick={() => setBanner(null)}>
              Dismiss
            </button>
          </div>
        )}

        <main className="main-stage">
          {tab === "shelf" && (
            <div className="shelf-backdrop-wrap">
              <div className="shelf-watermark" aria-hidden="true">
                LIGHTER
              </div>
              <div className="phone-shelf">
                {SHELF_MODELS.map((spec) => {
                  const dev =
                    spec.id === "custom"
                      ? devices.find((d) => d.name === selectedCustomName) ?? devices[0]
                      : devices.find((d) => d.name === spec.targetAvdName);
                  return (
                    <PhoneModelCard
                      key={spec.id}
                      spec={spec}
                      device={dev}
                      selected={selectedModelId === spec.id}
                      onSelect={() => setSelectedModelId(spec.id)}
                    />
                  );
                })}
              </div>

              <ActionDock
                spec={activeSpec}
                devices={devices}
                selectedCustomName={selectedCustomName}
                onSelectCustomName={setSelectedCustomName}
                metrics={usage?.device ?? null}
                busy={busy}
                headlessMode={headlessMode}
                onToggleHeadless={setHeadlessMode}
                ignoreGuardrail={ignoreGuardrail}
                onToggleIgnoreGuardrail={setIgnoreGuardrail}
                playstoreEnabled={playstoreEnabled}
                onTogglePlaystore={(runningName, enabled) => {
                  if (!runningName) {
                    setPlaystoreEnabled(enabled);
                    setBanner({
                      kind: "info",
                      text: `Play Store will be ${enabled ? "enabled" : "paused"} when Pixel A15 launches.`,
                    });
                    return;
                  }
                  void runAction(
                    "playstore",
                    `Play Store ${enabled ? "enabled" : "paused"} on '${runningName}'`,
                    async () => {
                      await desktopApi.setPlaystoreEnabled(runningName, enabled);
                      setPlaystoreEnabled(enabled);
                    },
                  );
                }}
                lowHostRamWarning={
                  hostFreeMb !== null &&
                  config !== null &&
                  hostFreeMb < config.host_guardrails.min_host_free_ram_mb
                    ? `Low RAM (${formatRamMb(hostFreeMb)} < ${formatRamMb(config.host_guardrails.min_host_free_ram_mb)})`
                    : null
                }
                onStart={(name) =>
                  void runAction("start", `Started '${name}'`, () =>
                    desktopApi.startDevice({
                      name,
                      headless: headlessMode,
                      snapshot: true,
                      ignore_guardrail: ignoreGuardrail,
                      ...(activeSpec.hasPlayStore ? { playstore_enabled: playstoreEnabled } : {}),
                    }),
                  )
                }
                onCreateAndStart={(spec) =>
                  void runAction("start", `Created and started '${spec.targetAvdName}'`, async () => {
                    await desktopApi.createDevice({
                      name: spec.targetAvdName,
                      profile: spec.id,
                    });
                    await desktopApi.startDevice({
                      name: spec.targetAvdName,
                      headless: headlessMode,
                      snapshot: true,
                      ignore_guardrail: ignoreGuardrail,
                      ...(spec.hasPlayStore ? { playstore_enabled: playstoreEnabled } : {}),
                    });
                  })
                }
                onCreateCustom={(params) =>
                  void runAction("create", `Created AVD '${params.name}'`, async () => {
                    await desktopApi.createDevice(params);
                    setSelectedCustomName(params.name);
                  })
                }
                onFreeze={(name) =>
                  void runAction("freeze", `Froze '${name}' (0 MB RAM)`, () =>
                    desktopApi.freezeDevice(name),
                  )
                }
                onStop={(name) =>
                  void runAction("stop", `Stopped '${name}'`, () =>
                    desktopApi.stopDevice(name, false),
                  )
                }
                onDelete={(name) =>
                  void runAction("delete", `Deleted '${name}'`, () =>
                    desktopApi.deleteDevice(name),
                  )
                }
              />
            </div>
          )}

          {tab === "mcp" && (
            <McpSetupView
              paths={paths}
              config={config}
              audit={audit}
              onRefreshAudit={() => void refreshAux()}
            />
          )}

          {tab === "cli" && <CliGuideView />}

          {tab === "doctor" && (
            <DoctorPathsView
              doctor={doctor}
              config={config}
              storage={storage}
              busy={busy}
              onRefresh={() => void refreshAux()}
              onCleanTmp={() =>
                void runAction("clean", "Cleaned temporary emulator caches", () =>
                  desktopApi.cleanTmp(),
                )
              }
              onPruneSnapshots={() =>
                void runAction("prune", "Pruned Quickboot snapshots", () =>
                  desktopApi.pruneSnapshots(),
                )
              }
            />
          )}
        </main>
      </div>
    </div>
  );
}

export default App;

