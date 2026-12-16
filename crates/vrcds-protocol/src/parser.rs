//! 流式零拷贝 JSON 字段投影解析器
//!
//! 关键性能策略（针对 3DS 268MHz ARM11 & 64MB FCRAM）：
//! 1. 使用 `serde::de::Visitor` + `IgnoredAny` 在词法扫描阶段直接丢弃所有无关字段，零多余堆分配。
//! 2. 避免构造 `serde_json::Value` DOM 树。
//! 3. `tags` 数组在解析流中实时折叠为 1 字节的 `TrustRank`（不分配 `Vec<String>`）。

use std::fmt;

use compact_str::CompactString;
use serde::de::{Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::Deserialize;

use crate::location::{parse_location, InstanceAccessType, ParsedLocation, RegionFlag};
use crate::models::{
    language_tag_to_official_zh, CurrentUserBrief, FriendFavoritesData, FriendSummary,
    InstanceSummary, NotificationItem, NotificationKind, Platform, ProfileOverview, ShowcasedBadge,
    TrustRank, UserStatus,
};

/// 仅提取 TrustRank 的流式 tags 消费器（零 Vec 分配）
struct TagsRankOnly(TrustRank);

impl<'de> Deserialize<'de> for TagsRankOnly {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct TagsVisitor;
        impl<'de> Visitor<'de> for TagsVisitor {
            type Value = TagsRankOnly;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a sequence of tag strings")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut rank = TrustRank::Visitor;
                while let Some(tag) = seq.next_element::<&str>()? {
                    if let Some(r) = TrustRank::from_tag(tag) {
                        if r > rank {
                            rank = r;
                        }
                    }
                }
                Ok(TagsRankOnly(rank))
            }
        }
        deserializer.deserialize_seq(TagsVisitor)
    }
}

/// 流式解析 `/auth/user/friends` 返回的好友数组
pub fn parse_friends_list(json: &str) -> Result<Vec<FriendSummary>, serde_json::Error> {
    struct FriendWrapper(FriendSummary);

    impl<'de> Deserialize<'de> for FriendWrapper {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            struct FriendVisitor;
            impl<'de> Visitor<'de> for FriendVisitor {
                type Value = FriendWrapper;
                fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                    f.write_str("a VRChat friend JSON object")
                }
                fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                    let mut id = CompactString::default();
                    let mut display_name = CompactString::default();
                    let mut status = UserStatus::Offline;
                    let mut status_description = CompactString::default();
                    let mut location = String::new();
                    let mut platform = Platform::Unknown;
                    let mut rank = TrustRank::Visitor;
                    let mut icon_url = String::new();
                    let mut avatar_url = String::new();

                    while let Some(key) = map.next_key::<&str>()? {
                        match key {
                            "id" => id = map.next_value()?,
                            "displayName" => display_name = map.next_value()?,
                            "status" => {
                                let s: CompactString = map.next_value()?;
                                status = UserStatus::from_api_str(&s);
                            }
                            "statusDescription" => {
                                status_description = map.next_value::<Option<CompactString>>()?.unwrap_or_default();
                            }
                            "location" => {
                                location = map.next_value::<Option<String>>()?.unwrap_or_default();
                            }
                            "platform" => {
                                let s: CompactString = map.next_value::<Option<CompactString>>()?.unwrap_or_default();
                                platform = Platform::from_api_str(&s);
                            }
                            "tags" => {
                                rank = map.next_value::<TagsRankOnly>()?.0;
                            }
                            "iconUrl" => {
                                icon_url = map.next_value::<Option<String>>()?.unwrap_or_default();
                            }
                            "currentAvatarImageUrl" => {
                                avatar_url = map.next_value::<Option<String>>()?.unwrap_or_default();
                            }
                            // 其余所有冗余字段零分配直接跳过
                            _ => {
                                let _ = map.next_value::<IgnoredAny>()?;
                            }
                        }
                    }

                    let avatar_raw_url = if !icon_url.is_empty() { icon_url } else { avatar_url };
                    let is_in_game = platform != Platform::Web
                        && !location.is_empty()
                        && location != "offline";

                    Ok(FriendWrapper(FriendSummary {
                        id,
                        display_name,
                        status,
                        status_description,
                        location,
                        platform,
                        rank,
                        avatar_raw_url,
                        is_in_game,
                    }))
                }
            }
            deserializer.deserialize_map(FriendVisitor)
        }
    }

    let wrapped: Vec<FriendWrapper> = serde_json::from_str(json)?;
    Ok(wrapped.into_iter().map(|w| w.0).collect())
}

