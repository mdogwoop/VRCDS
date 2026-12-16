<div align="center">

<img src="assets/vrcds_icon_512.png" alt="VRCDS Logo" width="112" />

# VRCDS

**Your VRChat friendship is now available on 3DS.**

[![License: GPL v3](https://img.shields.io/badge/License-GPLv3-blue.svg)](LICENSE)
[![Platform: Nintendo 3DS](https://img.shields.io/badge/Platform-Nintendo%203DS%20%2F%202DS-red.svg)](#installation)
[![Language: Rust](https://img.shields.io/badge/Written%20in-Rust-orange.svg)](#building-from-source)

**English** | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | [日本語](README.ja.md)


</div>

---

## Screenshots

<div align="center">
  <img src="docs/screenshots/vrcds_showcase.png" alt="VRCDS running on Original Nintendo 3DS (Aqua Blue) and New Nintendo 2DS XL" width="880" />
  <br />
  <sub><b>Back-Left:</b> New Nintendo 2DS XL — Profile view with badges, live world, bio &amp; social icons &nbsp;|&nbsp; <b>Front-Right:</b> Original Nintendo 3DS (Aqua Blue) — Seamless 320px dual-screen Active Worlds feed</sub>
</div>

---

## Features

- QR code & password login (2FA supported)
- Multi-account switching
- Active worlds & room details
- Self-invite to instances
- Online, offline & favorite friends
- User profiles, badges & social link QR codes
- Status & status message editor
- Notifications (v1 & v2)
- Multi-language UI (简体中文 / 繁體中文 / English / 日本語)

---

## Installation

You can scan the QR code below with **FBI** (*Remote Install → Scan QR Code*) to download and install the latest `VRCDS.cia` directly on your 3DS:

<img src="docs/screenshots/install_qr.png" alt="FBI Install QR Code" width="200" height="200" />

Or download manually from the [Releases](https://github.com/mdogwoop/VRCDS/releases/latest) page:
- **CIA (Recommended)**: Install `VRCDS.cia` via **FBI**.
- **3DSX**: Copy `vrcds-app.3dsx` to `sdmc:/3ds/vrcds/` and launch via the Homebrew Launcher.

---

## Building from Source

### Prerequisites
- [devkitPro](https://devkitpro.org/) with `3ds-dev`, `3ds-curl`, `3ds-mbedtls`, `3ds-zlib`, `citro2d`, `citro3d`
- Rust nightly toolchain + [`cargo-3ds`](https://github.com/rust3ds/cargo-3ds)
- `bannertool` & `makerom` (for `.cia` packaging)

### Build & Test

```bash
# 1. Run host PC unit & Old 3DS soak-simulation tests
cargo test

# 2. Cross-compile optimized 3DS Release binary (.elf / .3dsx)
cargo 3ds build -p vrcds-app --release
```

> **Note on Banner Audio**: Official release `.cia` builds include a commercially licensed 3-second HOME Menu banner jingle that is excluded from this public repository. When building `.cia` from source, place your own stereo WAV (≤ 3 seconds) at `assets/vrcds_banner.wav` before running `bannertool` and `makerom`. See [THIRD_PARTY_ASSETS.md](THIRD_PARTY_ASSETS.md) for details.

---

## License & Third-Party Assets

- **Source Code**: Licensed under the **GNU General Public License v3.0 (GPLv3)**. See [LICENSE](LICENSE) for the full text.
- **Third-Party Libraries & Assets**: See [THIRD_PARTY_ASSETS.md](THIRD_PARTY_ASSETS.md) for details on excluded commercial banner audio and icon attributions (`Simple Icons`, `Lucide`).
- *VRChat is a trademark of VRChat Inc. VRCDS is an independent, unofficial community homebrew project and is not affiliated with VRChat Inc. or Nintendo.*
