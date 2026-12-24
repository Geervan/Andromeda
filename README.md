# Andromeda

<div align="center">

<img src="webpage/assets/favicon.png" alt="Andromeda logo" width="112" />

**Your Android. A little lighter.**

[Website & Docs](https://geervan.github.io/Andromeda/) · [Check Releases](https://github.com/Geervan/Andromeda/releases) · [Install](#install) · [Available Models](#available-models) · [MCP](#mcp) · [Benchmarks](#benchmarks)

</div>

---

Run Android 15 and 16 without installing Java or Android Studio. Andromeda provisions Google SDK tools directly, lets you freeze idle emulators to `0 MB` RAM and wake them in ~4 seconds, and exposes 38 token-optimized MCP tools so coding agents can drive the exact same live device.

---

## Install

Download an archive from [Releases](https://github.com/Geervan/Andromeda/releases) or install directly from your terminal:

**Windows (PowerShell):**

```powershell
irm https://raw.githubusercontent.com/Geervan/Andromeda/main/install.ps1 | iex
```

**macOS / Linux:**

```sh
curl -fsSL https://raw.githubusercontent.com/Geervan/Andromeda/main/install.sh | sh
```

Update anytime with:

```sh
andromeda check-update
andromeda update
```

On first launch, you can pick any drive or directory for the Android SDK (~350 MB) and AVDs so your system drive stays clean. Existing Android Studio AVDs in `~/.android/avd` are discovered automatically.

---

## How It Works

1. **Zero-Java Setup:** Downloads Google `platform-tools`, `emulator`, and system images natively without Android Studio or a JDK.
2. **Freeze & Wake Daemon:** `andromed` snapshots running devices and stops emulator processes completely (`0 MB` host RAM, `0%` CPU) while keeping app state intact for ~4 s resume.
3. **One Device, Three Surfaces:** **Andromeda Desktop**, the `andromeda` CLI, and the `@andromeda/mcp` server all control the same live emulator and audit log.

---

## Available Models

| Profile | Android | Services | Guest RAM | Best For |
| :--- | :--- | :--- | :--- | :--- |
| **Pixel A15** *(Recommended)* | Android 15 (API 35) | Google Play Store ON (Maps, Sign-In, Firebase) | 2.0 GB | Daily app dev and full Google API compatibility |
| **Lean A16** *(Zero Bloat)* | Android 16 (API 36) | Pure AOSP (no Google apps) | 1.5 GB | Fastest cold boot and minimal disk/CPU footprint |
| **Lean A15** *(Low-Spec)* | Android 15 (API 35) | Pure AOSP | 1.5 GB | Broad API 35 compatibility on RAM-tight machines |

You can also boot existing custom AVDs or tune RAM, CPU, and API specs from the Desktop app or CLI.

---

## MCP

Connect coding agents (Claude Code, Cursor, Antigravity, Codex, Windsurf) to your running emulator over stdio (`andromeda-mcp.cjs`, requires Node.js):

- **38 tools across 6 groups:** Launch/freeze devices, install APKs, tap/type/swipe UI, inspect logs/crashes, and capture screen recordings (`14` read-only tools carry `readOnlyHint: true`).
- **Token-optimized output:** UI hierarchy XML is compacted with pre-computed tap centers, and inline screenshots are downscaled to `540 px` wide by default (`raw: true` and `full_res: true` available).
- **Security defaults:** Every call logs to `mcp-audit.jsonl`, and raw ADB (`execute_adb_command`) is blocked by default unless enabled in `andromeda.toml`.

```json
{
  "mcpServers": {
    "andromeda": {
      "command": "node",
      "args": ["<ANDROMEDA_BIN_DIR>/andromeda-mcp.cjs"]
    }
  }
}
```

See the full tool list and client configs on the [MCP Setup docs](https://geervan.github.io/Andromeda/mcp.html) (or copy a ready-made prompt from **MCP Setup** in the Desktop app).

---

## Benchmarks

Same-AVD comparisons (no apples-to-oranges): `Pixel_6` Stock vs. Optimized, `pixel_a15` Unoptimized vs. Optimized (60s-settled on a 12-thread / 7.3 GB Windows host, Play Store kept ON), and `lean_a16` Pure AOSP as-is:

| Metric | `Pixel_6` Stock | `Pixel_6` Opt. | `pixel_a15` Unopt.* | `pixel_a15` Opt.* | `lean_a16` (as-is) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Idle host CPU** (25s avg, settled) | 23.33% | **4.96%** (-78.7%) | 35.05% | **4.24%** (-87.9%) | **2.43%** |
| **Idle PC RAM** (60s WS) | 3,245 MB | 3,252 / 3,277 MB | 1,994.4 MB | **1,636.4 MB** (-18.0%) | 2,656 MB |
| **Android `MemAvailable`** | 632.4 MB | 796.2 MB | 830.7 MB | **876.1 MB** | 471.8 MB (of 1.5G) |
| **Cold boot** | 61.61 s | 69.54 / 63.18 s | 47.91 s | 52.10 s | **49.79 s** |
| **Total disk** (`daemon down`) | 11.26 GB | 11.26 GB | 3.16 GB (image+AVD) | 3.16 GB (image+AVD) | **2.63 GB** |
| **Wake from Freeze** | N/A | N/A | N/A | **4.11 s** (from 0 MB) | **4.66 s** (from 0 MB) |

`Pixel_6` and `lean_a16` were measured on a 16-thread / 15.64 GB Windows host. \*`pixel_a15` Unoptimized vs. Optimized (60s-settled) was measured on a 12-thread / 7.3 GB Windows host; see full tables on the [Benchmarks docs](https://geervan.github.io/Andromeda/benchmarks.html).

---

## Authors

- **Geervan** · [github.com/Geervan](https://github.com/Geervan)
- **Aditi Kishore** · [github.com/adtkre](https://github.com/adtkre)