/// 流式解析单次 `GET /instances/{loc}`（同步提取内嵌 `world` 对象，节省 50% 请求）
pub fn parse_instance_detail(json: &str) -> Result<InstanceSummary, serde_json::Error> {
    #[derive(Deserialize, Default)]
    struct RawPlatforms {
        #[serde(default)]
        standalonewindows: u16,
        #[serde(default)]
        android: u16,
        #[serde(default)]
        ios: u16,
    }

    #[derive(Deserialize, Default)]
    struct RawUnityPackage {
        #[serde(default)]
        platform: CompactString,
    }

    #[derive(Deserialize, Default)]
    struct RawEmbeddedWorld {
        #[serde(default)]
        id: CompactString,
        #[serde(default)]
        name: CompactString,
        #[serde(rename = "thumbnailImageUrl", default)]
        thumbnail_image_url: String,
        #[serde(rename = "imageUrl", default)]
        image_url: String,
        #[serde(rename = "unityPackages", default)]
        unity_packages: Vec<RawUnityPackage>,
    }

    #[derive(Deserialize)]
    struct RawInstance {
        #[serde(default)]
        location: String,
        #[serde(rename = "worldId", default)]
        world_id: CompactString,
        #[serde(rename = "displayName", default)]
        display_name: Option<CompactString>,
        #[serde(rename = "type", default)]
        inst_type: CompactString,
        #[serde(default)]
        region: CompactString,
        #[serde(default)]
        n_users: u16,
        #[serde(default)]
        capacity: u16,
        #[serde(default)]
        platforms: RawPlatforms,
        #[serde(default)]
        world: RawEmbeddedWorld,
    }

    let raw: RawInstance = serde_json::from_str(json)?;
    let parsed_loc = parse_location(&raw.location);
    let access_type = match raw.inst_type.as_str() {
        "public" => InstanceAccessType::Public,
        "hidden" => InstanceAccessType::FriendsPlus,
        "friends" => InstanceAccessType::Friends,
        "private" => InstanceAccessType::Invite,
        "group" => InstanceAccessType::Group,
        _ => match parsed_loc {
            ParsedLocation::World { access, .. } => access,
            _ => InstanceAccessType::Public,
        },
    };
    let region = if !raw.region.is_empty() {
        RegionFlag::from_code(&raw.region)
    } else if let ParsedLocation::World { region, .. } = parsed_loc {
        region
    } else {
        RegionFlag::Unknown
    };

    let world_thumb_raw_url = if !raw.world.thumbnail_image_url.is_empty() {
        raw.world.thumbnail_image_url
    } else {
        raw.world.image_url
    };

    let mut supports_windows = false;
    let mut supports_android = false;
    let mut supports_ios = false;
    for pkg in &raw.world.unity_packages {
        match pkg.platform.as_str() {
            "standalonewindows" => supports_windows = true,
            "android" => supports_android = true,
            "ios" => supports_ios = true,
            _ => {}
        }
    }
    if !supports_windows && !supports_android && !supports_ios {
        supports_windows = true;
        supports_android = raw.platforms.android > 0;
        supports_ios = raw.platforms.ios > 0;
    }

    Ok(InstanceSummary {
        location: raw.location,
        world_id: if !raw.world_id.is_empty() { raw.world_id } else { raw.world.id },
        world_name: raw.world.name,
        world_thumb_raw_url,
        room_display_name: raw.display_name.unwrap_or_default(),
        access_type,
        region,
        n_users: raw.n_users,
        capacity: raw.capacity,
        windows_users: raw.platforms.standalonewindows,
        android_users: raw.platforms.android,
        ios_users: raw.platforms.ios,
        supports_windows,
        supports_android,
        supports_ios,
    })
}

