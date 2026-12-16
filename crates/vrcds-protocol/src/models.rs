//! VRCDS 紧凑领域数据模型（针对 3DS 64MB FCRAM 优化）

use compact_str::CompactString;

use crate::location::{InstanceAccessType, RegionFlag};

/// VRChat 在线状态四色枚举（仅占 1 字节）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum UserStatus {
    JoinMe = 0,
    Active = 1,
    AskMe = 2,
    Busy = 3,
    Offline = 4,
}

impl UserStatus {
    pub fn from_api_str(s: &str) -> Self {
        match s {
            "join me" => Self::JoinMe,
            "active" => Self::Active,
            "ask me" => Self::AskMe,
            "busy" => Self::Busy,
            _ => Self::Offline,
        }
    }

    pub fn display_label(self) -> &'static str {
        match self {
            Self::JoinMe => "Join Me",
            Self::Active => "Active",
            Self::AskMe => "Ask Me",
            Self::Busy => "DND",
            Self::Offline => "Offline",
        }
    }
}

/// 玩家当前登录平台（UI 详情页映射为 Windows / Android / Apple 矢量图标）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Platform {
    Windows = 0,
    Android = 1,
    Ios = 2,
    Web = 3,
    Unknown = 4,
}

impl Platform {
    pub fn from_api_str(s: &str) -> Self {
        match s {
            "standalonewindows" => Self::Windows,
            "android" => Self::Android,
            "ios" => Self::Ios,
            "web" => Self::Web,
            _ => Self::Unknown,
        }
    }
}

/// 信任等级枚举（从 tags 中提取，无需在内存中长期保留完整 tags 数组）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum TrustRank {
    Visitor = 0,
    NewUser = 1,
    User = 2,
    Known = 3,
    Trusted = 4,
}

impl TrustRank {
    pub fn from_tag(tag: &str) -> Option<Self> {
        match tag {
            "system_trust_veteran" => Some(Self::Trusted),
            "system_trust_trusted" => Some(Self::Known),
            "system_trust_known" => Some(Self::User),
            "system_trust_basic" => Some(Self::NewUser),
            _ => None,
        }
    }

    pub fn display_label(self) -> &'static str {
        match self {
            Self::Visitor => "Visitor",
            Self::NewUser => "New User",
            Self::User => "User",
            Self::Known => "Known",
            Self::Trusted => "Trusted",
        }
    }
}

/// VRChat 官方中文语言标签映射（同时兼容 `/profile/{id}` 无前缀短码与 `/users/{id}` 的 `language_` 前缀）
pub fn language_tag_to_official_zh(tag: &str) -> Option<&'static str> {
    let code = tag.strip_prefix("language_").unwrap_or(tag);
    match code {
        "zho" => Some("中文"),
        "cmn" => Some("官话"),
        "yue" => Some("粤语"),
        "eng" => Some("English"),
        "jpn" => Some("日本語"),
        "kor" => Some("한국어"),
        "rus" => Some("Русский"),
        "deu" => Some("Deutsch"),
        "fra" => Some("Français"),
        "spa" => Some("Español"),
        _ => None,
    }
}

/// 好友精简投影（由 `/auth/user/friends` 流式投影而来，不含任何冗余字段）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FriendSummary {
    pub id: CompactString,
    pub display_name: CompactString,
    pub status: UserStatus,
    pub status_description: CompactString,
    /// 原始 location，用于房间聚合去重与请求 `/instances/{loc}`
    pub location: String,
    pub platform: Platform,
    pub rank: TrustRank,
    /// 优先 `iconUrl`，为空时回退 `currentAvatarImageUrl`
    pub avatar_raw_url: String,
    /// 是否正在游戏内在线（用于区分实心圆点 vs 空心圆圈）
    pub is_in_game: bool,
}

