import type {
  AuditEntry,
  DoctorReport,
  GetResourceUsageResult,
  ManagedDeviceView,
  StorageReport,
} from "@andromeda/shared";
import { Blocks, ChevronLeft, ChevronRight, HardDrive, Smartphone, Terminal } from "lucide-react";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import {
  type AndromedaConfigView,
  desktopApi,
  type DownloadProgressInfo,
  formatDownloadProgress,
  getWorkspacePaths,
  installCliToPath,
  isTauriRuntime,
  subscribeDaemonEvents,
  type WorkspacePathsInfo,
} from "./api";
import { ActionDock } from "./components/ActionDock";
import {
  buildPinnedCardSpec,
  PhoneModelCard,
  SHELF_MODELS,
  type ShelfModelSpec,
} from "./components/PhoneModelCard";
import { CliGuideView, DoctorPathsView, McpSetupView } from "./components/Views";
import { formatRamMb } from "./utils/format";

type NavTab = "shelf" | "mcp" | "cli" | "doctor";

const PINNED_STORAGE_KEY = "andromeda.pinned_custom_avds.v1";
const PRESET_AVD_NAMES = new Set([
  "andromeda_lean_a16",
  "andromeda_lean_a15",
  "andromeda_pixel_a15",
]);

function loadPinnedNames(): string[] {
  try {
    const raw = localStorage.getItem(PINNED_STORAGE_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed)
      ? parsed.filter((x): x is string => typeof x === "string" && !PRESET_AVD_NAMES.has(x))
      : [];
  } catch {
    return [];
  }
}