/// 流式解析 `GET /api/1/profile/{userId}` 个人/好友主页完整数据（全字段容忍 JSON null）
pub fn parse_profile_overview(json: &str) -> Result<ProfileOverview, serde_json::Error> {
    #[derive(Deserialize)]
    struct RawBadge {
        #[serde(rename = "badgeName", default)]
        badge_name: Option<CompactString>,
        #[serde(rename = "badgeImageUrl", default)]
        badge_image_url: Option<String>,
        #[serde(default)]
        showcased: Option<bool>,
    }

    #[derive(Deserialize)]
    struct RawProfile {
        #[serde(default)]
        id: Option<CompactString>,
        #[serde(rename = "displayName", default)]
        display_name: Option<CompactString>,
        #[serde(default)]
        pronouns: Option<CompactString>,
        #[serde(default)]
        status: Option<CompactString>,
        #[serde(rename = "statusDescription", default)]
        status_description: Option<CompactString>,
        #[serde(rename = "hasVrcPlus", default)]
        has_vrc_plus: Option<bool>,
        #[serde(rename = "bannerUrl", default)]
        banner_url: Option<String>,
        #[serde(rename = "iconUrl", default)]
        icon_url: Option<String>,
        #[serde(rename = "currentAvatarImageUrl", default)]
        avatar_url: Option<String>,
        #[serde(default)]
        bio: Option<String>,
        #[serde(rename = "bioLinks", default)]
        bio_links: Option<Vec<Option<String>>>,
        #[serde(default)]
        languages: Option<Vec<Option<CompactString>>>,
        #[serde(default)]
        tags: Option<Vec<Option<CompactString>>>,
        #[serde(default)]
        badges: Option<Vec<Option<RawBadge>>>,
    }

    let raw: RawProfile = serde_json::from_str(json)?;
    let mut languages: Vec<&'static str> = raw
        .languages
        .unwrap_or_default()
        .into_iter()
        .flatten()
        .filter_map(|tag| language_tag_to_official_zh(&tag))
        .collect();
    if languages.is_empty() {
        languages = raw
            .tags
            .unwrap_or_default()
            .into_iter()
            .flatten()
            .filter_map(|tag| language_tag_to_official_zh(&tag))
            .collect();
    }

    // 仅保留玩家勾选展示的透明 PNG 徽章（showcased == true）
    let showcased_badges = raw
        .badges
        .unwrap_or_default()
        .into_iter()
        .flatten()
        .filter_map(|b| {
            let url = b.badge_image_url.unwrap_or_default();
            if b.showcased.unwrap_or(false) && !url.is_empty() {
                Some(ShowcasedBadge {
                    name: b.badge_name.unwrap_or_default(),
                    image_url: url,
                })
            } else {
                None
            }
        })
        .collect();

    let icon = raw.icon_url.unwrap_or_default();
    let avatar_raw_url = if !icon.is_empty() {
        icon
    } else {
        raw.avatar_url.unwrap_or_default()
    };

    let bio_links = raw
        .bio_links
        .unwrap_or_default()
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .collect();

    Ok(ProfileOverview {
        id: raw.id.unwrap_or_default(),
        display_name: raw.display_name.unwrap_or_default(),
        pronouns: raw.pronouns.unwrap_or_default(),
        status: UserStatus::from_api_str(raw.status.as_deref().unwrap_or("")),
        status_description: raw.status_description.unwrap_or_default(),
        has_vrc_plus: raw.has_vrc_plus.unwrap_or(false),
        banner_raw_url: raw.banner_url.unwrap_or_default(),
        avatar_raw_url,
        bio: raw.bio.unwrap_or_default(),
        bio_links,
        languages,
        showcased_badges,
    })
}

/// 解析 `GET /auth/user` 当前用户基础信息与历史状态语 `statusHistory`
pub fn parse_current_user_brief(json: &str) -> Result<CurrentUserBrief, serde_json::Error> {
    #[derive(Deserialize)]
    struct RawPresence {
        #[serde(default)]
        world: CompactString,
        #[serde(default)]
        instance: CompactString,
        #[serde(default)]
        platform: CompactString,
    }
    #[derive(Deserialize)]
    struct RawAuthUser {
        #[serde(default)]
        id: CompactString,
        #[serde(rename = "displayName", default)]
        display_name: CompactString,
        #[serde(default)]
        status: CompactString,
        #[serde(rename = "statusDescription", default)]
        status_description: Option<CompactString>,
        #[serde(rename = "statusHistory", default)]
        status_history: Option<Vec<CompactString>>,
        #[serde(default)]
        presence: Option<RawPresence>,
    }
    let raw: RawAuthUser = serde_json::from_str(json)?;
    let (is_in_game, location) = match raw.presence {
        Some(p) if !p.world.is_empty() && p.world != "offline" && p.platform != "web" => {
            let loc = if p.instance.is_empty() {
                p.world.to_string()
            } else {
                format!("{}:{}", p.world, p.instance)
            };
            (true, loc)
        }
        _ => (false, String::new()),
    };
    Ok(CurrentUserBrief {
        id: raw.id,
        display_name: raw.display_name,
        status: UserStatus::from_api_str(&raw.status),
        status_description: raw.status_description.unwrap_or_default(),
        is_in_game,
        location,
        status_history: raw.status_history.unwrap_or_default(),
    })
}

