//! 零依赖 VRChat Location / Instance 标签解析器
//!
//! 兼容 VRCX-0 `vrchat-location` 解析语义，支持零拷贝解析如下格式：
//! `wrld_6a6b7552-d353-460f-8d3f-dd7d202096a7:68446~hidden(usr_xxx)~region(jp)`

use compact_str::CompactString;

/// 服务器区域国旗枚举（UI 层直接映射为矢量/图集国旗图标，不展示英文缩写）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RegionFlag {
    Jp,
    Us,
    Eu,
    Gb,
    Unknown,
}

impl RegionFlag {
    pub fn from_code(code: &str) -> Self {
        match code {
            "jp" => Self::Jp,
            "us" | "usw" | "use" => Self::Us,
            "eu" => Self::Eu,
            "gb" | "uk" => Self::Gb,
            _ => Self::Unknown,
        }
    }
}

/// 实例访问权限类型
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InstanceAccessType {
    Public,
    FriendsPlus,
    Friends,
    InvitePlus,
    Invite,
    Group,
    GroupPlus,
    GroupPublic,
}

impl InstanceAccessType {
    pub fn display_label(self) -> &'static str {
        match self {
            Self::Public => "Public",
            Self::FriendsPlus => "Friends+",
            Self::Friends => "Friends",
            Self::InvitePlus => "Invite+",
            Self::Invite => "Invite",
            Self::Group => "Group",
            Self::GroupPlus => "Group+",
            Self::GroupPublic => "Group Public",
        }
    }
}

/// 解析后的好友位置状态
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedLocation {
    /// 离线（若 platform == Web 则为网页端活跃）
    Offline,
    /// 私人房间（位置隐藏）
    Private,
    /// 正在切换世界途中
    Traveling,
    /// 可见的世界实例
    World {
        world_id: CompactString,
        instance_id: CompactString,
        access: InstanceAccessType,
        region: RegionFlag,
        owner_id: Option<CompactString>,
    },
}

/// 解析 VRChat 原始 `location` 字符串
pub fn parse_location(raw: &str) -> ParsedLocation {
    let s = raw.trim();
    if s.is_empty() || s == "offline" {
        return ParsedLocation::Offline;
    }
    if s == "private" {
        return ParsedLocation::Private;
    }
    if s == "traveling" {
        return ParsedLocation::Traveling;
    }

    let Some((world_id, instance_part)) = s.split_once(':') else {
        return ParsedLocation::Private;
    };
    if !world_id.starts_with("wrld_") {
        return ParsedLocation::Private;
    }

    let mut access = InstanceAccessType::Public;
    let mut region = RegionFlag::Us; // VRChat 缺省 region 为 US
    let mut owner_id: Option<CompactString> = None;
    let mut group_access: Option<&str> = None;

    for tag in instance_part.split('~').skip(1) {
        if let Some(val) = extract_paren(tag, "region") {
            region = RegionFlag::from_code(val);
        } else if let Some(val) = extract_paren(tag, "hidden") {
            access = InstanceAccessType::FriendsPlus;
            owner_id = Some(CompactString::from(val));
        } else if let Some(val) = extract_paren(tag, "friends") {
            access = InstanceAccessType::Friends;
            owner_id = Some(CompactString::from(val));
        } else if let Some(val) = extract_paren(tag, "private") {
            access = InstanceAccessType::Invite;
            owner_id = Some(CompactString::from(val));
        } else if let Some(val) = extract_paren(tag, "group") {
            access = InstanceAccessType::Group;
            owner_id = Some(CompactString::from(val));
        } else if let Some(val) = extract_paren(tag, "groupAccessType") {
            group_access = Some(val);
        } else if tag == "canRequestInvite" && access == InstanceAccessType::Invite {
            access = InstanceAccessType::InvitePlus;
        }
    }

    if access == InstanceAccessType::Group {
        match group_access {
            Some("plus") => access = InstanceAccessType::GroupPlus,
            Some("public") => access = InstanceAccessType::GroupPublic,
            _ => {}
        }
    }

    ParsedLocation::World {
        world_id: CompactString::from(world_id),
        instance_id: CompactString::from(instance_part),
        access,
        region,
        owner_id,
    }
}

fn extract_paren<'a>(segment: &'a str, prefix: &str) -> Option<&'a str> {
    let rest = segment.strip_prefix(prefix)?;
    let inner = rest.strip_prefix('(')?.strip_suffix(')')?;
    Some(inner)
}
