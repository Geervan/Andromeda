import type { ManagedDeviceView } from "@andromeda/shared";

export interface ShelfModelSpec {
  id: string;
  num: string;
  title: string;
  tagline: string;
  useCase: string;
  shortSpec: string;
  targetAvdName: string;
  apiLevel: number;
  flavor: string;
  accent: string;
  ink: string;
  hasPlayStore: boolean;
  badge?: string;
  osLabel: string;
}

export const SHELF_MODELS: ShelfModelSpec[] = [
  {
    id: "pixel-a15",
    num: "01",
    title: "Pixel A15",
    tagline: "Pixel UI + Google Play · Tuned",
    useCase: "Full Google Play, Sign-In, Maps & Firebase, Andromeda-tuned as your everyday go-to.",
    shortSpec: "API 35 · Play · 2.0 GB RAM",
    targetAvdName: "andromeda_pixel_a15",
    apiLevel: 35,
    flavor: "google_apis_playstore",
    accent: "#F7C948",
    ink: "#171206",
    hasPlayStore: true,
    badge: "RECOMMENDED",
    osLabel: "PIXEL 15",
  },
  {
    id: "lean-a16",
    num: "02",
    title: "Lean A16",
    tagline: "Stripped Android 16 · Pure AOSP",
    useCase: "Stripped Android 16 (API 36). Pure AOSP speed with zero Google bloat for Flutter, RN & Compose.",
    shortSpec: "API 36 · 1.5 GB RAM · Pure AOSP",
    targetAvdName: "andromeda_lean_a16",
    apiLevel: 36,
    flavor: "default",
    accent: "#B8F056",
    ink: "#111608",
    hasPlayStore: false,
    badge: "ZERO BLOAT",
    osLabel: "AOSP 16",
  },
  {
    id: "lean-a15",
    num: "03",
    title: "Lean A15",
    tagline: "Minimal Android 15 · Low-RAM",
    useCase: "Minimal Android 15 (API 35) fallback for RAM-tight machines, with 3.8s Quickboot wake.",
    shortSpec: "API 35 · 1.5 GB RAM · 3.8s",
    targetAvdName: "andromeda_lean_a15",
    apiLevel: 35,
    flavor: "default",
    accent: "#C5A3FA",
    ink: "#130D1E",
    hasPlayStore: false,
    badge: "LOW-SPEC",
    osLabel: "AOSP 15",
  },
  {
    id: "custom",
    num: "04",
    title: "Custom AVD",
    tagline: "Saved & Custom Devices",
    useCase: "Run existing AVDs or configure custom RAM, CPU & API specs.",
    shortSpec: "Pick or create any spec",
    targetAvdName: "",
    apiLevel: 35,
    flavor: "default",
    accent: "#F2EDE4",
    ink: "#131315",
    hasPlayStore: false,
    osLabel: "CUSTOM",
  },
];

export function buildPinnedCardSpec(device: ManagedDeviceView, slotNumber: number): ShelfModelSpec {
  const api = device.api_level ?? 35;
  const ramGb = ((device.ram_mb ?? 1536) / 1024).toFixed(1);
  return {
    id: `pinned:${device.name}`,
    num: String(slotNumber).padStart(2, "0"),
    title: device.name,
    tagline: device.is_external ? "Android Studio AVD" : "Saved Custom AVD",
    useCase: device.is_external
      ? "Loaded from ~/.android/avd"
      : "Custom virtual device profile",
    shortSpec: `API ${api} · ${ramGb} GB RAM · ${device.optimized ? "Optimized" : "Stock"}`,
    targetAvdName: device.name,
    apiLevel: api,
    flavor: "default",
    accent: "#60A5FA",
    ink: "#091322",
    hasPlayStore: false,
    osLabel: device.is_external ? "STUDIO" : "PINNED",
  };
}

interface PhoneModelCardProps {
  spec: ShelfModelSpec;
  device?: ManagedDeviceView;
  imageInstalled?: boolean;
  selected: boolean;
  onSelect: () => void;
}