/// 解析 v1 通知 (`GET /auth/user/notifications`)
pub fn parse_notifications_v1(json: &str) -> Result<Vec<NotificationItem>, serde_json::Error> {
    #[derive(Deserialize)]
    struct RawV1 {
        #[serde(default)]
        id: CompactString,
        #[serde(rename = "type", default)]
        kind: CompactString,
        #[serde(rename = "senderUsername", default)]
        sender_username: Option<CompactString>,
        #[serde(rename = "senderUserId", default)]
        sender_user_id: Option<CompactString>,
        #[serde(default)]
        message: Option<String>,
    }
    let list: Vec<RawV1> = serde_json::from_str(json)?;
    Ok(list
        .into_iter()
        .map(|n| NotificationItem {
            id: n.id,
            version: 1,
            kind: NotificationKind::from_api_str(&n.kind),
            title: n.sender_username.unwrap_or_else(|| CompactString::from("VRChat 好友")),
            message: n.message.unwrap_or_default(),
            sender_user_id: n.sender_user_id.unwrap_or_default(),
        })
        .collect())
}

/// 解析 v2 通知 (`GET /notifications`，含群组邀请、群组公告、Boop 等)
pub fn parse_notifications_v2(json: &str) -> Result<Vec<NotificationItem>, serde_json::Error> {
    #[derive(Deserialize)]
    struct RawV2 {
        #[serde(default)]
        id: CompactString,
        #[serde(rename = "type", default)]
        kind: CompactString,
        #[serde(default)]
        title: Option<CompactString>,
        #[serde(default)]
        message: Option<String>,
        #[serde(rename = "senderUserId", default)]
        sender_user_id: Option<CompactString>,
    }
    let list: Vec<RawV2> = serde_json::from_str(json)?;
    Ok(list
        .into_iter()
        .map(|n| NotificationItem {
            id: n.id,
            version: 2,
            kind: NotificationKind::from_api_str(&n.kind),
            title: n.title.unwrap_or_else(|| CompactString::from("系统通知")),
            message: n.message.unwrap_or_default(),
            sender_user_id: n.sender_user_id.unwrap_or_default(),
        })
        .collect())
}

