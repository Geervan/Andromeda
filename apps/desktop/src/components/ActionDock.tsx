import type { ManagedDeviceView, RuntimeMetrics } from "@andromeda/shared";
import {
  Download,
  Loader2,
  Monitor,
  PinOff,
  Play,
  Plus,
  RotateCcw,
  Snowflake,
  Sparkles,
  Square,
  Store,
  Terminal,
  Trash2,
} from "lucide-react";
import { useState } from "react";

import { type DownloadProgressInfo, formatDownloadProgress } from "../api";
import type { ShelfModelSpec } from "./PhoneModelCard";
import { formatRamMb, formatStorageBytes } from "../utils/format";

interface ActionDockProps {
  spec: ShelfModelSpec;
  devices: ManagedDeviceView[];
  selectedCustomName: string;
  onSelectCustomName: (name: string) => void;
  metrics: RuntimeMetrics | null;
  busy: string | null;
  headlessMode: boolean;
  onToggleHeadless: (v: boolean) => void;
  ignoreGuardrail: boolean;
  onToggleIgnoreGuardrail: (v: boolean) => void;
  playstoreEnabled: boolean;
  onTogglePlaystore: (name: string | null, enabled: boolean) => void;
  imageInstalled: boolean;
  sdkReady: boolean;
  sdkmanagerFound: boolean;
  downloadProgress: DownloadProgressInfo | null;
  onInstallImage: (apiLevel: number, flavor: string) => void;
  lowHostRamWarning: string | null;
  onStart: (name: string) => void;
  onCreateAndStart: (spec: ShelfModelSpec) => void;
  onCreateCustom: (params: {
    name: string;
    api_level: number;
    flavor: string;
    ram_mb: number;
    cores: number;
    disk_mb: number;
  }) => void;
  onFreeze: (name: string) => void;
  onStop: (name: string) => void;
  onDelete: (name: string) => void;
  onOptimize: (name: string) => void;
  onUnoptimize: (name: string) => void;
  onUnpin?: (name: string) => void;
}

