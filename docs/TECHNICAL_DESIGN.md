# VRCDS — Nintendo 3DS VRChat 好友管理工具技术方案（v3 · 真实 API & 物理双屏对齐版）

> **项目名称**：VRCDS（VRChat Companion for Nintendo 3DS）  
> **目标平台**：Nintendo 3DS / New Nintendo 3DS（`armv6k-nintendo-3ds` / Horizon OS）  
> **开发语言**：Rust（Nightly + `cargo-3ds` + `ctru-rs` + `citro2d`）  
> **开源协议**：GNU General Public License v3.0（GPLv3）  
> **Figma 设计稿**：[VRCDS - 3DS VRChat Companion UI Design](https://www.figma.com/design/vZSQTCihPTpcGN4wHGyExj)  
> **参考源码**：本地 `VRCX-0`、`VRCX`、`VRCM` 仓库 + 实测 VRChat 官方 API v1 响应样本

---

## 1. 真实 VRChat API 实测发现（决定功能与架构的核心依据）

通过对真实 VRChat 账号（280 位好友）调用官方 API v1 实测抓包，我们确认了以下直接决定 3DS 产品设计与性能优化上限的关键事实：

| 实测接口 | 实测响应体积 | 核心可用字段 | 对 3DS 设计的直接影响 |
| :--- | :--- | :--- | :--- |
| `POST /auth/device/code` & `/auth/device/status` | ~300 B | `deviceCode`、`verificationUrlComplete`、`interval`、`expiresIn`、登录后下发 `auth` Cookie | **3DS 首选登录方式**：上屏直接渲染二维码供手机扫码（`vrchat.com/home/device` 手动入口目前不可用，仅保留扫码或账号密码软键盘登录），退出登录后自动重新拉取新二维码。 |
| `GET /image/{fileId}/{ver}/{size}` | **64px = 4.6 KB**<br>**128px = 12.4 KB**<br>256px = 33.6 KB | VRChat 官方 CDN **原生支持 `64` / `128` / `256` 尺寸缩放** | **3DS 图片加载完全可行！** 玩家圆形头像直接拉 `64px`（~6 KB），世界封面直接拉 `128px`（~12 KB），无需下载 MB 级原图，极大节省 3DS Wi-Fi 带宽与 CPU 解码耗时。 |
| `GET /auth/user` | ~3.5 KB | `displayName`、`status`、`statusDescription`、**`statusHistory`**、`friends`（ID 数组）、`pronouns`、`isBoopingEnabled`、`iconUrl`、`currentAvatarThumbnailImageUrl` | 1. 新版 API 中 `onlineFriends`/`activeFriends` 已为空，**必须**通过 `/auth/user/friends` 分页拉取。<br>2. **`statusHistory`** 可直接在 3DS 上一键复用历史状态语，免打字！ |
| `GET /auth/user/friends?offline=false&n=20` | **21.6 KB**（约 1.08 KB/人） | `id`、`displayName`、`status`、`statusDescription`、`location`、`platform`（`standalonewindows`/`android`/`web`）、`iconUrl`、`currentAvatarImageUrl`、`tags` | 1. 好友列表**不含世界名称与房间人数**，只有 `location`（`wrld_xxx:...` / `private` / `offline`）。<br>2. `platform == "web"` 且 `location == "offline"` 即“网页端活跃（Active on Web）”。<br>3. 头像优先 `iconUrl`，为空时回退 `currentAvatarImageUrl`。 |
| `GET /instances/{worldId}:{instanceId}` | **~9.9 KB** | **直接内嵌完整 `world` 对象**（`world.name`、`world.authorName`、`world.thumbnailImageUrl`）+ `displayName`（房间名）、`type`、`region`、`n_users`、`capacity`、`platforms`（PC/Android/iOS 人数）、`ageGate`、`queueSize` | **重大网络优化发现**：按 `location` 聚合去重后，**单次请求 `/instances/{loc}` 即可同时拿到世界信息 + 实例人数**，无需再单独请求 `/worlds/{worldId}`，直接削减 **50%** 房间查询 RTT 与流量！ |
| `GET /favorite/groups` & `/favorites?type=friend` | ~3.6 KB + ~1.7 KB | 用户自定义收藏分组（如 `group_0`、`group_1`、`group_2` 等及其 `displayName`） | 好友筛选应直接映射用户真实的 VRChat 收藏分组，而非简陋的单一星标。 |
| `GET /profile/{userId}?asSelf=true` | ~3.2 KB | 完整个人主页字段：`bio`、`bioLinks`、`badges`（含 `showcased` 展示标记）、`languages`（`language_zho`/`cmn`/`eng`）、`bannerUrl`、`hasVrcPlus`、`pronouns` | **「我的页面」与用户主页核心数据源**：上屏专注展示个人身份、Banner、语言与展示徽章；下屏滚动展示多行 Bio、社交链接、全部徽章与底部设置/登出。 |
| `GET /auth/user/notifications` | 极小（按条） | `invite`、`requestInvite`、`friendRequest`、Boop 等 | 配合 Pipeline WebSocket 实时推送，一键回复/同意/忽略。 |

---

## 2. 产品功能编排（面向真实 VRChat 玩家，去除开发者调试项）

结合 **VRCM（移动端社交优先）** 与 **VRCX / VRCX-0（高效信息管理）** 的设计经验，面向 3DS 双屏的真实高频场景精简为 **4 大核心模块**：

1. **扫码登录（Device Login）**
   - 上屏渲染高对比度二维码 + 自动刷新倒计时，手机直接扫码授权；退出登录后自动重新请求并刷新新二维码。
   - 下屏提供“重新生成二维码”、“账号密码登录（3DS 系统软键盘）”与“快速重连上次会话”。（不展示不可用的手动网页输入链接）
2. **在玩 / 同世界好友聚合（仿 3DS 原生通知列表：320px 物理居中贯通）**
   - **默认浏览态（未点击进入详情）**：严格遵循 Nintendo 3DS 原生通知应用的物理双屏对齐规范——上屏（400×240）与下屏（320×240）中心对齐，**上屏列表区域严格保持 `320 px` 居中宽度（左右各留 `40 px` 背景延伸区）**，卡片宽度（`304 px`）、世界封面（`82×54`）、圆形头像（`20 px`）与字号在上下屏完全 1:1 等比例。手指在下屏向上滑或按方向键时，下屏卡片无形变、无缝“穿透铰链”顶入上屏！
   - 渲染坐标公式：设全局逻辑滚动坐标为 `scroll_y`，铰链物理间距补偿为 `HINGE_GAP ≈ 24 px`，则上屏视口绘制区间为 `[scroll_y, scroll_y + 218]`（居中偏移 `x = +40`），下屏视口绘制区间为 `[scroll_y + 218 + HINGE_GAP, scroll_y + 218 + HINGE_GAP + 208]`（偏移 `x = 0`），同一份渲染代码一次绘制双屏。
   - **点击进入详情态**：点选某房间后上屏切换为该房间完整详情，支持一键 `Invite Me`（邀请自己加入）。
3. **好友列表与资料详情（统一圆形头像 + 真实世界封面）**
   - 所有玩家头像统一采用 **VRChat 官方正圆形设计** + 右下角状态圆点。
   - 下屏支持按 `在线` / 真实自定义收藏分组（`favorite_groups`）/ `网页` / `离线` 切换；上屏展示选中好友的圆形头像、Trust Rank、代词 `pronouns`、所在世界真实小封面卡片、备注 `note` 与快捷互动（邀请 / 请求 / Boop）。
4. **通知中心（Tab 3 — 独立双屏）**
   - 上屏预览当前选中通知详情（例如房间邀请直接展示被邀请的世界封面、**区域国旗图标**以及 **Windows / Android / Apple 平台人数图标**）。
   - 下屏列出带圆形头像的房间邀请、好友申请、Boop 等通知，支持一键回复/同意/忽略。
5. **我的页面（Tab 4 — 纯粹个人主页 + 真实透明徽章 + 简介链接整合）**
   - **上屏（400×240）**：专注于个人身份展示 —— 个人主页 Banner 背景 + 圆形头像 + 昵称/Trust Rank/VRC+/代词 + 当前状态 + 对齐 VRChat 官方中文的语言胶囊（`中文`/`官话`/`English`）+ **仅展示已勾选的 4 枚真实透明 PNG 徽章图片**（`badgeImageUrl`）。
   - **下屏（320×240 视口，支持向上滑动）**：
     - 首屏展示多行**个人简介（Bio）**，并与**社交链接（`bioLinks`）合并**：常见域名（如 Spotify、GitHub、X、Bilibili 等）带品牌图标，不常见域名仅显示简洁域名；点击任意链接直接弹出二维码供手机扫码打开（解决 3DS 自带浏览器过时问题）。
     - 右下角悬浮**圆形铅笔 FAB 按钮**：点击统一编辑状态灯、状态语、简介、代词、社交链接以及管理/勾选展示徽章。
     - 向下滑动到底部显示 **`设置`** 与 **`退出登录`**（仅登出不删除本地会话，无多余介绍文案）。

> **视觉图标规范**：
> - **服务器区域**：统一使用矢量微型国旗图标（🇯🇵 JP、🇺🇸 US、🇪🇺 EU、🇬🇧 GB 等），替代文字代码。
> - **在线平台**：PC 端统一使用 **Windows 图标**，移动端分别使用 **Android 机器人图标** 与 **Apple 图标**。
> - 以上图标全部预打包进单张 `256×256` `t3x` 静态纹理图集，3DS 端零额外 Draw Call。

> **关于性能监控与调试工具**：普通用户无需关心 FCRAM/VRAM/帧耗时。所有性能诊断面板仅在编译期通过 `#[cfg(feature = "dev-overlay")]` 启用，开发测试时通过组合键 `L + R + SELECT` 呼出，正式发布版完全隐藏。

---

## 3. VRCX-0 代码复用与许可证合规（GPLv3）

- **许可证完全兼容**：本项目（`main/LICENSE`）与 `VRCX-0` 主仓库均为 **GPL-3.0-only**；`vrchat-location` 为 `MIT OR Apache-2.0`；`ctru-rs` / `citro2d` / `mbedTLS` 均为 zlib/MIT/Apache-2.0。
- **精准复用与裁剪策略**：
  - **100% 直接复用**：`VRCX-0/crates/vrchat-location`（零外部依赖纯 Rust，完美解析 `wrld_...~hidden(...)~region(jp)`）。
  - **借鉴协议并重写零拷贝版**：参考 `VRCX-0/crates/vrchat-protocol` 中的 `auth/device_login.rs`、`friends.rs`、`instances.rs`、`notifications.rs`，剥离 `specta`、`regex`、`quick-xml`、`chrono`。
  - **彻底重写传输与存储层**：坚决不引入 `vrchat-client`（剔除 `tokio` / `reqwest` / `hyper` / `tokio-tungstenite` / `brotli` / `rustls-tls-native-roots`）和 `persistence`（剔除 `rusqlite`）、`media`（剔除 `image + rayon`）。

---

## 4. 3DS 极致“100× 性能优化”工程方案

以 **Old 3DS（ARM11 268MHz、64 MB FCRAM、6 MB VRAM）** 为最低兼容基线，对比桌面端 VRCX/VRCX-0（150~400 MB 内存）实现两个数量级的资源压缩：

```mermaid
flowchart TD
    subgraph Core0["Core 0: 主线程 (60 FPS UI / 静止降频 15 FPS)"]
        HID["按键 + 电阻屏触控"]
        C2D["citro2d 硬件合批渲染 + 3DS 系统共享字体"]
        Store["SoA 好友内存池 + 房间聚合索引 + RingBuffer"]
        VRAM["头像/缩略图 64x64 RGB565 LRU 池 (≤ 1.5 MB VRAM)"]
    end

    subgraph Core1["Core 1: 后台线程 (无 Tokio，纯同步/poll 状态机)"]
        TLS["soc:u + mbedTLS (TLS Session 复用 + HTTP/1.1 Keep-Alive)"]
        WS["VRChat Pipeline WebSocket (增量事件推送)"]
        Proj["流式零拷贝 JSON 字段投影 (serde Visitor + IgnoredAny)"]
        Dec["整数缩放解码器 (直出 RGB565 Morton 纹理)"]
    end

    SD["SD 卡二级缓存 (sdmc:/3ds/vrcds/)"]

    HID --> Store --> C2D
    VRAM --> C2D
    Store <-->|"定长无锁通道"| TLS
    WS --> Proj --> Store
    TLS --> Proj
    TLS --> Dec --> SD
    Dec --> VRAM
```

### 六大核心优化手段
1. **单次 `/instances/{loc}` 聚合查询**：按好友 `location` 去重后再请求 `/instances/{loc}`，直接利用其内嵌 `world` 字段，房间+世界查询请求数直接减半；同时配合 Pipeline WebSocket 增量推送（`friend-online` / `friend-offline` / `friend-location` / `friend-update`），彻底消灭周期性全量轮询。
2. **流式零拷贝 JSON 字段投影**：自定义 `serde::de::Visitor`，仅解析白名单字段，其余字段在词法阶段用 `IgnoredAny` 直接丢弃（零堆分配）；短字符串用 `CompactString` 栈内联（≤ 24B），世界 ID 与收藏分组名通过 String Interner 映射为 `u16` 索引。
3. **SoA 冷热分离内存布局**：280~1000 名好友的热数据（状态、排名、显示名、房间索引）连续紧凑存储，常驻堆内存控制在 **< 6 MB**，列表排序与分组筛选耗时 **< 0.1 ms**。
4. **无 Tokio 轻量网络栈（`soc:u` + `mbedTLS`）**：链接 devkitPro portlibs 的 ARMv6k 优化版 `mbedTLS`，开启 TLS Session Ticket 复用与 HTTP/1.1 Keep-Alive，二次请求延迟稳定在 `< 80 ms`。
5. **PICA200 硬件合批 + 系统共享字体**：使用 `C2D_FontLoadSystem` 直接映射 3DS NAND 内置中日英字库（**零外部字库体积与内存开销**）；所有 UI 卡片与图标打包为单张 `256×256` `t3x` 图集，静止 30 秒无操作自动降频至 15 FPS 省电。
6. **头像与世界缩略图 `RGB565` 量化 + SD 卡二级缓存**：直接向官方 CDN 请求 `64px` 圆形头像（~4.6 KB）与 `128px` 世界封面（~12.4 KB），在 Core 1 解码量化为 `RGB565` 并写入 `sdmc:/3ds/vrcds/cache/` 二级缓存，显存内以固定 128 槽位 LRU 池管理（总计 ≤ 1.5 MB VRAM）。

---

## 5. 工程目录结构与分阶段开发计划

```text
VRCD/main/
├── Cargo.toml                  # Workspace (opt-level="s", lto="fat", panic="abort", strip=true)
├── .cargo/config.toml          # armv6k-nintendo-3ds 交叉编译配置
├── LICENSE                     # GPL-3.0-only
├── docs/
│   └── TECHNICAL_DESIGN.md     # 本技术方案
└── crates/
    ├── vrcds-protocol/         # Device Login / Friends / Instances / Favorites 零拷贝投影协议
    ├── vrcds-net-3ds/          # soc:u + mbedTLS Keep-Alive + Pipeline WebSocket
    ├── vrcds-store/            # SoA 好友表、房间聚合器、String Interner、SD 卡缓存
    ├── vrcds-ui-c2d/           # citro2d 双屏渲染（扫码登录 / 320px物理对齐在玩 / 好友 / 状态与通知）
    └── vrcds-app/              # 3DS 入口（Core 0/1 调度、Swkbd 备选输入、可选 dev-overlay）
```

### 里程碑规划
- **M1（双屏 UI 骨架 & 扫码登录）**：跑通 `cargo-3ds` + `citro2d` 双屏渲染与系统共享字体；实现 `mbedTLS` HTTPS 客户端与 Device Login 二维码生成（纯 Rust `qrcode` 矩阵直接绘制到上屏），完成真机/模拟器扫码登录与 Cookie 加密持久化。
- **M2（在玩聚合首页 & 好友收藏分组）**：接入 `vrchat-location`、流式 JSON 投影与 `/instances/{loc}` 聚合查询，跑通“在玩（同世界好友聚合）”与“好友列表（含真实收藏分组 + 完整资料）”双屏交互。
- **M3（Pipeline 实时推送 & 互动与状态切换）**：接入 WebSocket 实时事件、通知中心（接受/忽略）、`Invite Me` / `Request Invite` / `Boop` 快捷互动，以及基于 `statusHistory` 的一键状态切换。
- **M4（头像缓存 & 3DS 实机压测打磨）**：完成 `64×64 RGB565` 异步解码与 SD 卡二级缓存、静止降频省电，在 Old 3DS 实机 300+ 好友场景下验证内存 `< 6 MB`、稳定 60 FPS，打包发布首个 GPLv3 `.3dsx` / `.cia`。