/// 解析好友收藏夹自定义分组名 (`GET /favorite/groups?type=friend`) 与收藏好友列表 (`GET /favorites?type=friend&n=100`)
pub fn parse_friend_favorites(
    groups_json: &str,
    favs_json: &str,
) -> FriendFavoritesData {
    #[derive(Deserialize)]
    struct RawFavGroup {
        #[serde(default)]
        name: Option<CompactString>,
        #[serde(rename = "displayName", default)]
        display_name: Option<CompactString>,
    }

    #[derive(Deserialize)]
    struct RawFav {
        #[serde(rename = "favoriteId", default)]
        favorite_id: Option<CompactString>,
        #[serde(default)]
        tags: Option<Vec<Option<CompactString>>>,
    }

    let mut out = FriendFavoritesData::default();
    if let Ok(groups) = serde_json::from_str::<Vec<RawFavGroup>>(groups_json) {
        for g in groups {
            let idx = match g.name.as_deref() {
                Some("group_0") => Some(0usize),
                Some("group_1") => Some(1usize),
                Some("group_2") => Some(2usize),
                _ => None,
            };
            if let (Some(i), Some(dn)) = (idx, g.display_name) {
                let trimmed = dn.trim();
                if !trimmed.is_empty() {
                    out.group_names[i] = CompactString::new(trimmed);
                }
            }
        }
    }

    if let Ok(favs) = serde_json::from_str::<Vec<RawFav>>(favs_json) {
        for f in favs {
            if let Some(uid) = f.favorite_id {
                if uid.is_empty() {
                    continue;
                }
                for tag in f.tags.unwrap_or_default().into_iter().flatten() {
                    let idx = match tag.as_str() {
                        "group_0" => Some(0usize),
                        "group_1" => Some(1usize),
                        "group_2" => Some(2usize),
                        _ => None,
                    };
                    if let Some(i) = idx {
                        if !out.group_user_ids[i].contains(&uid) {
                            out.group_user_ids[i].push(uid.clone());
                        }
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::{parse_device_code_response, parse_device_status_response, DevicePollStatus};
    use crate::to_cdn_thumbnail_url;

    #[test]
    fn cdn_thumbnail_rewrites_file_and_image_urls() {
        let u1 = "https://api.vrchat.cloud/api/1/file/file_4d481abd-4ff8-4ac2-863b-f76f2a3b6b5b/1/file";
        assert_eq!(
            to_cdn_thumbnail_url(u1, 64).as_deref(),
            Some("https://api.vrchat.cloud/api/1/image/file_4d481abd-4ff8-4ac2-863b-f76f2a3b6b5b/1/64")
        );
        let u2 = "https://api.vrchat.cloud/api/1/image/file_e24074fc-8249-436b-b778-77e5f4ae62e9/6/256";
        assert_eq!(
            to_cdn_thumbnail_url(u2, 128).as_deref(),
            Some("https://api.vrchat.cloud/api/1/image/file_e24074fc-8249-436b-b778-77e5f4ae62e9/6/128")
        );
    }

    #[test]
    fn device_login_rejects_untrusted_host() {
        let bad = r#"{"deviceCode":"abc","verificationUrlComplete":"https://evil.example/home/device?code=1"}"#;
        assert!(parse_device_code_response(200, bad).is_err());

        let ok = r#"{"deviceCode":"abc","verificationUrlComplete":"https://vrchat.com/home/device?code=GYT1SLL3","interval":5,"expiresIn":300}"#;
        let sess = parse_device_code_response(200, ok).unwrap();
        assert_eq!(sess.interval_secs, 5);
        assert_eq!(sess.expires_in_secs, 300);

        assert_eq!(
            parse_device_status_response(400, r#"{"error":{"message":"authorization_pending"}}"#),
            DevicePollStatus::Pending
        );
    }

    #[test]
    fn friends_stream_projection_ignores_extra_fields() {
        let sample = r#"[
            {
                "id": "usr_1",
                "displayName": "希希希希希来",
                "status": "join me",
                "statusDescription": "",
                "location": "wrld_6a6b7552-d353-460f-8d3f-dd7d202096a7:68446~hidden(usr_1)~region(jp)",
                "platform": "standalonewindows",
                "tags": ["language_zho", "system_trust_veteran"],
                "iconUrl": "https://api.vrchat.cloud/api/1/file/file_aaa/1/file",
                "unusedHeavyBlob": {"a": [1,2,3,4,5]}
            },
            {
                "id": "usr_2",
                "displayName": "WebFriend",
                "status": "active",
                "location": "offline",
                "platform": "web",
                "tags": ["system_trust_known"]
            }
        ]"#;
        let friends = parse_friends_list(sample).unwrap();
        assert_eq!(friends.len(), 2);
        assert_eq!(friends[0].rank, TrustRank::Trusted);
        assert!(friends[0].is_in_game);
        assert!(!friends[1].is_in_game);
        assert_eq!(friends[1].platform, Platform::Web);
    }

    #[test]
    fn instance_projection_extracts_embedded_world_and_platforms() {
        let sample = r#"{
            "location": "wrld_abc:123~hidden(usr_1)~region(jp)",
            "worldId": "wrld_abc",
            "displayName": "希希希希希来 的房间",
            "type": "hidden",
            "region": "jp",
            "n_users": 4,
            "capacity": 40,
            "platforms": {"standalonewindows": 2, "android": 1, "ios": 1},
            "world": {
                "id": "wrld_abc",
                "name": "拾光KTV · Timeglow KTV",
                "thumbnailImageUrl": "https://api.vrchat.cloud/api/1/image/file_xxx/1/256"
            }
        }"#;
        let inst = parse_instance_detail(sample).unwrap();
        assert_eq!(inst.world_name, "拾光KTV · Timeglow KTV");
        assert_eq!(inst.region, RegionFlag::Jp);
        assert_eq!(inst.access_type, InstanceAccessType::FriendsPlus);
        assert_eq!(inst.windows_users, 2);
        assert_eq!(inst.android_users, 1);
        assert_eq!(inst.ios_users, 1);
    }

    #[test]
    fn profile_projection_keeps_official_mandarin_and_showcased_badges_only() {
        let sample = r#"{
            "id": "usr_me",
            "displayName": "mdogwoop",
            "pronouns": "he/him",
            "status": "ask me",
            "statusDescription": "zyon载音",
            "hasVrcPlus": true,
            "bio": "We have never trusted.",
            "bioLinks": ["https://open.spotify.com/track/1"],
            "languages": ["language_zho", "language_cmn", "language_eng"],
            "badges": [
                {"badgeName": "4 周年", "badgeImageUrl": "https://assets.vrchat.com/1.png", "showcased": true},
                {"badgeName": "赞助者", "badgeImageUrl": "https://assets.vrchat.com/2.png", "showcased": false}
            ]
        }"#;
        let p = parse_profile_overview(sample).unwrap();
        assert_eq!(p.languages, vec!["中文", "官话", "English"]);
        assert_eq!(p.showcased_badges.len(), 1);
        assert_eq!(p.showcased_badges[0].name, "4 周年");
    }
}
