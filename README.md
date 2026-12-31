<div align="center">

<img src="./assets/logo_icon.png" alt="WeWill VBAN Logo" width="82" />

# WeWill VBAN

### Send your audio to another device!

<br />

[![Release](https://img.shields.io/github/v/release/WeWillClub/WeWill-VBAN?color=10B981&label=Release&style=flat-square)](https://github.com/WeWillClub/WeWill-VBAN/releases)
[![CI Build](https://img.shields.io/github/actions/workflow/status/WeWillClub/WeWill-VBAN/build.yml?label=CI%20Build&style=flat-square)](https://github.com/WeWillClub/WeWill-VBAN/actions)
[![License: MPL-2.0](https://img.shields.io/badge/License-MPL--2.0-38BDF8?style=flat-square)](./LICENSE)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%2F11%20x64-0F172A?style=flat-square)](https://github.com/WeWillClub/WeWill-VBAN/releases)
[![Built with Rust](https://img.shields.io/badge/Built%20with-100%25%20Pure%20Rust-F74C00?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)

[![Downloads](https://img.shields.io/github/downloads/WeWillClub/WeWill-VBAN/total?style=for-the-badge&label=DOWNLOADS&labelColor=555555&color=2563eb)](https://github.com/WeWillClub/WeWill-VBAN/releases)
[![Stars](https://img.shields.io/github/stars/WeWillClub/WeWill-VBAN?style=for-the-badge&label=STARS&labelColor=555555&color=2563eb)](https://github.com/WeWillClub/WeWill-VBAN/stargazers)
[![Forks](https://img.shields.io/github/forks/WeWillClub/WeWill-VBAN?style=for-the-badge&label=FORKS&labelColor=555555&color=2563eb)](https://github.com/WeWillClub/WeWill-VBAN/forks)
[![Repo Views](https://komarev.com/ghpvc/?username=WeWillClub-WeWill-VBAN&label=REPO+VIEWS&style=for-the-badge&color=2563eb&labelColor=555555)](https://github.com/WeWillClub/WeWill-VBAN)

**English** &nbsp;•&nbsp; [فارسی (Persian)](./README.fa.md)

<br />

<img src="./docs/assets/hero-banner.jpg" alt="WeWill VBAN — Stream Deck & Desktop Audio Router" width="100%" />

</div>

<br />

**WeWill VBAN** is an ultra-lightweight, open-source Windows desktop audio router and **VBAN** UDP sender written in **100% pure Rust** (`eframe` / `egui` GPU-accelerated UI, native `windows` WASAPI & DWM integration), paired with a pure-Rust **Elgato Stream Deck / HotSpot / Redragon StreamDock** companion plugin (`tiny-skia` + `ab_glyph` + `tokio`).

Capture audio directly from specific running applications — no virtual audio cables required, no changes to your default Windows playback device — organize them into **Audio Groups**, shape loudness with selectable perceptual volume curves and **OBS-style dBFS VU meters**, and stream uncompressed **48 kHz 16-bit stereo PCM** over your local network to **OBS Studio**, **Voicemeeter**, or any VBAN-compatible receiver.

### Built for Streaming — Minimal Overhead

| Component | Binary Size | Idle / Tray CPU | Active RAM (WS) | Tray RAM (WS) |
| :--- | :---: | :---: | :---: | :---: |
| **Desktop App (`WeWillVBAN.exe`)** | **~8.6 MB** | **~0.15–0.3%** | **~30–47 MB** | **~12–16 MB** |
| **Stream Deck Plugin (`WeWillVbanPlugin.exe`)** | **~2.9 MB** | **~0.07%** | **~12 MB** | **~12 MB** |

*(Measured on Windows 10/11 x64 streaming 4 active VBAN groups / ~14 audio sources — zero external runtimes required.)*

---

## Preview

<p align="center">
  <img src="./docs/assets/desktop-ui-real.png" alt="WeWill VBAN Desktop App" width="96%" /><br />
  <sub><strong>Desktop App (Pure Rust)</strong> — Live Windows accent color, OBS-style dBFS meters, click-to-copy IP pill &amp; live <code>VBAN / Sys / Free</code> bandwidth readout</sub>
</p>

<br />

<p align="center">
  <img src="./docs/assets/streamdeck-real-gallery.png" alt="WeWill VBAN Stream Deck / StreamDock Plugin" width="96%" /><br />
  <sub><strong>Stream Deck / StreamDock Plugin (Pure Rust)</strong> — 6 key layouts &amp; 3 knob displays rendered natively with <code>tiny-skia</code> &amp; <code>ab_glyph</code></sub>
</p>

---

## Downloads

Grab the latest standalone pure-Rust build (no `.NET` or external runtime needed) from **[GitHub Releases](https://github.com/WeWillClub/WeWill-VBAN/releases)**:

| Package | Best For |
| :--- | :--- |
| **`WeWillVBAN-Setup-vX.Y.Z.exe`** | Most users — Per-User installer (no admin prompt), installs to `<chosen>\WeWill\wewill-vban`, auto-detects Stream Deck / StreamDock plugin folder (or prompts for a custom path), clean uninstaller |
| **`WeWillVBAN-Portable-vX.Y.Z.zip`** | Portable setups — extract and run `WeWillVBAN.exe` (includes `plugin\` folder) |
| **`com.wewill.vban.streamDeckPlugin`** | Standalone plugin package — double-click to import into Elgato Stream Deck or StreamDock |

Each release includes `SHA256SUMS.txt` so you can verify file integrity.

> **Note about Windows SmartScreen:** Because early releases are unsigned community builds, Windows SmartScreen may show an *Unknown publisher* prompt on first launch. You can verify checksums against `SHA256SUMS.txt` or inspect the reproducible GitHub Actions build workflow.

---

## Key Features

### Desktop App (`src/`)
- **100% Native Pure Rust Engine:** Lock-free SPSC audio ring buffers, dedicated WASAPI capture threads, native DWM dark/light/rounded titlebar, instant tray minimize (`<0.3%` CPU, `~12–16 MB` RAM), and bounded fast shutdown (`<200 ms`).
- **Native WASAPI Process Loopback:** Captures individual app audio trees (games, browsers, Discord, Telegram, music players, etc.) on Windows 10/11 without altering your default playback device. Also supports **System Audio Loopback** and **Microphones / Line-In**.
- **Audio Groups & Low-Latency VBAN Engine:** Unlimited custom groups streaming 28-byte standard VBAN UDP packets (`48,000 Hz`, 16-bit Stereo PCM) over local LAN with zero internet consumption (~1.6 Mbps per active group), VPN-bypass adapter binding, and a crisp **click-to-copy IP pill** right in the top bar.
- **Live Bandwidth Breakdown (`VBAN / Sys / Free`):** Top-bar capsule clearly separates **WeWill VBAN UDP traffic** from **Total PC Network traffic** and **Free Link Headroom**. Click it to jump straight into `Help & Guide → Technical & Network` for a live 4-card breakdown.
- **Live Windows Accent Color & Bilingual UI (EN / FA):** Automatically matches your Windows 10/11 Dark/Light mode and live DWM Accent color (plus 6 built-in accent presets). Switch between **English** and **Persian** (`Vazirmatn` embedded with contextual shaping) while keeping layout cleanly **LTR**.
- **Perceptual Volume Curves & OBS-Style dBFS Meters:** Switch between **Balanced (`x²`)**, **OBS Studio (`x³`)**, and **Linear (`x`)** response curves in `Settings → General`. All live VU meters use OBS-style `-60 to 0 dB` scaling with green/amber/red zones and atomic peak hold.
- **Import / Export Backup:** Export your entire configuration (groups, sources, volumes, curve, theme, language, hotkeys, Stream Deck preferences, network adapter) to `.json` and restore it anywhere (backward-compatible with legacy configs and creates a `.pre-import.bak` safety copy).
- **Lightweight GitHub Update Checker:** Checks `WeWillClub/WeWill-VBAN` once on launch (no background polling or telemetry), plus a manual **Check for Updates** button in `Settings → About`.
- **Global Hotkeys, System Tray & Log Rotation:** Per-group/per-source/master mute shortcuts, minimize-to-tray lifecycle (moves cleanly to Background Processes), 1 MB rotating startup log, and native `HKCU\...\Run` startup with `--tray`.

### Stream Deck & StreamDock Plugin (`plugin/`)
Compatible with **Elgato Stream Deck** and **HotSpot / Redragon StreamDock** (`.sdPlugin` format) via zero-port Windows Named Pipe (`\\.\pipe\WeWillVBAN_IPC` — `0 Mbps` LAN traffic):
- **Pure-Rust Renderer (`tiny-skia` + `ab_glyph`):** Razor-sharp native rendering with embedded Persian fallback shaping, vector arrows/tree branches, and `~2.9 MB` standalone footprint.
- **Multi Volume Meter (Key & Knob):** Compact OBS-style live volume bars in Horizontal or Vertical orientation, Stacked or Compact density, label alignment & truncation modes (`M`, `Mic.`, `Micr.`, `Micr`), customizable **Label Font Size**, optional **Volume % readout** (6 positions: `Opposite`, `Left Edge`, `Right Edge`, `Before Name`, `After Name`, `Bar Right` with independent font scaling), fader dBFS ceiling marker, multi-select `Mute Specific Items`, subfolder drill-down, and configurable `1× / 2× / 3× Click` & `Scroll` gestures.
- **Navigator Pair (1: Browser + 2: Volume & Mute Knob/Key):** Browse groups/sources with a companion knob or key showing live state; supports configurable `1× / 2× / 3× Click` & `Scroll`, inline Volume & Mute view, and synced pair grouping in the editor.
- **Capture Active Window Audio:** One-tap capture of whichever window is currently focused into your chosen group (`Per-Window Toggle` or `Single-Slot Latch` modes, including UWP/Store app child PID resolution).
- **Smart Selector & Edit Knob**, **Mute Toggle**, and **Master Mute All**.
- **Full Browser Editor:** Click **Full Editor** inside any action's Property Inspector to open a flicker-free, real-time loopback web editor (`127.0.0.1` ephemeral port with random token) featuring live hardware preview, drag-and-drop bar ordering, and a single-tab switcher across all active Stream Deck controls.

---

## Setting Up a VBAN Receiver on the Target System

**WeWill VBAN is a VBAN Sender (Transmitter).** To hear or record the audio streams on the receiving PC (or the same PC via `127.0.0.1`), install one of these VBAN-compatible receivers:

<details>
<summary><strong>Option 1: OBS Studio (<code>obs-vban</code> plugin)</strong></summary>

1. Download [OBS Studio](https://obsproject.com/download) and install the **obs-vban** plugin ([GitHub Releases](https://github.com/norihiro/obs-vban/releases) · [OBS Forums](https://obsproject.com/forum/resources/vban-audio-plugin.1623/)) on the target PC.
2. Add a new **VBAN Receptor** audio source in OBS.
3. Match the settings from your Audio Group in WeWill VBAN:
   - **IP Address:** Sender PC's local IP shown in the top bar of WeWill VBAN (or `127.0.0.1` on the same PC)
   - **Port:** `6980` (default)
   - **Stream Name:** Exact match to the group's Stream Name (e.g., `game`, `voice`, `music`)
   - **Sample Rate:** `48000 Hz`
   - **Channels:** `2` (Stereo)
4. Make sure Windows Firewall on the receiving PC allows incoming **UDP port 6980**.

</details>

<details>
<summary><strong>Option 2: Voicemeeter or VB-Audio VBAN Receptor</strong></summary>

1. Download [Voicemeeter](https://vb-audio.com/Voicemeeter/) (Windows) or [VB-Audio VBAN Receptor / Tools](https://vb-audio.com/Voicemeeter/vban.htm) (Windows / macOS / iOS / Android).
2. Enable **VBAN** on the receiving app and add an Incoming Stream matching **IP**, **Port (`6980`)**, and **Stream Name**.
3. Route the incoming stream to your headphones, speakers, or a virtual cable such as [VB-CABLE](https://vb-audio.com/Cable/) (or Voicemeeter VAIO) to use it as a virtual microphone in Discord or other apps.

</details>

> **Tip:** On the same PC, use `127.0.0.1`. Between two PCs, prefer wired Ethernet (or `5 GHz` Wi-Fi) for zero jitter.

---

## Building From Source

Prerequisites: Windows 10/11 (x64), [Rust (stable MSVC)](https://rustup.rs/), and optionally [Inno Setup 6](https://jrsoftware.org/isinfo.php).

```powershell
# Run unit & integration tests (desktop app + plugin)
cargo test --workspace --no-fail-fast

# Build both release binaries (target\release\WeWillVBAN.exe & WeWillVbanPlugin.exe)
cargo build --release --workspace

# Build full release bundle (Setup.exe + Portable ZIP + .streamDeckPlugin + SHA256SUMS.txt)
.\scripts\package-release.ps1 -Version "1.0.0"
```

---

## License & Trademarks

- Licensed under the **[Mozilla Public License Version 2.0 (MPL-2.0)](./LICENSE)**.
  - Modifications to existing files in this repository must remain open source under MPL-2.0 with attribution preserved.
  - New independent files you add may be licensed differently.
- Third-party Rust crate and font notices are listed in [THIRD_PARTY_NOTICES.md](./THIRD_PARTY_NOTICES.md).
- **Trademark Notice:** `VBAN`, `VB-Audio`, and `Voicemeeter` are trademarks of **VB-Audio Software (Vincent Burel)**. WeWill VBAN is an independent open-source tool compatible with the public VBAN protocol specification and is not officially affiliated with or endorsed by VB-Audio Software.