/// 实例与世界精简投影（单次 `GET /instances/{loc}` 即可同时拿到世界名/封面/人数/平台分布）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstanceSummary {
    pub location: String,
    pub world_id: CompactString,
    pub world_name: CompactString,
    pub world_thumb_raw_url: String,
    pub room_display_name: CompactString,
    pub access_type: InstanceAccessType,
    pub region: RegionFlag,
    pub n_users: u16,
    pub capacity: u16,
    pub windows_users: u16,
    pub android_users: u16,
    pub ios_users: u16,
    /// 该世界支持的平台（来自 `world.unityPackages`）
    pub supports_windows: bool,
    pub supports_android: bool,
    pub supports_ios: bool,
}

/// 展示中的透明 PNG 徽章（仅保留 `showcased == true` 的徽章）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShowcasedBadge {
    pub name: CompactString,
    pub image_url: String,
}

/// 个人/好友主页完整投影（来自 `GET /api/1/profile/{id}`）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileOverview {
    pub id: CompactString,
    pub display_name: CompactString,
    pub pronouns: CompactString,
    pub status: UserStatus,
    pub status_description: CompactString,
    pub has_vrc_plus: bool,
    pub banner_raw_url: String,
    pub avatar_raw_url: String,
    pub bio: String,
    pub bio_links: Vec<String>,
    pub languages: Vec<&'static str>,
    pub showcased_badges: Vec<ShowcasedBadge>,
}

/// 通知类型枚举（对齐 VRCX v1 + v2 通知接口）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum NotificationKind {
    Invite,
    FriendRequest,
    RequestInvite,
    GroupInvite,
    GroupAnnouncement,
    Boop,
    Other,
}

impl NotificationKind {
    pub fn from_api_str(s: &str) -> Self {
        match s {
            "invite" => Self::Invite,
            "friendRequest" => Self::FriendRequest,
            "requestInvite" => Self::RequestInvite,
            "group.invite" => Self::GroupInvite,
            "group.announcement" | "group.informative" => Self::GroupAnnouncement,
            "boop" => Self::Boop,
            _ => Self::Other,
        }
    }

    pub fn display_label(self) -> &'static str {
        match self {
            Self::Invite => "房间邀请",
            Self::FriendRequest => "好友申请",
            Self::RequestInvite => "请求邀请",
            Self::GroupInvite => "群组邀请",
            Self::GroupAnnouncement => "群组公告",
            Self::Boop => "Boop",
            Self::Other => "系统通知",
        }
    }

    /// 该通知类型在 3DS 通知卡片右侧展示的动作按钮组合（✓ 同意 / ✕ 拒绝 / 🗑 删除）
    pub fn supported_actions(self) -> (bool, bool, bool) {
        match self {
            Self::Invite | Self::FriendRequest | Self::RequestInvite | Self::GroupInvite => {
                (true, true, true)
            }
            Self::Boop => (true, false, true),
            Self::GroupAnnouncement | Self::Other => (false, false, true),
        }
    }
}

/// 统一通知条目（兼容 v1 `/auth/user/notifications` 与 v2 `/notifications`）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationItem {
    pub id: CompactString,
    pub version: u8,
    pub kind: NotificationKind,
    pub title: CompactString,
    pub message: String,
    pub sender_user_id: CompactString,
}

/// 当前登录用户精简信息（来自 `/auth/user`）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurrentUserBrief {
    pub id: CompactString,
    pub display_name: CompactString,
    pub status: UserStatus,
    pub status_description: CompactString,
    pub is_in_game: bool,
    pub location: String,
    pub status_history: Vec<CompactString>,
}

/// 好友收藏夹分组数据（固定 3 组：group_0 / group_1 / group_2，支持玩家自定义显示名）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FriendFavoritesData {
    /// 3 个收藏夹的显示名称（优先使用 VRChat 自定义名，如 "lsb staff"）
    pub group_names: [CompactString; 3],
    /// 3 个收藏夹各自包含的 `user_id` 列表
    pub group_user_ids: [Vec<CompactString>; 3],
}

impl Default for FriendFavoritesData {
    fn default() -> Self {
        Self {
            group_names: [
                CompactString::new("Group 1"),
                CompactString::new("Group 2"),
                CompactString::new("Group 3"),
            ],
            group_user_ids: [Vec::new(), Vec::new(), Vec::new()],
        }
    }
}