export function ActionDock({
  spec,
  devices,
  selectedCustomName,
  onSelectCustomName,
  metrics,
  busy,
  headlessMode,
  onToggleHeadless,
  ignoreGuardrail,
  onToggleIgnoreGuardrail,
  playstoreEnabled,
  onTogglePlaystore,
  imageInstalled,
  sdkReady,
  sdkmanagerFound,
  downloadProgress,
  onInstallImage,
  lowHostRamWarning,
  onStart,
  onCreateAndStart,
  onCreateCustom,
  onFreeze,
  onStop,
  onDelete,
  onOptimize,
  onUnoptimize,
  onUnpin,
}: ActionDockProps) {
  const [showCreateForm, setShowCreateForm] = useState(false);
  const [customName, setCustomName] = useState("andromeda_custom_a15");
  const [apiLevel, setApiLevel] = useState(35);
  const [flavor, setFlavor] = useState("default");
  const [ramMb, setRamMb] = useState(1536);
  const [cores, setCores] = useState(4);

  const isCustomTab = spec.id === "custom";
  const isPinnedCard = spec.id.startsWith("pinned:");
  const activeDevice = isCustomTab
    ? devices.find((d) => d.name === selectedCustomName) ?? devices[0]
    : devices.find((d) => d.name === spec.targetAvdName);

  const isBusy = busy !== null;
  const isRunning = activeDevice?.state === "running";
  const isBooting = activeDevice?.state === "booting";
  const isFrozen = activeDevice?.state === "frozen";

  return (
    <section
      className="console-panel"
      style={{ "--console-accent": spec.accent } as React.CSSProperties}
    >
      <div className="console-top">
        <div className="console-id">
          <div className="console-badge mono">{spec.num}</div>
          <div>
            <div className="console-title-row">
              <h2 className="console-title">
                {isCustomTab ? activeDevice?.name ?? "Custom AVDs" : spec.title}
              </h2>
              {spec.badge && <span className="rec-badge mono">{spec.badge}</span>}
              {activeDevice?.is_external && <span className="rec-badge mono">STUDIO</span>}
              {activeDevice && (
                <span className={`console-state mono state-${activeDevice.state}`}>
                  {activeDevice.state}
                  {activeDevice.serial ? ` · ${activeDevice.serial}` : ""}
                </span>
              )}
            </div>
            <p className="console-sub">
              {spec.useCase}
              {activeDevice ? ` (${activeDevice.name})` : " (not created on disk yet)"}
            </p>
          </div>
        </div>

        <div className="console-readouts mono">
          <div className="readout-cell">
            <span>API</span>
            <strong>{activeDevice?.api_level ?? spec.apiLevel}</strong>
          </div>
          <div className="readout-cell">
            <span>GUEST RAM</span>
            <strong>{formatRamMb(activeDevice?.ram_mb ?? (spec.id === "pixel-a15" ? 2048 : 1536))}</strong>
          </div>
          <div className="readout-cell">
            <span>HOST RAM</span>
            <strong>
              {isRunning && metrics ? formatRamMb(metrics.total_working_set_mb) : "0 MB"}
            </strong>
          </div>
          <div className="readout-cell">
            <span>DISK</span>
            <strong>
              {activeDevice
                ? formatStorageBytes(metrics ? metrics.disk_bytes : activeDevice.disk_bytes)
                : "—"}
            </strong>
          </div>
        </div>
      </div>

      <div className="console-bottom">
        <div className="console-actions">
          {!activeDevice && !isCustomTab && !imageInstalled && (
            <button
              type="button"
              className="btn-accent"
              disabled={isBusy || !sdkReady}
              onClick={() => onInstallImage(spec.apiLevel, spec.flavor)}
              title={
                !sdkReady
                  ? "Install or configure Android SDK first"
                  : sdkmanagerFound
                    ? "Download Android system image"
                    : "Download Android system image directly from Google SDK repository"
              }
            >
              <Download size={14} />
              {busy === "install-image"
                ? downloadProgress
                  ? formatDownloadProgress(downloadProgress)
                  : "Downloading Image..."
                : `Download Android ${spec.apiLevel} Image`}
            </button>
          )}

          {!activeDevice && !isCustomTab && imageInstalled && (
            <button
              type="button"
              className="btn-accent"
              disabled={isBusy || !sdkReady}
              onClick={() => onCreateAndStart(spec)}
            >
              <Play size={14} fill="currentColor" />
              {busy === "start" ? "Provisioning & Booting..." : "Create & Launch"}
            </button>
          )}

          {activeDevice && !isRunning && !isBooting && (
            <button
              type="button"
              className="btn-accent"
              disabled={isBusy}
              onClick={() => onStart(activeDevice.name)}
            >
              <Play size={14} fill="currentColor" />
              {busy === "start"
                ? isFrozen
                  ? "Waking..."
                  : "Booting..."
                : isFrozen
                  ? headlessMode
                    ? "Wake Headless"
                    : "Wake Emulator"
                  : headlessMode
                    ? "Start Headless"
                    : "Launch Emulator"}
            </button>
          )}

          {activeDevice && isBooting && (
            <button type="button" className="btn-accent" disabled>
              <Loader2 size={14} className="spin" />
              Booting Emulator...
            </button>
          )}

          {activeDevice && isRunning && (
            <>
              {headlessMode && (
                <button
                  type="button"
                  className="btn-subtle"
                  disabled={isBusy}
                  onClick={() => onFreeze(activeDevice.name)}
                >
                  <Snowflake size={14} />
                  {busy === "freeze" ? "Freezing..." : "Freeze (0 MB)"}
                </button>
              )}
              <button
                type="button"
                className="btn-subtle danger"
                disabled={isBusy}
                onClick={() => onStop(activeDevice.name)}
              >
                <Square size={12} fill="currentColor" />
                {busy === "stop" ? "Stopping..." : "Stop"}
              </button>
            </>
          )}

          {busy === "install-image" && downloadProgress && (
        <div className="dl-progress-wrap">
          <div className="dl-progress-track">
            <div
              className="dl-progress-fill"
              style={{
                width: `${downloadProgress.stage === "extracting" ? 100 : (downloadProgress.percent ?? 8)}%`,
              }}
            />
          </div>
        </div>
      )}

      {spec.hasPlayStore && (
            <button
              type="button"
              className="btn-subtle"
              disabled={isBusy}
              onClick={() =>
                onTogglePlaystore(isRunning && activeDevice ? activeDevice.name : null, !playstoreEnabled)
              }
              title={
                isRunning
                  ? "Enable or disable Google Play Store live on the running device"
                  : "Set whether Google Play Store should be enabled or paused when this device launches"
              }
            >
              <Store size={14} />
              {playstoreEnabled ? "Play Store: On" : "Play Store: Off"}
            </button>
          )}

          {isCustomTab && devices.length > 0 && (
            <select
              className="flat-select mono"
              value={activeDevice?.name ?? ""}
              onChange={(e) => onSelectCustomName(e.target.value)}
            >
              {devices.map((d) => (
                <option key={d.name} value={d.name}>
                  {d.name} ({d.state})
                </option>
              ))}
            </select>
          )}

          {isCustomTab && (
            <button
              type="button"
              className="btn-subtle"
              onClick={() => setShowCreateForm((v) => !v)}
            >
              <Plus size={14} />
              {showCreateForm ? "Cancel" : "New AVD"}
            </button>
          )}

          {(isCustomTab || isPinnedCard || spec.hasPlayStore) && activeDevice && !isBooting && (
            <button
              type="button"
              className="btn-subtle"
              disabled={isBusy}
              onClick={() =>
                activeDevice.optimized
                  ? onUnoptimize(activeDevice.name)
                  : onOptimize(activeDevice.name)
              }
              title={
                isRunning
                  ? activeDevice.optimized
                    ? "Re-enable Google background packages live on the running device"
                    : "Pause non-dev Google background packages live (keeps Play Store & 1.0x animations)"
                  : activeDevice.optimized
                    ? "Set optimization Off for next launch (re-enables Google background apps)"
                    : "Set optimization On for next launch (pauses Google background apps)"
              }
            >
              {activeDevice.optimized ? <RotateCcw size={13} /> : <Sparkles size={13} />}
              {busy === "optimize"
                ? activeDevice.optimized
                  ? "Restoring..."
                  : "Optimizing..."
                : activeDevice.optimized
                  ? "Optimize: On"
                  : "Optimize: Off"}
            </button>
          )}

          {isPinnedCard && activeDevice && onUnpin && (
            <button
              type="button"
              className="btn-subtle"
              disabled={isBusy}
              onClick={() => onUnpin(activeDevice.name)}
              title="Remove shortcut from shelf without deleting AVD from disk"
            >
              <PinOff size={13} />
              Unpin
            </button>
          )}

          {(isCustomTab || isPinnedCard) && activeDevice && !isRunning && !isBooting && (
            <button
              type="button"
              className="btn-subtle danger"
              disabled={isBusy}
              onClick={() => onDelete(activeDevice.name)}
            >
              <Trash2 size={14} />
              Delete
            </button>
          )}
        </div>

        <div className="console-toggles">
          <div className="rocker" role="group" aria-label="Launch mode">
            <button
              type="button"
              className={`rocker-btn ${!headlessMode ? "active" : ""}`}
              onClick={() => onToggleHeadless(false)}
            >
              <Monitor size={12} /> Windowed
            </button>
            <button
              type="button"
              className={`rocker-btn ${headlessMode ? "active" : ""}`}
              onClick={() => onToggleHeadless(true)}
            >
              <Terminal size={12} /> Headless
            </button>
          </div>

          <label className="check-option">
            <input
              type="checkbox"
              checked={ignoreGuardrail}
              onChange={(e) => onToggleIgnoreGuardrail(e.target.checked)}
            />
            <span>Ignore RAM floor</span>
          </label>

          {lowHostRamWarning && !ignoreGuardrail && !isRunning && (
            <span className="ram-warn-chip mono" title={`${lowHostRamWarning}. Close apps or check Ignore RAM floor.`}>
              {lowHostRamWarning}
            </span>
          )}
        </div>
      </div>

      {busy === "install-image" && downloadProgress && (
        <div className="dl-progress-wrap">
          <div className="dl-progress-track">
            <div
              className="dl-progress-fill"
              style={{
                width: `${downloadProgress.stage === "extracting" ? 100 : (downloadProgress.percent ?? 8)}%`,
              }}
            />
          </div>
        </div>
      )}

      {spec.hasPlayStore && (
        <div className="playstore-note">
          Note: <strong>Pixel A15</strong> auto-optimizes background Google apps on first boot while keeping Play
          Store, Sign-In, Maps SDK &amp; Firebase working. Use <strong>Unoptimize</strong> only if you need standalone
          Google apps (Google Maps, Gmail, YouTube), or pick <strong>Lean A16</strong> / <strong>Lean A15</strong> if
          you don&apos;t need Google Play.
        </div>
      )}

      {isCustomTab && showCreateForm && (
        <form
          className="custom-create-form"
          onSubmit={(e) => {
            e.preventDefault();
            onCreateCustom({
              name: customName.trim(),
              api_level: apiLevel,
              flavor,
              ram_mb: ramMb,
              cores,
              disk_mb: 2048,
            });
            setShowCreateForm(false);
          }}
        >
          <label>
            Name
            <input
              value={customName}
              onChange={(e) => setCustomName(e.target.value)}
              required
              pattern="[A-Za-z0-9_.-]+"
            />
          </label>
          <label>
            API
            <select value={apiLevel} onChange={(e) => setApiLevel(Number(e.target.value))}>
              <option value={36}>36 (Android 16)</option>
              <option value={35}>35 (Android 15)</option>
              <option value={34}>34 (Android 14)</option>
            </select>
          </label>
          <label>
            Flavor
            <select value={flavor} onChange={(e) => setFlavor(e.target.value)}>
              <option value="default">Pure AOSP (default)</option>
              <option value="google_apis_playstore">Pixel + Play Store</option>
            </select>
          </label>
          <label>
            RAM (MB)
            <input
              type="number"
              min={512}
              max={4096}
              step={128}
              value={ramMb}
              onChange={(e) => setRamMb(Number(e.target.value))}
            />
          </label>
          <label>
            Cores
            <input
              type="number"
              min={1}
              max={8}
              value={cores}
              onChange={(e) => setCores(Number(e.target.value))}
            />
          </label>
          <button type="submit" className="btn-accent" disabled={isBusy}>
            Create AVD
          </button>
        </form>
      )}
    </section>
  );
}
