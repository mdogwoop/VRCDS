<div align="center">

<img src="assets/vrcds_icon_512.png" alt="VRCDS Logo" width="112" />

# VRCDS

**你的 VRChat 好友社交，现已登陆 3DS。**

[![License: GPL v3](https://img.shields.io/badge/License-GPLv3-blue.svg)](LICENSE)
[![Platform: Nintendo 3DS](https://img.shields.io/badge/Platform-Nintendo%203DS%20%2F%202DS-red.svg)](#安装)
[![Language: Rust](https://img.shields.io/badge/Written%20in-Rust-orange.svg)](#从源码构建)

[English](README.md) | **简体中文** | [繁體中文](README.zh-TW.md) | [日本語](README.ja.md)

</div>

---

## 界面预览

<div align="center">
  <img src="docs/screenshots/vrcds_showcase.png" alt="VRCDS 在 Original Nintendo 3DS（海蓝色）与 New Nintendo 2DS XL 上的运行效果" width="880" />
  <br />
  <sub><b>左后：</b>New Nintendo 2DS XL — 个人主页（徽章、当前世界、简介与社交图标）&nbsp;|&nbsp; <b>右前：</b>Original Nintendo 3DS（海蓝色）— 320px 上下屏贯通好友世界列表</sub>
</div>

---

## 功能特性

- 扫码登录与账号密码登录（支持 2FA）
- 多账号快速切换
- 好友在玩世界与房间详情
- 一键邀请自己加入房间
- 在线、离线与收藏分组好友筛选
- 个人/好友主页、展示徽章与社交链接二维码
- 四色在线状态灯与状态语编辑
- 通知中心（v1 与 v2 通知）
- 多语言界面（简体中文 / 繁體中文 / English / 日本語）

---

## 安装

使用 3DS 上的 **FBI**（*Remote Install → Scan QR Code*）直接扫描下方二维码即可下载安装最新版 `VRCDS.cia`：

<img src="docs/screenshots/install_qr.png" alt="FBI 扫码安装二维码" width="200" height="200" />

或者前往 [Releases](https://github.com/mdogwoop/VRCDS/releases/latest) 页面手动下载：
- **CIA（推荐）**：通过 **FBI** 安装 `VRCDS.cia`。
- **3DSX**：将 `VRCDS.3dsx` 复制到 `sdmc:/3ds/vrcds/` 后通过 Homebrew Launcher 启动。

---

## 从源码构建

### 环境依赖
- [devkitPro](https://devkitpro.org/)（包含 `3ds-dev`、`3ds-curl`、`3ds-mbedtls`、`3ds-zlib`、`citro2d`、`citro3d`）
- Rust nightly 工具链 + [`cargo-3ds`](https://github.com/rust3ds/cargo-3ds)
- `bannertool` 与 `makerom`（用于打包 `.cia`）

### 编译与测试

```bash
# 1. 运行 PC 端单元测试与 Old 3DS 硬件受限仿真压测
cargo test

# 2. 交叉编译优化版 3DS Release（生成 .elf / .3dsx）
cargo 3ds build -p vrcds-app --release
```

> **关于横幅音频的说明**：官方发布的 `.cia` 包含一段商业授权的 3 秒 HOME 菜单横幅音乐，该音频文件未包含在本公开仓库中。从源码打包 `.cia` 时，请在运行 `bannertool` 与 `makerom` 前自行在 `assets/vrcds_banner.wav` 放置一段 3 秒以内的立体声 WAV 音频。详见 [THIRD_PARTY_ASSETS.md](THIRD_PARTY_ASSETS.md)。

---

## 开源许可与第三方资产

- **源代码**：采用 **GNU General Public License v3.0 (GPLv3)** 协议开源，完整条款见 [LICENSE](LICENSE)。
- **第三方库与资产**：排除在 GPLv3 之外的商业横幅音频及图标归属（`Simple Icons`、`Lucide`）详见 [THIRD_PARTY_ASSETS.md](THIRD_PARTY_ASSETS.md)。
- *VRChat 是 VRChat Inc. 的商标。VRCDS 是独立的非官方社区自制软件，与 VRChat Inc. 及任天堂（Nintendo）无任何关联。*
