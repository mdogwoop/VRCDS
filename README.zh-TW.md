<div align="center">

<img src="assets/vrcds_icon_512.png" alt="VRCDS Logo" width="112" />

# VRCDS

**你的 VRChat 好友社交，現已登陸 3DS。**

[![License: GPL v3](https://img.shields.io/badge/License-GPLv3-blue.svg)](LICENSE)
[![Platform: Nintendo 3DS](https://img.shields.io/badge/Platform-Nintendo%203DS%20%2F%202DS-red.svg)](#安裝方式)
[![Language: Rust](https://img.shields.io/badge/Written%20in-Rust-orange.svg)](#從原始碼建置)

[English](README.md) | [简体中文](README.zh-CN.md) | **繁體中文** | [日本語](README.ja.md)

</div>

---

## 畫面預覽

<div align="center">
  <img src="docs/screenshots/vrcds_showcase.png" alt="VRCDS 在 Original Nintendo 3DS（水藍色）與 New Nintendo 2DS XL 上的執行畫面" width="880" />
  <br />
  <sub><b>左後：</b>New Nintendo 2DS XL — 個人主頁（徽章、目前世界、簡介與社群圖示）&nbsp;|&nbsp; <b>右前：</b>Original Nintendo 3DS（水藍色）— 320px 上下螢幕連貫好友世界列表</sub>
</div>

---

## 功能特色

- 掃碼登入與帳號密碼登入（支援 2FA）
- 多帳號快速切換
- 好友在玩世界與房間詳情
- 一鍵邀請自己加入房間
- 線上、離線與收藏分組好友篩選
- 個人/好友主頁、展示徽章與社群連結 QR Code
- 四色線上狀態燈與狀態語編輯
- 通知中心（v1 與 v2 通知）
- 多語言介面（简体中文 / 繁體中文 / English / 日本語）

---

## 安裝方式

使用 3DS 上的 **FBI**（*Remote Install → Scan QR Code*）直接掃描下方 QR Code，即可下載並安裝最新版 `VRCDS.cia`：

<img src="docs/screenshots/install_qr.png" alt="FBI 掃碼安裝 QR Code" width="200" height="200" />

或前往 [Releases](https://github.com/mdogwoop/VRCDS/releases/latest) 頁面手動下載：
- **CIA（推薦）**：透過 **FBI** 安裝 `VRCDS.cia`。
- **3DSX**：將 `VRCDS.3dsx` 複製到 `sdmc:/3ds/vrcds/` 後透過 Homebrew Launcher 啟動。

---

## 從原始碼建置

### 環境需求
- [devkitPro](https://devkitpro.org/)（含 `3ds-dev`、`3ds-curl`、`3ds-mbedtls`、`3ds-zlib`、`citro2d`、`citro3d`）
- Rust nightly 工具鏈 + [`cargo-3ds`](https://github.com/rust3ds/cargo-3ds)
- `bannertool` 與 `makerom`（用於打包 `.cia`）

### 編譯與測試

```bash
# 1. 執行 PC 端單元測試與 Old 3DS 硬體受限模擬壓測
cargo test

# 2. 交叉編譯最佳化 3DS Release（產生 .elf / .3dsx）
cargo 3ds build -p vrcds-app --release
```

> **關於橫幅音訊的說明**：官方發佈的 `.cia` 內含一段商業授權的 3 秒 HOME 選單橫幅音樂，該音訊檔案未收錄於本公開倉庫中。從原始碼打包 `.cia` 時，請在執行 `bannertool` 與 `makerom` 前自行於 `assets/vrcds_banner.wav` 放置一段 3 秒以內的立體聲 WAV 音訊。詳見 [THIRD_PARTY_ASSETS.md](THIRD_PARTY_ASSETS.md)。

---

## 開源授權與第三方資產

- **原始碼**：採用 **GNU General Public License v3.0 (GPLv3)** 授權條款開源，完整內容請見 [LICENSE](LICENSE)。
- **第三方函式庫與資產**：排除於 GPLv3 之外的商業橫幅音訊及圖示歸屬（`Simple Icons`、`Lucide`）詳見 [THIRD_PARTY_ASSETS.md](THIRD_PARTY_ASSETS.md)。
- *VRChat 為 VRChat Inc. 的商標。VRCDS 為獨立的非官方社群自製軟體，與 VRChat Inc. 及任天堂（Nintendo）無任何關聯。*