export function PhoneModelCard({
  spec,
  device,
  imageInstalled = true,
  selected,
  onSelect,
}: PhoneModelCardProps) {
  const state = device?.state ?? (imageInstalled ? "ready" : "no image");
  const isRunning = state === "running" || state === "booting";
  const isFrozen = state === "frozen";
  const isPinned = spec.id.startsWith("pinned:");
  const gradId = spec.id.replace(/[^a-zA-Z0-9_-]/g, "_");

  return (
    <button
      type="button"
      className={`tilt-phone-card ${selected ? "is-selected" : ""}`}
      onClick={onSelect}
      style={
        {
          "--card-accent": spec.accent,
          "--card-ink": spec.ink,
        } as React.CSSProperties
      }
    >
      <div className="tilt-stage">
        <div className="tilt-phone">
          {/* Machined 3D chassis edge */}
          <div className="tilt-edge" aria-hidden="true">
            <span className="edge-num mono">{spec.num}</span>
            <span className="edge-btn" />
          </div>

          {/* Crisp OLED display inside angled phone */}
          <div className="tilt-screen">
            <svg
              viewBox="0 0 150 280"
              className="tilt-svg"
              preserveAspectRatio="xMidYMid slice"
              aria-hidden="true"
            >
              <defs>
                <linearGradient id={`tbg-${gradId}`} x1="0" y1="0" x2="1" y2="1">
                  {spec.id === "lean-a16" && (
                    <>
                      <stop offset="0%" stopColor="#1D2E14" />
                      <stop offset="100%" stopColor="#0C110A" />
                    </>
                  )}
                  {spec.id === "lean-a15" && (
                    <>
                      <stop offset="0%" stopColor="#231938" />
                      <stop offset="100%" stopColor="#0D0A14" />
                    </>
                  )}
                  {spec.id === "pixel-a15" && (
                    <>
                      <stop offset="0%" stopColor="#2F230D" />
                      <stop offset="100%" stopColor="#100D08" />
                    </>
                  )}
                  {isPinned && (
                    <>
                      <stop offset="0%" stopColor="#10253D" />
                      <stop offset="100%" stopColor="#090F1A" />
                    </>
                  )}
                  {spec.id === "custom" && (
                    <>
                      <stop offset="0%" stopColor="#202229" />
                      <stop offset="100%" stopColor="#101115" />
                    </>
                  )}
                </linearGradient>
              </defs>

              <rect width="150" height="280" fill={`url(#tbg-${gradId})`} />
              {spec.id === "lean-a16" && (
                <>
                  <path d="M-10 185 C40 135, 105 220, 165 155 L165 290 L-10 290 Z" fill="#B8F056" opacity="0.22" />
                  <circle cx="110" cy="66" r="44" fill="#B8F056" opacity="0.12" />
                </>
              )}
              {spec.id === "lean-a15" && (
                <>
                  <path d="M-10 175 C45 215, 100 135, 165 182 L165 290 L-10 290 Z" fill="#C5A3FA" opacity="0.24" />
                  <circle cx="105" cy="88" r="38" fill="#A78BFA" opacity="0.15" />
                </>
              )}
              {spec.id === "pixel-a15" && (
                <>
                  <path d="M-10 165 Q55 110 165 170 L165 290 L-10 290 Z" fill="#F7C948" opacity="0.22" />
                  <circle cx="42" cy="82" r="40" fill="#F59E0B" opacity="0.16" />
                </>
              )}
              {isPinned && (
                <>
                  <path d="M-10 170 C45 130, 105 210, 165 162 L165 290 L-10 290 Z" fill="#60A5FA" opacity="0.24" />
                  <circle cx="108" cy="74" r="42" fill="#38BDF8" opacity="0.14" />
                </>
              )}
              {spec.id === "custom" && (
                <g stroke="rgba(255,255,255,0.08)" strokeWidth="1">
                  <line x1="0" y1="70" x2="150" y2="70" />
                  <line x1="0" y1="140" x2="150" y2="140" />
                  <line x1="0" y1="210" x2="150" y2="210" />
                  <line x1="50" y1="0" x2="50" y2="280" />
                  <line x1="100" y1="0" x2="100" y2="280" />
                </g>
              )}
            </svg>

            <div className="tilt-statusbar">
              <span className="mono">{spec.osLabel}</span>
              <span className="tilt-cam" />
              <span
                className={`tilt-led ${
                  isRunning ? "live" : isFrozen ? "frozen" : ""
                }`}
              />
            </div>

            <div className="tilt-body">
              {spec.id === "custom" ? (
                <div className="tilt-custom">
                  <span className="plus-mark">+</span>
                  <span className="mono">CUSTOM</span>
                </div>
              ) : (
                <>
                  <div className="tilt-clock">
                    <span>
                      {isPinned
                        ? String((device?.api_level ?? 36) - 20)
                        : spec.id === "lean-a16"
                          ? "16"
                          : "15"}
                    </span>
                    <span className="accent-num">00</span>
                  </div>
                  <span className="tilt-pill mono">
                    {isPinned
                      ? device?.optimized
                        ? "OPTIMIZED"
                        : "STOCK"
                      : spec.hasPlayStore
                        ? "PLAY STORE"
                        : "PURE AOSP"}
                  </span>
                </>
              )}
            </div>

            <div className="tilt-homebar">
              <span />
            </div>
          </div>
        </div>
      </div>

      {/* Neo-tactile label tag beneath angled phone */}
      <div className="tilt-label-card">
        <div className="label-top">
          <div className="label-title-wrap">
            <span className="label-title">{spec.title}</span>
            {spec.badge && <span className="rec-badge mono">{spec.badge}</span>}
          </div>
          <span className={`label-state mono state-${state}`}>{state}</span>
        </div>
        <div className="label-use">{spec.useCase}</div>
        <div className="label-spec mono">{spec.shortSpec}</div>
      </div>
    </button>
  );
}