export function App() {
  const [tab, setTab] = useState<NavTab>("shelf");
  const [selectedModelId, setSelectedModelId] = useState<string>("lean-a16");
  const [selectedCustomName, setSelectedCustomName] = useState<string>("");
  const [pinnedNames, setPinnedNames] = useState<string[]>(() => loadPinnedNames());
  const shelfRef = useRef<HTMLDivElement | null>(null);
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
    is_dev_repo: true,
  });
  const [headlessMode, setHeadlessMode] = useState(false);
  const [ignoreGuardrail, setIgnoreGuardrail] = useState(false);
  const [playstoreEnabled, setPlaystoreEnabled] = useState(true);
  const [busy, setBusy] = useState<string | null>(null);
  const [downloadProgress, setDownloadProgress] = useState<DownloadProgressInfo | null>(null);
  const [banner, setBanner] = useState<{ kind: "info" | "error"; text: string } | null>(null);

  const shelfCards = useMemo(() => {
    const presets = SHELF_MODELS.filter((m) => m.id !== "custom");
    const customTemplate = SHELF_MODELS.find((m) => m.id === "custom")!;
    const pinnedCards = pinnedNames
      .map((name) => devices.find((d) => d.name === name))
      .filter((d): d is ManagedDeviceView => Boolean(d))
      .map((dev, idx) => buildPinnedCardSpec(dev, presets.length + idx + 1));
    return [
      ...presets,
      ...pinnedCards,
      {
        ...customTemplate,
        num: String(presets.length + pinnedCards.length + 1).padStart(2, "0"),
      },
    ];
  }, [devices, pinnedNames]);

  const activeSpec = shelfCards.find((m) => m.id === selectedModelId) ?? shelfCards[0];
  const activeDeviceName =
    activeSpec.id === "custom"
      ? selectedCustomName || devices[0]?.name || ""
      : activeSpec.targetAvdName;

  const pinCustomAvd = useCallback((name: string) => {
    if (!name || PRESET_AVD_NAMES.has(name)) return;
    setPinnedNames((prev) => {
      if (prev.includes(name)) return prev;
      const next = [...prev, name];
      try {
        localStorage.setItem(PINNED_STORAGE_KEY, JSON.stringify(next));
      } catch {}
      return next;
    });
    setSelectedModelId(`pinned:${name}`);
    setTimeout(() => {
      shelfRef.current?.scrollBy({ left: 260, behavior: "smooth" });
    }, 60);
  }, []);

  const unpinCustomAvd = useCallback((name: string) => {
    setPinnedNames((prev) => {
      const next = prev.filter((n) => n !== name);
      try {
        localStorage.setItem(PINNED_STORAGE_KEY, JSON.stringify(next));
      } catch {}
      return next;
    });
    setSelectedModelId((curr) => (curr === `pinned:${name}` ? "custom" : curr));
  }, []);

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
      const [devs, res, cfg, doc] = await Promise.all([
        desktopApi.listDevices(),
        desktopApi.getResourceUsage(activeDeviceName || undefined),
        desktopApi.getConfig(),
        desktopApi.getDoctor(),
      ]);
      setDevices(devs);
      setHostFreeMb(res.host.available_mb);
      setHostTotalMb(res.host.total_mb);
      setUsage(res);
      setConfig(cfg);
      setDoctor(doc);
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
    void subscribeDaemonEvents((ev) => {
      if (ev.kind === "download_progress" && ev.payload) {
        const p = ev.payload as Partial<DownloadProgressInfo>;
        setDownloadProgress({
          label: typeof p.label === "string" ? p.label : "Downloading",
          stage: typeof p.stage === "string" ? p.stage : "downloading",
          downloaded_bytes: typeof p.downloaded_bytes === "number" ? p.downloaded_bytes : 0,
          total_bytes: typeof p.total_bytes === "number" ? p.total_bytes : null,
          percent: typeof p.percent === "number" ? p.percent : null,
        });
        return;
      }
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
      setDownloadProgress(null);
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

  const isProfileImageInstalled = (spec: ShelfModelSpec): boolean => {
    if (spec.id === "custom") return true;
    const images = doctor?.installed_images;
    if (!images) return true;
    const abi = doctor?.host_abi ?? "x86_64";
    const expected = `system-images;android-${spec.apiLevel};${spec.flavor};${abi}`;
    return images.includes(expected);
  };

  const sdkReady = doctor?.sdk_status?.sdk_ready ?? true;
  const sdkmanagerFound = doctor?.sdk_status?.sdkmanager_found ?? false;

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
          {tab === "shelf" && !sdkReady && (
            <div className="sdk-setup-banner">
              <div className="sdk-banner-copy">
                <strong>Android SDK not detected</strong>
                <span className="mono">
                  {busy === "bootstrap-sdk" && downloadProgress
                    ? formatDownloadProgress(downloadProgress)
                    : doctor?.sdk_status?.missing_reason ?? "Install Platform-Tools & Emulator (~350 MB) or point to an existing SDK."}
                </span>
                {busy === "bootstrap-sdk" && downloadProgress && (
                  <div className="dl-progress-track">
                    <div
                      className="dl-progress-fill"
                      style={{ width: `${downloadProgress.stage === "extracting" ? 100 : (downloadProgress.percent ?? 8)}%` }}
                    />
                  </div>
                )}
              </div>
              <div className="dock-buttons">
                <button
                  type="button"
                  className="btn-accent"
                  disabled={busy !== null}
                  onClick={() =>
                    void runAction(
                      "bootstrap-sdk",
                      "Installed Android SDK (ADB & Emulator)",
                      () => desktopApi.bootstrapSdk(),
                    )
                  }
                >
                  {busy === "bootstrap-sdk"
                    ? downloadProgress?.stage === "extracting"
                      ? "Extracting SDK..."
                      : downloadProgress?.percent !== null && downloadProgress?.percent !== undefined
                        ? `Installing SDK (${downloadProgress.percent}%)`
                        : "Installing SDK..."
                    : "Install Android SDK (~350 MB)"}
                </button>
                <button type="button" className="btn-copy" onClick={() => setTab("doctor")}>
                  Storage &amp; Setup
                </button>
              </div>
            </div>
          )}

          {tab === "shelf" && (
            <div className="shelf-backdrop-wrap">
              <div className="shelf-watermark" aria-hidden="true">
                LIGHTER
              </div>
              <div className="shelf-slider-shell">
                {shelfCards.length > 4 && (
                  <button
                    type="button"
                    className="shelf-nav-btn left"
                    aria-label="Scroll models left"
                    onClick={() => shelfRef.current?.scrollBy({ left: -260, behavior: "smooth" })}
                  >
                    <ChevronLeft size={16} />
                  </button>
                )}
                <div className="phone-shelf" ref={shelfRef}>
                  {shelfCards.map((spec) => {
                    const dev =
                      spec.id === "custom"
                        ? devices.find((d) => d.name === selectedCustomName) ?? devices[0]
                        : devices.find((d) => d.name === spec.targetAvdName);
                    return (
                      <PhoneModelCard
                        key={spec.id}
                        spec={spec}
                        device={dev}
                        imageInstalled={isProfileImageInstalled(spec)}
                        selected={selectedModelId === spec.id}
                        onSelect={() => setSelectedModelId(spec.id)}
                      />
                    );
                  })}
                </div>
                {shelfCards.length > 4 && (
                  <button
                    type="button"
                    className="shelf-nav-btn right"
                    aria-label="Scroll models right"
                    onClick={() => shelfRef.current?.scrollBy({ left: 260, behavior: "smooth" })}
                  >
                    <ChevronRight size={16} />
                  </button>
                )}
              </div>

              <ActionDock
                spec={activeSpec}
                devices={devices}
                selectedCustomName={selectedCustomName}
                onSelectCustomName={(name) => {
                  setSelectedCustomName(name);
                  pinCustomAvd(name);
                }}
                metrics={usage?.device ?? null}
                busy={busy}
                headlessMode={headlessMode}
                onToggleHeadless={setHeadlessMode}
                ignoreGuardrail={ignoreGuardrail}
                onToggleIgnoreGuardrail={setIgnoreGuardrail}
                playstoreEnabled={playstoreEnabled}
                imageInstalled={isProfileImageInstalled(activeSpec)}
                sdkReady={sdkReady}
                sdkmanagerFound={sdkmanagerFound}
                downloadProgress={busy === "install-image" ? downloadProgress : null}
                onInstallImage={(apiLevel, flavor) =>
                  void runAction(
                    "install-image",
                    `Installed Android ${apiLevel} (${flavor}) system image`,
                    () => desktopApi.installProfileImage(apiLevel, flavor),
                  )
                }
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
                      snapshot: headlessMode,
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
                      snapshot: headlessMode,
                      ignore_guardrail: ignoreGuardrail,
                      ...(spec.hasPlayStore ? { playstore_enabled: playstoreEnabled } : {}),
                    });
                  })
                }
                onCreateCustom={(params) =>
                  void runAction("create", `Created AVD '${params.name}'`, async () => {
                    await desktopApi.createDevice(params);
                    setSelectedCustomName(params.name);
                    pinCustomAvd(params.name);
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
                onOptimize={(name) =>
                  void runAction("optimize", `Optimized '${name}' (paused background bloat, animations kept 1.0x)`, () =>
                    desktopApi.optimizeDevice(name, true, ignoreGuardrail),
                  )
                }
                onUnoptimize={(name) =>
                  void runAction("optimize", `Restored stock defaults on '${name}'`, () =>
                    desktopApi.unoptimizeDevice(name, ignoreGuardrail),
                  )
                }
                onUnpin={unpinCustomAvd}
                onDelete={(name) =>
                  void runAction("delete", `Deleted '${name}'`, async () => {
                    await desktopApi.deleteDevice(name);
                    unpinCustomAvd(name);
                  })
                }
              />
            </div>
          )}

          {tab === "mcp" && (
            <McpSetupView
              paths={paths}
              config={config}
              audit={audit}
              busy={busy}
              onToggleRawAdb={(enabled) =>
                void runAction(
                  "save-config",
                  `Raw ADB shell ${enabled ? "enabled" : "blocked"}`,
                  () => desktopApi.updateConfig({ allow_raw_adb: enabled }),
                )
              }
              onRefreshAudit={() => void refreshAux()}
            />
          )}

          {tab === "cli" && (
            <CliGuideView
              busy={busy}
              onInstallCliPath={() =>
                void runAction("install-cli", "Added Andromeda CLI to your User PATH (open a new terminal to run `andromeda`)", async () => {
                  await installCliToPath();
                })
              }
            />
          )}

          {tab === "doctor" && (
            <DoctorPathsView
              doctor={doctor}
              config={config}
              storage={storage}
              busy={busy}
              downloadProgress={busy === "bootstrap-sdk" ? downloadProgress : null}
              onSaveConfig={(params) =>
                void runAction("save-config", "Saved settings to andromeda.toml", () =>
                  desktopApi.updateConfig(params),
                )
              }
              onBootstrapSdk={() =>
                void runAction(
                  "bootstrap-sdk",
                  "Installed Android SDK (ADB & Emulator)",
                  () => desktopApi.bootstrapSdk(),
                )
              }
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

