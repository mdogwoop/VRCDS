<div align="center">

<img src="assets/vrcds_icon_512.png" alt="VRCDS Logo" width="112" />

# VRCDS

**VRChatのフレンド体験を、ニンテンドー3DSで。**

[![License: GPL v3](https://img.shields.io/badge/License-GPLv3-blue.svg)](LICENSE)
[![Platform: Nintendo 3DS](https://img.shields.io/badge/Platform-Nintendo%203DS%20%2F%202DS-red.svg)](#インストール)
[![Language: Rust](https://img.shields.io/badge/Written%20in-Rust-orange.svg)](#ソースからのビルド)

[English](README.md) | [简体中文](README.zh-CN.md) | [繁體中文](README.zh-TW.md) | **日本語**

</div>

---

## スクリーンショット

<div align="center">
  <img src="docs/screenshots/vrcds_showcase.png" alt="Original Nintendo 3DS（アクアブルー）と New Nintendo 2DS XL での VRCDS 動作画面" width="880" />
  <br />
  <sub><b>左奥：</b>New Nintendo 2DS XL — プロフィール画面（バッジ、現在ワールド、自己紹介、SNSアイコン）&nbsp;|&nbsp; <b>右手前：</b>Original Nintendo 3DS（アクアブルー）— 上下画面連動フレンドワールド一覧</sub>
</div>

---

## 主な機能

- QRコード＆パスワードログイン（2FA対応）
- マルチアカウント切り替え
- プレイ中ワールド一覧＆インスタンス詳細
- インスタンスへの自分招待（Invite Myself）
- オンライン・オフライン・お気に入りグループ別フレンド一覧
- プロフィール、展示バッジ＆SNSリンクQRコード
- ステータス＆ステータスメッセージ編集
- 通知センター（v1・v2対応）
- 多言語UI（简体中文 / 繁體中文 / English / 日本語）

---

## インストール

3DS の **FBI**（*Remote Install → Scan QR Code*）で以下のQRコードを読み取ると、最新の `VRCDS.cia` を直接ダウンロード・インストールできます：

<img src="docs/screenshots/install_qr.png" alt="FBI インストール用QRコード" width="200" height="200" />

または [Releases](https://github.com/mdogwoop/VRCDS/releases/latest) から手動でダウンロードしてください：
- **CIA（推奨）**：**FBI** から `VRCDS.cia` をインストール。
- **3DSX**：`VRCDS.3dsx` を `sdmc:/3ds/vrcds/` にコピーし、Homebrew Launcher から起動。

---

## ソースからのビルド

### 必要な環境
- [devkitPro](https://devkitpro.org/)（`3ds-dev`、`3ds-curl`、`3ds-mbedtls`、`3ds-zlib`、`citro2d`、`citro3d`）
- Rust nightly ツールチェーン + [`cargo-3ds`](https://github.com/rust3ds/cargo-3ds)
- `bannertool` および `makerom`（`.cia` パッケージ作成用）

### ビルドとテスト

```bash
# 1. PC向けユニットテストおよび Old 3DS 負荷シミュレーションテストの実行
cargo test

# 2. 3DS向け最適化 Release ビルド（.elf / .3dsx を生成）
cargo 3ds build -p vrcds-app --release
```

> **バナー音声について**：公式リリースの `.cia` には商用ライセンス取得済みの3秒間HOMEメニューバナー音声が含まれていますが、公開リポジトリには含まれていません。ソースから `.cia` をビルドする場合は、`bannertool` と `makerom` を実行する前に任意の3秒以内のステレオWAVファイルを `assets/vrcds_banner.wav` として配置してください。詳細は [THIRD_PARTY_ASSETS.md](THIRD_PARTY_ASSETS.md) をご覧ください。

---

## ライセンスとサードパーティ資産

- **ソースコード**：**GNU General Public License v3.0 (GPLv3)** の下で公開されています。全文は [LICENSE](LICENSE) をご覧ください。
- **サードパーティライブラリ・資産**：GPLv3 対象外の商用バナー音声およびアイコンの帰属（`Simple Icons`、`Lucide`）については [THIRD_PARTY_ASSETS.md](THIRD_PARTY_ASSETS.md) をご覧ください。
- *VRChat は VRChat Inc. の商標です。VRCDS は非公式の独立したコミュニティ製自作ソフトであり、VRChat Inc. および任天堂株式会社とは一切関係ありません。*
