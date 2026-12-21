import type { ManagedDeviceView } from "@andromeda/shared";

export interface ShelfModelSpec {
  id: string;
  num: string;
  title: string;
  tagline: string;
  useCase: string;
  shortSpec: string;
  targetAvdName: string;
  accent: string;
  ink: string;
  hasPlayStore: boolean;
  recommended?: boolean;
  osLabel: string;
}

export const SHELF_MODELS: ShelfModelSpec[] = [
  {
    id: "lean-a15",
    num: "01",
    title: "Lean A15",
    tagline: "Fast Android 15 · Pure AOSP",
    useCase: "Daily Kotlin, Compose, Flutter & RN dev — fastest wake, lowest RAM.",
    shortSpec: "API 35 · 1.0 GB RAM · 3.8s",
    targetAvdName: "andromeda_lean_a15",
    accent: "#B8F056",
    ink: "#111608",
    hasPlayStore: false,
    recommended: true,
    osLabel: "AOSP 15",
  },
  {
    id: "pixel-a15",
    num: "02",
    title: "Pixel A15",
    tagline: "Pixel UI + Google Play",
    useCase: "Google Sign-In, Maps, Firebase, Push & Play Store testing.",
    shortSpec: "API 35 · Play · 2.0 GB RAM",
    targetAvdName: "andromeda_pixel_a15",
    accent: "#F7C948",
    ink: "#171206",
    hasPlayStore: true,
    osLabel: "PIXEL 15",
  },
  {
    id: "lean-a14",
    num: "03",
    title: "Lean A14",
    tagline: "Android 14 · Lightweight",
    useCase: "Android 14 (API 34) compatibility & legacy OS behavior checks.",
    shortSpec: "API 34 · 1.4 GB RAM · 4.7s",
    targetAvdName: "andromeda_lean_a14",
    accent: "#C5A3FA",
    ink: "#130D1E",
    hasPlayStore: false,
    osLabel: "AOSP 14",
  },
  {
    id: "custom",
    num: "04",
    title: "Custom AVD",
    tagline: "Saved & Custom Devices",
    useCase: "Run existing AVDs or configure custom RAM, CPU & API specs.",
    shortSpec: "Pick or create any spec",
    targetAvdName: "",
    accent: "#F2EDE4",
    ink: "#131315",
    hasPlayStore: false,
    osLabel: "CUSTOM",
  },
];

interface PhoneModelCardProps {
  spec: ShelfModelSpec;
  device?: ManagedDeviceView;
  selected: boolean;
  onSelect: () => void;
}

export function PhoneModelCard({ spec, device, selected, onSelect }: PhoneModelCardProps) {
  const state = device?.state ?? "ready";
  const isRunning = state === "running" || state === "booting";
  const isFrozen = state === "frozen";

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
                <linearGradient id={`tbg-${spec.id}`} x1="0" y1="0" x2="1" y2="1">
                  {spec.id === "lean-a15" && (
                    <>
                      <stop offset="0%" stopColor="#1D2E14" />
                      <stop offset="100%" stopColor="#0C110A" />
                    </>
                  )}
                  {spec.id === "pixel-a15" && (
                    <>
                      <stop offset="0%" stopColor="#2F230D" />
                      <stop offset="100%" stopColor="#100D08" />
                    </>
                  )}
                  {spec.id === "lean-a14" && (
                    <>
                      <stop offset="0%" stopColor="#231938" />
                      <stop offset="100%" stopColor="#0D0A14" />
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

              <rect width="150" height="280" fill={`url(#tbg-${spec.id})`} />
              {spec.id === "lean-a15" && (
                <>
                  <path d="M-10 185 C40 135, 105 220, 165 155 L165 290 L-10 290 Z" fill="#B8F056" opacity="0.22" />
                  <circle cx="110" cy="66" r="44" fill="#B8F056" opacity="0.12" />
                </>
              )}
              {spec.id === "pixel-a15" && (
                <>
                  <path d="M-10 165 Q55 110 165 170 L165 290 L-10 290 Z" fill="#F7C948" opacity="0.22" />
                  <circle cx="42" cy="82" r="40" fill="#F59E0B" opacity="0.16" />
                </>
              )}
              {spec.id === "lean-a14" && (
                <>
                  <path d="M-10 175 C45 215, 100 135, 165 182 L165 290 L-10 290 Z" fill="#C5A3FA" opacity="0.24" />
                  <circle cx="105" cy="88" r="38" fill="#A78BFA" opacity="0.15" />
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
                    <span>{spec.id === "lean-a14" ? "14" : "15"}</span>
                    <span className="accent-num">00</span>
                  </div>
                  <span className="tilt-pill mono">
                    {spec.hasPlayStore ? "PLAY STORE" : "PURE AOSP"}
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
            {spec.recommended && <span className="rec-badge mono">RECOMMENDED</span>}
          </div>
          <span className={`label-state mono state-${state}`}>{state}</span>
        </div>
        <div className="label-use">{spec.useCase}</div>
        <div className="label-spec mono">{spec.shortSpec}</div>
      </div>
    </button>
  );
}
